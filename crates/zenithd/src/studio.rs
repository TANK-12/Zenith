//! Zenith Studio: Write (plain Markdown notes/docs in `ZENITH_HOME/studio/notes`
//! and optional configured `studio.folders`), PDF tools (inspect, merge, split,
//! rotate, compress, text extraction and pure-Rust Markdown-to-PDF export), and
//! Canvas sketches (vector stroke JSON + optional PNG export).
//!
//! Standard library only, zero external crates, zero unsafe code. Every destructive
//! note or sketch edit records a snapshot in `ZENITH_HOME/studio/undo.json` so it
//! undoes and redoes in one move (Creed 1). All PDF outputs land cleanly inside
//! `ZENITH_HOME/studio/outputs/` without touching original files.

use crate::crypto;
use crate::json::{self, Value};
use crate::media;
use crate::music::expand;
use crate::util::{now_ms, random_token, write_atomic};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant, UNIX_EPOCH};

/// Declarative limits from `registry/studio.json`.
#[derive(Clone, Debug)]
pub struct Rules {
    /// Allowed note extensions (lowercase, without dot).
    pub note_extensions: Vec<String>,
    /// Maximum note size in bytes.
    pub max_note_bytes: usize,
    /// Maximum notes listed across built-in and extra folders.
    pub max_notes: usize,
    /// Maximum sketch JSON size in bytes.
    pub max_sketch_bytes: usize,
    /// Maximum sketches listed.
    pub max_sketches: usize,
    /// Maximum exported PNG size in bytes.
    pub max_png_bytes: usize,
    /// Maximum undo entries kept on disk.
    pub max_undo: usize,
}

impl Rules {
    /// Parses `registry/studio.json` with safe defaults.
    pub fn from(v: &Value) -> Rules {
        let num = |k: &str, d: usize, top: f64| {
            v.get(k)
                .and_then(Value::as_f64)
                .filter(|n| *n >= 1.0 && *n <= top)
                .map_or(d, |n| n as usize)
        };
        let exts = v
            .get("noteExtensions")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.trim().to_ascii_lowercase()))
                    .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric()))
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec!["md".into(), "txt".into()]);
        Rules {
            note_extensions: exts,
            max_note_bytes: num("maxNoteBytes", 524_288, 2_097_152.0),
            max_notes: num("maxNotes", 500, 5_000.0),
            max_sketch_bytes: num("maxSketchBytes", 786_432, 2_097_152.0),
            max_sketches: num("maxSketches", 200, 2_000.0),
            max_png_bytes: num("maxPngBytes", 1_048_576, 4_194_304.0),
            max_undo: num("maxUndo", 50, 200.0),
        }
    }
}

/// One Markdown/plain-text note in Studio Write.
#[derive(Clone, Debug)]
pub struct NoteMeta {
    /// Stable id (`n_<hex>`).
    pub id: String,
    /// Display title (first `# Heading` or filename stem).
    pub title: String,
    /// Filename (e.g. `ideas.md`).
    pub filename: String,
    /// Folder label (`Zenith notes` or configured folder path).
    pub folder: String,
    /// Whether this note lives in `ZENITH_HOME/studio/notes`.
    pub builtin: bool,
    /// Word count.
    pub words: usize,
    /// Size in bytes.
    pub bytes: u64,
    /// Last modified timestamp (ms since epoch).
    pub updated_at: u64,
    /// Short first-line preview snippet for list and Ask search.
    pub snippet: String,
    path: PathBuf,
    root: PathBuf,
}

impl NoteMeta {
    /// JSON summary for list responses.
    pub fn to_json(&self) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("title", Value::from(self.title.as_str())),
            ("filename", Value::from(self.filename.as_str())),
            ("folder", Value::from(self.folder.as_str())),
            ("builtin", Value::Bool(self.builtin)),
            ("words", Value::from(self.words)),
            ("bytes", Value::from(self.bytes)),
            ("updatedAt", Value::from(self.updated_at)),
            ("snippet", Value::from(self.snippet.as_str())),
        ])
    }
}

/// One saved Canvas sketch summary.
#[derive(Clone, Debug)]
pub struct SketchMeta {
    /// Stable slug id.
    pub id: String,
    /// Human title.
    pub title: String,
    /// Stroke / shape count.
    pub strokes: usize,
    /// Canvas width.
    pub width: u32,
    /// Canvas height.
    pub height: u32,
    /// Last modified timestamp (ms).
    pub updated_at: u64,
    /// Optional exported PNG file id (served via `/api/studio/file/:id`).
    pub png_id: Option<String>,
}

impl SketchMeta {
    /// JSON summary for list responses.
    pub fn to_json(&self) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("title", Value::from(self.title.as_str())),
            ("strokes", Value::from(self.strokes)),
            ("width", Value::from(u64::from(self.width))),
            ("height", Value::from(u64::from(self.height))),
            ("updatedAt", Value::from(self.updated_at)),
            (
                "pngId",
                self.png_id
                    .as_deref()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
            ),
        ])
    }
}

/// One generated Studio file (exported PDF, merged/split PDF, or Canvas PNG).
#[derive(Clone, Debug)]
pub struct OutputFile {
    /// Stable id (`out_<hex>`).
    pub id: String,
    /// Filename without path.
    pub name: String,
    /// Title (filename stem).
    pub title: String,
    /// Lowercase extension (`pdf` or `png`).
    pub ext: String,
    /// MIME type.
    pub mime: String,
    /// Size in bytes.
    pub size: u64,
    /// Modified timestamp in ms.
    pub updated_at: u64,
    path: PathBuf,
}

impl OutputFile {
    /// JSON representation.
    pub fn to_json(&self) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("name", Value::from(self.name.as_str())),
            ("title", Value::from(self.title.as_str())),
            ("ext", Value::from(self.ext.as_str())),
            ("mime", Value::from(self.mime.as_str())),
            ("size", Value::from(self.size)),
            ("updatedAt", Value::from(self.updated_at)),
            ("folder", Value::from("Studio outputs")),
            ("source", Value::from("studio")),
        ])
    }
}

/// One undoable Studio edit on a note or sketch.
#[derive(Clone, Debug)]
struct UndoEntry {
    kind: String, // "note" | "sketch"
    summary: String,
    path: String,
    before: Option<String>,
    after: Option<String>,
    at: u64,
}

impl UndoEntry {
    fn to_json(&self) -> Value {
        json::obj([
            ("kind", Value::from(self.kind.as_str())),
            ("summary", Value::from(self.summary.as_str())),
            ("path", Value::from(self.path.as_str())),
            (
                "before",
                self.before
                    .as_deref()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
            ),
            (
                "after",
                self.after
                    .as_deref()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
            ),
            ("at", Value::from(self.at)),
        ])
    }

    fn from_json(v: &Value) -> Option<UndoEntry> {
        Some(UndoEntry {
            kind: v.str_of("kind")?.to_string(),
            summary: v.str_of("summary")?.to_string(),
            path: v.str_of("path")?.to_string(),
            before: v.str_of("before").map(String::from),
            after: v.str_of("after").map(String::from),
            at: v.get("at").and_then(Value::as_f64).unwrap_or(0.0) as u64,
        })
    }
}

/// Input payload for [`Studio::save_sketch`].
pub struct SketchSave<'a> {
    /// Existing sketch id, or `None` to create a new sketch.
    pub id: Option<&'a str>,
    /// Human title.
    pub title: &'a str,
    /// Canvas width in pixels.
    pub width: u32,
    /// Canvas height in pixels.
    pub height: u32,
    /// Background colour string.
    pub background: &'a str,
    /// Vector stroke array.
    pub strokes: &'a Value,
    /// Optional PNG data URL (`data:image/png;base64,...`).
    pub png_data_url: Option<&'a str>,
}

/// Studio state rooted in `ZENITH_HOME/studio`.
pub struct Studio {
    root: PathBuf,
    undo_log: Vec<UndoEntry>,
    undo_cursor: usize,
    /// Cached notes from the last refresh (also used by Ask search).
    pub notes: Vec<NoteMeta>,
    /// Cached sketches from the last refresh (also used by Ask search).
    pub sketches: Vec<SketchMeta>,
    /// Cached output files (PDFs and PNGs in `studio/outputs`).
    pub outputs: Vec<OutputFile>,
}

