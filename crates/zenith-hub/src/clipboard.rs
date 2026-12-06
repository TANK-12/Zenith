//! Native Rust Clipboard app (`clipboard`): searchable pinned & recent clips,
//! automatic kind & secret-hint detection, safe on-demand system clipboard capture,
//! and one-move undo. Mode `0600`, strictly `localOnly: true`.

use crate::json::{self, Value};
use crate::util::{json_err, json_ok, next_id, now_ms, read_json_file, write_atomic};
use crate::AppContext;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX_STATE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_CLIPS: usize = 300;
const MAX_TEXT_CHARS: usize = 16_000;
const MAX_UNDO: usize = 30;

/// One saved clipboard entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    /// Unique identifier.
    pub id: String,
    /// Optional short label (e.g. `"Home Wi-Fi"`, `"Cargo check"`).
    pub title: String,
    /// Clip text content.
    pub text: String,
    /// Auto-detected kind (`"text"`, `"link"`, `"path"`, `"code"`, `"colour"`, `"secret"`).
    pub kind: String,
    /// Pinned clips stay at the top and survive `clear_unpinned`.
    pub pinned: bool,
    /// Last copied/updated timestamp (ms).
    pub updated_at: u64,
}

impl Clip {
    fn to_json(&self) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("title", Value::from(self.title.as_str())),
            ("text", Value::from(self.text.as_str())),
            ("kind", Value::from(self.kind.as_str())),
            ("secret", Value::from(self.kind == "secret")),
            ("pinned", Value::from(self.pinned)),
            ("updatedAt", Value::from(self.updated_at)),
        ])
    }

    fn from_json(v: &Value) -> Option<Clip> {
        let id = v.str_of("id")?.trim();
        let text = v.str_of("text")?;
        if id.is_empty() || text.trim().is_empty() {
            return None;
        }
        let clipped: String = text.chars().take(MAX_TEXT_CHARS).collect();
        let kind = classify_clip(&clipped).to_string();
        Some(Clip {
            id: id.chars().take(64).collect(),
            title: v
                .str_of("title")
                .unwrap_or("")
                .trim()
                .chars()
                .take(120)
                .collect(),
            text: clipped,
            kind,
            pinned: v.bool_of("pinned").unwrap_or(false),
            updated_at: v.u64_of("updatedAt").unwrap_or(0),
        })
    }
}

/// Classifies clip text into `"secret"`, `"colour"`, `"link"`, `"path"`, `"code"`, or `"text"`.
pub fn classify_clip(text: &str) -> &'static str {
    let t = text.trim();
    if looks_like_secret(t) {
        return "secret";
    }
    if (t.len() == 4 || t.len() == 7 || t.len() == 9)
        && t.starts_with('#')
        && t[1..].chars().all(|c| c.is_ascii_hexdigit())
    {
        return "colour";
    }
    if !t.contains(char::is_whitespace) && (t.starts_with("https://") || t.starts_with("http://")) {
        return "link";
    }
    if !t.contains('\n')
        && (t.starts_with("~/") || t.starts_with('/') || t.starts_with("./"))
        && t.len() <= 260
    {
        return "path";
    }
    if t.contains('\n')
        && (t.contains("fn ")
            || t.contains("const ")
            || t.contains("export ")
            || t.contains("def ")
            || t.contains("import ")
            || t.contains('{'))
    {
        return "code";
    }
    "text"
}

