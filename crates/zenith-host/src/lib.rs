//! zenith-host's logic, apart from the window so it is tested without a display: which port
//! zenithd answers on, whether what answers there is zenithd, starting zenithd when nothing
//! does, which links may leave for the system's browser, the page shown when zenithd
//! cannot be reached, how often a stopped zenithd is started again, and the desktop entry.

use std::collections::hash_map::RandomState;
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

/// zenithd's port when ZENITH_PORT is not set (zenithd's own default).
pub const DEFAULT_PORT: u16 = 47860;

/// The port to use: ZENITH_PORT's value when given, else 47860.
pub fn port_from(var: Option<String>) -> Result<u16, String> {
    match var {
        None => Ok(DEFAULT_PORT),
        Some(v) => v
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|p| *p != 0)
            .ok_or_else(|| format!("ZENITH_PORT is \"{v}\", not a port from 1 to 65535")),
    }
}

/// The address the window opens: zenithd's root, which sends on to the shell face.
pub fn home_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/")
}

/// zenithd's health, as far as the window needs it.
#[derive(Debug, Default, PartialEq, Eq, Clone)]
pub struct Health {
    /// The answering zenithd's process id (older zenithd builds do not say).
    pub pid: Option<u32>,
    /// The answering zenithd's version string (e.g. `0.1.0`).
    pub version: Option<String>,
    /// The answering zenithd's hashed `ZENITH_HOME` identifier (16 hex chars).
    pub home: Option<String>,
    /// The answering zenithd's fast executable fingerprint (16 hex chars).
    pub exe_id: Option<String>,
}

/// What answers on a port.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// zenithd, giving its name on /api/health.
    Zenithd(Health),
    /// Something holds the port but did not answer as zenithd does: another program, or a
    /// zenithd too busy to answer in time.
    Other,
    /// Nothing listens there (the connection was refused).
    Nothing,
}

fn parse_json(raw: &str) -> Option<JsonVal> {
    let mut p = JsonParser {
        bytes: raw.as_bytes(),
        pos: 0,
    };
    let val = p.parse_val(0)?;
    p.skip_ws();
    if p.pos == p.bytes.len() {
        Some(val)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq)]
enum JsonVal {
    Null,
    Bool(bool),
    UInt(u64),
    Num,
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    fn get(&self, key: &str) -> Option<&JsonVal> {
        let JsonVal::Obj(entries) = self else {
            return None;
        };
        entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_u64(&self) -> Option<u64> {
        match self {
            JsonVal::UInt(n) => Some(*n),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            JsonVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self, depth: usize) -> Option<JsonVal> {
        if depth > 32 {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'"' => self.parse_str().map(JsonVal::Str),
            b'{' => self.parse_obj(depth + 1),
            b'[' => self.parse_arr(depth + 1),
            b't' => self.eat(b"true").then_some(JsonVal::Bool(true)),
            b'f' => self.eat(b"false").then_some(JsonVal::Bool(false)),
            b'n' => self.eat(b"null").then_some(JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_num(),
            _ => None,
        }
    }

    fn eat(&mut self, lit: &[u8]) -> bool {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            true
        } else {
            false
        }
    }

    fn parse_hex4(&mut self) -> Option<u16> {
        let slice = self.bytes.get(self.pos..self.pos + 4)?;
        let s = std::str::from_utf8(slice).ok()?;
        let v = u16::from_str_radix(s, 16).ok()?;
        self.pos += 4;
        Some(v)
    }

    fn parse_str(&mut self) -> Option<String> {
        if self.peek() != Some(b'"') {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        while let Some(&b) = self.bytes.get(self.pos) {
            self.pos += 1;
            match b {
                b'"' => return Some(out),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos)?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let code = self.parse_hex4()?;
                            if (0xD800..=0xDBFF).contains(&code) {
                                if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                    return None;
                                }
                                self.pos += 2;
                                let low = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return None;
                                }
                                let cp = 0x10000
                                    + ((u32::from(code) - 0xD800) << 10)
                                    + (u32::from(low) - 0xDC00);
                                out.push(char::from_u32(cp)?);
                            } else {
                                out.push(char::from_u32(u32::from(code))?);
                            }
                        }
                        _ => return None,
                    }
                }
                0x00..=0x1F => return None,
                _ => {
                    // Preserve multi-byte UTF-8 sequences cleanly.
                    let start = self.pos - 1;
                    while let Some(&next) = self.bytes.get(self.pos) {
                        if next == b'"' || next == b'\\' || next < 0x20 {
                            break;
                        }
                        self.pos += 1;
                    }
                    let chunk = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
                    out.push_str(chunk);
                }
            }
        }
        None
    }

    fn parse_num(&mut self) -> Option<JsonVal> {
        let start = self.pos;
        let neg = self.peek() == Some(b'-');
        if neg {
            self.pos += 1;
        }
        match self.peek()? {
            b'0' => self.pos += 1,
            b'1'..=b'9' => {
                while self.peek().is_some_and(|b| b.is_ascii_digit()) {
                    self.pos += 1;
                }
            }
            _ => return None,
        }
        let mut is_float = false;
        if self.peek() == Some(b'.') {
            is_float = true;
            self.pos += 1;
            if !self.peek().is_some_and(|b| b.is_ascii_digit()) {
                return None;
            }
            while self.peek().is_some_and(|b| b.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !self.peek().is_some_and(|b| b.is_ascii_digit()) {
                return None;
            }
            while self.peek().is_some_and(|b| b.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        if !neg && !is_float {
            let s = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
            if let Ok(n) = s.parse::<u64>() {
                return Some(JsonVal::UInt(n));
            }
        }
        Some(JsonVal::Num)
    }

    fn parse_arr(&mut self, depth: usize) -> Option<JsonVal> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Some(JsonVal::Arr(items));
        }
        loop {
            items.push(self.parse_val(depth)?);
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Some(JsonVal::Arr(items));
                }
                _ => return None,
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Option<JsonVal> {
        self.pos += 1;
        let mut entries = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(JsonVal::Obj(entries));
        }
        loop {
            self.skip_ws();
            let key = self.parse_str()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return None;
            }
            self.pos += 1;
            let val = self.parse_val(depth)?;
            entries.push((key, val));
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Some(JsonVal::Obj(entries));
                }
                _ => return None,
            }
        }
    }
}

