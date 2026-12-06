//! Native Rust Files app (`files`): safe file browser, previewer, stars, recents and undoable trash.
//!
//! Strictly local-only (`localOnly: true`), scoped to `ctx.user_home`, refuses symlinks and
//! protected secret/key directories (`.ssh`, `.gnupg`, `.secrets`, `.git`, `signin`), never calls
//! `remove_file` or `remove_dir_all`, and stages trashed items inside `$ZENITH_HOME/apps/files/trash/`
//! (with `gio trash` fallback across filesystems) so one-move undo restores cleanly.

use crate::json::{self, Value};
use crate::util::{
    ensure_private_dir, json_err, json_ok, next_id, now_ms, parse_query, read_json_file,
    write_atomic,
};
use crate::AppContext;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_STATE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ENTRIES: usize = 500;
const MAX_PREVIEW_BYTES: usize = 65_536;
const MAX_RECENTS: usize = 40;
const MAX_UNDO: usize = 30;

const PROTECTED_SEGMENTS: [&str; 6] = [".ssh", ".gnupg", ".secrets", ".git", "signin", "secrets"];

#[derive(Clone, Debug)]
struct TrashedItem {
    id: String,
    name: String,
    original_path: String,
    staged_path: String,
    trashed_at: u64,
}

impl TrashedItem {
    fn to_json(&self) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("name", Value::from(self.name.as_str())),
            ("originalPath", Value::from(self.original_path.as_str())),
            ("trashedAt", Value::from(self.trashed_at)),
            ("restorable", Value::from(!self.staged_path.is_empty())),
        ])
    }

    fn from_json(v: &Value) -> Option<TrashedItem> {
        Some(TrashedItem {
            id: v.str_of("id")?.to_string(),
            name: v.str_of("name")?.to_string(),
            original_path: v.str_of("originalPath")?.to_string(),
            staged_path: v.str_of("stagedPath").unwrap_or("").to_string(),
            trashed_at: v.u64_of("trashedAt").unwrap_or(0),
        })
    }

    fn to_stored_json(&self) -> Value {
        let mut o = self.to_json();
        o.set("stagedPath", Value::from(self.staged_path.as_str()));
        o
    }
}

#[derive(Clone, Debug)]
enum UndoOp {
    Star { path: String, was_starred: bool },
    Mkdir { path: String },
    Rename { from: String, to: String },
    Trash { id: String },
}

impl UndoOp {
    fn to_json(&self) -> Value {
        match self {
            UndoOp::Star { path, was_starred } => json::obj([
                ("kind", Value::from("star")),
                ("path", Value::from(path.as_str())),
                ("wasStarred", Value::from(*was_starred)),
            ]),
            UndoOp::Mkdir { path } => json::obj([
                ("kind", Value::from("mkdir")),
                ("path", Value::from(path.as_str())),
            ]),
            UndoOp::Rename { from, to } => json::obj([
                ("kind", Value::from("rename")),
                ("from", Value::from(from.as_str())),
                ("to", Value::from(to.as_str())),
            ]),
            UndoOp::Trash { id } => json::obj([
                ("kind", Value::from("trash")),
                ("id", Value::from(id.as_str())),
            ]),
        }
    }

