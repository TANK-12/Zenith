//! A strict, small HTTP/1.1 reader and writer for one request per connection.
//!
//! Limits are fixed and low because only this machine talks to zenithd:
//! 16 KiB of request head, 1 MiB of body, no chunked bodies. Every response
//! closes the connection.

use crate::json::Value;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};

/// The largest request head (request line and headers) accepted.
pub const MAX_HEAD: usize = 16 * 1024;
/// The largest request body accepted.
pub const MAX_BODY: usize = 1024 * 1024;

/// One parsed request.
#[derive(Debug, Default)]
pub struct Request {
    /// GET, POST and so on.
    pub method: String,
    /// The decoded path, without the query.
    pub path: String,
    /// The decoded query pairs, in order.
    pub query: Vec<(String, String)>,
    /// Header names in lower case, values trimmed.
    pub headers: Vec<(String, String)>,
    /// The body bytes.
    pub body: Vec<u8>,
}

impl Request {
    /// The first header with this (lower-case) name.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// The first value of the cookie `name` in the `Cookie` headers, if sent.
    pub fn cookie(&self, name: &str) -> Option<&str> {
        self.cookies(name).next()
    }

    /// Every value of the cookie `name`, in the order sent. A browser sends
    /// several when cookies of one name come from different paths or ports
    /// of the same address, so a check must look at all of them.
    pub fn cookies<'a, 'n>(&'a self, name: &'n str) -> impl Iterator<Item = &'a str> + use<'a, 'n> {
        self.headers
            .iter()
            .filter(|(k, _)| k == "cookie")
            .flat_map(|(_, v)| v.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .filter(move |(k, _)| k.trim() == name)
            .map(|(_, v)| v.trim().trim_matches('"'))
    }

    /// The body's fields when it is a form (`application/x-www-form-urlencoded`);
    /// `None` for another content type or a bad encoding.
    pub fn form(&self) -> Option<Vec<(String, String)>> {
        let ct = self.header("content-type").unwrap_or("");
        if !ct.starts_with("application/x-www-form-urlencoded") {
            return None;
        }
        std::str::from_utf8(&self.body).ok().and_then(parse_pairs)
    }

    /// The first query value with this name.
    pub fn query_value(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Why a request could not be read; each maps to a status code.
#[derive(Debug)]
pub enum ReadError {
    /// The peer closed or timed out before a whole request arrived.
    Closed,
    /// The request is malformed or too large: the status and a short reason.
    Bad(u16, &'static str),
}

/// Reads one request from `stream`.
pub fn read_request(stream: &mut impl Read) -> Result<Request, ReadError> {
    let mut buf: Vec<u8> = Vec::with_capacity(2048);
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(i) = find(&buf, b"\r\n\r\n") {
            break i;
        }
        if buf.len() > MAX_HEAD {
            return Err(ReadError::Bad(431, "request head too large"));
        }
        let n = stream.read(&mut chunk).map_err(|_| ReadError::Closed)?;
        if n == 0 {
            return Err(ReadError::Closed);
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    if head_end > MAX_HEAD {
        return Err(ReadError::Bad(431, "request head too large"));
    }
    let head = std::str::from_utf8(&buf[..head_end])
        .map_err(|_| ReadError::Bad(400, "request head is not text"))?;
    let mut lines = head.split("\r\n");
    let line = lines.next().unwrap_or("");
    let mut parts = line.split(' ');
    let (method, target, version) = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(m), Some(t), Some(v), None) => (m, t, v),
        _ => return Err(ReadError::Bad(400, "bad request line")),
    };
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return Err(ReadError::Bad(505, "only HTTP/1.x"));
    }
    if method.is_empty() || !method.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(ReadError::Bad(400, "bad method"));
    }
    if !target.starts_with('/') {
        return Err(ReadError::Bad(400, "only path targets"));
    }
    let mut headers = Vec::new();
    for l in lines {
        let (name, value) = l
            .split_once(':')
            .ok_or(ReadError::Bad(400, "bad header line"))?;
        if name.is_empty() || !name.bytes().all(is_token_char) {
            return Err(ReadError::Bad(400, "bad header name"));
        }
        headers.push((name.to_ascii_lowercase(), value.trim().to_string()));
    }
    if headers.len() > 100 {
        return Err(ReadError::Bad(431, "too many headers"));
    }
    if headers.iter().filter(|(k, _)| k == "host").count() > 1 {
        return Err(ReadError::Bad(400, "host given twice"));
    }
    if headers.iter().any(|(k, _)| k == "transfer-encoding") {
        return Err(ReadError::Bad(501, "chunked bodies are not accepted"));
    }
    let lengths: Vec<&str> = headers
        .iter()
        .filter(|(k, _)| k == "content-length")
        .map(|(_, v)| v.as_str())
        .collect();
    let length = match lengths.as_slice() {
        [] => 0,
        [one] if !one.is_empty() && one.bytes().all(|b| b.is_ascii_digit()) => one
            .parse::<usize>()
            .map_err(|_| ReadError::Bad(413, "body too large"))?,
        [_] => return Err(ReadError::Bad(400, "bad content-length")),
        _ => return Err(ReadError::Bad(400, "content-length given twice")),
    };
    if length > MAX_BODY {
        return Err(ReadError::Bad(413, "body too large"));
    }
    let mut body = buf[head_end + 4..].to_vec();
    if body.len() > length {
        return Err(ReadError::Bad(400, "more body than content-length"));
    }
    while body.len() < length {
        let want = (length - body.len()).min(chunk.len());
        let n = stream
            .read(&mut chunk[..want])
            .map_err(|_| ReadError::Closed)?;
        if n == 0 {
            return Err(ReadError::Closed);
        }
        body.extend_from_slice(&chunk[..n]);
    }
    let (raw_path, raw_query) = target.split_once('?').unwrap_or((target, ""));
    let path = percent_decode(raw_path, false).ok_or(ReadError::Bad(400, "bad path encoding"))?;
    if path.contains('\0') {
        return Err(ReadError::Bad(400, "bad path"));
    }
    let query = parse_pairs(raw_query).ok_or(ReadError::Bad(400, "bad query encoding"))?;
    Ok(Request {
        method: method.to_string(),
        path,
        query,
        headers,
        body,
    })
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Decodes %XX escapes (and `+` as a space when `plus` is set); `None`
/// for a bad escape or bytes that are not UTF-8.
pub fn percent_decode(text: &str, plus: bool) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b'+' if plus => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Parses `a=1&b=two` (a query or a form body).
pub fn parse_pairs(text: &str) -> Option<Vec<(String, String)>> {
    let mut out = Vec::new();
    for part in text.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = part.split_once('=').unwrap_or((part, ""));
        out.push((percent_decode(k, true)?, percent_decode(v, true)?));
    }
    Some(out)
}

