//! Loopback HTTP/1.1 bridge from Zenith's `Change this` to SEED (`~/Seed`,
//! port 8544 by default, or `ZENITH_SEED_URL`).
//!
//! Standard library only (`TcpStream`), zero external crates. Strictly enforces
//! loopback hosts (`127.0.0.1` or `localhost`) so zenithd can never be tricked
//! into SSRF against external hosts.

use crate::json::{self, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

const MAX_RESPONSE_BYTES: usize = 3 * 1024 * 1024;

/// Parsed loopback SEED endpoint (`127.0.0.1:<port>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeedTarget {
    /// Original base URL (e.g. `http://127.0.0.1:8544`).
    pub base_url: String,
    /// Host header value (`127.0.0.1:8544`).
    pub host_header: String,
    /// Port on `127.0.0.1`.
    pub port: u16,
}

impl SeedTarget {
    /// Parses a loopback HTTP URL; refuses non-loopback hosts.
    pub fn parse(raw: &str) -> Result<SeedTarget, String> {
        let trimmed = raw.trim().trim_end_matches('/');
        let rest = trimmed
            .strip_prefix("http://")
            .ok_or_else(|| "SEED URL must use http:// on loopback".to_string())?;
        let authority = rest.split('/').next().unwrap_or("");
        let (host, port_str) = authority.rsplit_once(':').ok_or_else(|| {
            "SEED URL must include a port (for example http://127.0.0.1:8544)".to_string()
        })?;
        if host != "127.0.0.1" && host != "localhost" {
            return Err("SEED bridge only connects to 127.0.0.1 or localhost".to_string());
        }
        let port: u16 = port_str
            .parse()
            .ok()
            .filter(|p| *p != 0)
            .ok_or_else(|| "SEED URL has an invalid port".to_string())?;
        Ok(SeedTarget {
            base_url: format!("http://{host}:{port}"),
            host_header: format!("{host}:{port}"),
            port,
        })
    }
}

/// Probes SEED status and active AI provider without blocking long when offline.
pub fn status(base_url: &str) -> Value {
    let target = match SeedTarget::parse(base_url) {
        Ok(t) => t,
        Err(e) => {
            return json::obj([
                ("available", Value::Bool(false)),
                ("url", Value::from(base_url)),
                ("error", Value::from(e)),
            ]);
        }
    };
    match http_json(
        &target,
        "GET",
        "/api/v1/status?probe=0",
        None,
        Duration::from_millis(800),
        Duration::from_secs(3),
    ) {
        Ok((200, st)) => {
            let providers = http_json(
                &target,
                "GET",
                "/api/v1/providers?probe=0",
                None,
                Duration::from_millis(800),
                Duration::from_secs(3),
            )
            .ok()
            .filter(|(code, _)| *code == 200)
            .map(|(_, v)| v)
            .unwrap_or(Value::Null);
            json::obj([
                ("available", Value::Bool(true)),
                ("url", Value::from(target.base_url)),
                (
                    "version",
                    st.get("version")
                        .cloned()
                        .unwrap_or_else(|| Value::from("0.1.0")),
                ),
                (
                    "safeMode",
                    st.get("safe_mode").cloned().unwrap_or(Value::Bool(false)),
                ),
                (
                    "activeProvider",
                    st.get("active_provider").cloned().unwrap_or(Value::Null),
                ),
                (
                    "providers",
                    providers
                        .get("providers")
                        .cloned()
                        .unwrap_or_else(|| Value::Arr(Vec::new())),
                ),
            ])
        }
        Ok((code, body)) => json::obj([
            ("available", Value::Bool(false)),
            ("url", Value::from(target.base_url)),
            (
                "error",
                Value::from(
                    body.str_of("error")
                        .map(String::from)
                        .unwrap_or_else(|| format!("SEED answered HTTP {code}")),
                ),
            ),
        ]),
        Err(e) => json::obj([
            ("available", Value::Bool(false)),
            ("url", Value::from(target.base_url)),
            ("error", Value::from(e)),
        ]),
    }
}

/// Calls SEED's `POST /api/v1/engine/plan` to draft an add-on or tweak without installing yet.
pub fn engine_plan(base_url: &str, payload: &Value) -> Result<Value, (u16, String)> {
    let target = SeedTarget::parse(base_url).map_err(|e| (400, e))?;
    let (code, body) = http_json(
        &target,
        "POST",
        "/api/v1/engine/plan",
        Some(payload),
        Duration::from_secs(2),
        Duration::from_secs(90),
    )
    .map_err(|e| (503, e))?;
    if code == 200 {
        Ok(body)
    } else {
        Err((
            code,
            body.str_of("error")
                .unwrap_or("SEED could not plan this change")
                .to_string(),
        ))
    }
}