impl Studio {
    /// Opens Studio state under `<home>/studio`.
    pub fn open(home: &Path) -> Studio {
        let root = home.join("studio");
        let (undo_log, undo_cursor) = load_undo(&root.join("undo.json"));
        let mut s = Studio {
            root,
            undo_log,
            undo_cursor,
            notes: Vec::new(),
            sketches: Vec::new(),
            outputs: Vec::new(),
        };
        s.refresh_outputs();
        s.refresh_sketches(&Rules::from(&Value::Null));
        s
    }

    fn notes_dir(&self) -> PathBuf {
        self.root.join("notes")
    }

    fn sketches_dir(&self) -> PathBuf {
        self.root.join("sketches")
    }

    /// Studio outputs folder (`ZENITH_HOME/studio/outputs`).
    pub fn outputs_dir(&self) -> PathBuf {
        self.root.join("outputs")
    }

    fn trash_dir(&self) -> PathBuf {
        self.root.join("trash")
    }

    /// Scans built-in notes + optional configured folders, sketches, and outputs.
    pub fn refresh(&mut self, extra_folders: &[String], user_home: &Path, rules: &Rules) {
        self.refresh_notes(extra_folders, user_home, rules);
        self.refresh_sketches(rules);
        self.refresh_outputs();
    }

    /// Scans Markdown/plain-text notes safely (no symlinks escaping roots, no hidden files).
    pub fn refresh_notes(&mut self, extra_folders: &[String], user_home: &Path, rules: &Rules) {
        let mut out = Vec::new();
        let builtin_dir = self.notes_dir();
        if builtin_dir.is_dir() {
            if let Ok(canon) = builtin_dir.canonicalize() {
                scan_notes_dir(&canon, &canon, "Zenith notes", true, rules, &mut out);
            }
        }
        for raw in extra_folders {
            let expanded = expand(raw, user_home);
            if !expanded.is_dir() {
                continue;
            }
            let Ok(canon) = expanded.canonicalize() else {
                continue;
            };
            if builtin_dir.canonicalize().ok().as_ref() == Some(&canon) {
                continue;
            }
            scan_notes_dir(&canon, &canon, raw, false, rules, &mut out);
            if out.len() >= rules.max_notes {
                break;
            }
        }
        out.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
        out.truncate(rules.max_notes);
        self.notes = out;
    }