/// A response body.
#[derive(Debug)]
pub enum Body {
    /// Bytes in memory.
    Bytes(Vec<u8>),
    /// A byte range of an open file.
    File {
        /// The file.
        file: File,
        /// The first byte to send.
        start: u64,
        /// How many bytes to send.
        len: u64,
    },
}

/// One response.
#[derive(Debug)]
pub struct Response {
    /// The status code.
    pub status: u16,
    /// Extra headers.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Body,
}

impl Response {
    /// A response with a body and content type.
    pub fn new(status: u16, content_type: &str, body: impl Into<Vec<u8>>) -> Response {
        Response {
            status,
            headers: vec![("Content-Type".into(), content_type.into())],
            body: Body::Bytes(body.into()),
        }
    }

    /// A JSON response.
    pub fn json(status: u16, value: &Value) -> Response {
        Response::new(status, "application/json; charset=utf-8", value.to_json())
            .with("Cache-Control", "no-store")
    }

    /// A JSON error: `{"error": message}`.
    pub fn error(status: u16, message: &str) -> Response {
        Response::json(
            status,
            &Value::Obj(vec![("error".into(), Value::from(message))]),
        )
    }

    /// A plain-text response.
    pub fn text(status: u16, text: &str) -> Response {
        Response::new(status, "text/plain; charset=utf-8", text)
    }

    /// A 303 redirect.
    pub fn see_other(location: &str) -> Response {
        Response::new(303, "text/plain; charset=utf-8", "").with("Location", location)
    }

    /// Adds a header.
    pub fn with(mut self, name: &str, value: &str) -> Response {
        self.headers.push((name.into(), value.into()));
        self
    }
}

/// The reason phrase for a status code.
pub fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        206 => "Partial Content",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        416 => "Range Not Satisfiable",
        421 => "Misdirected Request",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        505 => "HTTP Version Not Supported",
        _ => "Unknown",
    }
}