/// zenithd's health in a raw HTTP answer: status 200, a JSON body and a top-level
/// `"name": "zenithd"` field, as zenithd writes it. None for anything else.
pub fn read_health(raw: &str) -> Option<Health> {
    let ok = raw.starts_with("HTTP/1.1 200 ") || raw.starts_with("HTTP/1.0 200 ");
    let (head, body) = raw.split_once("\r\n\r\n")?;
    let json = head.lines().any(|l| {
        l.to_ascii_lowercase()
            .starts_with("content-type: application/json")
    });
    if !(ok && json) {
        return None;
    }
    let parsed = parse_json(body)?;
    if parsed.get("name")?.as_str()? != "zenithd" {
        return None;
    }
    let pid = parsed
        .get("pid")
        .and_then(JsonVal::as_u64)
        .and_then(|n| u32::try_from(n).ok());
    let version = parsed
        .get("version")
        .and_then(JsonVal::as_str)
        .map(str::to_string);
    let home = parsed
        .get("home")
        .and_then(JsonVal::as_str)
        .map(str::to_string);
    let exe_id = parsed
        .get("exeId")
        .and_then(JsonVal::as_str)
        .map(str::to_string);
    Some(Health {
        pid,
        version,
        home,
        exe_id,
    })
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// Lower-case hex SHA-256 of `data`, matching `zenithd::crypto::sha256`.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let compress = |h: &mut [u32; 8], block: &[u8]| {
        let mut w = [0u32; 64];
        for (i, word) in block.as_chunks::<4>().0.iter().take(16).enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    };
    let (chunks, rest) = data.as_chunks::<64>();
    for block in chunks {
        compress(&mut h, block);
    }
    let mut tail = [0u8; 128];
    tail[..rest.len()].copy_from_slice(rest);
    tail[rest.len()] = 0x80;
    let n = if rest.len() < 56 { 64 } else { 128 };
    let bits = (data.len() as u64).wrapping_mul(8);
    tail[n - 8..n].copy_from_slice(&bits.to_be_bytes());
    for block in tail[..n].as_chunks::<64>().0 {
        compress(&mut h, block);
    }
    let mut out = String::with_capacity(64);
    for word in h {
        for b in word.to_be_bytes() {
            out.push_str(&format!("{b:02x}"));
        }
    }
    out
}

/// Resolves Zenith's data folder identically to `zenithd::config::Config::from_env`.
pub fn resolve_zenith_home() -> PathBuf {
    if let Some(h) = std::env::var_os("ZENITH_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(h);
    }
    if let Some(data) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(data).join("zenith");
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(local).join("Zenith");
    }
    let base = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(target_os = "macos")]
    {
        return base
            .join("Library")
            .join("Application Support")
            .join("Zenith");
    }
    #[cfg(not(target_os = "macos"))]
    base.join(".local").join("share").join("zenith")
}

/// 16-hex SHA-256 identifier of `home`, matching `zenithd::signin::home_id`.
pub fn home_id(home: &Path) -> String {
    let full = fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    let mut id = sha256_hex(full.to_string_lossy().as_bytes());
    id.truncate(16);
    id
}

/// Fast deterministic executable fingerprint, matching `zenithd::config::exe_id`.
pub fn exe_id(path: &Path) -> Option<String> {
    let canon = fs::canonicalize(path).ok()?;
    let meta = fs::metadata(&canon).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| (d.as_secs(), d.subsec_nanos()))
        .unwrap_or((0, 0));
    let seed = format!(
        "{}|{}|{}|{}",
        canon.to_string_lossy(),
        meta.len(),
        mtime.0,
        mtime.1
    );
    let mut id = sha256_hex(seed.as_bytes());
    id.truncate(16);
    Some(id)
}

/// The exact `zenithd` build and data home this window expects to talk to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedService {
    /// Compiled version of `zenith-host`.
    pub version: String,
    /// Resolved `ZENITH_HOME` path.
    pub home: PathBuf,
    /// Hashed `home_id(&home)`.
    pub home_id: String,
    /// Expected `exe_id` of the companion `zenithd` binary (when locatable on disk).
    pub exe_id: Option<String>,
}

impl ExpectedService {
    /// Builds the expected identity for this `zenith-host` and its companion `zenithd`.
    pub fn for_current(zenithd: &Path) -> ExpectedService {
        let home = resolve_zenith_home();
        let hid = home_id(&home);
        ExpectedService {
            version: env!("CARGO_PKG_VERSION").to_string(),
            home,
            home_id: hid,
            exe_id: exe_id(zenithd),
        }
    }
}

/// How an answering `zenithd` compares to [`ExpectedService`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceMatch {
    /// Same version, same home and matching executable fingerprint.
    Matches,
    /// Answering service belongs to a different `ZENITH_HOME` (never stopped).
    DifferentHome,
    /// Same home (or legacy build without home), but older/different version or binary.
    StaleBuild {
        /// Plain-English mismatch explanation.
        detail: String,
    },
}

/// Compares a live `/api/health` payload against [`ExpectedService`].
pub fn health_matches(health: &Health, expected: &ExpectedService) -> ServiceMatch {
    if let Some(h) = &health.home {
        if h != &expected.home_id {
            return ServiceMatch::DifferentHome;
        }
    }
    match &health.version {
        Some(v) if v != &expected.version => {
            return ServiceMatch::StaleBuild {
                detail: format!("running version {v}, this window is {}", expected.version),
            };
        }
        None => {
            return ServiceMatch::StaleBuild {
                detail: "running zenithd did not report a version".to_string(),
            };
        }
        Some(_) => {}
    }
    if let Some(want_exe) = &expected.exe_id {
        match &health.exe_id {
            Some(got) if got != want_exe => {
                return ServiceMatch::StaleBuild {
                    detail: "running zenithd binary differs from this installation".to_string(),
                };
            }
            None => {
                return ServiceMatch::StaleBuild {
                    detail: "running zenithd is an older build without binary identity".to_string(),
                };
            }
            Some(_) => {}
        }
    }
    ServiceMatch::Matches
}

/// The Content-Length a raw answer's head gives, once the head is complete.
fn content_length(raw: &[u8]) -> Option<(usize, usize)> {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    let head = String::from_utf8_lossy(&raw[..end]).to_ascii_lowercase();
    let len = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"))
        .and_then(|v| v.trim().parse().ok())?;
    Some((end, len))
}

/// Ask a port who it is: GET /api/health with zenithd's Host header, `wait` at most in all
/// (connecting, sending and reading together), so a server that answers a byte at a time
/// cannot hold the window.
pub fn probe(port: u16, wait: Duration) -> Answer {
    let deadline = Instant::now() + wait;
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = match TcpStream::connect_timeout(&addr, wait) {
        Ok(s) => s,
        Err(e) if e.kind() == ErrorKind::ConnectionRefused => return Answer::Nothing,
        // On Windows, a closed loopback port retries SYN for ~1 s before WSAECONNREFUSED, so a
        // shorter connect deadline reports TimedOut when nothing is listening; on Unix a closed
        // loopback port refuses at once and TimedOut means a full backlog (Answer::Other).
        Err(e) if cfg!(windows) && e.kind() == ErrorKind::TimedOut => return Answer::Nothing,
        Err(_) => return Answer::Other,
    };
    let _ = stream.set_write_timeout(Some(wait));
    let ask =
        format!("GET /api/health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(ask.as_bytes()).is_err() {
        return Answer::Other;
    }
    let mut got = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || got.len() > 64 * 1024 {
            break;
        }
        let _ = stream.set_read_timeout(Some(left));
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => got.extend_from_slice(&chunk[..n]),
        }
        if let Some((head, len)) = content_length(&got) {
            if got.len() >= head + len {
                break;
            }
        }
    }
    match read_health(&String::from_utf8_lossy(&got)) {
        Some(h) => Answer::Zenithd(h),
        None => Answer::Other,
    }
}

