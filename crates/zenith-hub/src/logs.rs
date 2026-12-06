//! Native Rust Logs & Services app (`logs`): read-only viewer for Zenith notices,
//! `zenithd.log`, allowlisted Forge app logs (`outputs/logs/*.log`), cross-log search,
//! last-error block extraction, and `systemctl --user` service/timer status.

use crate::json::{self, Value};
use crate::util::{json_err, json_ok, parse_query};
use crate::AppContext;
use std::fs::{self, File};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, UNIX_EPOCH};

const MAX_TAIL_BYTES: u64 = 131_072;
const MAX_LINES: usize = 600;
const MAX_SOURCES: usize = 120;

#[derive(Clone, Debug)]
struct LogSource {
    id: String,
    label: String,
    group: &'static str,
    size: u64,
    modified_at: u64,
    path: Option<PathBuf>,
}

impl LogSource {
    fn to_json(&self) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("label", Value::from(self.label.as_str())),
            ("group", Value::from(self.group)),
            ("size", Value::from(self.size)),
            ("modifiedAt", Value::from(self.modified_at)),
        ])
    }
}

fn valid_log_basename(name: &str) -> bool {
    name.ends_with(".log")
        && name.len() > 4
        && name.len() <= 96
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn discover_sources(ctx: &AppContext<'_>) -> Vec<LogSource> {
    let mut out = vec![LogSource {
        id: "zenith:notices".into(),
        label: "Zenith core notices".into(),
        group: "Zenith",
        size: ctx.notices.iter().map(|(_, t)| t.len() as u64).sum(),
        modified_at: ctx.notices.last().map_or(0, |(at, _)| *at),
        path: None,
    }];

    let zlog = ctx.user_home.join(".local/state/zenith/zenithd.log");
    if let Ok(m) = fs::symlink_metadata(&zlog) {
        if m.is_file() && !m.file_type().is_symlink() {
            let mt = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            out.push(LogSource {
                id: "zenith:daemon".into(),
                label: "zenithd.log".into(),
                group: "Zenith",
                size: m.len(),
                modified_at: mt,
                path: Some(zlog),
            });
        }
    }

    let forge_logs = ctx.forge_root.join("outputs/logs");
    if let Ok(rd) = fs::read_dir(&forge_logs) {
        let mut forge_items = Vec::new();
        for e in rd.flatten() {
            let p = e.path();
            let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !valid_log_basename(fname) {
                continue;
            }
            let Ok(m) = fs::symlink_metadata(&p) else {
                continue;
            };
            if !m.is_file() || m.file_type().is_symlink() {
                continue;
            }
            let mt = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let stem = fname.trim_end_matches(".log");
            forge_items.push(LogSource {
                id: format!("forge:{stem}"),
                label: fname.to_string(),
                group: "Forge",
                size: m.len(),
                modified_at: mt,
                path: Some(p),
            });
        }
        forge_items.sort_by(|a, b| {
            b.modified_at
                .cmp(&a.modified_at)
                .then_with(|| a.label.cmp(&b.label))
        });
        forge_items.truncate(MAX_SOURCES);
        out.extend(forge_items);
    }

    out
}

fn read_tail_lines(path: &Path, home_prefix: &str) -> Vec<String> {
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let Ok(meta) = file.metadata() else {
        return Vec::new();
    };
    if meta.len() > MAX_TAIL_BYTES {
        let _ = file.seek(SeekFrom::End(-(MAX_TAIL_BYTES as i64)));
    }
    let mut buf = Vec::new();
    let _ = (&mut file).take(MAX_TAIL_BYTES).read_to_end(&mut buf);
    let raw = String::from_utf8_lossy(&buf);
    let mut lines: Vec<&str> = raw.lines().collect();
    // If we seeked mid-line, skip partial first line.
    if meta.len() > MAX_TAIL_BYTES && !lines.is_empty() {
        lines.remove(0);
    }
    let start = lines.len().saturating_sub(MAX_LINES);
    lines[start..]
        .iter()
        .map(|l| redact(l, home_prefix))
        .collect()
}

fn redact(line: &str, home_prefix: &str) -> String {
    if !home_prefix.is_empty() && home_prefix != "/" && line.contains(home_prefix) {
        line.replace(home_prefix, "~")
    } else {
        line.to_string()
    }
}

/// Classifies a log line into `"error"`, `"warn"`, or `"info"`.
pub fn line_severity(line: &str) -> &'static str {
    let low = line.to_ascii_lowercase();
    if low.contains("error")
        || low.contains("traceback")
        || low.contains("panicked at")
        || low.contains("exception:")
        || low.contains("critical")
        || low.contains("fatal")
    {
        "error"
    } else if low.contains("warn") || low.contains("deprecated") || low.contains("timeout") {
        "warn"
    } else {
        "info"
    }
}