    fn from_json(v: &Value) -> Option<UndoOp> {
        match v.str_of("kind")? {
            "star" => Some(UndoOp::Star {
                path: v.str_of("path")?.to_string(),
                was_starred: v.bool_of("wasStarred").unwrap_or(false),
            }),
            "mkdir" => Some(UndoOp::Mkdir {
                path: v.str_of("path")?.to_string(),
            }),
            "rename" => Some(UndoOp::Rename {
                from: v.str_of("from")?.to_string(),
                to: v.str_of("to")?.to_string(),
            }),
            "trash" => Some(UndoOp::Trash {
                id: v.str_of("id")?.to_string(),
            }),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct FilesState {
    starred: Vec<String>,
    recents: Vec<(String, u64)>,
    trashed: Vec<TrashedItem>,
    undo: Vec<UndoOp>,
}

impl FilesState {
    fn state_path(home: &Path) -> PathBuf {
        home.join("apps").join("files").join("state.json")
    }

    fn trash_dir(home: &Path) -> PathBuf {
        home.join("apps").join("files").join("trash")
    }

    fn load(home: &Path) -> Result<FilesState, String> {
        let Some(v) = read_json_file(&Self::state_path(home), MAX_STATE_BYTES)? else {
            return Ok(FilesState::default());
        };
        let starred = v
            .get("starred")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .take(200)
                    .collect()
            })
            .unwrap_or_default();
        let recents = v
            .get("recents")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| {
                        Some((x.str_of("path")?.to_string(), x.u64_of("at").unwrap_or(0)))
                    })
                    .take(MAX_RECENTS)
                    .collect()
            })
            .unwrap_or_default();
        let trashed = v
            .get("trashed")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(TrashedItem::from_json)
                    .take(200)
                    .collect()
            })
            .unwrap_or_default();
        let undo = v
            .get("undo")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(UndoOp::from_json)
                    .take(MAX_UNDO)
                    .collect()
            })
            .unwrap_or_default();
        Ok(FilesState {
            starred,
            recents,
            trashed,
            undo,
        })
    }

    fn save(&self, home: &Path) -> Result<(), String> {
        let doc = json::obj([
            (
                "starred",
                Value::Arr(
                    self.starred
                        .iter()
                        .map(|s| Value::from(s.as_str()))
                        .collect(),
                ),
            ),
            (
                "recents",
                Value::Arr(
                    self.recents
                        .iter()
                        .map(|(p, at)| {
                            json::obj([("path", Value::from(p.as_str())), ("at", Value::from(*at))])
                        })
                        .collect(),
                ),
            ),
            (
                "trashed",
                Value::Arr(
                    self.trashed
                        .iter()
                        .map(TrashedItem::to_stored_json)
                        .collect(),
                ),
            ),
            (
                "undo",
                Value::Arr(self.undo.iter().map(UndoOp::to_json).collect()),
            ),
        ]);
        write_atomic(&Self::state_path(home), doc.to_pretty().as_bytes())
    }

    fn push_undo(&mut self, op: UndoOp) {
        self.undo.push(op);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
    }

    fn touch_recent(&mut self, path: &str) {
        self.recents.retain(|(p, _)| p != path);
        self.recents.insert(0, (path.to_string(), now_ms()));
        self.recents.truncate(MAX_RECENTS);
    }
}

/// Validates a plain single-segment filename (no slashes, control chars, `.` or `..`).
pub fn valid_child_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 180
        && trimmed != "."
        && trimmed != ".."
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
        && !trimmed.chars().any(char::is_control)
}

fn is_protected_path(user_home: &Path, target: &Path) -> bool {
    let Ok(rel) = target.strip_prefix(user_home) else {
        return true;
    };
    for comp in rel.components() {
        if let Component::Normal(os) = comp {
            let s = os.to_string_lossy();
            if PROTECTED_SEGMENTS.iter().any(|p| s.eq_ignore_ascii_case(p)) {
                return true;
            }
        }
    }
    false
}

/// Resolves an existing non-symlink path strictly inside `user_home`.
fn resolve_inside(
    user_home: &Path,
    raw: &str,
    allow_protected_read: bool,
) -> Result<PathBuf, String> {
    let canon_home = user_home
        .canonicalize()
        .map_err(|_| "user home folder is unavailable".to_string())?;
    let candidate = if raw.trim().is_empty() || raw.trim() == "~" {
        canon_home.clone()
    } else if let Some(rest) = raw.trim().strip_prefix("~/") {
        canon_home.join(rest)
    } else {
        let p = PathBuf::from(raw.trim());
        if p.is_absolute() {
            if let Ok(rel) = p.strip_prefix(user_home) {
                canon_home.join(rel)
            } else {
                p
            }
        } else {
            canon_home.join(p)
        }
    };
    let sym_meta =
        fs::symlink_metadata(&candidate).map_err(|_| "path does not exist".to_string())?;
    if sym_meta.file_type().is_symlink() {
        return Err("refusing to follow symbolic link".into());
    }
    crate::util::verify_no_symlink_chain(&canon_home, &candidate)?;
    let canon = candidate
        .canonicalize()
        .map_err(|_| "could not resolve path".to_string())?;
    if !canon.starts_with(&canon_home) {
        return Err("path is outside your home folder".into());
    }
    if !allow_protected_read && is_protected_path(&canon_home, &canon) {
        return Err("protected key, git or sign-in folder may not be opened or modified".into());
    }
    Ok(canon)
}