    /// Lists saved Canvas sketches in `ZENITH_HOME/studio/sketches`.
    pub fn refresh_sketches(&mut self, rules: &Rules) {
        let mut out = Vec::new();
        let dir = self.sketches_dir();
        let outputs_dir = self.outputs_dir();
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if !meta.file_type().is_file() || meta.len() > rules.max_sketch_bytes as u64 {
                    continue;
                }
                let Ok(raw) = fs::read_to_string(&path) else {
                    continue;
                };
                let Ok(val) = json::parse(&raw) else { continue };
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                if !valid_slug(stem) {
                    continue;
                }
                let title = val.str_of("title").unwrap_or(stem).to_string();
                let strokes = val
                    .get("strokes")
                    .and_then(Value::as_array)
                    .map_or(0, |a| a.len());
                let width = val
                    .get("width")
                    .and_then(Value::as_f64)
                    .map_or(960, |n| n.clamp(200.0, 2400.0) as u32);
                let height = val
                    .get("height")
                    .and_then(Value::as_f64)
                    .map_or(560, |n| n.clamp(200.0, 1800.0) as u32);
                let updated_at = mtime_ms(&meta);
                let png_path = outputs_dir.join(format!("{stem}.png"));
                let png_id = if png_path.is_file() {
                    Some(file_id("out", &png_path))
                } else {
                    None
                };
                out.push(SketchMeta {
                    id: stem.to_string(),
                    title,
                    strokes,
                    width,
                    height,
                    updated_at,
                    png_id,
                });
                if out.len() >= rules.max_sketches {
                    break;
                }
            }
        }
        out.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.title.cmp(&b.title))
        });
        self.sketches = out;
    }

    /// Lists PDF and PNG files created inside `ZENITH_HOME/studio/outputs`.
    pub fn refresh_outputs(&mut self) {
        let mut out = Vec::new();
        let dir = self.outputs_dir();
        if let Ok(canon_dir) = dir.canonicalize() {
            if let Ok(entries) = fs::read_dir(&canon_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let Ok(meta) = fs::symlink_metadata(&path) else {
                        continue;
                    };
                    if !meta.file_type().is_file() {
                        continue;
                    }
                    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    if name.starts_with('.') {
                        continue;
                    }
                    let ext = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let mime = match ext.as_str() {
                        "pdf" => "application/pdf",
                        "png" => "image/png",
                        _ => continue,
                    };
                    let title = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or(name)
                        .to_string();
                    out.push(OutputFile {
                        id: file_id("out", &path),
                        name: name.to_string(),
                        title,
                        ext,
                        mime: mime.to_string(),
                        size: meta.len(),
                        updated_at: mtime_ms(&meta),
                        path,
                    });
                }
            }
        }
        out.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.name.cmp(&b.name))
        });
        self.outputs = out;
    }

    /// Reads one note's full Markdown content by id.
    pub fn read_note(&self, id: &str, rules: &Rules) -> Result<Value, String> {
        let note = self
            .notes
            .iter()
            .find(|n| n.id == id)
            .ok_or_else(|| "That note was not found".to_string())?;
        let canon = note
            .path
            .canonicalize()
            .map_err(|_| "That note is no longer on disk".to_string())?;
        if !canon.starts_with(&note.root) {
            return Err("That note points outside its allowed folder".to_string());
        }
        let meta = fs::metadata(&canon).map_err(|e| format!("Could not read note: {e}"))?;
        if !meta.is_file() {
            return Err("That note is not a regular file".to_string());
        }
        if meta.len() > rules.max_note_bytes as u64 {
            return Err("That note is larger than Studio opens inline".to_string());
        }
        let content =
            fs::read_to_string(&canon).map_err(|e| format!("Could not read note: {e}"))?;
        let mut obj = note.to_json();
        obj.set("content", Value::from(content));
        Ok(obj)
    }

    /// Creates or updates a Markdown note, recording an undo entry.
    pub fn save_note(
        &mut self,
        id: Option<&str>,
        title: &str,
        content: &str,
        extra_folders: &[String],
        user_home: &Path,
        rules: &Rules,
    ) -> Result<Value, String> {
        if content.len() > rules.max_note_bytes {
            return Err("That note is larger than Studio's size limit".to_string());
        }
        let target_path = if let Some(existing_id) = id.filter(|s| !s.trim().is_empty()) {
            let note = self
                .notes
                .iter()
                .find(|n| n.id == existing_id)
                .ok_or_else(|| "That note was not found".to_string())?;
            let canon = note
                .path
                .canonicalize()
                .map_err(|_| "That note is no longer on disk".to_string())?;
            if !canon.starts_with(&note.root) {
                return Err("Refused to write outside the note's folder".to_string());
            }
            canon
        } else {
            let dir = self.notes_dir();
            fs::create_dir_all(&dir).map_err(|e| format!("Could not create notes folder: {e}"))?;
            let clean_title = title.trim();
            let stem = slugify(
                if clean_title.is_empty() {
                    first_heading(content).unwrap_or("untitled-note")
                } else {
                    clean_title
                },
                "note",
            );
            let mut candidate = dir.join(format!("{stem}.md"));
            let mut suffix = 2u32;
            while candidate.exists() {
                candidate = dir.join(format!("{stem}-{suffix}.md"));
                suffix += 1;
            }
            candidate
        };

        // Keep an explicit title synced with the note's first `# ` heading so editing
        // the title box in Write persists across saves instead of reverting.
        let final_content = sync_title_heading(title, content);
        if final_content.len() > rules.max_note_bytes {
            return Err("That note is larger than Studio's size limit".to_string());
        }
        let before = if target_path.exists() {
            fs::read_to_string(&target_path).ok()
        } else {
            None
        };
        let label = display_title(
            title,
            &final_content,
            target_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Note"),
        );
        if before.as_deref() != Some(final_content.as_str()) {
            write_atomic(&target_path, final_content.as_bytes())
                .map_err(|e| format!("Could not save note: {e}"))?;
            let action = if before.is_some() {
                format!("Saved note “{label}”")
            } else {
                format!("Created note “{label}”")
            };
            self.push_undo(
                UndoEntry {
                    kind: "note".into(),
                    summary: action,
                    path: target_path.to_string_lossy().into_owned(),
                    before,
                    after: Some(final_content.clone()),
                    at: now_ms(),
                },
                rules.max_undo,
            );
        }
        self.refresh_notes(extra_folders, user_home, rules);
        let saved = self
            .notes
            .iter()
            .find(|n| n.path.canonicalize().ok() == target_path.canonicalize().ok())
            .cloned()
            .ok_or_else(|| "Saved note could not be reloaded".to_string())?;
        let mut obj = saved.to_json();
        obj.set("content", Value::from(final_content));
        Ok(json::obj([("note", obj), ("undo", self.undo_json())]))
    }

    /// Moves a built-in note aside to `studio/trash/` and records an undo step.
    pub fn delete_note(
        &mut self,
        id: &str,
        extra_folders: &[String],
        user_home: &Path,
        rules: &Rules,
    ) -> Result<Value, String> {
        let note = self
            .notes
            .iter()
            .find(|n| n.id == id)
            .cloned()
            .ok_or_else(|| "That note was not found".to_string())?;
        if !note.builtin {
            return Err(
                "Notes in external folders are read/edit only; remove them from your file manager"
                    .to_string(),
            );
        }
        let canon = note
            .path
            .canonicalize()
            .map_err(|_| "That note is no longer on disk".to_string())?;
        if !canon.starts_with(&note.root) {
            return Err("Refused to move a file outside Zenith's notes folder".to_string());
        }
        let before = fs::read_to_string(&canon).ok();
        let trash = self.trash_dir();
        fs::create_dir_all(&trash).map_err(|e| format!("Could not open Studio trash: {e}"))?;
        let backup = trash.join(format!("{}-{}.md", now_ms(), slugify(&note.title, "note")));
        fs::rename(&canon, &backup).map_err(|e| format!("Could not move note aside: {e}"))?;
        self.push_undo(
            UndoEntry {
                kind: "note".into(),
                summary: format!("Removed note “{}”", note.title),
                path: canon.to_string_lossy().into_owned(),
                before,
                after: None,
                at: now_ms(),
            },
            rules.max_undo,
        );
        self.refresh_notes(extra_folders, user_home, rules);
        Ok(json::obj([
            ("removed", Value::from(id)),
            ("undo", self.undo_json()),
        ]))
    }

    /// Exports a Markdown note directly to a clean A4 PDF using pure Rust (zero external tools).
    pub fn export_note_pdf(&mut self, title: &str, content: &str) -> Result<OutputFile, String> {
        let clean_title = display_title(title, content, "Zenith Note");
        let pdf_bytes = render_markdown_pdf(&clean_title, content);
        let dir = self.outputs_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("Could not create outputs folder: {e}"))?;
        let slug = slugify(&clean_title, "note");
        let name = format!("{slug}-{}.pdf", now_ms() % 100_000);
        let dest = dir.join(&name);
        write_atomic(&dest, &pdf_bytes).map_err(|e| format!("Could not write PDF: {e}"))?;
        self.refresh_outputs();
        self.outputs
            .iter()
            .find(|o| o.name == name)
            .cloned()
            .ok_or_else(|| "Exported PDF could not be indexed".to_string())
    }

    /// Reads a saved Canvas sketch JSON by id.
    pub fn read_sketch(&self, id: &str, rules: &Rules) -> Result<Value, String> {
        if !valid_slug(id) {
            return Err("Invalid sketch id".to_string());
        }
        let path = self.sketches_dir().join(format!("{id}.json"));
        let meta =
            fs::symlink_metadata(&path).map_err(|_| "That sketch was not found".to_string())?;
        if !meta.file_type().is_file() || meta.len() > rules.max_sketch_bytes as u64 {
            return Err("That sketch cannot be opened".to_string());
        }
        let raw = fs::read_to_string(&path).map_err(|e| format!("Could not read sketch: {e}"))?;
        let mut val = json::parse(&raw).map_err(|e| format!("Sketch file is unreadable: {e}"))?;
        val.set("id", Value::from(id));
        Ok(val)
    }

    /// Saves a Canvas sketch (vector strokes JSON + optional PNG export), recording an undo entry.
    pub fn save_sketch(&mut self, input: &SketchSave<'_>, rules: &Rules) -> Result<Value, String> {
        let id = input.id;
        let title = input.title;
        let width = input.width;
        let height = input.height;
        let background = input.background;
        let strokes = input.strokes;
        let png_data_url = input.png_data_url;
        if !matches!(strokes, Value::Arr(_)) {
            return Err("Sketch strokes must be a list".to_string());
        }
        let clean_title = if title.trim().is_empty() {
            "Untitled sketch".to_string()
        } else {
            title.trim().chars().take(80).collect()
        };
        let slug = match id.filter(|s| !s.trim().is_empty()) {
            Some(existing) if valid_slug(existing) => existing.to_string(),
            Some(_) => return Err("Invalid sketch id".to_string()),
            None => {
                let base = slugify(&clean_title, "sketch");
                let dir = self.sketches_dir();
                let mut candidate = base.clone();
                let mut n = 2u32;
                while dir.join(format!("{candidate}.json")).exists() {
                    candidate = format!("{base}-{n}");
                    n += 1;
                }
                candidate
            }
        };
        let doc = json::obj([
            ("id", Value::from(slug.as_str())),
            ("title", Value::from(clean_title.as_str())),
            ("width", Value::from(u64::from(width.clamp(200, 2400)))),
            ("height", Value::from(u64::from(height.clamp(200, 1800)))),
            (
                "background",
                Value::from(background.chars().take(32).collect::<String>()),
            ),
            ("strokes", strokes.clone()),
            ("updatedAt", Value::from(now_ms())),
        ]);
        let serialized = doc.to_pretty();
        if serialized.len() > rules.max_sketch_bytes {
            return Err("That sketch is larger than Studio's size limit".to_string());
        }
        let dir = self.sketches_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("Could not create sketches folder: {e}"))?;
        let path = dir.join(format!("{slug}.json"));
        let before = match fs::symlink_metadata(&path) {
            Ok(meta) if !meta.file_type().is_file() => {
                return Err("Refused to overwrite a non-regular sketch file".to_string());
            }
            Ok(_) => fs::read_to_string(&path).ok(),
            Err(_) => None,
        };
        write_atomic(&path, serialized.as_bytes())
            .map_err(|e| format!("Could not save sketch: {e}"))?;
        self.push_undo(
            UndoEntry {
                kind: "sketch".into(),
                summary: format!("Saved sketch “{clean_title}”"),
                path: path.to_string_lossy().into_owned(),
                before,
                after: Some(serialized),
                at: now_ms(),
            },
            rules.max_undo,
        );

        let mut png_output: Option<OutputFile> = None;
        if let Some(url) = png_data_url.filter(|s| !s.is_empty()) {
            let png_bytes = decode_png_data_url(url, rules.max_png_bytes)?;
            let out_dir = self.outputs_dir();
            fs::create_dir_all(&out_dir)
                .map_err(|e| format!("Could not create outputs folder: {e}"))?;
            let png_path = out_dir.join(format!("{slug}.png"));
            write_atomic(&png_path, &png_bytes)
                .map_err(|e| format!("Could not save PNG export: {e}"))?;
            self.refresh_outputs();
            png_output = self
                .outputs
                .iter()
                .find(|o| o.name == format!("{slug}.png"))
                .cloned();
        }
        self.refresh_sketches(rules);
        Ok(json::obj([
            ("sketch", doc),
            (
                "png",
                png_output.map(|o| o.to_json()).unwrap_or(Value::Null),
            ),
            ("undo", self.undo_json()),
        ]))
    }

    /// Moves a sketch aside to `studio/trash/` (undoable).
    pub fn delete_sketch(&mut self, id: &str, rules: &Rules) -> Result<Value, String> {
        if !valid_slug(id) {
            return Err("Invalid sketch id".to_string());
        }
        let path = self.sketches_dir().join(format!("{id}.json"));
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return Err("That sketch was not found".to_string());
        };
        if !meta.file_type().is_file() {
            return Err("Refused to move a non-regular sketch file".to_string());
        }
        let before = fs::read_to_string(&path).ok();
        let trash = self.trash_dir();
        fs::create_dir_all(&trash).map_err(|e| format!("Could not open Studio trash: {e}"))?;
        let backup = trash.join(format!("{}-{id}.json", now_ms()));
        fs::rename(&path, &backup).map_err(|e| format!("Could not remove sketch: {e}"))?;
        // Also move any exported PNG beside it into trash so no orphaned PNG lingers.
        let png_path = self.outputs_dir().join(format!("{id}.png"));
        if fs::symlink_metadata(&png_path).is_ok_and(|m| m.file_type().is_file()) {
            let _ = fs::rename(&png_path, trash.join(format!("{}-{id}.png", now_ms())));
            self.refresh_outputs();
        }
        self.push_undo(
            UndoEntry {
                kind: "sketch".into(),
                summary: format!("Removed sketch “{id}”"),
                path: path.to_string_lossy().into_owned(),
                before,
                after: None,
                at: now_ms(),
            },
            rules.max_undo,
        );
        self.refresh_sketches(rules);
        Ok(json::obj([
            ("removed", Value::from(id)),
            ("undo", self.undo_json()),
        ]))
    }

    /// One-move undo or redo for Studio note and sketch edits.
    pub fn step_undo(
        &mut self,
        redo: bool,
        extra_folders: &[String],
        user_home: &Path,
        rules: &Rules,
    ) -> Result<Value, String> {
        let (next_cursor, entry) = if redo {
            if self.undo_cursor >= self.undo_log.len() {
                return Ok(json::obj([
                    ("what", Value::Null),
                    ("undo", self.undo_json()),
                ]));
            }
            (
                self.undo_cursor + 1,
                self.undo_log[self.undo_cursor].clone(),
            )
        } else {
            if self.undo_cursor == 0 {
                return Ok(json::obj([
                    ("what", Value::Null),
                    ("undo", self.undo_json()),
                ]));
            }
            (
                self.undo_cursor - 1,
                self.undo_log[self.undo_cursor - 1].clone(),
            )
        };
        let target = PathBuf::from(&entry.path);
        // Validate target strictly BEFORE mutating cursor or disk.
        if !self.is_allowed_undo_path(&target, extra_folders, user_home) {
            return Err("Undo target is outside Studio's allowed folders".to_string());
        }
        let content = if redo { &entry.after } else { &entry.before };
        match content {
            Some(text) => {
                write_atomic(&target, text.as_bytes())
                    .map_err(|e| format!("Could not restore file: {e}"))?;
            }
            None => {
                if fs::symlink_metadata(&target).is_ok() {
                    let trash = self.trash_dir();
                    fs::create_dir_all(&trash)
                        .map_err(|e| format!("Could not open Studio trash: {e}"))?;
                    let backup = trash.join(format!("undo-{}-{}.bak", now_ms(), random_token()));
                    fs::rename(&target, &backup)
                        .map_err(|e| format!("Could not move file aside for undo: {e}"))?;
                }
            }
        }
        // Only advance cursor once filesystem mutation succeeded.
        self.undo_cursor = next_cursor;
        self.save_undo_file();
        self.refresh(extra_folders, user_home, rules);
        Ok(json::obj([
            ("what", Value::from(entry.summary.as_str())),
            ("kind", Value::from(entry.kind.as_str())),
            ("undo", self.undo_json()),
        ]))
    }

    fn is_allowed_undo_path(
        &self,
        target: &Path,
        extra_folders: &[String],
        user_home: &Path,
    ) -> bool {
        use std::path::Component;
        if target
            .components()
            .any(|c| matches!(c, Component::ParentDir))
        {
            return false;
        }
        let _ = fs::create_dir_all(&self.root);
        let Ok(studio_root) = self.root.canonicalize() else {
            return false;
        };
        let mut allowed_roots = vec![studio_root];
        for raw in extra_folders {
            if let Ok(canon) = expand(raw, user_home).canonicalize() {
                allowed_roots.push(canon);
            }
        }
        // Walk up to the nearest existing ancestor and canonicalize it, so missing
        // subdirectories inside ZENITH_HOME/studio still work while `..` escapes fail.
        let mut ancestor = target.parent();
        while let Some(dir) = ancestor {
            if let Ok(canon) = dir.canonicalize() {
                return allowed_roots.iter().any(|root| canon.starts_with(root));
            }
            ancestor = dir.parent();
        }
        false
    }

    fn push_undo(&mut self, entry: UndoEntry, max_undo: usize) {
        self.undo_log.truncate(self.undo_cursor);
        self.undo_log.push(entry);
        if self.undo_log.len() > max_undo {
            let excess = self.undo_log.len() - max_undo;
            self.undo_log.drain(0..excess);
        }
        self.undo_cursor = self.undo_log.len();
        self.save_undo_file();
    }

    fn save_undo_file(&self) {
        let v = json::obj([
            ("cursor", Value::from(self.undo_cursor)),
            (
                "entries",
                Value::Arr(self.undo_log.iter().map(UndoEntry::to_json).collect()),
            ),
        ]);
        let _ = write_atomic(&self.root.join("undo.json"), v.to_pretty().as_bytes());
    }

    /// Current undo/redo status for the UI.
    pub fn undo_json(&self) -> Value {
        let undo_what = self
            .undo_cursor
            .checked_sub(1)
            .and_then(|i| self.undo_log.get(i))
            .map(|e| Value::from(e.summary.as_str()))
            .unwrap_or(Value::Null);
        let redo_what = self
            .undo_log
            .get(self.undo_cursor)
            .map(|e| Value::from(e.summary.as_str()))
            .unwrap_or(Value::Null);
        json::obj([
            ("canUndo", Value::Bool(self.undo_cursor > 0)),
            (
                "canRedo",
                Value::Bool(self.undo_cursor < self.undo_log.len()),
            ),
            ("undoWhat", undo_what),
            ("redoWhat", redo_what),
        ])
    }

    /// Opens an output file by id safely (verifying canonical path stays inside `studio/outputs`).
    pub fn open_output(&self, id: &str) -> Option<(File, u64, String, String)> {
        let item = self.outputs.iter().find(|o| o.id == id)?;
        let root = self.outputs_dir().canonicalize().ok()?;
        let canon = item.path.canonicalize().ok()?;
        if !canon.starts_with(&root) {
            return None;
        }
        let meta = fs::symlink_metadata(&canon).ok()?;
        if !meta.file_type().is_file() {
            return None;
        }
        let file = File::open(&canon).ok()?;
        Some((file, meta.len(), item.name.clone(), item.mime.clone()))
    }

    /// Lists all PDFs available to Studio PDF tools: Studio outputs + scanned Media read PDFs.
    /// Never spawns external subprocesses while holding the core mutex.
    pub fn pdf_list_json(&self, media_lib: &media::Library) -> Value {
        let mut items = Vec::new();
        for o in &self.outputs {
            if o.ext == "pdf" {
                let mut v = o.to_json();
                v.set(
                    "pages",
                    quick_pdf_page_count(&o.path, o.size)
                        .map(Value::from)
                        .unwrap_or(Value::Null),
                );
                v.set(
                    "streamUrl",
                    Value::from(format!("/api/studio/file/{}", o.id)),
                );
                items.push(v);
            }
        }
        for m in &media_lib.reads {
            if m.ext == "pdf" {
                items.push(json::obj([
                    ("id", Value::from(m.id.as_str())),
                    ("name", Value::from(m.rel.as_str())),
                    ("title", Value::from(m.title.as_str())),
                    ("ext", Value::from("pdf")),
                    ("mime", Value::from("application/pdf")),
                    ("size", Value::from(m.size)),
                    ("folder", Value::from(m.folder.as_str())),
                    ("source", Value::from("media")),
                    ("pages", Value::Null),
                    (
                        "streamUrl",
                        Value::from(format!("/api/media/stream/{}", m.id)),
                    ),
                ]));
            }
        }
        json::obj([
            ("pdfs", Value::Arr(items)),
            ("tools", pdf_tools_availability()),
        ])
    }

    /// Resolves a PDF id to a validated on-disk path (Studio output or Media read PDF).
    pub fn resolve_pdf(
        &self,
        id: &str,
        media_lib: &media::Library,
    ) -> Result<(PathBuf, String), String> {
        if let Some(o) = self.outputs.iter().find(|o| o.id == id && o.ext == "pdf") {
            let root = self
                .outputs_dir()
                .canonicalize()
                .map_err(|_| "Studio outputs folder is missing".to_string())?;
            let canon = o
                .path
                .canonicalize()
                .map_err(|_| "That PDF is no longer on disk".to_string())?;
            if !canon.starts_with(&root) {
                return Err("Refused to open a PDF outside Studio outputs".to_string());
            }
            return Ok((canon, o.title.clone()));
        }
        if let Some(m) = media_lib
            .reads
            .iter()
            .find(|m| m.id == id && m.ext == "pdf")
        {
            let path = m
                .canonical_path()
                .ok_or_else(|| "That PDF is no longer inside its folder".to_string())?;
            return Ok((path, m.title.clone()));
        }
        Err("That PDF was not found in Studio outputs or scanned documents".to_string())
    }

    /// Inspects one PDF: page count, byte size, and short text preview.
    pub fn pdf_info(&self, id: &str, media_lib: &media::Library) -> Result<Value, String> {
        let (path, title) = self.resolve_pdf(id, media_lib)?;
        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let pages = pdf_page_count(&path);
        let preview = run_pdftotext(&path)
            .ok()
            .map(|t| t.chars().take(600).collect::<String>())
            .unwrap_or_default();
        Ok(json::obj([
            ("id", Value::from(id)),
            ("title", Value::from(title)),
            ("size", Value::from(size)),
            ("pages", pages.map(Value::from).unwrap_or(Value::Null)),
            ("preview", Value::from(preview)),
        ]))
    }

    /// Merges 2+ PDFs in order via `qpdf`, writing a fresh file in `studio/outputs/`.
    pub fn pdf_merge(
        &mut self,
        ids: &[String],
        output_name: Option<&str>,
        media_lib: &media::Library,
    ) -> Result<OutputFile, String> {
        if ids.len() < 2 {
            return Err("Pick at least two PDFs to merge".to_string());
        }
        if ids.len() > 24 {
            return Err("Merge up to 24 PDFs at once".to_string());
        }
        let mut paths = Vec::with_capacity(ids.len());
        for id in ids {
            paths.push(self.resolve_pdf(id, media_lib)?.0);
        }
        let dir = self.outputs_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("Could not create outputs folder: {e}"))?;
        let base = slugify(output_name.unwrap_or("merged"), "merged");
        let name = format!("{base}-{}.pdf", now_ms() % 100_000);
        let dest = dir.join(&name);

        let mut cmd = Command::new("qpdf");
        cmd.arg("--empty").arg("--pages");
        for p in &paths {
            cmd.arg(p);
        }
        cmd.arg("--").arg(&dest);
        run_tool(&mut cmd, "qpdf")?;
        self.refresh_outputs();
        self.outputs
            .iter()
            .find(|o| o.name == name)
            .cloned()
            .ok_or_else(|| "Merged PDF could not be indexed".to_string())
    }

    /// Extracts a validated page range (e.g. `1-3` or `2,4`) into a new PDF via `qpdf`.
    pub fn pdf_split(
        &mut self,
        id: &str,
        pages: &str,
        media_lib: &media::Library,
    ) -> Result<OutputFile, String> {
        let range = validate_page_range(pages)?;
        let (src, title) = self.resolve_pdf(id, media_lib)?;
        let dir = self.outputs_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("Could not create outputs folder: {e}"))?;
        let slug = slugify(&title, "split");
        let name = format!("{slug}-pages-{}.pdf", now_ms() % 100_000);
        let dest = dir.join(&name);

        let mut cmd = Command::new("qpdf");
        cmd.arg(&src)
            .arg("--pages")
            .arg(".")
            .arg(&range)
            .arg("--")
            .arg(&dest);
        run_tool(&mut cmd, "qpdf")?;
        self.refresh_outputs();
        self.outputs
            .iter()
            .find(|o| o.name == name)
            .cloned()
            .ok_or_else(|| "Split PDF could not be indexed".to_string())
    }

    /// Rotates all pages (or a validated range) by 90, 180 or 270 degrees via `qpdf`.
    pub fn pdf_rotate(
        &mut self,
        id: &str,
        degrees: u32,
        pages: Option<&str>,
        media_lib: &media::Library,
    ) -> Result<OutputFile, String> {
        if !matches!(degrees, 90 | 180 | 270) {
            return Err("Rotation must be 90, 180 or 270 degrees".to_string());
        }
        let range = match pages.map(str::trim).filter(|s| !s.is_empty()) {
            Some(r) => validate_page_range(r)?,
            None => "1-z".to_string(),
        };
        let (src, title) = self.resolve_pdf(id, media_lib)?;
        let dir = self.outputs_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("Could not create outputs folder: {e}"))?;
        let slug = slugify(&title, "rotated");
        let name = format!("{slug}-rot{degrees}-{}.pdf", now_ms() % 100_000);
        let dest = dir.join(&name);

        let mut cmd = Command::new("qpdf");
        cmd.arg(&src)
            .arg(format!("--rotate=+{degrees}:{range}"))
            .arg("--")
            .arg(&dest);
        run_tool(&mut cmd, "qpdf")?;
        self.refresh_outputs();
        self.outputs
            .iter()
            .find(|o| o.name == name)
            .cloned()
            .ok_or_else(|| "Rotated PDF could not be indexed".to_string())
    }

    /// Compresses PDF streams and object tables via `qpdf`, reporting before/after bytes.
    pub fn pdf_compress(
        &mut self,
        id: &str,
        media_lib: &media::Library,
    ) -> Result<(OutputFile, u64), String> {
        let (src, title) = self.resolve_pdf(id, media_lib)?;
        let before_size = fs::metadata(&src).map(|m| m.len()).unwrap_or(0);
        let dir = self.outputs_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("Could not create outputs folder: {e}"))?;
        let slug = slugify(&title, "compressed");
        let name = format!("{slug}-small-{}.pdf", now_ms() % 100_000);
        let dest = dir.join(&name);

        let mut cmd = Command::new("qpdf");
        cmd.arg("--stream-data=compress")
            .arg("--recompress-flate")
            .arg("--object-streams=generate")
            .arg(&src)
            .arg(&dest);
        run_tool(&mut cmd, "qpdf")?;
        self.refresh_outputs();
        let file = self
            .outputs
            .iter()
            .find(|o| o.name == name)
            .cloned()
            .ok_or_else(|| "Compressed PDF could not be indexed".to_string())?;
        Ok((file, before_size))
    }

    /// Extracts plain text from a PDF via `pdftotext`, optionally saving as a new Write note.
    pub fn pdf_extract_text(
        &mut self,
        id: &str,
        save_as_note: bool,
        extra_folders: &[String],
        user_home: &Path,
        media_lib: &media::Library,
        rules: &Rules,
    ) -> Result<Value, String> {
        let (src, title) = self.resolve_pdf(id, media_lib)?;
        let raw = run_pdftotext(&src)?;
        let header = format!("# {title}\n\n");
        let max_body = if save_as_note {
            rules.max_note_bytes.saturating_sub(header.len() + 1)
        } else {
            rules.max_note_bytes
        };
        let text = truncate_utf8(&raw, max_body);
        let mut out = json::obj([
            ("title", Value::from(title.as_str())),
            ("text", Value::from(text.as_str())),
        ]);
        if save_as_note {
            let md = format!("{header}{text}\n");
            let saved = self.save_note(None, &title, &md, extra_folders, user_home, rules)?;
            if let Some(note) = saved.get("note") {
                out.set("note", note.clone());
            }
            if let Some(undo) = saved.get("undo") {
                out.set("undo", undo.clone());
            }
        }
        Ok(out)
    }

    /// Finds an output file by filename after an external PDF operation finished.
    pub fn find_output_by_name(&self, name: &str) -> Option<OutputFile> {
        self.outputs.iter().find(|o| o.name == name).cloned()
    }

    /// Full Studio snapshot for `GET /api/studio`.
    pub fn snapshot_json(&self, media_lib: &media::Library) -> Value {
        let mut v = json::obj([
            (
                "notes",
                Value::Arr(self.notes.iter().map(NoteMeta::to_json).collect()),
            ),
            (
                "sketches",
                Value::Arr(self.sketches.iter().map(SketchMeta::to_json).collect()),
            ),
            (
                "outputs",
                Value::Arr(self.outputs.iter().map(OutputFile::to_json).collect()),
            ),
            ("undo", self.undo_json()),
        ]);
        let pdfs = self.pdf_list_json(media_lib);
        if let Some(p) = pdfs.get("pdfs") {
            v.set("pdfs", p.clone());
        }
        if let Some(t) = pdfs.get("tools") {
            v.set("pdfTools", t.clone());
        }
        v
    }
}