/// Extracts the most recent error line (and up to 12 surrounding traceback/context lines).
pub fn extract_last_error(lines: &[String]) -> String {
    let Some(idx) = lines.iter().rposition(|l| line_severity(l) == "error") else {
        return String::new();
    };
    let start = idx.saturating_sub(3);
    let end = (idx + 10).min(lines.len());
    lines[start..end].join("\n")
}

fn read_source_lines(ctx: &AppContext<'_>, src: &LogSource) -> Vec<String> {
    let home_str = ctx.user_home.to_string_lossy().into_owned();
    if src.id == "zenith:notices" {
        if ctx.notices.is_empty() {
            return vec!["Zenith core is healthy: 0 warnings or error notices recorded.".into()];
        }
        return ctx
            .notices
            .iter()
            .map(|(at, t)| format!("[{at}] {}", redact(t, &home_str)))
            .collect();
    }
    match &src.path {
        Some(p) => read_tail_lines(p, &home_str),
        None => Vec::new(),
    }
}

fn list_user_services() -> (String, Vec<Value>) {
    if !cfg!(target_os = "linux") || std::env::var_os("ZENITH_NO_SYSTEMCTL").is_some() {
        return ("unavailable".into(), Vec::new());
    }
    let Ok(mut child) = Command::new("systemctl")
        .args([
            "--user",
            "list-units",
            "--type=service,timer",
            "--all",
            "--no-legend",
            "--no-pager",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return ("unavailable".into(), Vec::new());
    };
    let deadline = Instant::now() + Duration::from_millis(800);
    let ok = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return ("timeout".into(), Vec::new());
            }
        }
    };
    if !ok {
        return ("unavailable".into(), Vec::new());
    }
    let mut buf = Vec::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = (&mut out).take(262_144).read_to_end(&mut buf);
    }
    let text = String::from_utf8_lossy(&buf);
    let mut items = Vec::new();
    for raw in text.lines() {
        let trimmed = raw.trim_start_matches(['●', '*', ' ', '\t']);
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() < 4 {
            continue;
        }
        let unit = parts[0];
        // Focus on Forge, Zenith, Relay, Jan, Petal, PipeWire, Portal and user app units.
        let relevant = [
            "forge",
            "zenith",
            "relay",
            "jan",
            "petal",
            "pipewire",
            "wireplumber",
            "xdg",
        ]
        .iter()
        .any(|p| unit.to_ascii_lowercase().contains(p));
        if !relevant && parts[2] != "failed" {
            continue;
        }
        let active = parts[2];
        let sub = parts[3];
        let desc = if parts.len() > 4 {
            parts[4..].join(" ")
        } else {
            String::new()
        };
        let state = if active == "failed" || sub == "failed" {
            "failed"
        } else if active == "active" {
            "running"
        } else {
            "stopped"
        };
        items.push((
            match state {
                "failed" => 0u8,
                "running" => 1,
                _ => 2,
            },
            unit.to_string(),
            json::obj([
                ("unit", Value::from(unit)),
                ("state", Value::from(state)),
                ("sub", Value::from(sub)),
                ("description", Value::from(desc)),
            ]),
        ));
    }
    items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let out = items.into_iter().take(80).map(|(_, _, v)| v).collect();
    ("ok".into(), out)
}