/// Calls SEED's `POST /api/v1/engine/apply` to mirror a planned mod into SEED's store.
pub fn engine_apply(base_url: &str, payload: &Value) -> Result<Value, (u16, String)> {
    let target = SeedTarget::parse(base_url).map_err(|e| (400, e))?;
    let (code, body) = http_json(
        &target,
        "POST",
        "/api/v1/engine/apply",
        Some(payload),
        Duration::from_secs(2),
        Duration::from_secs(30),
    )
    .map_err(|e| (503, e))?;
    if code == 200 {
        Ok(body)
    } else {
        Err((
            code,
            body.str_of("error")
                .unwrap_or("SEED refused to apply this change")
                .to_string(),
        ))
    }
}

fn http_json(
    target: &SeedTarget,
    method: &str,
    path: &str,
    body: Option<&Value>,
    connect_timeout: Duration,
    read_timeout: Duration,
) -> Result<(u16, Value), String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], target.port));
    let mut stream = TcpStream::connect_timeout(&addr, connect_timeout).map_err(|_| {
        format!(
            "SEED is not running on {}. Start SEED (~/Seed/bin/seed --port {}) to build with AI.",
            target.base_url, target.port
        )
    })?;
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_read_timeout(Some(read_timeout));

    let payload = body.map(Value::to_json).unwrap_or_default();
    // HTTP/1.0 avoids Transfer-Encoding: chunked from any local WSGI/HTTP server.
    let req = if body.is_some() {
        format!(
            "{method} {path} HTTP/1.0\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            target.host_header,
            payload.len()
        )
    } else {
        format!(
            "{method} {path} HTTP/1.0\r\nHost: {}\r\nConnection: close\r\n\r\n",
            target.host_header
        )
    };
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("Could not send request to SEED: {e}"))?;

    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if raw.len() + n > MAX_RESPONSE_BYTES {
                    return Err("SEED response exceeded Zenith's size limit".to_string());
                }
                raw.extend_from_slice(&buf[..n]);
            }
            Err(e) => return Err(format!("Could not read SEED response: {e}")),
        }
    }
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "SEED returned an incomplete HTTP response".to_string())?;
    let head = std::str::from_utf8(&raw[..split])
        .map_err(|_| "SEED response header was not UTF-8".to_string())?;
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| "SEED returned an invalid HTTP status".to_string())?;
    let body_bytes = &raw[split + 4..];
    let body_text =
        std::str::from_utf8(body_bytes).map_err(|_| "SEED returned non-UTF-8 JSON".to_string())?;
    let parsed = json::parse(body_text)
        .unwrap_or_else(|_| json::obj([("error", Value::from(body_text.trim()))]));
    Ok((status, parsed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn target_refuses_non_loopback() {
        assert!(SeedTarget::parse("http://127.0.0.1:8544").is_ok());
        assert!(SeedTarget::parse("http://localhost:8544/").is_ok());
        assert!(SeedTarget::parse("http://example.com:8544").is_err());
        assert!(SeedTarget::parse("https://127.0.0.1:8544").is_err());
        assert!(SeedTarget::parse("http://127.0.0.1:0").is_err());
    }

    #[test]
    fn bridge_talks_to_local_mock_seed() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            for _ in 0..3 {
                let (mut s, _) = listener.accept().unwrap();
                let mut req = [0u8; 4096];
                let n = s.read(&mut req).unwrap();
                let head = String::from_utf8_lossy(&req[..n]);
                let body = if head.starts_with("GET /api/v1/status") {
                    r#"{"version":"0.1.0","safe_mode":false,"active_provider":"local-qwen"}"#
                } else if head.starts_with("GET /api/v1/providers") {
                    r#"{"providers":[{"id":"local-qwen","label":"Local Qwen"}]}"#
                } else {
                    r#"{"ok":true,"manifest":{"id":"demo-tool","name":"Demo","kind":"tool","entry":"index.html"},"files":{"index.html":"<!doctype html><h1>Hi</h1>"}}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(resp.as_bytes());
            }
        });
        let url = format!("http://127.0.0.1:{port}");
        let st = status(&url);
        assert_eq!(st.get("available"), Some(&Value::Bool(true)));
        assert_eq!(st.str_of("activeProvider"), Some("local-qwen"));
        let planned =
            engine_plan(&url, &json::obj([("prompt", Value::from("Make a timer"))])).unwrap();
        assert_eq!(
            planned.get("manifest").unwrap().str_of("id"),
            Some("demo-tool")
        );
        handle.join().unwrap();
    }
}