/// Which zenithd to start: ZENITHD when set, else the zenithd beside this program (the
/// shared target folder and release folders put both together), else zenithd on PATH.
pub fn zenithd_path(var: Option<String>, me: Option<PathBuf>) -> PathBuf {
    if let Some(v) = var.filter(|v| !v.is_empty()) {
        return PathBuf::from(v);
    }
    let bin = format!("zenithd{}", std::env::consts::EXE_SUFFIX);
    if let Some(dir) = me.as_deref().and_then(Path::parent) {
        let beside = dir.join(&bin);
        if beside.is_file() {
            return beside;
        }
    }
    PathBuf::from(bin)
}

/// Whether an environment path is absolute on this system.
fn is_abs_path(s: &str) -> bool {
    #[cfg(unix)]
    {
        s.starts_with('/')
    }
    #[cfg(not(unix))]
    {
        Path::new(s).is_absolute()
    }
}

/// What `zenith-host` should do from its command-line arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliAction {
    /// Open the window (starting zenithd when nothing answers).
    Run {
        /// When true (`--safe-mode`), pass `--safe-mode` to `zenithd`.
        safe_mode: bool,
    },
    /// Print `--version` and exit.
    Version,
    /// Print `--help` and exit.
    Help,
    /// Install the Linux `.desktop` entry and icon and exit.
    InstallDesktop,
}

/// Reads command-line arguments strictly so an unknown flag never falls through into opening
/// a window on screen.
pub fn parse_args<I, S>(args: I) -> Result<CliAction, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let list: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
    match list.as_slice() {
        [] => Ok(CliAction::Run { safe_mode: false }),
        [a] if a == "--safe-mode" => Ok(CliAction::Run { safe_mode: true }),
        [a] if matches!(a.as_str(), "-V" | "--version" | "version") => Ok(CliAction::Version),
        [a] if matches!(a.as_str(), "-h" | "--help" | "help") => Ok(CliAction::Help),
        [a] if a == "--install-desktop" => Ok(CliAction::InstallDesktop),
        [a, ..] => Err(format!("unknown argument {a:?}")),
    }
}

/// Resolves a Windows system tool under `%SystemRoot%\System32` so the current directory is
/// never searched first.
#[cfg(windows)]
pub fn system32_exe(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32").join(name)
}

/// Where a zenithd the window starts writes its output: $XDG_STATE_HOME/zenith/zenithd.log,
/// $ZENITH_HOME/logs/zenithd.log when ZENITH_HOME is set, %LOCALAPPDATA%\Zenith\logs\zenithd.log
/// on Windows, or ~/.local/state/zenith/zenithd.log; None with no usable folder set.
pub fn log_path(state: Option<String>, home: Option<String>) -> Option<PathBuf> {
    log_path_in(
        state,
        std::env::var("ZENITH_HOME").ok(),
        if cfg!(windows) {
            std::env::var("LOCALAPPDATA").ok()
        } else {
            None
        },
        home,
    )
}

/// Pure path calculation for [`log_path`].
pub fn log_path_in(
    state: Option<String>,
    zenith_home: Option<String>,
    local_app_data: Option<String>,
    home: Option<String>,
) -> Option<PathBuf> {
    if let Some(s) = state.filter(|s| is_abs_path(s)) {
        return Some(Path::new(&s).join("zenith/zenithd.log"));
    }
    if let Some(z) = zenith_home.filter(|s| is_abs_path(s)) {
        return Some(Path::new(&z).join("logs/zenithd.log"));
    }
    if let Some(local) = local_app_data.filter(|s| is_abs_path(s)) {
        return Some(Path::new(&local).join("Zenith/logs/zenithd.log"));
    }
    let h = home.filter(|h| is_abs_path(h))?;
    Some(Path::new(&h).join(".local/state/zenith/zenithd.log"))
}

/// Where WebView2 keeps its browser profile on Windows: inside ZENITH_HOME/webview when set,
/// else %LOCALAPPDATA%\Zenith\webview, so unpacked release folders stay clean.
pub fn webview_data_dir(
    zenith_home: Option<String>,
    local_app_data: Option<String>,
) -> Option<PathBuf> {
    if let Some(h) = zenith_home.filter(|s| is_abs_path(s)) {
        return Some(Path::new(&h).join("webview"));
    }
    if let Some(l) = local_app_data.filter(|s| is_abs_path(s)) {
        return Some(Path::new(&l).join("Zenith/webview"));
    }
    None
}

/// What the window found or did before it opened.
#[derive(Debug, PartialEq, Eq)]
pub enum Ready {
    /// zenithd was already answering (or another window's zenithd won the port first).
    Running,
    /// The window started zenithd; this is its process id. It keeps running after the
    /// window closes, like any service, so the next window opens at once.
    Started(u32),
}

/// The last `n` lines of a text, joined with spaces (a short reason for the error page).
fn last_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join(" ")
}

/// The process group a process is in, from /proc (None once it is gone, or on Windows).
#[cfg(unix)]
fn group_of(pid: u32) -> Option<u32> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after = stat.rsplit_once(')')?.1;
    after.split_whitespace().nth(2)?.parse().ok()
}

#[cfg(not(unix))]
fn group_of(_pid: u32) -> Option<u32> {
    None
}

