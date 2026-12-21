//! Shared pure-stdlib filesystem, time, ID and query-string helpers for hub apps.

use crate::json::{self, Value};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU64 = AtomicU64::new(1);

/// Current wall-clock timestamp in milliseconds since Unix epoch.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Generates a compact monotonic + timestamp identifier with `prefix`.
pub fn next_id(prefix: &str) -> String {
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{:x}-{seq:x}", now_ms())
}

/// Writes `bytes` atomically to `path` via a sibling temp file, setting `0600`
/// permissions on Unix and refusing symlink targets.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "target path has no parent folder".to_string())?;
    ensure_private_dir(parent)?;
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("refusing to write through a symbolic link".into());
    }
    let tmp = parent.join(format!(
        ".{}.tmp-{}-{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("state"),
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(&tmp)
        .map_err(|e| format!("could not create temporary file: {e}"))?;
    if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("could not write temporary file: {e}"));
    }
    drop(file);
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("could not replace state file: {e}")
    })
}

/// Creates `dir` (and parents) with `0700` permissions on Unix, refusing symlinks.
pub fn ensure_private_dir(dir: &Path) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(dir) {
        if meta.file_type().is_symlink() {
            return Err("state folder may not be a symbolic link".into());
        }
        if meta.is_dir() {
            return Ok(());
        }
    }
    fs::create_dir_all(dir).map_err(|e| format!("could not create folder: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Loads a JSON file up to `max_bytes`; returns `Ok(None)` if missing.
/// If a state file exists on disk and is damaged, returns `Err` so callers
/// never silently overwrite corrupt user data.
pub fn read_json_file(path: &Path, max_bytes: u64) -> Result<Option<Value>, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("could not inspect file: {e}")),
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("state file is not a regular file".into());
    }
    if meta.len() > max_bytes {
        return Err(format!("state file exceeds {max_bytes} bytes"));
    }
    let text = fs::read_to_string(path).map_err(|e| format!("could not read file: {e}"))?;
    let val = json::parse(&text).map_err(|e| format!("corrupt JSON: {e}"))?;
    Ok(Some(val))
}

/// Decodes a URL query string (`a=1&b=hello%20world`) into a map.
pub fn parse_query(query: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for pair in query.trim_start_matches('?').split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        out.insert(url_decode(k), url_decode(v));
    }
    out
}

/// Decodes percent-encoded UTF-8 (`+` decoded as space).
pub fn url_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Formats a standard JSON error response `(status, json_body)`.
pub fn json_err(status: u16, msg: impl AsRef<str>) -> (u16, String) {
    (
        status,
        json::obj([("error", Value::from(msg.as_ref()))]).to_json(),
    )
}

/// Formats a `200 OK` JSON response `(200, json_body)`.
pub fn json_ok(val: &Value) -> (u16, String) {
    (200, val.to_json())
}

/// User home directory from environment (`HOME` or `USERPROFILE`).
pub fn user_home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
}

/// Validates an ISO calendar date `YYYY-MM-DD`, checking real month lengths and leap years.
pub fn valid_iso_date(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes[0..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (
        s[0..4].parse::<u32>(),
        s[5..7].parse::<u32>(),
        s[8..10].parse::<u32>(),
    ) else {
        return false;
    };
    if !(1970..=2200).contains(&y) || !(1..=12).contains(&m) || d == 0 {
        return false;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0);
    let max_d = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    d <= max_d
}

const PROTECTED_SEGMENTS: &[&str] = &[
    ".ssh", ".gnupg", ".secrets", ".aws", ".kube", ".git", "signin", "secrets",
];

/// Returns `true` when `full` (or `root` itself) passes through a protected
/// credential, git or sign-in directory.
pub fn has_protected_segment(root: &Path, full: &Path) -> bool {
    for p in [root, full] {
        for comp in p.components() {
            if let std::path::Component::Normal(os) = comp {
                let low = os.to_string_lossy().to_ascii_lowercase();
                if PROTECTED_SEGMENTS.iter().any(|s| low == *s) {
                    return true;
                }
            }
        }
    }
    let slash = full.to_string_lossy().replace('\\', "/");
    slash.contains("/.config/rclone") || slash.contains("/relay/secrets")
}

/// Verifies that `candidate` is lexically inside `canon_root` and has no symbolic-link
/// ancestor (or leaf) beneath `canon_root` (fails closed when `strip_prefix` fails).
pub fn verify_no_symlink_chain(canon_root: &Path, candidate: &Path) -> Result<(), String> {
    if fs::symlink_metadata(candidate).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("refusing symbolic link".into());
    }
    let rel = candidate
        .strip_prefix(canon_root)
        .map_err(|_| "path is outside allowed root".to_string())?;
    let mut cur = canon_root.to_path_buf();
    for comp in rel.components() {
        match comp {
            std::path::Component::Normal(part) => {
                cur.push(part);
                let meta =
                    fs::symlink_metadata(&cur).map_err(|_| "path does not exist".to_string())?;
                if meta.file_type().is_symlink() {
                    return Err("refusing symbolic link directory".into());
                }
            }
            std::path::Component::CurDir => {}
            _ => return Err("parent path traversal is not allowed".into()),
        }
    }
    Ok(())
}

/// Runs `cmd` with piped `stdout` drained concurrently up to `max_bytes` so output exceeding
/// the OS pipe buffer (64 KiB) never deadlocks `try_wait()`.
pub fn run_command_bounded_stdout(
    mut cmd: std::process::Command,
    timeout: std::time::Duration,
    max_bytes: u64,
) -> Result<Vec<u8>, &'static str> {
    use std::io::Read as _;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|_| "unavailable")?;
    let reader = child.stdout.take().map(|mut out| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = (&mut out).take(max_bytes).read_to_end(&mut buf);
            // Drain any remaining bytes so the child never hits SIGPIPE/block before exit.
            let _ = std::io::copy(&mut out, &mut std::io::sink());
            buf
        })
    });

    let deadline = Instant::now() + timeout;
    let ok = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.success(),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(15));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                if let Some(h) = reader {
                    let _ = h.join();
                }
                return Err("timeout");
            }
        }
    };
    let buf = reader.and_then(|h| h.join().ok()).unwrap_or_default();
    if ok {
        Ok(buf)
    } else {
        Err("failed")
    }
}