/// Writes the response and its body (no body for HEAD).
pub fn write_response(out: &mut impl Write, resp: Response, head_only: bool) -> io::Result<()> {
    let len = match &resp.body {
        Body::Bytes(b) => b.len() as u64,
        Body::File { len, .. } => *len,
    };
    let mut head = format!("HTTP/1.1 {} {}\r\n", resp.status, reason(resp.status));
    for (k, v) in &resp.headers {
        // Header values are made by zenithd; drop any line breaks defensively.
        let v: String = v.chars().filter(|c| *c != '\r' && *c != '\n').collect();
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str(&format!(
        "Content-Length: {len}\r\nConnection: close\r\n\r\n"
    ));
    out.write_all(head.as_bytes())?;
    if head_only {
        return out.flush();
    }
    match resp.body {
        Body::Bytes(b) => out.write_all(&b)?,
        Body::File {
            mut file,
            start,
            len,
        } => {
            file.seek(SeekFrom::Start(start))?;
            let copied = io::copy(&mut file.take(len), out)?;
            if copied != len {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "file shrank"));
            }
        }
    }
    out.flush()
}

/// Parses a `Range: bytes=...` header against a file size. `Ok(None)` means
/// send it all; `Ok(Some((start, len)))` one part; `Err(())` means 416.
///
/// zenithd does not write `multipart/byteranges`, so a header with several
/// parts gets the whole file when every part is well formed and at least one
/// overlaps the file (RFC 9110, section 14.2, lets a server ignore such a
/// header); a malformed part, or none that overlaps, is still 416.
#[allow(clippy::result_unit_err)]
pub fn byte_range(header: Option<&str>, size: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(h) = header else { return Ok(None) };
    let spec = h.strip_prefix("bytes=").ok_or(())?.trim();
    if spec.contains(',') {
        let mut satisfiable = 0;
        for part in spec.split(',') {
            match single_byte_range(part.trim(), size) {
                Ok(_) => satisfiable += 1,
                Err(true) => return Err(()),
                Err(false) => {}
            }
        }
        return if satisfiable > 0 { Ok(None) } else { Err(()) };
    }
    single_byte_range(spec, size).map(Some).map_err(|_| ())
}

/// One range part (`a-b`, `a-` or `-n`) as `(start, len)` within `0..size`.
/// `Err(true)` means the part is malformed; `Err(false)` that it is well
/// formed but does not overlap the file.
fn single_byte_range(part: &str, size: u64) -> Result<(u64, u64), bool> {
    let (a, b) = part.split_once('-').ok_or(true)?;
    let num = |t: &str| -> Result<u64, bool> {
        if t.is_empty() || !t.bytes().all(|c| c.is_ascii_digit()) {
            return Err(true);
        }
        t.parse().map_err(|_| true)
    };
    let (start, end) = if a.is_empty() {
        let n = num(b)?;
        if n == 0 {
            return Err(true);
        }
        if size == 0 {
            return Err(false);
        }
        (size.saturating_sub(n), size - 1)
    } else {
        let start = num(a)?;
        let end = if b.is_empty() {
            None
        } else {
            let end = num(b)?;
            if end < start {
                return Err(true);
            }
            Some(end)
        };
        if start >= size {
            return Err(false);
        }
        (start, end.unwrap_or(u64::MAX).min(size - 1))
    };
    Ok((start, end - start + 1))
}

