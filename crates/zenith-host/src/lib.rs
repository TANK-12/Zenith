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
    if hcode == 200 && hbody.contains("\"safeMode\":true") {
        return Ok(());
    }
    let (scode, sbody) = call(&format!(
        "GET /api/session HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    ))?;
    if scode != 200 {
        return Err(format!("could not read session token (HTTP {scode})"));
    }
    let token = sbody
        .split_once("\"token\":\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(t, _)| t)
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