fn scan_notes_dir(
    root: &Path,
    dir: &Path,
    folder_label: &str,
    builtin: bool,
    rules: &Rules,
    out: &mut Vec<NoteMeta>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= rules.max_notes {
            return;
        }
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !rules.note_extensions.iter().any(|e| e == &ext) {
            continue;
        }
        if meta.len() > rules.max_note_bytes as u64 {
            continue;
        }
        let Ok(canon) = path.canonicalize() else {
            continue;
        };
        if !canon.starts_with(root) {
            continue;
        }
        let content = fs::read_to_string(&canon).unwrap_or_default();
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
        let title = display_title("", &content, stem);
        let words = content.split_whitespace().count();
        let snippet = content
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#'))
            .unwrap_or("")
            .chars()
            .take(120)
            .collect();
        out.push(NoteMeta {
            id: file_id("n", &canon),
            title,
            filename: name.to_string(),
            folder: folder_label.to_string(),
            builtin,
            words,
            bytes: meta.len(),
            updated_at: mtime_ms(&meta),
            snippet,
            path: canon,
            root: root.to_path_buf(),
        });
    }
}

fn load_undo(path: &Path) -> (Vec<UndoEntry>, usize) {
    let Ok(raw) = fs::read_to_string(path) else {
        return (Vec::new(), 0);
    };
    let Ok(v) = json::parse(&raw) else {
        return (Vec::new(), 0);
    };
    let entries: Vec<UndoEntry> = v
        .get("entries")
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .filter_map(UndoEntry::from_json)
        .collect();
    let cursor = v
        .get("cursor")
        .and_then(Value::as_f64)
        .map(|n| (n.max(0.0) as usize).min(entries.len()))
        .unwrap_or(entries.len());
    (entries, cursor)
}