/// Heuristic secret detector (blurred by default in UI until hovered or toggled).
pub fn looks_like_secret(t: &str) -> bool {
    if t.contains("-----BEGIN ") && t.contains("PRIVATE KEY-----") {
        return true;
    }
    for prefix in ["sk-ant-", "sk-proj-", "ghp_", "gho_", "github_pat_", "AIza"] {
        if t.starts_with(prefix) && t.len() >= 24 {
            return true;
        }
    }
    // Single dense token >= 28 chars mixing upper, lower and digits without spaces or slashes.
    if t.len() >= 28
        && t.len() <= 256
        && !t.chars().any(char::is_whitespace)
        && !t.starts_with("http://")
        && !t.starts_with("https://")
        && !t.contains('/')
    {
        let has_up = t.chars().any(|c| c.is_ascii_uppercase());
        let has_lo = t.chars().any(|c| c.is_ascii_lowercase());
        let has_dg = t.chars().any(|c| c.is_ascii_digit());
        if has_up && has_lo && has_dg {
            return true;
        }
    }
    false
}

#[derive(Clone, Debug, Default)]
struct ClipStore {
    clips: Vec<Clip>,
    undo: Vec<(String, Vec<Clip>)>,
}

impl ClipStore {
    fn path(home: &Path) -> PathBuf {
        home.join("apps").join("clipboard").join("state.json")
    }

    fn load(home: &Path) -> Result<ClipStore, String> {
        let Some(v) = read_json_file(&Self::path(home), MAX_STATE_BYTES)? else {
            return Ok(ClipStore::default());
        };
        let clips = v
            .get("clips")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Clip::from_json)
                    .take(MAX_CLIPS)
                    .collect()
            })
            .unwrap_or_default();
        let undo = v
            .get("undo")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|u| {
                        let why = u.str_of("why")?.to_string();
                        let list = u
                            .get("clips")
                            .and_then(Value::as_array)?
                            .iter()
                            .filter_map(Clip::from_json)
                            .take(MAX_CLIPS)
                            .collect();
                        Some((why, list))
                    })
                    .take(MAX_UNDO)
                    .collect()
            })
            .unwrap_or_default();
        Ok(ClipStore { clips, undo })
    }

    fn save(&self, home: &Path) -> Result<(), String> {
        let doc = json::obj([
            (
                "clips",
                Value::Arr(self.clips.iter().map(Clip::to_json).collect()),
            ),
            (
                "undo",
                Value::Arr(
                    self.undo
                        .iter()
                        .rev()
                        .take(12)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .map(|(why, list)| {
                            json::obj([
                                ("why", Value::from(why.as_str())),
                                (
                                    "clips",
                                    Value::Arr(list.iter().map(Clip::to_json).collect()),
                                ),
                            ])
                        })
                        .collect(),
                ),
            ),
        ]);
        write_atomic(&Self::path(home), doc.to_pretty().as_bytes())
    }

    fn sort(&mut self) {
        self.clips.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });
    }

    fn upsert(&mut self, title: &str, text: &str, pin: Option<bool>) -> String {
        let clipped: String = text.chars().take(MAX_TEXT_CHARS).collect();
        let clean_title: String = title.trim().chars().take(120).collect();
        let now = now_ms();
        if let Some(existing) = self.clips.iter_mut().find(|c| c.text == clipped) {
            existing.updated_at = now;
            if !clean_title.is_empty() {
                existing.title = clean_title;
            }
            if let Some(p) = pin {
                existing.pinned = p;
            }
            existing.kind = classify_clip(&existing.text).to_string();
            self.sort();
            return "Updated existing clip".into();
        }
        let c = Clip {
            id: next_id("cb"),
            title: clean_title,
            kind: classify_clip(&clipped).to_string(),
            text: clipped,
            pinned: pin.unwrap_or(false),
            updated_at: now,
        };
        self.clips.insert(0, c);
        self.sort();
        if self.clips.len() > MAX_CLIPS {
            // Drop oldest unpinned first.
            if let Some(pos) = self.clips.iter().rposition(|x| !x.pinned) {
                self.clips.remove(pos);
            } else {
                self.clips.pop();
            }
        }
        "Saved to Clipboard".into()
    }
}