/// Dispatches `/api/app/logs/*` requests.
pub fn handle(
    ctx: &AppContext<'_>,
    method: &str,
    subpath: &str,
    query: &str,
    _body_str: &str,
) -> (u16, String) {
    if ctx.remote {
        return json_err(403, "Logs & Services runs only on the main machine");
    }
    let qmap = parse_query(query);
    let sources = discover_sources(ctx);

    match (method, subpath) {
        ("GET", "") => {
            let wanted = qmap.get("source").map(String::as_str).unwrap_or("");
            let level = qmap.get("level").map(String::as_str).unwrap_or("all");
            let selected = sources
                .iter()
                .find(|s| s.id == wanted)
                .or_else(|| sources.first());
            let raw_lines = selected
                .map(|s| read_source_lines(ctx, s))
                .unwrap_or_default();
            let last_error = extract_last_error(&raw_lines);
            let filtered_lines: Vec<Value> = raw_lines
                .into_iter()
                .enumerate()
                .filter_map(|(i, line)| {
                    let sev = line_severity(&line);
                    let keep = match level {
                        "error" => sev == "error",
                        "warn" => sev == "error" || sev == "warn",
                        _ => true,
                    };
                    keep.then(|| {
                        json::obj([
                            ("line", Value::from(i + 1)),
                            ("severity", Value::from(sev)),
                            ("text", Value::from(line)),
                        ])
                    })
                })
                .collect();

            let (svc_status, services) = list_user_services();
            let failed_svcs = services
                .iter()
                .filter(|s| s.str_of("state") == Some("failed"))
                .count();

            json_ok(&json::obj([
                (
                    "sources",
                    Value::Arr(sources.iter().map(LogSource::to_json).collect()),
                ),
                (
                    "selectedSource",
                    Value::from(selected.map_or("zenith:notices", |s| s.id.as_str())),
                ),
                ("lines", Value::Arr(filtered_lines)),
                ("lastError", Value::from(last_error)),
                ("servicesStatus", Value::from(svc_status)),
                ("services", Value::Arr(services)),
                (
                    "counts",
                    json::obj([
                        ("sources", Value::from(sources.len())),
                        ("failedServices", Value::from(failed_svcs)),
                    ]),
                ),
            ]))
        }
        ("GET", "search") => {
            let needle = qmap
                .get("q")
                .map(|s| s.trim().to_lowercase())
                .unwrap_or_default();
            if needle.is_empty() {
                return json_ok(&json::obj([("hits", Value::Arr(Vec::new()))]));
            }
            let mut hits = Vec::new();
            for src in sources.iter().take(40) {
                for (idx, line) in read_source_lines(ctx, src).into_iter().enumerate() {
                    if line.to_lowercase().contains(&needle) {
                        hits.push(json::obj([
                            ("source", Value::from(src.id.as_str())),
                            ("label", Value::from(src.label.as_str())),
                            ("line", Value::from(idx + 1)),
                            ("severity", Value::from(line_severity(&line))),
                            ("text", Value::from(line)),
                        ]));
                        if hits.len() >= 120 {
                            break;
                        }
                    }
                }
                if hits.len() >= 120 {
                    break;
                }
            }
            json_ok(&json::obj([("hits", Value::Arr(hits))]))
        }
        _ => json_err(404, "unknown Logs endpoint"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::now_ms;

    #[test]
    fn logs_discovers_allowlisted_logs_extracts_errors_and_searches() {
        let root = std::env::temp_dir().join(format!(
            "zenith-logs-test-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let zhome = root.join("zhome");
        let uhome = root.join("uhome");
        let forge = root.join("forge");
        fs::create_dir_all(forge.join("outputs/logs")).unwrap();
        fs::create_dir_all(&uhome).unwrap();
        fs::write(
            forge.join("outputs/logs/calendar.log"),
            "INFO started\nWARNING slow query\nERROR database locked\n  at line 42\n",
        )
        .unwrap();

        let notices = vec![(1000, "Zenith started cleanly".to_string())];
        let ctx = AppContext {
            home: &zhome,
            user_home: &uhome,
            forge_root: &forge,
            repo_root: &root,
            remote: false,
            activity: &[],
            notices: &notices,
        };

        let (c, b) = handle(&ctx, "GET", "", "source=forge:calendar&level=warn", "");
        assert_eq!(c, 200);
        let v = json::parse(&b).unwrap();
        assert_eq!(v.get("lines").unwrap().as_array().unwrap().len(), 2);
        assert!(v
            .str_of("lastError")
            .unwrap()
            .contains("ERROR database locked"));

        let (cs, bs) = handle(&ctx, "GET", "search", "q=database+locked", "");
        assert_eq!(cs, 200);
        assert_eq!(
            json::parse(&bs)
                .unwrap()
                .get("hits")
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            1
        );

        let _ = fs::remove_dir_all(&root);
    }
}