fn file_id(prefix: &str, path: &Path) -> String {
    let digest = crypto::sha256(path.to_string_lossy().as_bytes());
    format!("{prefix}_{}", &crypto::hex(&digest)[..16])
}

fn mtime_ms(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn first_heading(content: &str) -> Option<&str> {
    content.lines().find_map(|line| {
        let trimmed = line.trim();
        trimmed
            .strip_prefix("# ")
            .map(str::trim)
            .filter(|s| !s.is_empty())
    })
}

fn display_title(explicit: &str, content: &str, fallback: &str) -> String {
    let e = explicit.trim();
    if !e.is_empty() {
        return e.chars().take(80).collect();
    }
    if let Some(h) = first_heading(content) {
        return h.chars().take(80).collect();
    }
    fallback.replace(['-', '_'], " ")
}

/// Keeps an explicit title synced with the note's first `# ` heading so editing the
/// title input persists across saves instead of silently reverting.
fn sync_title_heading(title: &str, content: &str) -> String {
    let clean = title.trim();
    if clean.is_empty() {
        return content.to_string();
    }
    let single_line: String = clean
        .chars()
        .filter(|c| *c != '\r' && *c != '\n')
        .take(80)
        .collect();
    if single_line.is_empty() {
        return content.to_string();
    }
    let mut replaced = false;
    let mut lines: Vec<String> = Vec::new();
    for line in content.lines() {
        if !replaced && line.trim_start().starts_with("# ") {
            lines.push(format!("# {single_line}"));
            replaced = true;
        } else {
            lines.push(line.to_string());
        }
    }
    if replaced {
        let mut out = lines.join("\n");
        if content.ends_with('\n') {
            out.push('\n');
        }
        out
    } else if content.trim().is_empty() {
        format!("# {single_line}\n\n")
    } else {
        format!("# {single_line}\n\n{content}")
    }
}

/// UTF-8 safe prefix truncation capped at `max_bytes`.
pub fn truncate_utf8(raw: &str, max_bytes: usize) -> String {
    if raw.len() <= max_bytes {
        return raw.to_string();
    }
    let mut end = max_bytes.min(raw.len());
    while end > 0 && !raw.is_char_boundary(end) {
        end -= 1;
    }
    raw[..end].to_string()
}

fn valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        && s.as_bytes()[0].is_ascii_alphanumeric()
}