/// Stop a started zenithd and everything in its process group (a wrapper script's children
/// too), then reap it.
fn stop_group(child: &mut Child) {
    #[cfg(unix)]
    {
        let group = format!("-{}", child.id());
        let _ = Command::new("kill")
            .args(["-KILL", "--", &group])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        let _ = Command::new(system32_exe("taskkill.exe"))
            .args(["/F", "/T", "/PID", &child.id().to_string()])
            .creation_flags(0x0800_0000)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// The log, opened for adding (never emptied, so a running zenithd's lines stay whole),
/// with a line saying this start began; a log over 1 MiB moves to zenithd.log.old first.
/// Returns the file twice (output and errors) and where this start's lines begin.
fn open_log(path: &Path, port: u16) -> std::io::Result<(File, File, u64)> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    if fs::metadata(path).is_ok_and(|m| m.len() > 1024 * 1024) {
        let _ = fs::rename(path, path.with_extension("log.old"));
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    let from = file.metadata()?.len();
    writeln!(file, "zenith-host: starting zenithd on port {port}")?;
    let copy = file.try_clone()?;
    Ok((file, copy, from))
}

/// Enables Safe Mode on an already-running local `zenithd` over loopback so
/// `zenith-host --safe-mode` works even when `zenithd` stayed alive after closing
/// an earlier window.
pub fn enable_safe_mode(port: u16, wait: Duration) -> Result<(), String> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let call = |req: &str| -> Result<(u16, String), String> {
        let mut s = TcpStream::connect_timeout(&addr, wait)
            .map_err(|e| format!("zenithd did not answer ({e})"))?;
        let _ = s.set_write_timeout(Some(wait));
        let _ = s.set_read_timeout(Some(wait));
        s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
        let mut raw = String::new();
        s.read_to_string(&mut raw).map_err(|e| e.to_string())?;
        let (head, body) = raw
            .split_once("\r\n\r\n")
            .ok_or_else(|| "zenithd returned an incomplete response".to_string())?;
        let code = head
            .get(9..12)
            .and_then(|c| c.parse::<u16>().ok())
            .ok_or_else(|| "zenithd returned an invalid HTTP status".to_string())?;
        Ok((code, body.to_string()))
    };
    let (hcode, hbody) = call(&format!(
        "GET /api/health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    ))?;
    if hcode == 200
        && parse_json(&hbody)
            .and_then(|v| v.get("safeMode").and_then(JsonVal::as_bool))
            .unwrap_or(false)
    {
        return Ok(());
    }
    let (scode, sbody) = call(&format!(
        "GET /api/session HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    ))?;
    if scode != 200 {
        return Err(format!("could not read session token (HTTP {scode})"));
    }
    let token = parse_json(&sbody)
        .and_then(|v| v.get("token").and_then(JsonVal::as_str).map(str::to_string))
        .ok_or_else(|| "zenithd gave no session token".to_string())?;
    let body = r#"{"enabled":true}"#;
    let (pcode, _) = call(&format!(
        "POST /api/mods/safe-mode HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Zenith-Token: {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    ))?;
    if pcode == 200 || pcode == 423 {
        Ok(())
    } else {
        Err(format!("zenithd refused Safe Mode request (HTTP {pcode})"))
    }
}

/// Make sure zenithd answers on `port`. Use it when it does; refuse a port something else
/// holds; otherwise start `zenithd serve` in its own process group.
pub fn ensure(
    port: u16,
    zenithd: &Path,
    log: Option<&Path>,
    wait: Duration,
) -> Result<Ready, String> {
    ensure_matching(port, zenithd, log, wait, None)
}

/// Make sure a matching `zenithd` answers on `port`. When `expected` is given:
/// - a service for a different `ZENITH_HOME` is refused and never stopped;
/// - a stale/different build for the same `ZENITH_HOME` is stopped ONLY after
///   cryptographic (`runtime/service.json` control key) or OS kernel proof of
///   ownership (never on the strength of `/api/health` alone);
/// - then this window's matching `zenithd` is started and verified.
pub fn ensure_matching(
    port: u16,
    zenithd: &Path,
    log: Option<&Path>,
    wait: Duration,
    expected: Option<&ExpectedService>,
) -> Result<Ready, String> {
    match probe(port, Duration::from_secs(2)) {
        Answer::Zenithd(h) => {
            if let Some(exp) = expected {
                match health_matches(&h, exp) {
                    ServiceMatch::Matches => return Ok(Ready::Running),
                    ServiceMatch::DifferentHome => {
                        return Err(format!(
                            "A zenithd for a different Zenith data folder is already using port {port}. \
                             Stop it, or set ZENITH_PORT to a free port."
                        ));
                    }
                    ServiceMatch::StaleBuild { detail } => {
                        stop_verified_stale(port, &h, exp, &detail)?;
                    }
                }
            } else {
                return Ok(Ready::Running);
            }
        }
        Answer::Other => return Err(taken(port)),
        Answer::Nothing => {}
    }
    let opened = log.map(|p| open_log(p, port));
    let (out, err, words) = match (log, opened) {
        (Some(p), Some(Ok((a, b, from)))) => (Stdio::from(a), Stdio::from(b), Some((p, from))),
        _ => (Stdio::null(), Stdio::null(), None),
    };
    let mut cmd = Command::new(zenithd);
    cmd.arg("serve");
    if std::env::var("ZENITH_SAFE_MODE")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
    {
        cmd.arg("--safe-mode");
    }
    cmd.env("ZENITH_PORT", port.to_string())
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err);
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    cmd.creation_flags(0x0000_0200 | 0x0800_0000);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("zenithd could not start ({}): {e}.", zenithd.display()))?;
    let pid = child.id();
    let start = Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            // It stopped: another window's zenithd may hold the port now, or a wrapper may
            // have started zenithd and left, so look once more before calling it a failure.
            let grace = Instant::now();
            while grace.elapsed() < Duration::from_secs(1) {
                if let Answer::Zenithd(h) = probe(port, Duration::from_millis(500)) {
                    if expected.is_none_or(|exp| health_matches(&h, exp) == ServiceMatch::Matches) {
                        return Ok(Ready::Running);
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            return Err(format!(
                "zenithd stopped as it started ({status}): {}",
                said_since(words)
            ));
        }
        match probe(port, Duration::from_secs(1)) {
            Answer::Zenithd(h) => {
                let ours = h.pid.is_none_or(|p| p == pid || group_of(p) == Some(pid));
                if !ours {
                    stop_group(&mut child);
                    if let Some(exp) = expected {
                        if health_matches(&h, exp) != ServiceMatch::Matches {
                            return Err(format!(
                                "Another Zenith service won port {port} with a different build or data folder."
                            ));
                        }
                    }
                    return Ok(Ready::Running);
                }
                // Reap it when it ends, so it never lingers as a zombie under the window.
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return Ok(Ready::Started(pid));
            }
            Answer::Other | Answer::Nothing => {}
        }
        if start.elapsed() >= wait {
            stop_group(&mut child);
            return Err(format!(
                "zenithd did not answer on port {port} within {} ms, so the window stopped it \
                 again.{}",
                wait.as_millis(),
                words
                    .map(|(p, _)| format!(" Its words are in {}.", p.display()))
                    .unwrap_or_default()
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn read_regular_no_symlink(path: &Path) -> Option<String> {
    if let Some(parent) = path.parent() {
        if fs::symlink_metadata(parent).is_ok_and(|m| m.file_type().is_symlink()) {
            return None;
        }
    }
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    fs::read_to_string(path).ok()
}

/// Attempts Layer 1 (authenticated `runtime/service.json` shutdown), then Layer 2
/// (Linux `/proc` kernel ownership proof for legacy builds predating `service.json`).
/// Refuses to signal any process whose ownership is not independently proven.
fn stop_verified_stale(
    port: u16,
    health: &Health,
    expected: &ExpectedService,
    detail: &str,
) -> Result<(), String> {
    // Layer 1: authenticated graceful shutdown via ZENITH_HOME/runtime/service.json.
    if try_authenticated_shutdown(port, health, expected)
        && wait_port_clear(port, Duration::from_secs(4))
    {
        return Ok(());
    }

    // Layer 2: legacy owned zenithd (0.0.0 / 0.1.0 before runtime/service.json) verified
    // via OS kernel process metadata (UID + zenithd exe + exact ZENITH_HOME + listening socket).
    #[cfg(target_os = "linux")]
    if let Some(pid) = health.pid.filter(|&p| p > 1) {
        if verify_linux_legacy_zenithd(pid, port, &expected.home_id) {
            let _ = Command::new("kill")
                .args(["-TERM", "--", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            if wait_port_clear(port, Duration::from_secs(4)) {
                return Ok(());
            }
            return Err(format!(
                "Stopped the older zenithd (process {pid}), but port {port} stayed busy."
            ));
        }
    }

    Err(format!(
        "An older zenithd is already running on port {port} ({detail}), and its ownership \
         for {} could not be verified. Stop it manually, then open Zenith again.",
        expected.home.display()
    ))
}

fn try_authenticated_shutdown(port: u16, health: &Health, expected: &ExpectedService) -> bool {
    let key_path = expected.home.join("runtime").join("service.json");
    let Some(raw) = read_regular_no_symlink(&key_path) else {
        return false;
    };
    let Some(doc) = parse_json(&raw) else {
        return false;
    };
    let rec_port = doc.get("port").and_then(JsonVal::as_u64);
    let rec_pid = doc.get("pid").and_then(JsonVal::as_u64);
    let rec_home = doc.get("home").and_then(JsonVal::as_str);
    let Some(control_key) = doc
        .get("controlKey")
        .and_then(JsonVal::as_str)
        .filter(|k| k.len() >= 32)
    else {
        return false;
    };
    if rec_port != Some(u64::from(port)) || rec_home != Some(expected.home_id.as_str()) {
        return false;
    }
    if let (Some(hp), Some(rp)) = (health.pid, rec_pid) {
        if u64::from(hp) != rp {
            return false;
        }
    }
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let call = |req: &str| -> Option<(u16, String)> {
        let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok()?;
        let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
        let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
        s.write_all(req.as_bytes()).ok()?;
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        let (head, body) = out.split_once("\r\n\r\n")?;
        let code = head.get(9..12)?.parse::<u16>().ok()?;
        Some((code, body.to_string()))
    };
    let Some((scode, sbody)) = call(&format!(
        "GET /api/session HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )) else {
        return false;
    };
    if scode != 200 {
        return false;
    }
    let Some(token) = parse_json(&sbody)
        .and_then(|v| v.get("token").and_then(JsonVal::as_str).map(str::to_string))
    else {
        return false;
    };
    let body = "{}";
    let Some((pcode, _)) = call(&format!(
        "POST /api/system/shutdown HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\
         X-Zenith-Token: {token}\r\nX-Zenith-Control: {control_key}\r\n\
         Content-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{body}"
    )) else {
        return false;
    };
    pcode == 200
}

fn wait_port_clear(port: u16, wait: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < wait {
        if probe(port, Duration::from_millis(250)) == Answer::Nothing {
            return true;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    false
}

#[cfg(target_os = "linux")]
fn proc_uid(pid: &str) -> Option<u32> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    status.lines().find_map(|l| {
        let rest = l.strip_prefix("Uid:")?;
        rest.split_whitespace().next()?.parse().ok()
    })
}

#[cfg(target_os = "linux")]
fn verify_linux_legacy_zenithd(pid: u32, port: u16, expected_home_id: &str) -> bool {
    let pid_s = pid.to_string();
    // 1. Must belong to the exact same UID as this process.
    let (Some(my_uid), Some(their_uid)) = (proc_uid("self"), proc_uid(&pid_s)) else {
        return false;
    };
    if my_uid != their_uid {
        return false;
    }
    // 2. Executable must be zenithd (never an arbitrary program).
    let Ok(exe) = fs::read_link(format!("/proc/{pid}/exe")) else {
        return false;
    };
    let exe_name = exe
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if exe_name != "zenithd" && exe_name != "zenithd (deleted)" {
        return false;
    }
    // 3. Process environment must resolve to the exact same ZENITH_HOME.
    let Ok(env_bytes) = fs::read(format!("/proc/{pid}/environ")) else {
        return false;
    };
    let mut zhome = None;
    let mut xdg_data = None;
    let mut home = None;
    for entry in env_bytes.split(|&b| b == 0) {
        if let Ok(text) = std::str::from_utf8(entry) {
            if let Some((k, v)) = text.split_once('=') {
                if !v.is_empty() {
                    match k {
                        "ZENITH_HOME" => zhome = Some(PathBuf::from(v)),
                        "XDG_DATA_HOME" => xdg_data = Some(PathBuf::from(v)),
                        "HOME" => home = Some(PathBuf::from(v)),
                        _ => {}
                    }
                }
            }
        }
    }
    let resolved = zhome
        .or_else(|| xdg_data.map(|d| d.join("zenith")))
        .or_else(|| home.map(|h| h.join(".local/share/zenith")));
    let Some(resolved_home) = resolved else {
        return false;
    };
    if home_id(&resolved_home) != expected_home_id {
        return false;
    }
    // 4. Confirm this PID actually owns the listening TCP socket on 127.0.0.1:<port>.
    let want_local = format!("0100007F:{port:04X}");
    let Ok(tcp) = fs::read_to_string("/proc/net/tcp") else {
        return false;
    };
    let inodes: Vec<&str> = tcp
        .lines()
        .skip(1)
        .filter_map(|line| {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.get(1).copied() == Some(want_local.as_str())
                && cols.get(3).copied() == Some("0A")
            {
                cols.get(9).copied()
            } else {
                None
            }
        })
        .collect();
    if inodes.is_empty() {
        return false;
    }
    let Ok(fds) = fs::read_dir(format!("/proc/{pid}/fd")) else {
        return false;
    };
    for fd in fds.flatten() {
        if let Ok(target) = fs::read_link(fd.path()) {
            let s = target.to_string_lossy();
            if let Some(ino) = s.strip_prefix("socket:[").and_then(|r| r.strip_suffix(']')) {
                if inodes.contains(&ino) {
                    return true;
                }
            }
        }
    }
    false
}

/// Maximum age (in ms) for an in-flight supervised handoff to pause `watch()` before expiring.
pub const PENDING_HANDOFF_TTL_MS: u64 = 30_000;

/// Maximum age (in ms) for an in-flight OS installer handoff (e.g. Windows Setup) to pause
/// `watch()` so `zenith-host` never respawns `zenithd.exe` while Setup overwrites files.
pub const OS_HANDOFF_TTL_MS: u64 = 180_000;

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Returns true while `ZENITH_HOME/updates/state.json` records a fresh in-flight
/// supervised update/rollback handoff (within [`PENDING_HANDOFF_TTL_MS`]) OR a
/// fresh OS installer handoff (within [`OS_HANDOFF_TTL_MS`]), so `watch` pauses
/// instead of racing to restart the old `zenithd`, yet never wedges permanently.
pub fn pending_handoff_active(home: &Path) -> bool {
    pending_handoff_active_at(home, now_epoch_ms())
}

/// Time-explicit version of [`pending_handoff_active`] for deterministic tests.
pub fn pending_handoff_active_at(home: &Path, now_ms: u64) -> bool {
    let path = home.join("updates").join("state.json");
    let Some(raw) = read_regular_no_symlink(&path) else {
        return false;
    };
    let Some(doc) = parse_json(&raw) else {
        return false;
    };
    let within_ttl = |obj: &JsonVal, ttl_ms: u64| -> bool {
        let Some(started_at) = obj.get("startedAt").and_then(JsonVal::as_u64) else {
            return false;
        };
        started_at > 0
            && now_ms.saturating_sub(started_at) <= ttl_ms
            && started_at.saturating_sub(now_ms) <= 5_000
    };
    if doc
        .get("pending")
        .is_some_and(|p| within_ttl(p, PENDING_HANDOFF_TTL_MS))
    {
        return true;
    }
    doc.get("osHandoff")
        .is_some_and(|o| within_ttl(o, OS_HANDOFF_TTL_MS))
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn verify_bundle_host(
    bundle_path: &Path,
    host_path: &Path,
    expected_version: Option<&str>,
) -> Option<PathBuf> {
    if fs::symlink_metadata(bundle_path)
        .ok()?
        .file_type()
        .is_symlink()
    {
        return None;
    }
    if fs::symlink_metadata(host_path)
        .ok()?
        .file_type()
        .is_symlink()
    {
        return None;
    }
    let bundle_dir = fs::canonicalize(bundle_path).ok()?;
    let canon_host = fs::canonicalize(host_path).ok()?;
    if !canon_host.starts_with(&bundle_dir) || !canon_host.is_file() {
        return None;
    }
    let prov_raw = read_regular_no_symlink(&bundle_dir.join("zenith-release.json"))?;
    let prov = parse_json(&prov_raw)?;
    if prov.get("schema").and_then(JsonVal::as_u64) != Some(1) {
        return None;
    }
    if prov.get("product").and_then(JsonVal::as_str) != Some("Zenith") {
        return None;
    }
    let prov_ver = prov
        .get("version")
        .and_then(JsonVal::as_str)
        .filter(|v| !v.is_empty())?;
    if let Some(want) = expected_version {
        if prov_ver != want {
            return None;
        }
    }
    if let Some(mode) = prov.get("binary_digest_mode").and_then(JsonVal::as_str) {
        if mode != "sha256" {
            return None;
        }
    }
    let want_hash = prov
        .get("binaries")
        .and_then(|b| b.get("zenith-host"))
        .and_then(JsonVal::as_str)
        .filter(|h| is_hex64(h))?;
    let bytes = fs::read(&canon_host).ok()?;
    if sha256_hex(&bytes) != want_hash {
        return None;
    }
    Some(canon_host)
}

/// Validates `ZENITH_HOME/updates/handoff.json` against the target bundle's
/// `zenith-release.json` and binary SHA-256 digest before returning a verified
/// replacement `zenith-host` executable path.
pub fn verified_handoff_host(home: &Path, expected_version: &str, port: u16) -> Option<PathBuf> {
    let handoff_path = home.join("updates").join("handoff.json");
    let raw = read_regular_no_symlink(&handoff_path)?;
    let doc = parse_json(&raw)?;
    if doc.get("version").and_then(JsonVal::as_str) != Some(expected_version) {
        return None;
    }
    if doc.get("port").and_then(JsonVal::as_u64) != Some(u64::from(port)) {
        return None;
    }
    let bundle = doc.get("bundlePath").and_then(JsonVal::as_str)?;
    let host = doc.get("hostPath").and_then(JsonVal::as_str)?;
    verify_bundle_host(Path::new(bundle), Path::new(host), Some(expected_version))
}

/// Validates `ZENITH_HOME/updates/state.json`'s `active` slot against its
/// `zenith-release.json` and `zenith-host` SHA-256 digest, returning
/// `(host_path, version, visibility)`.
fn verified_active_entry(home: &Path) -> Option<(PathBuf, String, String)> {
    let state_path = home.join("updates").join("state.json");
    let raw = read_regular_no_symlink(&state_path)?;
    let doc = parse_json(&raw)?;
    let active = doc.get("active")?;
    let version = active.get("version").and_then(JsonVal::as_str)?;
    let bundle = active.get("bundlePath").and_then(JsonVal::as_str)?;
    let host = active.get("hostPath").and_then(JsonVal::as_str)?;
    let canon_host = verify_bundle_host(Path::new(bundle), Path::new(host), Some(version))?;
    let prov_raw = read_regular_no_symlink(&Path::new(bundle).join("zenith-release.json"))?;
    let prov = parse_json(&prov_raw)?;
    let vis = prov
        .get("visibility")
        .and_then(JsonVal::as_str)
        .unwrap_or("public")
        .to_string();
    Some((canon_host, version.to_string(), vis))
}

/// Validates `ZENITH_HOME/updates/state.json`'s `active` slot against its
/// `zenith-release.json` and `zenith-host` SHA-256 digest so an existing
/// shortcut from an older bundle delegates seamlessly to the active upgraded
/// (or rolled-back) installation.
pub fn verified_active_host(home: &Path) -> Option<PathBuf> {
    verified_active_entry(home).map(|(p, _, _)| p)
}

fn bundle_provenance_for_exe(exe: &Path) -> Option<(String, String)> {
    let mut dir = exe.parent()?;
    for _ in 0..3 {
        if dir.join(".git").exists() {
            return None;
        }
        for candidate in [dir.to_path_buf(), dir.join("Resources")] {
            let prov_path = candidate.join("zenith-release.json");
            if let Some(raw) = read_regular_no_symlink(&prov_path) {
                let doc = parse_json(&raw)?;
                if doc.get("schema").and_then(JsonVal::as_u64) == Some(1)
                    && doc.get("product").and_then(JsonVal::as_str) == Some("Zenith")
                {
                    let ver = doc.get("version").and_then(JsonVal::as_str)?.to_string();
                    let vis = doc
                        .get("visibility")
                        .and_then(JsonVal::as_str)
                        .unwrap_or("public")
                        .to_string();
                    return Some((ver, vis));
                }
            }
        }
        dir = dir.parent()?;
    }
    None
}

fn parse_simple_semver(raw: &str) -> Option<(u64, u64, u64, Vec<String>)> {
    let (core, pre_part) = match raw.trim().split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (raw.trim(), None),
    };
    let mut nums = core.split('.');
    let major = nums.next()?.parse().ok()?;
    let minor = nums.next()?.parse().ok()?;
    let patch = nums.next()?.parse().ok()?;
    if nums.next().is_some() {
        return None;
    }
    let pre = pre_part
        .map(|p| p.split('.').map(str::to_string).collect())
        .unwrap_or_default();
    Some((major, minor, patch, pre))
}

fn semver_is_older(a: &str, b: &str) -> bool {
    let (Some(va), Some(vb)) = (parse_simple_semver(a), parse_simple_semver(b)) else {
        return false;
    };
    let core_ord = (va.0, va.1, va.2).cmp(&(vb.0, vb.1, vb.2));
    if core_ord != std::cmp::Ordering::Equal {
        return core_ord == std::cmp::Ordering::Less;
    }
    match (va.3.is_empty(), vb.3.is_empty()) {
        (true, true) => false,
        (false, true) => true,
        (true, false) => false,
        (false, false) => {
            for (x, y) in va.3.iter().zip(vb.3.iter()) {
                let ord = match (x.parse::<u64>().ok(), y.parse::<u64>().ok()) {
                    (Some(nx), Some(ny)) => nx.cmp(&ny),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => x.cmp(y),
                };
                if ord != std::cmp::Ordering::Equal {
                    return ord == std::cmp::Ordering::Less;
                }
            }
            va.3.len() < vb.3.len()
        }
    }
}

/// Returns true when `exe` lives inside a packaged Zenith bundle (regular
/// `zenith-release.json` beside or above it, and no `.git` source checkout).
pub fn is_packaged_host(exe: &Path) -> bool {
    bundle_provenance_for_exe(exe).is_some()
}

/// Returns the verified active `zenith-host` path to delegate to at startup,
/// or `None` when already delegated, running with explicit `ZENITHD`, running
/// from a local source checkout, already executing the active binary, or when
/// launching a newer manual install / different-visibility private build.
pub fn should_delegate_active(
    current_exe: Option<&Path>,
    home: &Path,
    already_delegated: bool,
    zenithd_override: bool,
) -> Option<PathBuf> {
    if already_delegated || zenithd_override {
        return None;
    }
    let me = fs::canonicalize(current_exe?).ok()?;
    let (my_ver, my_vis) = bundle_provenance_for_exe(&me)?;
    let (active, act_ver, act_vis) = verified_active_entry(home)?;
    if active == me {
        return None;
    }
    // Allow delegation when launching the recorded `previous` slot (covers rollback).
    let state_path = home.join("updates").join("state.json");
    let matches_previous = read_regular_no_symlink(&state_path)
        .and_then(|raw| parse_json(&raw))
        .and_then(|doc| {
            doc.get("previous")?
                .get("hostPath")
                .and_then(JsonVal::as_str)
                .map(PathBuf::from)
        })
        .and_then(|p| fs::canonicalize(p).ok())
        .is_some_and(|prev| prev == me);
    if matches_previous {
        return Some(active);
    }
    // Otherwise delegate ONLY from a strictly older build of the same visibility so a
    // manually installed newer release or private build is never downgraded backwards.
    if my_vis == act_vis && semver_is_older(&my_ver, &act_ver) {
        return Some(active);
    }
    None
}

/// Why a port cannot be used.
fn taken(port: u16) -> String {
    format!(
        "Something on port {port} did not answer as zenithd does: another program, or a \
         zenithd too busy to answer. Stop it, or set ZENITH_PORT to a free port."
    )
}

/// What a zenithd wrote to the log since this start began, in short, and where the log is.
fn said_since(words: Option<(&Path, u64)>) -> String {
    let Some((path, from)) = words else {
        return "It left no words (its log could not open).".into();
    };
    let text = fs::read(path)
        .ok()
        .map(|b| String::from_utf8_lossy(b.get(from as usize..).unwrap_or(&[])).into_owned())
        .unwrap_or_default();
    let text: String = text
        .lines()
        .filter(|l| !l.starts_with("zenith-host: "))
        .collect::<Vec<_>>()
        .join("\n");
    match last_lines(&text, 3) {
        s if s.is_empty() => format!("It left no words. Its log is {}.", path.display()),
        s => format!("{s} (from {})", path.display()),
    }
}

/// Whether a link a page opens in a new window may go to the system's browser: http or
/// https with a host, with no spaces or control characters, so a page can never hand the
/// opener a file, a flag or another program's scheme.
pub fn may_open_outside(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"));
    let host_first = rest.and_then(|r| r.chars().next());
    matches!(host_first, Some(c) if !"/?#-\\".contains(c))
        && !url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "\"<>|\\".contains(c))
}

/// Text made safe to put inside HTML.
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// The page the window shows when zenithd cannot be reached: what happened, plainly. It
/// needs nothing from zenithd.
pub fn trouble_page(reason: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en-GB\"><meta charset=\"utf-8\"><title>Zenith</title>\
         <style>:root{{color-scheme:light dark;font:16px/1.5 system-ui,sans-serif}}\
         body{{max-width:36rem;margin:15vh auto;padding:0 24px}}h1{{font-size:1.5rem}}</style>\
         <h1>Zenith could not open</h1><p>{}</p>\
         <p>Nothing was changed. Close this window and open Zenith again once that is \
         sorted.</p></html>",
        escape_html(reason)
    )
}

/// How many times the window starts a stopped zenithd again within [`RESTART_WITHIN`].
pub const RESTART_LIMIT: usize = 5;
/// The stretch of time [`RESTART_LIMIT`] counts over.
pub const RESTART_WITHIN: Duration = Duration::from_secs(30);

/// When to start a stopped zenithd again: at most `limit` times within `within`, so a
/// zenithd that stops as soon as it starts is not started in a tight loop; once it has run
/// quietly that long, it may be started again.
#[derive(Debug)]
pub struct Supervisor {
    limit: usize,
    within: Duration,
    starts: VecDeque<Instant>,
}

impl Default for Supervisor {
    fn default() -> Self {
        Supervisor::new(RESTART_LIMIT, RESTART_WITHIN)
    }
}

impl Supervisor {
    /// A supervisor that allows `limit` starts within `within`.
    pub fn new(limit: usize, within: Duration) -> Supervisor {
        Supervisor {
            limit,
            within,
            starts: VecDeque::new(),
        }
    }

    /// Notes a start about to happen at `now`; `Err` with the reason, in plain words, when
    /// it would be one too many.
    pub fn record_attempt(&mut self, now: Instant) -> Result<(), String> {
        while self
            .starts
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= self.within)
        {
            self.starts.pop_front();
        }
        if self.starts.len() >= self.limit {
            return Err(format!(
                "zenithd stopped again after {} restarts within {} seconds, so the window \
                 does not start it again. Its words are in its log.",
                self.limit,
                self.within.as_secs()
            ));
        }
        self.starts.push_back(now);
        Ok(())
    }
}

/// How long the window waits on `CloseRequested` for the shell to say an unsaved-work dialog
/// opened (`close:prompt`) before closing anyway (a plain page or a hung script).
pub const CLOSE_WAIT: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum ClosePhase {
    #[default]
    Idle,
    Asking {
        seq: u64,
        token: String,
    },
    Prompting {
        token: String,
    },
}

fn fresh_close_token(seq: u64) -> String {
    let mut h1 = RandomState::new().build_hasher();
    h1.write_u64(seq);
    h1.write_u32(std::process::id());
    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(Instant::now().elapsed().as_nanos() as u64);
    format!("{:016x}{:016x}", h1.finish(), h2.finish())
}

/// Coordinates native window close (`CloseRequested`) with the shell's unsaved-work check:
/// asks once with a per-request token, pauses its fallback timer when `close:prompt:<token>`
/// arrives, and closes on `close:allow:<token>` or when no prompt arrives within [`CLOSE_WAIT`].
#[derive(Debug, Default)]
pub struct CloseGuard {
    phase: ClosePhase,
    seq: u64,
}

impl CloseGuard {
    /// Starts a close check when idle, returning `(seq, token)` for the main-frame script and
    /// fallback timer; `None` while a check or Stay/Discard dialog is already open.
    pub fn request(&mut self) -> Option<(u64, String)> {
        if self.phase != ClosePhase::Idle {
            return None;
        }
        self.seq += 1;
        let token = fresh_close_token(self.seq);
        self.phase = ClosePhase::Asking {
            seq: self.seq,
            token: token.clone(),
        };
        Some((self.seq, token))
    }

    /// Clears an in-flight ask or dialog when the top-level page reloads or moves to the
    /// trouble screen, so the close button can never stay wedged.
    pub fn reset(&mut self) {
        self.phase = ClosePhase::Idle;
    }

    /// Handles a message from the page (`close:prompt:<token>`, `close:stay:<token>`,
    /// `close:allow:<token>`); ignores unprompted or wrong-token messages so cross-origin
    /// frames cannot close or stall the window.
    pub fn on_ipc(&mut self, msg: &str) -> bool {
        let active = match &self.phase {
            ClosePhase::Idle => return false,
            ClosePhase::Asking { token, .. } | ClosePhase::Prompting { token } => token.as_str(),
        };
        let Some((kind, got)) = msg.rsplit_once(':') else {
            return false;
        };
        if got != active {
            return false;
        }
        match kind {
            "close:allow" => {
                self.phase = ClosePhase::Idle;
                true
            }
            "close:prompt" => {
                if let ClosePhase::Asking { token, .. } = &self.phase {
                    self.phase = ClosePhase::Prompting {
                        token: token.clone(),
                    };
                }
                false
            }
            "close:stay" => {
                self.phase = ClosePhase::Idle;
                false
            }
            _ => false,
        }
    }

    /// Fallback deadline for `seq`: closes (`true`) only if still waiting for a reply from
    /// that exact ask and no dialog opened.
    pub fn on_timeout(&mut self, seq: u64) -> bool {
        if matches!(&self.phase, ClosePhase::Asking { seq: s, .. } if *s == seq) {
            self.phase = ClosePhase::Idle;
            true
        } else {
            false
        }
    }
}

/// Zenith's icon, a 64x64 SVG (the sky, the zenith point and the horizon).
pub const ICON_SVG: &str = include_str!("../assets/zenith.svg");

/// The name the desktop entry, the icon and the window's app id share, so docks match them.
pub const APP_ID: &str = "zenith";

/// Where desktop entries and icons go: $XDG_DATA_HOME, or ~/.local/share; None with
/// neither set (a relative value counts as not set, as the XDG rules say).
pub fn data_home(data: Option<String>, home: Option<String>) -> Option<PathBuf> {
    match (data.filter(|s| s.starts_with('/')), home) {
        (Some(d), _) => Some(PathBuf::from(d)),
        (None, Some(h)) if h.starts_with('/') => Some(Path::new(&h).join(".local/share")),
        _ => None,
    }
}

/// A program path as a desktop entry's Exec value: as it is when it holds only plain
/// characters, else in double quotes with the characters the entry rules reserve escaped.
fn exec_field(path: &Path) -> String {
    let text = path.to_string_lossy();
    let plain = text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+,:@".contains(c));
    if plain {
        return text.into_owned();
    }
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            // Inside quotes these take a backslash, and the entry's string rules then
            // double every backslash.
            '"' | '`' | '$' => out.push_str(&format!("\\\\{c}")),
            '\\' => out.push_str("\\\\\\\\"),
            '%' => out.push_str("%%"),
            '\n' | '\r' | '\t' => out.push(' '),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Zenith's desktop entry, starting `exec_path`.
pub fn desktop_entry(exec_path: &Path) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Zenith\n\
         Comment=Personal workspace and living core\n\
         Exec={}\n\
         Icon={APP_ID}\n\
         Terminal=false\n\
         Categories=Utility;\n\
         StartupWMClass={APP_ID}\n",
        exec_field(exec_path)
    )
}

/// Writes a file whole or not at all: a temporary file beside it, then a rename.
fn write_whole(path: &Path, text: &str) -> Result<(), String> {
    let dir = path
        .parent()
        .ok_or_else(|| format!("{} has no folder", path.display()))?;
    fs::create_dir_all(dir).map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
    let tmp = path.with_extension("tmp-zenith");
    fs::write(&tmp, text)
        .and_then(|()| fs::rename(&tmp, path))
        .map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("{} could not be written: {e}", path.display())
        })
}

/// Installs Zenith's icon and desktop entry under `data_home` (usually ~/.local/share):
/// icons/hicolor/scalable/apps/zenith.svg, then applications/zenith.desktop starting
/// `exec_path`. Returns where both went, the icon first. Running it again replaces both.
pub fn install_desktop(data_home: &Path, exec_path: &Path) -> Result<(PathBuf, PathBuf), String> {
    let icon = data_home
        .join("icons/hicolor/scalable/apps")
        .join(format!("{APP_ID}.svg"));
    let entry = data_home
        .join("applications")
        .join(format!("{APP_ID}.desktop"));
    write_whole(&icon, ICON_SVG)?;
    write_whole(&entry, &desktop_entry(exec_path))?;
    Ok((icon, entry))
}
