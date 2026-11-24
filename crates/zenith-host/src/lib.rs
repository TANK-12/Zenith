//! zenith-host's logic, apart from the window so it is tested without a display: which port
//! zenithd answers on, whether what answers there is zenithd, starting zenithd when nothing
//! does, which links may leave for the system's browser, and the page shown when zenithd
//! cannot be reached.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::os::unix::process::CommandExt;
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
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Health {
    /// The answering zenithd's process id (older zenithd builds do not say).
    pub pid: Option<u32>,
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

/// zenithd's health in a raw HTTP answer: status 200, a JSON body and the body opening
/// with zenithd's name, as zenithd writes it. None for anything else.
pub fn read_health(raw: &str) -> Option<Health> {
    let ok = raw.starts_with("HTTP/1.1 200 ") || raw.starts_with("HTTP/1.0 200 ");
    let (head, body) = raw.split_once("\r\n\r\n")?;
    let json = head.lines().any(|l| {
        l.to_ascii_lowercase()
            .starts_with("content-type: application/json")
    });
    if !(ok && json && body.trim_start().starts_with("{\"name\":\"zenithd\"")) {
        return None;
    }
    let pid = body.split_once("\"pid\":").and_then(|(_, rest)| {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    });
    Some(Health { pid })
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
/// shared target folder builds both), else zenithd on PATH.
pub fn zenithd_path(var: Option<String>, me: Option<PathBuf>) -> PathBuf {
    if let Some(v) = var.filter(|v| !v.is_empty()) {
        return PathBuf::from(v);
    }
    if let Some(dir) = me.as_deref().and_then(Path::parent) {
        let beside = dir.join("zenithd");
        if beside.is_file() {
            return beside;
        }
    }
    PathBuf::from("zenithd")
}

/// Where a zenithd the window starts writes its output: $XDG_STATE_HOME/zenith/zenithd.log,
/// or ~/.local/state/zenith/zenithd.log; None with neither variable set.
pub fn log_path(state: Option<String>, home: Option<String>) -> Option<PathBuf> {
    let base = match (state.filter(|s| s.starts_with('/')), home) {
        (Some(s), _) => PathBuf::from(s),
        (None, Some(h)) if h.starts_with('/') => Path::new(&h).join(".local/state"),
        _ => return None,
    };
    Some(base.join("zenith/zenithd.log"))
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

/// The process group a process is in, from /proc (None once it is gone).
fn group_of(pid: u32) -> Option<u32> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after = stat.rsplit_once(')')?.1;
    after.split_whitespace().nth(2)?.parse().ok()
}

/// Stop a started zenithd and everything in its process group (a wrapper script's children
/// too), then reap it.
fn stop_group(child: &mut Child) {
    let group = format!("-{}", child.id());
    let _ = Command::new("kill")
        .args(["-KILL", "--", &group])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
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

/// Make sure zenithd answers on `port`. Use it when it does; refuse a port something else
/// holds; otherwise start `zenithd serve` in its own process group (so it outlives the
/// window and the terminal) with its output added to `log`, and wait up to `wait` for it
/// to answer. The answer must come from the zenithd started here (its process or its
/// group); when another window's zenithd won the port, that one is used and this one
/// stopped. A zenithd that does not answer in time is stopped with its whole group, so
/// nothing is left half started.
pub fn ensure(
    port: u16,
    zenithd: &Path,
    log: Option<&Path>,
    wait: Duration,
) -> Result<Ready, String> {
    match probe(port, Duration::from_secs(2)) {
        Answer::Zenithd(_) => return Ok(Ready::Running),
        Answer::Other => return Err(taken(port)),
        Answer::Nothing => {}
    }
    let opened = log.map(|p| open_log(p, port));
    let (out, err, words) = match (log, opened) {
        (Some(p), Some(Ok((a, b, from)))) => (Stdio::from(a), Stdio::from(b), Some((p, from))),
        _ => (Stdio::null(), Stdio::null(), None),
    };
    let mut child = Command::new(zenithd)
        .arg("serve")
        .env("ZENITH_PORT", port.to_string())
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .process_group(0)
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
                if let Answer::Zenithd(_) = probe(port, Duration::from_millis(500)) {
                    return Ok(Ready::Running);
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
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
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