/// Reads plain text from the local desktop clipboard (`wl-paste` or `xclip`) with a 500 ms
/// hard timeout and stripped `DBUS_SESSION_BUS_ADDRESS` so Mutter/GNOME idle state is never touched.
fn read_system_clipboard() -> Result<String, String> {
    if std::env::var_os("ZENITH_NO_SYSTEM_CLIP").is_some() {
        return Err("system clipboard reading is disabled in this environment".into());
    }
    let candidates: &[(&str, &[&str])] = &[
        ("wl-paste", &["--no-newline", "--type", "text/plain"]),
        ("xclip", &["-o", "-selection", "clipboard"]),
    ];
    for (prog, args) in candidates {
        let mut cmd = Command::new(prog);
        cmd.args(*args)
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let Ok(mut child) = cmd.spawn() else {
            continue;
        };
        let deadline = Instant::now() + Duration::from_millis(500);
        let ok = loop {
            match child.try_wait() {
                Ok(Some(st)) => break st.success(),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(15));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
            }
        };
        if !ok {
            continue;
        }
        if let Some(mut out) = child.stdout.take() {
            let mut buf = Vec::new();
            let _ = (&mut out)
                .take(MAX_TEXT_CHARS as u64 * 4)
                .read_to_end(&mut buf);
            let s = String::from_utf8_lossy(&buf).into_owned();
            if !s.trim().is_empty() {
                return Ok(s);
            }
        }
    }
    Err("no plain text available on the system clipboard (or wl-paste/xclip not running)".into())
}

fn payload(store: &ClipStore, what: Option<String>) -> Value {
    let pinned_count = store.clips.iter().filter(|c| c.pinned).count();
    let secret_count = store.clips.iter().filter(|c| c.kind == "secret").count();
    let mut out = json::obj([
        (
            "clips",
            Value::Arr(store.clips.iter().map(Clip::to_json).collect()),
        ),
        (
            "counts",
            json::obj([
                ("total", Value::from(store.clips.len())),
                ("pinned", Value::from(pinned_count)),
                ("secrets", Value::from(secret_count)),
                ("canUndo", Value::from(!store.undo.is_empty())),
            ]),
        ),
    ]);
    if let Some(w) = what {
        out.set("what", Value::from(w));
    }
    out
}