/// The content type for a file name, by extension.
pub fn content_type(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    match ext.to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "webmanifest" => "application/manifest+json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "txt" | "md" => "text/plain; charset=utf-8",
        "mp3" => "audio/mpeg",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/ogg; codecs=opus",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &[u8]) -> Result<Request, ReadError> {
        read_request(&mut &text[..])
    }

    #[test]
    fn reads_a_post_with_body_and_query() {
        let r =
            read(b"POST /a%20b?x=1&y=two+words HTTP/1.1\r\nHost: h\r\nContent-Length: 2\r\n\r\nhi")
                .unwrap();
        assert_eq!(r.method, "POST");
        assert_eq!(r.path, "/a b");
        assert_eq!(r.query_value("y"), Some("two words"));
        assert_eq!(r.header("host"), Some("h"));
        assert_eq!(r.body, b"hi");
    }

    #[test]
    fn refuses_bad_requests() {
        let cases: [(&[u8], u16); 10] = [
            (b"GET / HTTP/2\r\n\r\n", 505),
            (b"get / HTTP/1.1\r\n\r\n", 400),
            (b"GET http://x/ HTTP/1.1\r\n\r\n", 400),
            (b"GET / HTTP/1.1\r\nBad Header: x\r\n\r\n", 400),
            (
                b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
                501,
            ),
            (
                b"POST / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n",
                400,
            ),
            (b"POST / HTTP/1.1\r\nContent-Length: 99999999\r\n\r\n", 413),
            (b"POST / HTTP/1.1\r\nContent-Length: +1\r\n\r\nx", 400),
            (b"GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n", 400),
            (b"GET /%zz HTTP/1.1\r\n\r\n", 400),
        ];
        for (text, status) in cases {
            match read(text) {
                Err(ReadError::Bad(s, _)) => {
                    assert_eq!(s, status, "{:?}", String::from_utf8_lossy(text))
                }
                other => panic!("{:?}: {other:?}", String::from_utf8_lossy(text)),
            }
        }
        let big = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(MAX_HEAD));
        assert!(matches!(read(big.as_bytes()), Err(ReadError::Bad(431, _))));
        assert!(matches!(
            read(b"GET / HTTP/1.1\r\n"),
            Err(ReadError::Closed)
        ));
    }

    #[test]
    fn reads_cookies_and_forms() {
        let r = read(
            b"POST /pair HTTP/1.1\r\nCookie: a=1; Zenith-Device=abc ; b=2\r\n\
Content-Type: application/x-www-form-urlencoded\r\nContent-Length: 26\r\n\r\n\
code=123+456&device_name=P",
        )
        .unwrap();
        assert_eq!(r.cookie("Zenith-Device"), Some("abc"));
        assert_eq!(r.cookie("b"), Some("2"));
        assert_eq!(r.cookie("c"), None);
        let two =
            read(b"GET / HTTP/1.1\r\nCookie: Zenith-Device=old; a=1; Zenith-Device=new\r\n\r\n")
                .unwrap();
        assert_eq!(two.cookie("Zenith-Device"), Some("old"));
        assert_eq!(
            two.cookies("Zenith-Device").collect::<Vec<_>>(),
            ["old", "new"]
        );
        let form = r.form().unwrap();
        assert_eq!(form[0], ("code".into(), "123 456".into()));
        assert_eq!(
            content_type("app.webmanifest"),
            "application/manifest+json; charset=utf-8"
        );
    }

    #[test]
    fn short_body_is_a_closed_connection() {
        assert!(matches!(
            read(b"POST / HTTP/1.1\r\nContent-Length: 5\r\n\r\nab"),
            Err(ReadError::Closed)
        ));
    }

    #[test]
    fn parses_byte_ranges() {
        assert_eq!(byte_range(None, 10), Ok(None));
        assert_eq!(byte_range(Some("bytes=0-3"), 10), Ok(Some((0, 4))));
        assert_eq!(byte_range(Some("bytes=5-"), 10), Ok(Some((5, 5))));
        assert_eq!(byte_range(Some("bytes=-3"), 10), Ok(Some((7, 3))));
        assert_eq!(byte_range(Some("bytes=8-100"), 10), Ok(Some((8, 2))));
        assert_eq!(byte_range(Some("bytes=10-"), 10), Err(()));
        assert_eq!(byte_range(Some("bytes=3-1"), 10), Err(()));
        assert_eq!(byte_range(Some("bytes=-0"), 10), Err(()));
        assert_eq!(byte_range(Some("bytes=+1-2"), 10), Err(()));
        assert_eq!(byte_range(Some("bytes=-"), 10), Err(()));
        assert_eq!(byte_range(Some("bytes=0-0"), 0), Err(()));
        // Several parts: the whole file when one fits and all are well formed.
        assert_eq!(byte_range(Some("bytes=0-1,3-4"), 10), Ok(None));
        assert_eq!(byte_range(Some("bytes=0-3, 999-1000"), 10), Ok(None));
        assert_eq!(byte_range(Some("bytes=-2, 50-"), 10), Ok(None));
        assert_eq!(byte_range(Some("bytes=500-600, 700-800"), 50), Err(()));
        assert_eq!(byte_range(Some("bytes=0-3, bad"), 10), Err(()));
        assert_eq!(byte_range(Some("bytes=0-3, "), 10), Err(()));
        assert_eq!(byte_range(Some("bytes=0-3, 5-2"), 10), Err(()));
        assert_eq!(byte_range(Some("bytes=0-3, -0"), 10), Err(()));
        assert_eq!(byte_range(Some("bytes=-1, -1"), 0), Err(()));
        assert_eq!(byte_range(Some("items=0-1"), 10), Err(()));
    }

    #[test]
    fn writes_a_response_with_length_and_close() {
        let mut out = Vec::new();
        write_response(
            &mut out,
            Response::text(200, "hi").with("X-A", "b\r\nEvil: 1"),
            false,
        )
        .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(text.contains("X-A: bEvil: 1\r\n"));
        assert!(text.contains("Content-Length: 2\r\nConnection: close\r\n\r\nhi"));
    }
}