fn slugify(text: &str, fallback: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
        if out.len() >= 44 {
            break;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.len() < 2 {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Validates a `qpdf` page range: strictly digits, commas, hyphens, and optional `z` (last page).
pub fn validate_page_range(raw: &str) -> Result<String, String> {
    let clean: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.is_empty() || clean.len() > 64 {
        return Err("Enter a page range such as 1-3 or 2,4".to_string());
    }
    for part in clean.split(',') {
        if part.is_empty() {
            return Err("Empty item in page range".to_string());
        }
        let bounds: Vec<&str> = part.split('-').collect();
        if bounds.len() > 2 {
            return Err("Use single ranges such as 1-3".to_string());
        }
        for b in bounds {
            let ok = b == "z"
                || (!b.is_empty()
                    && b.bytes().all(|c| c.is_ascii_digit())
                    && b.parse::<u32>().is_ok_and(|n| n >= 1));
            if !ok {
                return Err(
                    "Page numbers must be positive integers (or z for the last page)".to_string(),
                );
            }
        }
    }
    Ok(clean)
}

const PDF_TOOL_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_TOOL_OUTPUT_BYTES: usize = 2 * 1024 * 1024;

fn tool_exists(bin: &str) -> bool {
    Command::new(bin)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

fn pdf_tools_availability() -> Value {
    static CACHED: OnceLock<(bool, bool, bool)> = OnceLock::new();
    let (qpdf, pdftotext, pdfinfo) = *CACHED.get_or_init(|| {
        (
            tool_exists("qpdf"),
            tool_exists("pdftotext"),
            tool_exists("pdfinfo"),
        )
    });
    json::obj([
        ("qpdf", Value::Bool(qpdf)),
        ("pdftotext", Value::Bool(pdftotext)),
        ("pdfinfo", Value::Bool(pdfinfo)),
        ("builtinExport", Value::Bool(true)),
    ])
}

/// Runs a PDF helper subprocess with a hard wall-clock timeout and bounded output capture.
fn run_cmd_timeout(
    cmd: &mut Command,
    name: &str,
    timeout: Duration,
) -> Result<(bool, Vec<u8>, Vec<u8>), String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| format!("{name} is not installed on this machine"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let read_capped = |opt: Option<std::process::ChildStdout>| {
        std::thread::spawn(move || {
            let mut out = Vec::new();
            if let Some(s) = opt {
                let _ = s.take(MAX_TOOL_OUTPUT_BYTES as u64).read_to_end(&mut out);
            }
            out
        })
    };
    let read_err_capped = |opt: Option<std::process::ChildStderr>| {
        std::thread::spawn(move || {
            let mut out = Vec::new();
            if let Some(s) = opt {
                let _ = s.take(65_536).read_to_end(&mut out);
            }
            out
        })
    };
    let t_out = read_capped(stdout);
    let t_err = read_err_capped(stderr);

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = t_out.join();
                    let _ = t_err.join();
                    return Err(format!(
                        "{name} timed out after {} seconds",
                        timeout.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{name} failed: {e}"));
            }
        }
    };
    let out_bytes = t_out.join().unwrap_or_default();
    let err_bytes = t_err.join().unwrap_or_default();
    Ok((status.success(), out_bytes, err_bytes))
}

fn run_tool(cmd: &mut Command, name: &str) -> Result<(), String> {
    let (ok, _, err_bytes) = run_cmd_timeout(cmd, name, PDF_TOOL_TIMEOUT)?;
    if ok {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&err_bytes).trim().to_string();
    if stderr.is_empty() {
        Err(format!("{name} failed"))
    } else {
        Err(format!("{name}: {stderr}"))
    }
}

fn run_pdftotext(path: &Path) -> Result<String, String> {
    let mut cmd = Command::new("pdftotext");
    cmd.arg("-layout").arg(path).arg("-");
    let (ok, out_bytes, err_bytes) = run_cmd_timeout(&mut cmd, "pdftotext", PDF_TOOL_TIMEOUT)?;
    if !ok {
        let stderr = String::from_utf8_lossy(&err_bytes).trim().to_string();
        return Err(if stderr.is_empty() {
            "pdftotext could not read that PDF".to_string()
        } else {
            format!("pdftotext: {stderr}")
        });
    }
    Ok(String::from_utf8_lossy(&out_bytes).into_owned())
}

/// Fast, non-spawning page count heuristic for small Studio output PDFs (<= 256 KiB).
fn quick_pdf_page_count(path: &Path, size: u64) -> Option<u64> {
    if size > 262_144 {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let needle = b"/Type /Page";
    let mut count = 0u64;
    for i in 0..bytes.len().saturating_sub(needle.len()) {
        if &bytes[i..i + needle.len()] == needle {
            let next = bytes.get(i + needle.len()).copied().unwrap_or(b' ');
            if next != b's' && next != b'S' {
                count += 1;
            }
        }
    }
    (count > 0).then_some(count)
}

fn pdf_page_count(path: &Path) -> Option<u64> {
    let mut cmd = Command::new("pdfinfo");
    cmd.arg(path);
    if let Ok((true, out_bytes, _)) = run_cmd_timeout(&mut cmd, "pdfinfo", Duration::from_secs(5)) {
        let text = String::from_utf8_lossy(&out_bytes);
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("Pages:") {
                if let Ok(n) = rest.trim().parse::<u64>() {
                    return Some(n);
                }
            }
        }
    }
    let size = fs::metadata(path).map(|m| m.len()).unwrap_or(u64::MAX);
    quick_pdf_page_count(path, size)
}

/// Runs PDF inspection on an already-resolved path (safe to call outside `shared.core` lock).
pub fn run_pdf_info(id: &str, path: &Path, title: &str) -> Value {
    let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let pages = pdf_page_count(path);
    let preview = run_pdftotext(path)
        .ok()
        .map(|t| t.chars().take(600).collect::<String>())
        .unwrap_or_default();
    json::obj([
        ("id", Value::from(id)),
        ("title", Value::from(title)),
        ("size", Value::from(size)),
        ("pages", pages.map(Value::from).unwrap_or(Value::Null)),
        ("preview", Value::from(preview)),
    ])
}

/// Merges resolved PDF paths into `outputs_dir` (safe to call outside `shared.core` lock).
pub fn run_pdf_merge(
    paths: &[PathBuf],
    output_name: Option<&str>,
    outputs_dir: &Path,
) -> Result<String, String> {
    fs::create_dir_all(outputs_dir).map_err(|e| format!("Could not create outputs folder: {e}"))?;
    let base = slugify(output_name.unwrap_or("merged"), "merged");
    let name = format!("{base}-{}.pdf", now_ms() % 100_000);
    let dest = outputs_dir.join(&name);
    let mut cmd = Command::new("qpdf");
    cmd.arg("--empty").arg("--pages");
    for p in paths {
        cmd.arg(p);
    }
    cmd.arg("--").arg(&dest);
    run_tool(&mut cmd, "qpdf")?;
    Ok(name)
}

/// Extracts a validated page range from a resolved PDF path outside the core lock.
pub fn run_pdf_split(
    src: &Path,
    title: &str,
    pages: &str,
    outputs_dir: &Path,
) -> Result<String, String> {
    let range = validate_page_range(pages)?;
    fs::create_dir_all(outputs_dir).map_err(|e| format!("Could not create outputs folder: {e}"))?;
    let slug = slugify(title, "split");
    let name = format!("{slug}-pages-{}.pdf", now_ms() % 100_000);
    let dest = outputs_dir.join(&name);
    let mut cmd = Command::new("qpdf");
    cmd.arg(src)
        .arg("--pages")
        .arg(".")
        .arg(&range)
        .arg("--")
        .arg(&dest);
    run_tool(&mut cmd, "qpdf")?;
    Ok(name)
}

/// Rotates pages of a resolved PDF path outside the core lock.
pub fn run_pdf_rotate(
    src: &Path,
    title: &str,
    degrees: u32,
    pages: Option<&str>,
    outputs_dir: &Path,
) -> Result<String, String> {
    if !matches!(degrees, 90 | 180 | 270) {
        return Err("Rotation must be 90, 180 or 270 degrees".to_string());
    }
    let range = match pages.map(str::trim).filter(|s| !s.is_empty()) {
        Some(r) => validate_page_range(r)?,
        None => "1-z".to_string(),
    };
    fs::create_dir_all(outputs_dir).map_err(|e| format!("Could not create outputs folder: {e}"))?;
    let slug = slugify(title, "rotated");
    let name = format!("{slug}-rot{degrees}-{}.pdf", now_ms() % 100_000);
    let dest = outputs_dir.join(&name);
    let mut cmd = Command::new("qpdf");
    cmd.arg(src)
        .arg(format!("--rotate=+{degrees}:{range}"))
        .arg("--")
        .arg(&dest);
    run_tool(&mut cmd, "qpdf")?;
    Ok(name)
}

/// Compresses a resolved PDF path outside the core lock, returning `(filename, before_size)`.
pub fn run_pdf_compress(
    src: &Path,
    title: &str,
    outputs_dir: &Path,
) -> Result<(String, u64), String> {
    let before_size = fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    fs::create_dir_all(outputs_dir).map_err(|e| format!("Could not create outputs folder: {e}"))?;
    let slug = slugify(title, "compressed");
    let name = format!("{slug}-small-{}.pdf", now_ms() % 100_000);
    let dest = outputs_dir.join(&name);
    let mut cmd = Command::new("qpdf");
    cmd.arg("--stream-data=compress")
        .arg("--recompress-flate")
        .arg("--object-streams=generate")
        .arg(src)
        .arg(&dest);
    run_tool(&mut cmd, "qpdf")?;
    Ok((name, before_size))
}

/// Extracts plain text from a resolved PDF path outside the core lock.
pub fn run_pdf_extract(src: &Path) -> Result<String, String> {
    run_pdftotext(src)
}

/// Decodes a `data:image/png;base64,...` payload and validates the PNG magic header.
pub fn decode_png_data_url(url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let b64 = url
        .strip_prefix("data:image/png;base64,")
        .ok_or_else(|| "Canvas export must be a PNG data URL".to_string())?;
    if b64.len() > (max_bytes * 4) / 3 + 16 {
        return Err("Exported PNG exceeds Studio's size limit".to_string());
    }
    let bytes = base64_decode(b64).ok_or_else(|| "Invalid PNG base64 data".to_string())?;
    if bytes.len() > max_bytes {
        return Err("Exported PNG exceeds Studio's size limit".to_string());
    }
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("Exported data is not a valid PNG image".to_string());
    }
    Ok(bytes)
}

pub(crate) fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Pure-Rust minimal PDF 1.4 writer for exporting Markdown notes to clean multi-page A4 PDFs.
pub fn render_markdown_pdf(title: &str, markdown: &str) -> Vec<u8> {
    let mut lines: Vec<(bool, String)> = Vec::new();
    lines.push((true, pdf_ascii(title)));
    lines.push((false, String::new()));
    for raw_line in markdown.lines() {
        let trimmed = raw_line.trim_end();
        if let Some(h) = trimmed
            .strip_prefix("### ")
            .or_else(|| trimmed.strip_prefix("## "))
            .or_else(|| trimmed.strip_prefix("# "))
        {
            for wrapped in wrap_text(&pdf_ascii(h.trim()), 72) {
                lines.push((true, wrapped));
            }
        } else if trimmed.is_empty() {
            lines.push((false, String::new()));
        } else {
            let clean = trimmed.replace("**", "").replace("__", "").replace('`', "");
            for wrapped in wrap_text(&pdf_ascii(&clean), 82) {
                lines.push((false, wrapped));
            }
        }
    }
    let lines_per_page = 46usize;
    let pages: Vec<&[(bool, String)]> = if lines.is_empty() {
        vec![&[]]
    } else {
        lines.chunks(lines_per_page).collect()
    };

    // Object numbering:
    // 1: Catalog
    // 2: Pages
    // 3: Font Helvetica
    // 4: Font Helvetica-Bold
    // For page i (0..N): page obj = 5 + 2*i, content obj = 6 + 2*i
    let mut objects: Vec<String> = Vec::new();
    let page_ids: Vec<usize> = (0..pages.len()).map(|i| 5 + 2 * i).collect();
    objects.push("<< /Type /Catalog /Pages 2 0 R >>".to_string());
    let kids = page_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    objects.push(format!(
        "<< /Type /Pages /Kids [ {kids} ] /Count {} >>",
        pages.len()
    ));
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string());
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".to_string());

    for (idx, chunk) in pages.iter().enumerate() {
        let content_id = 6 + 2 * idx;
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {content_id} 0 R >>"
        ));
        let mut stream = String::from("BT\n");
        let mut y = 788i32;
        for (bold, text) in *chunk {
            let font = if *bold { "/F2 13 Tf" } else { "/F1 11 Tf" };
            let esc = pdf_escape(text);
            stream.push_str(&format!("{font}\n1 0 0 1 54 {y} Tm\n({esc}) Tj\n"));
            y -= if *bold { 19 } else { 15 };
        }
        stream.push_str("ET\n");
        objects.push(format!(
            "<< /Length {} >>\nstream\n{stream}endstream",
            stream.len()
        ));
    }

    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = vec![0usize];
    for (i, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        let obj = format!("{} 0 obj\n{body}\nendobj\n", i + 1);
        pdf.extend_from_slice(obj.as_bytes());
    }
    let xref_pos = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    pdf
}