/// Dispatches `/api/app/clipboard/*` requests.
pub fn handle(
    ctx: &AppContext<'_>,
    method: &str,
    subpath: &str,
    _query: &str,
    body_str: &str,
) -> (u16, String) {
    if ctx.remote {
        return json_err(403, "Clipboard stays on the main machine");
    }
    let mut store = match ClipStore::load(ctx.home) {
        Ok(s) => s,
        Err(e) => return json_err(500, format!("could not load Clipboard: {e}")),
    };

    match (method, subpath) {
        ("GET", "") => json_ok(&payload(&store, None)),
        ("POST", "clip") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let action = body.str_of("action").unwrap_or("add");
            let prev = store.clips.clone();
            let what = match action {
                "add" => {
                    let text = body.str_of("text").unwrap_or("");
                    if text.trim().is_empty() {
                        return json_err(400, "enter text to save to Clipboard");
                    }
                    let title = body.str_of("title").unwrap_or("");
                    let pinned = body.bool_of("pinned");
                    store.upsert(title, text, pinned)
                }
                "edit" => {
                    let id = body.str_of("id").unwrap_or("");
                    let Some(c) = store.clips.iter_mut().find(|x| x.id == id) else {
                        return json_err(404, "clip not found");
                    };
                    if let Some(t) = body.str_of("title") {
                        c.title = t.trim().chars().take(120).collect();
                    }
                    if let Some(txt) = body.str_of("text") {
                        if txt.trim().is_empty() {
                            return json_err(400, "clip text may not be empty");
                        }
                        c.text = txt.chars().take(MAX_TEXT_CHARS).collect();
                        c.kind = classify_clip(&c.text).to_string();
                    }
                    c.updated_at = now_ms();
                    store.sort();
                    "Updated clip".into()
                }
                "pin" => {
                    let id = body.str_of("id").unwrap_or("");
                    let Some(c) = store.clips.iter_mut().find(|x| x.id == id) else {
                        return json_err(404, "clip not found");
                    };
                    c.pinned = !c.pinned;
                    let now_pinned = c.pinned;
                    store.sort();
                    if now_pinned {
                        "Pinned clip".into()
                    } else {
                        "Unpinned clip".into()
                    }
                }
                "delete" => {
                    let id = body.str_of("id").unwrap_or("");
                    let Some(pos) = store.clips.iter().position(|x| x.id == id) else {
                        return json_err(404, "clip not found");
                    };
                    store.clips.remove(pos);
                    "Removed clip".into()
                }
                "clear_unpinned" => {
                    let before = store.clips.len();
                    store.clips.retain(|x| x.pinned);
                    let removed = before.saturating_sub(store.clips.len());
                    if removed == 0 {
                        return json_ok(&payload(
                            &store,
                            Some("No unpinned clips to clear".into()),
                        ));
                    }
                    format!("Cleared {removed} unpinned clip(s)")
                }
                _ => return json_err(400, "unknown clipboard action"),
            };
            store.undo.push((what.clone(), prev));
            if store.undo.len() > MAX_UNDO {
                store.undo.remove(0);
            }
            if let Err(e) = store.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&payload(&store, Some(what)))
        }
        ("POST", "pull-system") => match read_system_clipboard() {
            Ok(txt) => {
                let prev = store.clips.clone();
                let what = store.upsert("", &txt, None);
                store.undo.push((what.clone(), prev));
                if let Err(e) = store.save(ctx.home) {
                    return json_err(500, e);
                }
                json_ok(&payload(
                    &store,
                    Some("Captured current system clipboard".into()),
                ))
            }
            Err(e) => json_err(400, e),
        },
        ("POST", "undo") => {
            let Some((why, prev)) = store.undo.pop() else {
                return json_ok(&payload(&store, Some("Nothing to undo".into())));
            };
            store.clips = prev;
            if let Err(e) = store.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&payload(&store, Some(format!("Undid: {why}"))))
        }
        _ => json_err(404, "unknown Clipboard endpoint"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn clipboard_dedups_detects_secrets_pins_and_undoes() {
        let dir = std::env::temp_dir().join(format!(
            "zenith-clip-test-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let ctx = AppContext {
            home: &dir,
            user_home: &dir,
            forge_root: &dir,
            repo_root: &dir,
            remote: false,
            activity: &[],
            notices: &[],
        };

        assert_eq!(classify_clip("#18609f"), "colour");
        assert_eq!(classify_clip("https://openzenith.app/docs"), "link");
        assert_eq!(classify_clip("AbcDefGhiJklMnoPqrStuVwx123456"), "secret");

        let (c1, _) = handle(
            &ctx,
            "POST",
            "clip",
            "",
            r#"{"action":"add","title":"Check cmd","text":"bin/zenith-dev check --tests","pinned":true}"#,
        );
        assert_eq!(c1, 200);
        let (c2, b2) = handle(
            &ctx,
            "POST",
            "clip",
            "",
            r#"{"action":"add","text":"AbcDefGhiJklMnoPqrStuVwx123456"}"#,
        );
        assert_eq!(c2, 200);
        let v2 = json::parse(&b2).unwrap();
        assert_eq!(v2.get("counts").unwrap().u64_of("secrets"), Some(1));

        // Clear unpinned leaves pinned intact, undo brings secret back.
        let (_, bc) = handle(&ctx, "POST", "clip", "", r#"{"action":"clear_unpinned"}"#);
        assert_eq!(
            json::parse(&bc)
                .unwrap()
                .get("clips")
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let (_, bu) = handle(&ctx, "POST", "undo", "", "{}");
        assert_eq!(
            json::parse(&bu)
                .unwrap()
                .get("clips")
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            2
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