fn entry_json(path: &Path, starred: &[String]) -> Option<Value> {
    let sym = fs::symlink_metadata(path).ok()?;
    let name = path.file_name()?.to_string_lossy().into_owned();
    let is_symlink = sym.file_type().is_symlink();
    let kind = if is_symlink {
        "symlink"
    } else if sym.is_dir() {
        "dir"
    } else if sym.is_file() {
        "file"
    } else {
        "other"
    };
    let mtime_ms = sym
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let path_str = path.to_string_lossy().into_owned();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    Some(json::obj([
        ("name", Value::from(name)),
        ("path", Value::from(path_str.as_str())),
        ("kind", Value::from(kind)),
        (
            "size",
            Value::from(if sym.is_file() { sym.len() } else { 0 }),
        ),
        ("modifiedAt", Value::from(mtime_ms)),
        ("ext", Value::from(ext)),
        (
            "starred",
            Value::from(starred.iter().any(|s| s == &path_str)),
        ),
    ]))
}

fn quick_places(user_home: &Path) -> Value {
    let canon_home = user_home
        .canonicalize()
        .unwrap_or_else(|_| user_home.to_path_buf());
    let mut out = vec![json::obj([
        ("id", Value::from("home")),
        ("label", Value::from("Home")),
        ("path", Value::from(canon_home.to_string_lossy().as_ref())),
        ("exists", Value::from(true)),
    ])];
    for (id, label, sub) in [
        ("desktop", "Desktop", "Desktop"),
        ("documents", "Documents", "Documents"),
        ("downloads", "Downloads", "Downloads"),
        ("pictures", "Pictures", "Pictures"),
        ("music", "Music", "Music"),
        ("videos", "Videos", "Videos"),
    ] {
        let p = canon_home.join(sub);
        let exists =
            fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
        if exists {
            out.push(json::obj([
                ("id", Value::from(id)),
                ("label", Value::from(label)),
                ("path", Value::from(p.to_string_lossy().as_ref())),
                ("exists", Value::from(true)),
            ]));
        }
    }
    Value::Arr(out)
}

fn list_dir_payload(
    ctx: &AppContext<'_>,
    state: &FilesState,
    raw_dir: &str,
    show_hidden: bool,
    what: Option<String>,
) -> Result<Value, String> {
    let canon_home = ctx
        .user_home
        .canonicalize()
        .map_err(|_| "user home folder is unavailable".to_string())?;
    let dir = resolve_inside(ctx.user_home, raw_dir, false)?;
    if !dir.is_dir() {
        return Err("path is not a folder".into());
    }
    let rd = fs::read_dir(&dir).map_err(|e| format!("could not read folder: {e}"))?;
    let mut entries = Vec::new();
    for item in rd.flatten() {
        let p = item.path();
        let fname = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !show_hidden && fname.starts_with('.') {
            continue;
        }
        if is_protected_path(&canon_home, &p) {
            continue;
        }
        if let Some(ej) = entry_json(&p, &state.starred) {
            entries.push(ej);
        }
        if entries.len() >= MAX_ENTRIES {
            break;
        }
    }
    entries.sort_by(|a, b| {
        let a_dir = a.str_of("kind") == Some("dir");
        let b_dir = b.str_of("kind") == Some("dir");
        b_dir.cmp(&a_dir).then_with(|| {
            a.str_of("name")
                .unwrap_or("")
                .to_lowercase()
                .cmp(&b.str_of("name").unwrap_or("").to_lowercase())
        })
    });

    // Breadcrumbs from canon_home -> dir
    let mut crumbs = vec![json::obj([
        ("label", Value::from("Home")),
        ("path", Value::from(canon_home.to_string_lossy().as_ref())),
    ])];
    if let Ok(rel) = dir.strip_prefix(&canon_home) {
        let mut cur = canon_home.clone();
        for comp in rel.components() {
            if let Component::Normal(seg) = comp {
                cur.push(seg);
                crumbs.push(json::obj([
                    ("label", Value::from(seg.to_string_lossy().as_ref())),
                    ("path", Value::from(cur.to_string_lossy().as_ref())),
                ]));
            }
        }
    }

    let starred_items: Vec<Value> = state
        .starred
        .iter()
        .filter_map(|s| {
            let p = PathBuf::from(s);
            if !p.starts_with(&canon_home) || is_protected_path(&canon_home, &p) {
                return None;
            }
            entry_json(&p, &state.starred)
        })
        .collect();

    let recent_items: Vec<Value> = state
        .recents
        .iter()
        .filter_map(|(s, _)| {
            let p = PathBuf::from(s);
            if !p.starts_with(&canon_home) || is_protected_path(&canon_home, &p) {
                return None;
            }
            entry_json(&p, &state.starred)
        })
        .collect();

    let mut out = json::obj([
        ("cwd", Value::from(dir.to_string_lossy().as_ref())),
        ("home", Value::from(canon_home.to_string_lossy().as_ref())),
        ("breadcrumbs", Value::Arr(crumbs)),
        ("places", quick_places(ctx.user_home)),
        ("entries", Value::Arr(entries)),
        ("starred", Value::Arr(starred_items)),
        ("recents", Value::Arr(recent_items)),
        (
            "trashed",
            Value::Arr(state.trashed.iter().map(TrashedItem::to_json).collect()),
        ),
        ("canUndo", Value::from(!state.undo.is_empty())),
    ]);
    if let Some(w) = what {
        out.set("what", Value::from(w));
    }
    Ok(out)
}