fn pdf_ascii(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '—' | '–' => '-',
            '“' | '”' => '"',
            '‘' | '’' => '\'',
            '•' => '*',
            c if c.is_ascii() && (c >= ' ' || c == '\t') => c,
            _ => ' ',
        })
        .collect()
}

fn pdf_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            _ => out.push(c),
        }
    }
    out
}

fn wrap_text(text: &str, max_cols: usize) -> Vec<String> {
    if text.len() <= max_cols {
        return vec![text.to_string()];
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        if !cur.is_empty() && cur.len() + 1 + word.len() > max_cols {
            out.push(cur);
            cur = String::new();
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_save_undo_redo_delete_and_export_pdf() {
        let dir = std::env::temp_dir().join(format!("zenith-studio-test-{}", random_token()));
        let rules = Rules::from(&Value::Null);
        let mut studio = Studio::open(&dir);
        let saved = studio
            .save_note(
                None,
                "First Note",
                "# First Note\n\nHello Zenith.",
                &[],
                &dir,
                &rules,
            )
            .unwrap();
        let id = saved.get("note").unwrap().str_of("id").unwrap().to_string();
        assert_eq!(studio.notes.len(), 1);
        let edited = studio
            .save_note(
                Some(&id),
                "First Note",
                "# First Note\n\nUpdated text.",
                &[],
                &dir,
                &rules,
            )
            .unwrap();
        assert_eq!(
            edited.get("undo").unwrap().get("canUndo"),
            Some(&Value::Bool(true))
        );
        // Undo restores original text.
        studio.step_undo(false, &[], &dir, &rules).unwrap();
        let read = studio.read_note(&id, &rules).unwrap();
        assert!(read.str_of("content").unwrap().contains("Hello Zenith."));
        // Redo restores updated text.
        studio.step_undo(true, &[], &dir, &rules).unwrap();
        let read2 = studio.read_note(&id, &rules).unwrap();
        assert!(read2.str_of("content").unwrap().contains("Updated text."));
        // Export PDF produces a valid PDF 1.4 file.
        let pdf = studio
            .export_note_pdf("First Note", "# First Note\n\nPDF body.")
            .unwrap();
        assert_eq!(pdf.ext, "pdf");
        assert!(pdf.size > 200);
        // Delete moves aside and undo brings it back.
        studio.delete_note(&id, &[], &dir, &rules).unwrap();
        assert_eq!(studio.notes.len(), 0);
        studio.step_undo(false, &[], &dir, &rules).unwrap();
        assert_eq!(studio.notes.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn page_range_validator_blocks_injection() {
        assert_eq!(validate_page_range("1-3, 5").unwrap(), "1-3,5");
        assert_eq!(validate_page_range("2-z").unwrap(), "2-z");
        for bad in ["", "--rotate", "0-2", "1-2-3", "1;rm", "abc", "1,,2"] {
            assert!(validate_page_range(bad).is_err(), "{bad} must fail");
        }
    }

    #[test]
    fn sketches_save_and_png_decoder_checks_magic() {
        let dir = std::env::temp_dir().join(format!("zenith-sketch-test-{}", random_token()));
        let rules = Rules::from(&Value::Null);
        let mut studio = Studio::open(&dir);
        let strokes =
            json::parse(r##"[{"tool":"pen","color":"#fff","size":2,"points":[[1,1],[5,5]]}]"##)
                .unwrap();
        let saved = studio
            .save_sketch(
                &SketchSave {
                    id: None,
                    title: "Wireframe",
                    width: 800,
                    height: 500,
                    background: "#111620",
                    strokes: &strokes,
                    png_data_url: None,
                },
                &rules,
            )
            .unwrap();
        let id = saved
            .get("sketch")
            .unwrap()
            .str_of("id")
            .unwrap()
            .to_string();
        assert_eq!(studio.sketches.len(), 1);
        let loaded = studio.read_sketch(&id, &rules).unwrap();
        assert_eq!(loaded.str_of("title"), Some("Wireframe"));
        assert!(decode_png_data_url("data:image/png;base64,bm90cG5n", 1024).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn explicit_title_syncs_heading_and_undo_blocks_parent_dir_escape() {
        let dir = std::env::temp_dir().join(format!("zenith-studio-reg-{}", random_token()));
        let rules = Rules::from(&Value::Null);
        let mut studio = Studio::open(&dir);
        let saved = studio
            .save_note(
                None,
                "Morning Notes",
                "# Old Heading\n\nBody text.",
                &[],
                &dir,
                &rules,
            )
            .unwrap();
        let note = saved.get("note").unwrap();
        assert_eq!(note.str_of("title"), Some("Morning Notes"));
        assert!(note
            .str_of("content")
            .unwrap()
            .starts_with("# Morning Notes\n"));

        // Renaming the title updates the heading and persists on disk.
        let id = note.str_of("id").unwrap().to_string();
        let renamed = studio
            .save_note(
                Some(&id),
                "Renamed Plan",
                note.str_of("content").unwrap(),
                &[],
                &dir,
                &rules,
            )
            .unwrap();
        assert_eq!(
            renamed.get("note").unwrap().str_of("title"),
            Some("Renamed Plan")
        );
        assert!(studio
            .read_note(&id, &rules)
            .unwrap()
            .str_of("content")
            .unwrap()
            .starts_with("# Renamed Plan\n"));

        // ParentDir traversal in tampered undo log is rejected without advancing cursor.
        let notes_dir = dir.join("studio/notes");
        let escape = notes_dir.join("../../outside.md");
        assert!(!studio.is_allowed_undo_path(&escape, &[], &dir));
        let cursor_before = studio.undo_cursor;
        studio.undo_log.push(UndoEntry {
            kind: "note".into(),
            summary: "Tampered".into(),
            path: escape.to_string_lossy().into_owned(),
            before: Some("x".into()),
            after: Some("y".into()),
            at: 1,
        });
        studio.undo_cursor = studio.undo_log.len();
        assert!(studio.step_undo(false, &[], &dir, &rules).is_err());
        assert_eq!(studio.undo_cursor, studio.undo_log.len());
        assert!(cursor_before > 0);
        let _ = fs::remove_dir_all(&dir);
    }
}