fn preview_file(
    ctx: &AppContext<'_>,
    state: &mut FilesState,
    raw_path: &str,
) -> Result<Value, String> {
    let full = resolve_inside(ctx.user_home, raw_path, false)?;
    let meta = fs::symlink_metadata(&full).map_err(|_| "could not inspect file".to_string())?;
    if !meta.is_file() {
        return Err("select a regular file to preview".into());
    }
    let name = full
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = full
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let path_str = full.to_string_lossy().into_owned();
    state.touch_recent(&path_str);
    let _ = state.save(ctx.home);

    let is_image = matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico"
    );
    if is_image {
        return Ok(json::obj([
            ("name", Value::from(name)),
            ("path", Value::from(path_str)),
            ("size", Value::from(meta.len())),
            ("previewKind", Value::from("image")),
            ("ext", Value::from(ext)),
        ]));
    }

    let mut file = fs::File::open(&full).map_err(|e| format!("could not open file: {e}"))?;
    let mut buf = vec![0u8; MAX_PREVIEW_BYTES.min(meta.len() as usize)];
    use std::io::Read as _;
    let n = file
        .read(&mut buf)
        .map_err(|e| format!("could not read file: {e}"))?;
    buf.truncate(n);
    match std::str::from_utf8(&buf) {
        Ok(text) => Ok(json::obj([
            ("name", Value::from(name)),
            ("path", Value::from(path_str)),
            ("size", Value::from(meta.len())),
            ("previewKind", Value::from("text")),
            (
                "truncated",
                Value::from(meta.len() > MAX_PREVIEW_BYTES as u64),
            ),
            ("text", Value::from(text)),
            ("ext", Value::from(ext)),
        ])),
        Err(e) if e.error_len().is_none() && n == MAX_PREVIEW_BYTES => {
            let valid = std::str::from_utf8(&buf[..e.valid_up_to()]).unwrap_or("");
            Ok(json::obj([
                ("name", Value::from(name)),
                ("path", Value::from(path_str)),
                ("size", Value::from(meta.len())),
                ("previewKind", Value::from("text")),
                ("truncated", Value::Bool(true)),
                ("text", Value::from(valid)),
                ("ext", Value::from(ext)),
            ]))
        }
        Err(_) => Ok(json::obj([
            ("name", Value::from(name)),
            ("path", Value::from(path_str)),
            ("size", Value::from(meta.len())),
            ("previewKind", Value::from("binary")),
            ("ext", Value::from(ext)),
        ])),
    }
}

/// Dispatches `/api/app/files/*` requests.
pub fn handle(
    ctx: &AppContext<'_>,
    method: &str,
    subpath: &str,
    query: &str,
    body_str: &str,
) -> (u16, String) {
    if ctx.remote {
        return json_err(403, "Files runs only on the main machine");
    }
    let mut state = match FilesState::load(ctx.home) {
        Ok(s) => s,
        Err(e) => return json_err(500, format!("could not load Files state: {e}")),
    };
    let qmap = parse_query(query);

    match (method, subpath) {
        ("GET", "") => {
            let dir = qmap.get("path").map(String::as_str).unwrap_or("");
            let hidden = qmap.get("hidden").is_some_and(|v| v == "1" || v == "true");
            match list_dir_payload(ctx, &state, dir, hidden, None) {
                Ok(v) => json_ok(&v),
                Err(e) => json_err(400, e),
            }
        }
        ("GET", "preview") => {
            let Some(p) = qmap.get("path") else {
                return json_err(400, "missing path parameter");
            };
            match preview_file(ctx, &mut state, p) {
                Ok(v) => json_ok(&v),
                Err(e) => json_err(400, e),
            }
        }
        ("POST", "star") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let raw = body.str_of("path").unwrap_or("");
            let cwd = body.str_of("cwd").unwrap_or("");
            let hidden = body.bool_of("hidden").unwrap_or(false);
            let full = match resolve_inside(ctx.user_home, raw, false) {
                Ok(p) => p,
                Err(e) => return json_err(400, e),
            };
            let ps = full.to_string_lossy().into_owned();
            let name = full
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| ps.clone());
            let was = state.starred.iter().any(|s| s == &ps);
            if was {
                state.starred.retain(|s| s != &ps);
            } else {
                state.starred.insert(0, ps.clone());
            }
            state.push_undo(UndoOp::Star {
                path: ps,
                was_starred: was,
            });
            if let Err(e) = state.save(ctx.home) {
                return json_err(500, e);
            }
            let said = format!("{} {name}", if was { "Unstarred" } else { "Starred" });
            match list_dir_payload(ctx, &state, cwd, hidden, Some(said)) {
                Ok(v) => json_ok(&v),
                Err(e) => json_err(400, e),
            }
        }
        ("POST", "mkdir") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let cwd = body.str_of("cwd").unwrap_or("");
            let hidden = body.bool_of("hidden").unwrap_or(false);
            let name = body.str_of("name").unwrap_or("").trim();
            if !valid_child_name(name) {
                return json_err(400, "enter a plain folder name without slashes");
            }
            if PROTECTED_SEGMENTS
                .iter()
                .any(|s| name.eq_ignore_ascii_case(s))
            {
                return json_err(400, "that folder name is reserved");
            }
            let parent = match resolve_inside(ctx.user_home, cwd, false) {
                Ok(p) => p,
                Err(e) => return json_err(400, e),
            };
            let target = parent.join(name);
            if fs::symlink_metadata(&target).is_ok() {
                return json_err(409, "an item with that name already exists");
            }
            if let Err(e) = fs::create_dir(&target) {
                return json_err(500, format!("could not create folder: {e}"));
            }
            state.push_undo(UndoOp::Mkdir {
                path: target.to_string_lossy().into_owned(),
            });
            let _ = state.save(ctx.home);
            match list_dir_payload(
                ctx,
                &state,
                &parent.to_string_lossy(),
                hidden,
                Some(format!("Created folder {name}")),
            ) {
                Ok(v) => json_ok(&v),
                Err(e) => json_err(400, e),
            }
        }
        ("POST", "duplicate") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let raw = body.str_of("path").unwrap_or("");
            let cwd = body.str_of("cwd").unwrap_or("");
            let hidden = body.bool_of("hidden").unwrap_or(false);
            let src = match resolve_inside(ctx.user_home, raw, false) {
                Ok(p) => p,
                Err(e) => return json_err(400, e),
            };
            let meta = match fs::symlink_metadata(&src) {
                Ok(m) if m.is_file() && !m.file_type().is_symlink() => m,
                _ => return json_err(400, "only regular files can be duplicated in one click"),
            };
            if meta.len() > 128 * 1024 * 1024 {
                return json_err(413, "file is over 128 MiB");
            }
            let Some(parent) = src.parent() else {
                return json_err(400, "no parent folder");
            };
            let stem = src
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "copy".into());
            let ext = src
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default();
            let mut dest = parent.join(format!("{stem} (copy){ext}"));
            let mut n = 2u32;
            while fs::symlink_metadata(&dest).is_ok() && n < 100 {
                dest = parent.join(format!("{stem} (copy {n}){ext}"));
                n += 1;
            }
            if fs::symlink_metadata(&dest).is_ok() {
                return json_err(409, "copy destination already exists");
            }
            if let Err(e) = fs::copy(&src, &dest) {
                return json_err(500, format!("could not duplicate file: {e}"));
            }
            let dname = dest
                .file_name()
                .map(|x| x.to_string_lossy().into_owned())
                .unwrap_or_default();
            let view_dir = if cwd.trim().is_empty() {
                parent.to_string_lossy().into_owned()
            } else {
                cwd.to_string()
            };
            match list_dir_payload(
                ctx,
                &state,
                &view_dir,
                hidden,
                Some(format!("Created {dname}")),
            ) {
                Ok(v) => json_ok(&v),
                Err(e) => json_err(400, e),
            }
        }
        ("POST", "rename") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let raw = body.str_of("path").unwrap_or("");
            let cwd = body.str_of("cwd").unwrap_or("");
            let hidden = body.bool_of("hidden").unwrap_or(false);
            let new_name = body.str_of("newName").unwrap_or("").trim();
            if !valid_child_name(new_name) {
                return json_err(400, "enter a plain name without slashes");
            }
            if PROTECTED_SEGMENTS
                .iter()
                .any(|s| new_name.eq_ignore_ascii_case(s))
            {
                return json_err(400, "that name is reserved");
            }
            let src = match resolve_inside(ctx.user_home, raw, false) {
                Ok(p) => p,
                Err(e) => return json_err(400, e),
            };
            let canon_home = ctx
                .user_home
                .canonicalize()
                .map_err(|_| "home unavailable".to_string())
                .unwrap_or_default();
            if src == canon_home {
                return json_err(400, "cannot rename your home folder");
            }
            let Some(parent) = src.parent() else {
                return json_err(400, "no parent folder");
            };
            let dest = parent.join(new_name);
            if fs::symlink_metadata(&dest).is_ok() {
                return json_err(409, "an item with that name already exists");
            }
            if let Err(e) = fs::rename(&src, &dest) {
                return json_err(500, format!("could not rename: {e}"));
            }
            state.push_undo(UndoOp::Rename {
                from: src.to_string_lossy().into_owned(),
                to: dest.to_string_lossy().into_owned(),
            });
            let _ = state.save(ctx.home);
            let view_dir = if cwd.trim().is_empty() {
                parent.to_string_lossy().into_owned()
            } else {
                cwd.to_string()
            };
            match list_dir_payload(
                ctx,
                &state,
                &view_dir,
                hidden,
                Some(format!("Renamed to {new_name}")),
            ) {
                Ok(v) => json_ok(&v),
                Err(e) => json_err(400, e),
            }
        }
        ("POST", "trash") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let raw = body.str_of("path").unwrap_or("");
            let cwd = body.str_of("cwd").unwrap_or("");
            let hidden = body.bool_of("hidden").unwrap_or(false);
            let src = match resolve_inside(ctx.user_home, raw, false) {
                Ok(p) => p,
                Err(e) => return json_err(400, e),
            };
            let canon_home = ctx
                .user_home
                .canonicalize()
                .unwrap_or_else(|_| ctx.user_home.to_path_buf());
            if src == canon_home {
                return json_err(400, "refusing to trash home folder");
            }
            let Some(parent) = src.parent().map(Path::to_path_buf) else {
                return json_err(400, "no parent folder");
            };
            let name = src
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "item".into());
            let trash_dir = FilesState::trash_dir(ctx.home);
            if let Err(e) = ensure_private_dir(&trash_dir) {
                return json_err(500, e);
            }
            let id = next_id("tr");
            let staged = trash_dir.join(&id);
            let staged_str = match fs::rename(&src, &staged) {
                Ok(()) => staged.to_string_lossy().into_owned(),
                Err(_) => {
                    // Cross-device fallback: try `gio trash` with bounded 1.5s timeout (never `rm`).
                    let gio_ok = std::process::Command::new("gio")
                        .arg("trash")
                        .arg(&src)
                        .env_remove("DBUS_SESSION_BUS_ADDRESS")
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn()
                        .ok()
                        .is_some_and(|mut ch| {
                            let deadline =
                                std::time::Instant::now() + std::time::Duration::from_millis(1500);
                            loop {
                                match ch.try_wait() {
                                    Ok(Some(s)) => break s.success(),
                                    Ok(None) if std::time::Instant::now() < deadline => {
                                        std::thread::sleep(std::time::Duration::from_millis(20));
                                    }
                                    _ => {
                                        let _ = ch.kill();
                                        let _ = ch.wait();
                                        break false;
                                    }
                                }
                            }
                        });
                    if !gio_ok {
                        return json_err(
                            500,
                            "could not move item to Zenith Trash or system trash",
                        );
                    }
                    String::new()
                }
            };
            state.trashed.insert(
                0,
                TrashedItem {
                    id: id.clone(),
                    name: name.clone(),
                    original_path: src.to_string_lossy().into_owned(),
                    staged_path: staged_str.clone(),
                    trashed_at: now_ms(),
                },
            );
            if !staged_str.is_empty() {
                state.push_undo(UndoOp::Trash { id });
            }
            if let Err(e) = state.save(ctx.home) {
                return json_err(500, e);
            }
            let view_dir = if cwd.trim().is_empty() {
                parent.to_string_lossy().into_owned()
            } else {
                cwd.to_string()
            };
            match list_dir_payload(
                ctx,
                &state,
                &view_dir,
                hidden,
                Some(format!("Moved {name} to Trash")),
            ) {
                Ok(v) => json_ok(&v),
                Err(e) => json_err(400, e),
            }
        }
        ("POST", "restore") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let id = body.str_of("id").unwrap_or("");
            let cwd = body.str_of("cwd").unwrap_or("");
            let hidden = body.bool_of("hidden").unwrap_or(false);
            let Some(pos) = state.trashed.iter().position(|t| t.id == id) else {
                return json_err(404, "trash item not found");
            };
            let item = state.trashed[pos].clone();
            if item.staged_path.is_empty() {
                return json_err(400, "item is in the system desktop trash; restore it there");
            }
            let orig = PathBuf::from(&item.original_path);
            if fs::symlink_metadata(&orig).is_ok() {
                return json_err(
                    409,
                    "a file already exists at the original path; refusing to overwrite",
                );
            }
            if let Err(e) = fs::rename(&item.staged_path, &orig) {
                return json_err(500, format!("could not restore item: {e}"));
            }
            state.trashed.remove(pos);
            state
                .undo
                .retain(|u| !matches!(u, UndoOp::Trash { id: uid } if uid == id));
            let _ = state.save(ctx.home);
            match list_dir_payload(
                ctx,
                &state,
                cwd,
                hidden,
                Some(format!("Restored {}", item.name)),
            ) {
                Ok(v) => json_ok(&v),
                Err(e) => json_err(400, e),
            }
        }
        ("POST", "undo") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let cwd = body.str_of("cwd").unwrap_or("");
            let hidden = body.bool_of("hidden").unwrap_or(false);
            let Some(op) = state.undo.pop() else {
                return match list_dir_payload(
                    ctx,
                    &state,
                    cwd,
                    hidden,
                    Some("Nothing to undo".into()),
                ) {
                    Ok(v) => json_ok(&v),
                    Err(e) => json_err(400, e),
                };
            };
            let said = match op {
                UndoOp::Star { path, was_starred } => {
                    state.starred.retain(|s| s != &path);
                    if was_starred {
                        state.starred.insert(0, path);
                    }
                    "Undid star change".to_string()
                }
                UndoOp::Mkdir { path } => {
                    // Only remove if still completely empty (never remove_dir_all).
                    if fs::remove_dir(&path).is_err() {
                        return json_err(409, "folder is no longer empty; refusing to remove it");
                    }
                    "Removed newly created empty folder".to_string()
                }
                UndoOp::Rename { from, to } => {
                    if fs::symlink_metadata(&from).is_ok() {
                        return json_err(409, "original name is now taken; refusing to overwrite");
                    }
                    if let Err(e) = fs::rename(&to, &from) {
                        return json_err(500, format!("could not undo rename: {e}"));
                    }
                    "Restored previous name".to_string()
                }
                UndoOp::Trash { id } => {
                    let Some(pos) = state.trashed.iter().position(|t| t.id == id) else {
                        return json_err(404, "trashed item already restored");
                    };
                    let item = state.trashed[pos].clone();
                    if fs::symlink_metadata(&item.original_path).is_ok() {
                        return json_err(
                            409,
                            "a file now exists at the original path; refusing to overwrite",
                        );
                    }
                    if let Err(e) = fs::rename(&item.staged_path, &item.original_path) {
                        return json_err(500, format!("could not restore trashed item: {e}"));
                    }
                    state.trashed.remove(pos);
                    format!("Restored {}", item.name)
                }
            };
            let _ = state.save(ctx.home);
            match list_dir_payload(ctx, &state, cwd, hidden, Some(said)) {
                Ok(v) => json_ok(&v),
                Err(e) => json_err(400, e),
            }
        }
        _ => json_err(404, "unknown Files endpoint"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_browses_safely_blocks_escape_and_undoes_trash_rename_and_mkdir() {
        let root = std::env::temp_dir().join(format!(
            "zenith-files-test-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let zhome = root.join("zhome");
        let uhome = root.join("uhome");
        fs::create_dir_all(uhome.join("Documents")).unwrap();
        fs::create_dir_all(uhome.join(".ssh")).unwrap();
        fs::write(uhome.join(".ssh/id_ed25519"), "secret").unwrap();
        fs::write(
            uhome.join("Documents/hello.md"),
            "# Hello Zenith\nPlain files.",
        )
        .unwrap();

        let ctx = AppContext {
            home: &zhome,
            user_home: &uhome,
            forge_root: &root,
            repo_root: &root,
            remote: false,
            activity: &[],
            notices: &[],
        };

        // Escape outside user_home and protected .ssh are refused.
        let (c_esc, _) = handle(&ctx, "GET", "", "path=/etc", "");
        assert_eq!(c_esc, 400);
        let (c_ssh, _) = handle(&ctx, "GET", "preview", "path=.ssh/id_ed25519", "");
        assert_eq!(c_ssh, 400);

        // Browse Documents, preview hello.md, rename, undo rename, trash, undo trash.
        let (c_ls, b_ls) = handle(&ctx, "GET", "", "path=Documents", "");
        assert_eq!(c_ls, 200);
        assert!(b_ls.contains("hello.md"));

        let (c_pv, b_pv) = handle(&ctx, "GET", "preview", "path=Documents/hello.md", "");
        assert_eq!(c_pv, 200);
        assert!(b_pv.contains("Hello Zenith"));

        let (c_rn, _) = handle(
            &ctx,
            "POST",
            "rename",
            "",
            r#"{"path":"Documents/hello.md","newName":"notes.md"}"#,
        );
        assert_eq!(c_rn, 200);
        assert!(uhome.join("Documents/notes.md").exists());

        let (c_un1, _) = handle(&ctx, "POST", "undo", "", r#"{"cwd":"Documents"}"#);
        assert_eq!(c_un1, 200);
        assert!(uhome.join("Documents/hello.md").exists());

        let (c_tr, _) = handle(
            &ctx,
            "POST",
            "trash",
            "",
            r#"{"path":"Documents/hello.md"}"#,
        );
        assert_eq!(c_tr, 200);
        assert!(!uhome.join("Documents/hello.md").exists());

        let (c_un2, _) = handle(&ctx, "POST", "undo", "", r#"{"cwd":"Documents"}"#);
        assert_eq!(c_un2, 200);
        assert!(uhome.join("Documents/hello.md").exists());

        // Remote session is strictly 403.
        let remote_ctx = AppContext {
            remote: true,
            ..ctx
        };
        assert_eq!(handle(&remote_ctx, "GET", "", "", "").0, 403);

        let _ = fs::remove_dir_all(&root);
    }
}
