//! Natural-language explorer for files, settings, apps and direct actions
//! (Relay task 1562).
//!
//! Driven declaratively by `registry/nl-actions.json`. Standard library only,
//! 100% offline, ~0 MB extra RAM:
//! - Plain-words file search over local folders with type, age, unopened time
//!   (`atime`), size and sort constraints.
//! - Direct execution of settings & desktop actions with one-move undo and a
//!   short conversational follow-up context ("more", "a bit more", "less",
//!   "again", "undo", "bigger first") backed by a visible chip.
//! - Strict safety: destructive file verbs (`delete`, `remove`, `trash`, `move`,
//!   `overwrite`) never execute from search and always ask confirmation first.
//! - Screen guard: actions with `screen_guard` ("wake" | "input") check Mutter
//!   `PowerSaveMode` on Linux so a blanked laptop panel is never woken.

use crate::forge::App;
use crate::json::{self, Value};
use crate::music::expand;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_SCAN_FILES: usize = 5000;
const SCAN_DEPTH: usize = 3;
const FILE_CACHE_TTL_SECS: u64 = 45;
const HISTORY_LIMIT: usize = 20;

const FILE_STOP: &[&str] = &[
    "a",
    "an",
    "the",
    "my",
    "me",
    "i",
    "we",
    "our",
    "this",
    "that",
    "these",
    "those",
    "in",
    "on",
    "at",
    "of",
    "to",
    "for",
    "from",
    "with",
    "by",
    "about",
    "into",
    "show",
    "find",
    "open",
    "list",
    "get",
    "give",
    "see",
    "look",
    "where",
    "is",
    "are",
    "was",
    "were",
    "be",
    "been",
    "have",
    "has",
    "had",
    "havent",
    "didnt",
    "made",
    "created",
    "modified",
    "edited",
    "updated",
    "opened",
    "accessed",
    "used",
    "unused",
    "touched",
    "saved",
    "file",
    "files",
    "folder",
    "folders",
    "item",
    "items",
    "stuff",
    "thing",
    "things",
    "all",
    "any",
    "some",
    "only",
    "just",
    "big",
    "large",
    "huge",
    "massive",
    "heavy",
    "small",
    "tiny",
    "little",
    "light",
    "newest",
    "latest",
    "recent",
    "oldest",
    "biggest",
    "largest",
    "smallest",
    "heaviest",
    "lightest",
    "first",
    "last",
    "past",
    "ago",
    "over",
    "under",
    "above",
    "below",
    "bigger",
    "larger",
    "smaller",
    "more",
    "less",
    "than",
    "mb",
    "gb",
    "kb",
    "bytes",
    "byte",
    "day",
    "days",
    "week",
    "weeks",
    "month",
    "months",
    "year",
    "years",
    "today",
    "yesterday",
    "sort",
    "sorted",
    "order",
    "ordered",
    "filter",
    "filtered",
];

/// One indexed local file record.
#[derive(Clone, Debug)]
pub(crate) struct FileRecord {
    pub name: String,
    pub path: String,
    pub folder: String,
    pub ext: String,
    pub size: u64,
    pub mtime: f64,
    pub atime: f64,
}

/// Parsed natural-language constraints for a file query.
#[derive(Clone, Debug, Default)]
pub(crate) struct FileSpec {
    pub file_kind: Option<String>,
    pub ext: Option<String>,
    pub newer_days: Option<f64>,
    pub older_days: Option<f64>,
    pub unopened_days: Option<f64>,
    pub min_bytes: Option<u64>,
    pub max_bytes: Option<u64>,
    pub want_big: bool,
    pub want_small: bool,
    pub sort: Option<String>,
    pub dir: Option<String>,
    pub folder_hint: Option<String>,
    pub keywords: Vec<String>,
    pub has_constraint: bool,
}

/// One ranked file match.
#[derive(Clone, Debug)]
pub(crate) struct FileHit {
    pub name: String,
    pub path: String,
    pub folder: String,
    pub size: u64,
    pub detail: String,
    pub score: f64,
}

/// Parsed intent ready for preview in `/api/search` or execution in `/api/nl/run`.
#[derive(Clone, Debug)]
pub(crate) enum Intent {
    Confirm {
        summary: String,
        detail: String,
        files: Vec<FileHit>,
    },
    Undo {
        undoes: String,
        label: String,
        summary: String,
    },
    Action {
        action_id: String,
        label: String,
        icon: String,
        direction: Option<String>,
        step: Option<i64>,
        target_value: Option<Value>,
        params: Vec<(String, Value)>,
        followup: Option<String>,
        app_label: Option<String>,
        undoable: bool,
    },
    Files {
        hits: Vec<FileHit>,
        total: usize,
    },
    Apps {
        apps: Vec<(String, String, String, f64)>,
    },
}

/// One executed action recorded for one-move undo and conversational follow-up.
#[derive(Clone, Debug)]
pub(crate) struct HistoryEntry {
    pub action_id: String,
    pub kind: String,
    pub label: String,
    pub icon: String,
    pub before: Value,
    pub after: Value,
    pub direction: Option<String>,
    pub step: Option<i64>,
    pub summary: String,
    pub hint: String,
    pub app_key: Option<String>,
    pub at_secs: f64,
}

/// Simulated/in-memory system state (used in dry-run mode and tests, and as a
/// cache of last-known values).
#[derive(Clone, Debug)]
pub(crate) struct SysValues {
    pub brightness: i64,
    pub volume: i64,
    pub volume_on: bool,
    pub night_light: bool,
    pub wifi: bool,
    pub bluetooth: bool,
    pub dnd: bool,
    pub mic: bool,
    pub airplane: bool,
    pub power_mode: String,
    pub morning_brief: bool,
    pub workspace: i64,
    pub fullscreen: bool,
    pub theme_mode: String,
    pub text_size: i64,
    pub animations: bool,
    pub file_sort: String,
    pub file_dir: String,
    pub file_kind: Option<String>,
    pub timers: Vec<i64>,
}

impl Default for SysValues {
    fn default() -> Self {
        Self {
            brightness: 70,
            volume: 50,
            volume_on: true,
            night_light: false,
            wifi: true,
            bluetooth: false,
            dnd: false,
            mic: true,
            airplane: false,
            power_mode: "balanced".to_string(),
            morning_brief: true,
            workspace: 1,
            fullscreen: false,
            theme_mode: "light".to_string(),
            text_size: 100,
            animations: true,
            file_sort: "name".to_string(),
            file_dir: "asc".to_string(),
            file_kind: None,
            timers: Vec::new(),
        }
    }
}

/// Per-core NL explorer state: registry, cached file index, undo history,
/// conversational context and dry-run/test hooks.
#[derive(Clone, Debug)]
pub struct NlState {
    pub(crate) registry: Value,
    pub(crate) dry_run: bool,
    pub(crate) screen_off_override: Option<bool>,
    pub(crate) now_override: Option<f64>,
    pub(crate) files: Vec<FileRecord>,
    pub(crate) files_at: u64,
    pub(crate) fixture_loaded: bool,
    pub(crate) history: Vec<HistoryEntry>,
    pub(crate) last_context: Option<HistoryEntry>,
    pub(crate) sys: SysValues,
}

impl Default for NlState {
    fn default() -> Self {
        Self::new(Value::Null)
    }
}

impl NlState {
    /// Creates NL state from `registry/nl-actions.json`.
    pub fn new(registry: Value) -> Self {
        let dry_run = env::var("ZENITH_NL_DRY_RUN")
            .ok()
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        let now_override = env::var("ZENITH_NL_NOW_EPOCH")
            .ok()
            .and_then(|v| v.parse::<f64>().ok());
        let mut state = Self {
            registry,
            dry_run,
            screen_off_override: None,
            now_override,
            files: Vec::new(),
            files_at: 0,
            fixture_loaded: false,
            history: Vec::new(),
            last_context: None,
            sys: SysValues::default(),
        };
        if let Ok(path) = env::var("ZENITH_NL_FIXTURE_FILES") {
            if !path.trim().is_empty() {
                state.load_fixtures(Path::new(&path));
            }
        }
        state
    }

    /// Loads deterministic fixture file metadata for tests and scoring.
    pub fn load_fixtures(&mut self, path: &Path) {
        let Ok(text) = fs::read_to_string(path) else {
            return;
        };
        let Ok(doc) = json::parse(&text) else {
            return;
        };
        if let Some(now) = doc.get("now_epoch").and_then(Value::as_f64) {
            if self.now_override.is_none() {
                self.now_override = Some(now);
            }
        }
        let mut out = Vec::new();
        for f in doc.get("files").and_then(Value::as_array).unwrap_or(&[]) {
            let Some(name) = f.str_of("name") else {
                continue;
            };
            let Some(fp) = f.str_of("path") else {
                continue;
            };
            out.push(FileRecord {
                name: name.to_string(),
                path: fp.to_string(),
                folder: f.str_of("folder").unwrap_or("").to_string(),
                ext: f.str_of("ext").unwrap_or("").to_lowercase(),
                size: f.get("size").and_then(Value::as_f64).unwrap_or(0.0) as u64,
                mtime: f.get("mtime").and_then(Value::as_f64).unwrap_or(0.0),
                atime: f.get("atime").and_then(Value::as_f64).unwrap_or(0.0),
            });
        }
        self.files = out;
        self.fixture_loaded = true;
    }

    pub(crate) fn now_secs(&self) -> f64 {
        if let Some(n) = self.now_override {
            return n;
        }
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0)
    }

    pub(crate) fn ttl_secs(&self) -> f64 {
        self.registry
            .get("context_ttl_seconds")
            .and_then(Value::as_f64)
            .filter(|t| *t > 0.0)
            .unwrap_or(120.0)
    }

    /// Refreshes the local file index when stale.
    pub fn ensure_files(&mut self) {
        if self.fixture_loaded {
            return;
        }
        let now_u = self.now_secs() as u64;
        if !self.files.is_empty() && now_u.saturating_sub(self.files_at) < FILE_CACHE_TTL_SECS {
            return;
        }
        let mut records = Vec::new();
        let mut seen = HashSet::new();
        let folders = self
            .registry
            .get("file_folders")
            .and_then(Value::as_array)
            .unwrap_or(&[]);
        let user_home = env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let mut queue: Vec<(PathBuf, String, usize)> = Vec::new();
        for f in folders {
            if let Some(raw) = f.as_str() {
                let p = expand(raw, &user_home);
                let label = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(raw)
                    .to_string();
                queue.push((p, label, 0));
            }
        }
        while let Some((dir, label, depth)) = queue.pop() {
            if records.len() >= MAX_SCAN_FILES {
                break;
            }
            let Ok(rd) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('.')
                    || matches!(
                        name.as_str(),
                        "node_modules" | "__pycache__" | ".venv" | "target"
                    )
                {
                    continue;
                }
                let path = entry.path();
                let path_s = path.to_string_lossy().to_string();
                if !seen.insert(path_s.clone()) {
                    continue;
                }
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                if meta.is_dir() {
                    if depth + 1 < SCAN_DEPTH {
                        queue.push((path, label.clone(), depth + 1));
                    }
                    continue;
                }
                if !meta.is_file() {
                    continue;
                }
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0);
                let atime = meta
                    .accessed()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(mtime);
                records.push(FileRecord {
                    name,
                    path: path_s,
                    folder: label.clone(),
                    ext,
                    size: meta.len(),
                    mtime,
                    atime,
                });
                if records.len() >= MAX_SCAN_FILES {
                    break;
                }
            }
        }
        self.files = records;
        self.files_at = now_u;
    }

    pub(crate) fn active_context(&self) -> Option<&HistoryEntry> {
        let ctx = self.last_context.as_ref()?;
        let age = (self.now_secs() - ctx.at_secs).max(0.0);
        (age <= self.ttl_secs()).then_some(ctx)
    }

    /// Syncs Zenith-owned settings (`look.mode`, `look.text`, `look.motion`) from
    /// the live settings store before computing relative steps or undo snapshots.
    pub fn sync_from_settings(&mut self, values: &[(String, Value)]) {
        for (id, val) in values {
            match id.as_str() {
                "look.mode" => {
                    if let Some(m) = val.as_str() {
                        self.sys.theme_mode = m.to_string();
                    }
                }
                "look.text" => {
                    if let Some(s) = val.as_str() {
                        if let Ok(p) = s.parse::<i64>() {
                            self.sys.text_size = p;
                        }
                    } else if let Some(num) = val.as_f64() {
                        self.sys.text_size = num.round() as i64;
                    }
                }
                "look.motion" => {
                    if let Some(m) = val.as_str() {
                        self.sys.animations = m != "off";
                    }
                }
                _ => {}
            }
        }
    }

    fn supports_step(&self, ctx: &HistoryEntry) -> bool {
        match ctx.action_id.as_str() {
            "brightness" => true,
            "volume" => !matches!(ctx.after, Value::Bool(_)),
            "text_size" | "timer" | "window_move_workspace" | "workspace_switch" => true,
            _ => false,
        }
    }

    /// Serialisable conversational follow-up context chip state.
    pub fn context_json(&self) -> Value {
        let Some(ctx) = self.active_context() else {
            return json::obj([("active", Value::Bool(false))]);
        };
        let rem = (self.ttl_secs() - (self.now_secs() - ctx.at_secs))
            .max(0.0)
            .round() as u64;
        json::obj([
            ("active", Value::Bool(true)),
            ("action_id", Value::from(ctx.action_id.as_str())),
            ("label", Value::from(ctx.label.as_str())),
            ("icon", Value::from(ctx.icon.as_str())),
            ("summary", Value::from(ctx.summary.as_str())),
            ("hint", Value::from(ctx.hint.as_str())),
            ("supports_step", Value::Bool(self.supports_step(ctx))),
            ("can_undo", Value::Bool(!self.history.is_empty())),
            ("expires_in_s", Value::Num(rem as f64)),
        ])
    }

    /// Clears the active conversational follow-up context.
    pub fn clear_context(&mut self) -> Value {
        self.last_context = None;
        self.context_json()
    }

    fn action_spec(&self, id: &str) -> Option<&Value> {
        self.registry
            .get("actions")
            .and_then(Value::as_array)?
            .iter()
            .find(|a| a.str_of("id") == Some(id))
    }

    /// Parses a plain-words query without executing anything.
    pub(crate) fn parse_intent(&self, query: &str, apps: &[App]) -> Option<Intent> {
        let raw = tidy(query);
        if raw.is_empty() {
            return None;
        }
        let low = raw
            .to_lowercase()
            .trim_end_matches(['?', '!', '.', ' '])
            .to_string();

        // 1. Conversational follow-ups
        if let Some(fup) = self.match_followup(&low) {
            if fup == "undo" {
                let top = self.history.last()?;
                return Some(Intent::Undo {
                    undoes: top.action_id.clone(),
                    label: format!("Undo {}", top.label),
                    summary: format!("Undo: {}", top.summary),
                });
            }
            let ctx = self.active_context()?;
            return self.followup_intent(ctx, fup);
        }

        // 2. Destructive file guard (NEVER auto-executes)
        if self.is_destructive(&low) {
            let (hits, _) = self.search_files(&raw, 5, None, None);
            return Some(Intent::Confirm {
                summary: "File delete or move always asks you first".to_string(),
                detail: "Nothing was changed. Review files before removing or moving anything."
                    .to_string(),
                files: hits,
            });
        }

        // 3. Direct actions
        if let Some(act) = self.parse_action(&raw, &low, apps) {
            return Some(act);
        }

        // 4. Natural-language file search (gated to real file-explorer queries so
        // bare words like "music", "notes", "light" or "sound" never shadow Places/Settings)
        let spec = self.parse_file_query(&raw);
        if is_file_explorer_query(&low, &spec) {
            let (hits, total) = self.search_files(&raw, 6, None, None);
            if !hits.is_empty() {
                return Some(Intent::Files { hits, total });
            }
        }

        // 5. Descriptive app matching ("the thing that packs files", "app for writing a novel")
        let app_hits = match_apps_nl(&raw, apps, 4);
        if !app_hits.is_empty() {
            return Some(Intent::Apps { apps: app_hits });
        }

        None
    }

    fn is_destructive(&self, low: &str) -> bool {
        let verbs = self
            .registry
            .get("guarded_verbs")
            .and_then(Value::as_array)
            .unwrap_or(&[]);
        let mut stripped = low.trim();
        for lead in [
            "please ",
            "can you ",
            "could you ",
            "would you ",
            "i want to ",
            "i need to ",
        ] {
            if let Some(rest) = stripped.strip_prefix(lead) {
                stripped = rest.trim();
            }
        }
        let first = stripped.split_whitespace().next().unwrap_or("");
        let has_file_noun = has_any_word(
            stripped,
            &[
                "file",
                "files",
                "folder",
                "folders",
                "video",
                "videos",
                "photo",
                "photos",
                "image",
                "images",
                "pdf",
                "pdfs",
                "doc",
                "docs",
                "note",
                "notes",
                "backup",
                "backups",
                "archive",
                "archives",
                "download",
                "downloads",
            ],
        );
        for v in verbs {
            if let Some(verb) = v.as_str() {
                if first == verb {
                    if verb == "move"
                        && !has_file_noun
                        && (has_word(stripped, "window")
                            || has_word(stripped, "pane")
                            || stripped.contains("to workspace"))
                    {
                        continue;
                    }
                    return true;
                }
            }
        }
        low.contains("to trash")
            || low.contains("permanently delete")
            || low.contains("overwrite file")
    }

    fn match_followup(&self, low: &str) -> Option<&'static str> {
        let cleaned = low.trim_matches([' ', '.', '!', '?']);
        let fups = self.registry.get("follow_ups")?;
        for kind in ["undo", "small_more", "small_less", "more", "less"] {
            if let Some(list) = fups.get(kind).and_then(Value::as_array) {
                if list
                    .iter()
                    .any(|p| p.as_str().is_some_and(|s| s.eq_ignore_ascii_case(cleaned)))
                {
                    return Some(kind);
                }
            }
        }
        None
    }

    fn followup_intent(&self, ctx: &HistoryEntry, fup: &str) -> Option<Intent> {
        let spec = self.action_spec(&ctx.action_id);
        let label = spec
            .and_then(|s| s.str_of("label"))
            .unwrap_or(&ctx.label)
            .to_string();
        let icon = spec
            .and_then(|s| s.str_of("icon"))
            .unwrap_or(&ctx.icon)
            .to_string();
        let kind = spec.and_then(|s| s.str_of("kind")).unwrap_or(&ctx.kind);
        let reverse = fup == "less" || fup == "small_less";
        let small = fup == "small_more" || fup == "small_less";
        // Muted volume: "less" unmutes rather than stepping numeric volume
        if ctx.action_id == "volume" && matches!(ctx.after, Value::Bool(_)) {
            let cur_on = ctx.after == Value::Bool(true);
            let next_on = if reverse { !cur_on } else { cur_on };
            return Some(Intent::Action {
                action_id: ctx.action_id.clone(),
                label,
                icon,
                direction: Some(if next_on { "on" } else { "off" }.to_string()),
                step: None,
                target_value: Some(Value::Bool(next_on)),
                params: Vec::new(),
                followup: Some(fup.to_string()),
                app_label: None,
                undoable: true,
            });
        }
        if kind == "toggle" || kind == "service" {
            let cur_b = ctx.after == Value::Bool(true);
            let next_b = if reverse { !cur_b } else { cur_b };
            return Some(Intent::Action {
                action_id: ctx.action_id.clone(),
                label,
                icon,
                direction: Some(if next_b { "on" } else { "off" }.to_string()),
                step: None,
                target_value: Some(Value::Bool(next_b)),
                params: Vec::new(),
                followup: Some(fup.to_string()),
                app_label: None,
                undoable: true,
            });
        }
        if !self.supports_step(ctx) {
            return None;
        }
        let last_dir = ctx.direction.as_deref().unwrap_or("up");
        let direction = if reverse {
            if last_dir == "down" {
                "up"
            } else {
                "down"
            }
        } else {
            last_dir
        }
        .to_string();
        let step_key = if small { "small_step" } else { "step" };
        let step = spec
            .and_then(|s| s.get(step_key))
            .and_then(Value::as_f64)
            .map(|n| n as i64)
            .or(ctx.step)
            .unwrap_or(10);

        Some(Intent::Action {
            action_id: ctx.action_id.clone(),
            label,
            icon,
            direction: Some(direction),
            step: Some(step),
            target_value: None,
            params: Vec::new(),
            followup: Some(fup.to_string()),
            app_label: None,
            undoable: true,
        })
    }

    fn parse_action(&self, raw: &str, low: &str, apps: &[App]) -> Option<Intent> {
        let list_of = |spec: &Value, key: &str| -> Vec<String> {
            spec.get(key)
                .and_then(Value::as_array)
                .unwrap_or(&[])
                .iter()
                .filter_map(|v| v.as_str().map(str::to_lowercase))
                .collect()
        };
        let has_any = |phrases: &[String]| phrases.iter().any(|p| has_phrase(low, p));
        let toggle_val = |default_on: bool| -> bool {
            if has_any_word(
                low,
                &["off", "disable", "stop", "pause", "mute", "silence", "no"],
            ) || low.contains("turn off")
                || low.contains("shut off")
            {
                return false;
            }
            if has_any_word(low, &["on", "enable", "start", "unmute", "yes"])
                || low.contains("turn on")
            {
                return true;
            }
            default_on
        };

        // A. File sort & filter
        if low.starts_with("sort ")
            || low.starts_with("order ")
            || matches!(
                low,
                "bigger first"
                    | "biggest first"
                    | "largest first"
                    | "smaller first"
                    | "smallest first"
                    | "newest first"
                    | "oldest first"
            )
        {
            let (sort, dir) = if has_any_word(low, &["newest", "latest", "recent", "date"]) {
                ("mtime", "desc")
            } else if has_any_word(low, &["oldest", "earliest"]) {
                ("mtime", "asc")
            } else if has_any_word(low, &["bigger", "biggest", "largest", "size"]) {
                ("size", "desc")
            } else if has_any_word(low, &["smaller", "smallest"]) {
                ("size", "asc")
            } else {
                ("name", "asc")
            };
            return Some(Intent::Action {
                action_id: "file_sort".to_string(),
                label: "File sort".to_string(),
                icon: "↕".to_string(),
                direction: None,
                step: None,
                target_value: None,
                params: vec![
                    ("sort".to_string(), Value::from(sort)),
                    ("dir".to_string(), Value::from(dir)),
                ],
                followup: None,
                app_label: None,
                undoable: true,
            });
        }

        if low.starts_with("show only ")
            || low.starts_with("only show ")
            || low.starts_with("filter ")
        {
            let fspec = self.parse_file_query(raw);
            if fspec.file_kind.is_some()
                || has_any_word(low, &["all", "clear", "reset", "everything"])
            {
                return Some(Intent::Action {
                    action_id: "file_filter".to_string(),
                    label: "File filter".to_string(),
                    icon: "⧩".to_string(),
                    direction: None,
                    step: None,
                    target_value: None,
                    params: vec![(
                        "file_kind".to_string(),
                        fspec.file_kind.map(Value::from).unwrap_or(Value::Null),
                    )],
                    followup: None,
                    app_label: None,
                    undoable: true,
                });
            }
        }

        // B. Brightness
        if let Some(bspec) = self.action_spec("brightness") {
            let nouns = list_of(bspec, "nouns");
            let down = list_of(bspec, "down_words");
            let up = list_of(bspec, "up_words");
            let has_n = has_any(&nouns);
            let has_d = has_any(&down);
            let has_u = has_any(&up);
            let pct = extract_percent(low);
            if !low.contains("wallpaper")
                && ((has_n && (has_d || has_u || pct.is_some()))
                    || matches!(
                        low,
                        "dimmer" | "brighter" | "dim screen" | "brighten screen"
                    ))
            {
                if let Some(val) = pct {
                    if has_any_word(low, &["set", "to", "at"]) || low.contains("brightness") {
                        let clamped = val.clamp(5, 100);
                        return Some(Intent::Action {
                            action_id: "brightness".to_string(),
                            label: "Brightness".to_string(),
                            icon: "☀".to_string(),
                            direction: Some("set".to_string()),
                            step: None,
                            target_value: Some(Value::Num(clamped as f64)),
                            params: Vec::new(),
                            followup: None,
                            app_label: None,
                            undoable: true,
                        });
                    }
                }
                let dir = if has_d && !has_u { "down" } else { "up" };
                return Some(Intent::Action {
                    action_id: "brightness".to_string(),
                    label: "Brightness".to_string(),
                    icon: "☀".to_string(),
                    direction: Some(dir.to_string()),
                    step: Some(15),
                    target_value: None,
                    params: Vec::new(),
                    followup: None,
                    app_label: None,
                    undoable: true,
                });
            }
        }

        // C. Microphone (before Volume)
        if let Some(mspec) = self.action_spec("mic") {
            let nouns = list_of(mspec, "nouns");
            if has_any(&nouns)
                && has_any_word(
                    low,
                    &[
                        "mute", "unmute", "on", "off", "enable", "disable", "silence",
                    ],
                )
            {
                let val = if has_word(low, "unmute") {
                    true
                } else {
                    !has_any_word(low, &["mute", "off", "disable", "silence"])
                };
                return Some(Intent::Action {
                    action_id: "mic".to_string(),
                    label: "Microphone".to_string(),
                    icon: "🎙".to_string(),
                    direction: Some(if val { "on" } else { "off" }.to_string()),
                    step: None,
                    target_value: Some(Value::Bool(val)),
                    params: Vec::new(),
                    followup: None,
                    app_label: None,
                    undoable: true,
                });
            }
        }

        // D. Volume
        if let Some(vspec) = self.action_spec("volume") {
            let nouns = list_of(vspec, "nouns");
            let up = list_of(vspec, "up_words");
            let down = list_of(vspec, "down_words");
            let mute = list_of(vspec, "mute_words");
            let unmute = list_of(vspec, "unmute_words");
            let dnd_nouns = self
                .action_spec("dnd")
                .map(|s| list_of(s, "nouns"))
                .unwrap_or_default();
            if has_any(&unmute) {
                return Some(Intent::Action {
                    action_id: "volume".to_string(),
                    label: "Volume".to_string(),
                    icon: "🔊".to_string(),
                    direction: Some("on".to_string()),
                    step: None,
                    target_value: Some(Value::Bool(true)),
                    params: Vec::new(),
                    followup: None,
                    app_label: None,
                    undoable: true,
                });
            }
            if has_any(&mute) && !has_any(&dnd_nouns) {
                return Some(Intent::Action {
                    action_id: "volume".to_string(),
                    label: "Volume".to_string(),
                    icon: "🔊".to_string(),
                    direction: Some("off".to_string()),
                    step: None,
                    target_value: Some(Value::Bool(false)),
                    params: Vec::new(),
                    followup: None,
                    app_label: None,
                    undoable: true,
                });
            }
            if has_any(&nouns)
                || matches!(
                    low,
                    "louder" | "quieter" | "softer" | "volume up" | "volume down"
                )
            {
                if let Some(val) = extract_percent(low) {
                    if has_any_word(low, &["set", "to", "at"]) || low.starts_with("volume ") {
                        return Some(Intent::Action {
                            action_id: "volume".to_string(),
                            label: "Volume".to_string(),
                            icon: "🔊".to_string(),
                            direction: Some("set".to_string()),
                            step: None,
                            target_value: Some(Value::Num(val.clamp(0, 100) as f64)),
                            params: Vec::new(),
                            followup: None,
                            app_label: None,
                            undoable: true,
                        });
                    }
                }
                if has_any(&up) || has_any(&down) {
                    let dir = if has_any(&down) && !has_any(&up) {
                        "down"
                    } else {
                        "up"
                    };
                    return Some(Intent::Action {
                        action_id: "volume".to_string(),
                        label: "Volume".to_string(),
                        icon: "🔊".to_string(),
                        direction: Some(dir.to_string()),
                        step: Some(10),
                        target_value: None,
                        params: Vec::new(),
                        followup: None,
                        app_label: None,
                        undoable: true,
                    });
                }
            }
        }

        // E. Toggles & services (require an explicit toggle/action verb so bare nouns don't hijack searches)
        let has_toggle_verb = has_any_word(
            low,
            &[
                "on", "off", "enable", "disable", "toggle", "turn", "switch", "mute", "unmute",
                "silence", "stop", "start", "pause", "reduce", "reduced",
            ],
        );
        for aid in [
            "night_light",
            "wifi",
            "bluetooth",
            "dnd",
            "airplane",
            "morning_brief",
            "animations",
        ] {
            if let Some(spec) = self.action_spec(aid) {
                let nouns = list_of(spec, "nouns");
                if has_toggle_verb && has_any(&nouns) {
                    if aid == "dnd"
                        && has_any_word(
                            low,
                            &[
                                "campaign",
                                "character",
                                "dice",
                                "5e",
                                "session",
                                "dungeon",
                                "dragon",
                                "rpg",
                                "game",
                            ],
                        )
                    {
                        continue;
                    }
                    let val = if aid == "animations"
                        && (low.contains("reduce motion") || low.contains("reduced motion"))
                    {
                        false
                    } else {
                        toggle_val(true)
                    };
                    return Some(Intent::Action {
                        action_id: aid.to_string(),
                        label: spec.str_of("label").unwrap_or(aid).to_string(),
                        icon: spec.str_of("icon").unwrap_or("✦").to_string(),
                        direction: Some(if val { "on" } else { "off" }.to_string()),
                        step: None,
                        target_value: Some(Value::Bool(val)),
                        params: Vec::new(),
                        followup: None,
                        app_label: None,
                        undoable: true,
                    });
                }
            }
        }

        // F. Power mode
        if let Some(pspec) = self.action_spec("power_mode") {
            let nouns = list_of(pspec, "nouns");
            if has_any(&nouns)
                || low.contains("battery saver")
                || low.contains("power saver")
                || low.contains("quiet mode")
                || low.contains("performance mode")
            {
                if let Some(choices) = pspec.get("choices").and_then(Value::as_object) {
                    for (choice_id, arr) in choices {
                        let words: Vec<String> = arr
                            .as_array()
                            .unwrap_or(&[])
                            .iter()
                            .filter_map(|v| v.as_str().map(str::to_lowercase))
                            .collect();
                        if has_any(&words) {
                            return Some(Intent::Action {
                                action_id: "power_mode".to_string(),
                                label: "Power mode".to_string(),
                                icon: "⚡".to_string(),
                                direction: Some("set".to_string()),
                                step: None,
                                target_value: Some(Value::from(choice_id.as_str())),
                                params: Vec::new(),
                                followup: None,
                                app_label: None,
                                undoable: true,
                            });
                        }
                    }
                }
            }
        }

        // G. Timer
        if has_any_word(low, &["timer", "countdown", "alarm", "reminder"]) {
            if let Some(secs) = parse_timer_seconds(low) {
                return Some(Intent::Action {
                    action_id: "timer".to_string(),
                    label: "Timer".to_string(),
                    icon: "⏲".to_string(),
                    direction: Some("up".to_string()),
                    step: Some(secs),
                    target_value: Some(Value::Num(secs as f64)),
                    params: Vec::new(),
                    followup: None,
                    app_label: None,
                    undoable: true,
                });
            }
        }

        // H. Window & Workspace
        if has_any_word(low, &["workspace", "desktop"]) {
            let num = extract_first_int(low);
            let has_dir = has_any_word(low, &["next", "prev", "previous", "left", "right", "back"]);
            if has_any_word(low, &["move", "send", "put", "throw"]) {
                return Some(Intent::Action {
                    action_id: "window_move_workspace".to_string(),
                    label: "Move window to workspace".to_string(),
                    icon: "⧉".to_string(),
                    direction: Some("up".to_string()),
                    step: Some(1),
                    target_value: Some(Value::Num(num.unwrap_or(2).clamp(1, 10) as f64)),
                    params: Vec::new(),
                    followup: None,
                    app_label: None,
                    undoable: true,
                });
            }
            if num.is_some() || has_dir {
                let dir = if has_any_word(low, &["prev", "previous", "left", "back"]) {
                    "down"
                } else {
                    "up"
                };
                return Some(Intent::Action {
                    action_id: "workspace_switch".to_string(),
                    label: "Switch workspace".to_string(),
                    icon: "⊞".to_string(),
                    direction: Some(dir.to_string()),
                    step: Some(1),
                    target_value: num.map(|n| Value::Num(n.clamp(1, 10) as f64)),
                    params: Vec::new(),
                    followup: None,
                    app_label: None,
                    undoable: true,
                });
            }
        }

        if has_any_word(low, &["fullscreen", "maximize", "maximise"]) || low.contains("full screen")
        {
            let val = !has_any_word(low, &["exit", "leave", "unfullscreen", "off"]);
            return Some(Intent::Action {
                action_id: "window_fullscreen".to_string(),
                label: "Fullscreen window".to_string(),
                icon: "⛶".to_string(),
                direction: Some(if val { "on" } else { "off" }.to_string()),
                step: None,
                target_value: Some(Value::Bool(val)),
                params: Vec::new(),
                followup: None,
                app_label: None,
                undoable: true,
            });
        }

        // I. Colour mode ("switch to dark mode", "light mode")
        if has_phrase(low, "dark mode")
            || has_phrase(low, "light mode")
            || has_phrase(low, "dark theme")
            || has_phrase(low, "light theme")
            || has_phrase(low, "colour mode")
            || has_phrase(low, "color mode")
        {
            let mode = if has_word(low, "dark") || has_word(low, "night") {
                "dark"
            } else if has_word(low, "light") || has_word(low, "day") {
                "light"
            } else {
                "auto"
            };
            return Some(Intent::Action {
                action_id: "theme_mode".to_string(),
                label: "Colour mode".to_string(),
                icon: "◐".to_string(),
                direction: Some("set".to_string()),
                step: None,
                target_value: Some(Value::from(mode)),
                params: Vec::new(),
                followup: None,
                app_label: None,
                undoable: true,
            });
        }

        // J. Text size ("make text bigger", "smaller font")
        if let Some(tx) = self.action_spec("text_size") {
            let nouns = list_of(tx, "nouns");
            let up = list_of(tx, "up_words");
            let down = list_of(tx, "down_words");
            if has_any(&nouns) && (has_any(&up) || has_any(&down)) {
                let dir = if has_any(&down) && !has_any(&up) {
                    "down"
                } else {
                    "up"
                };
                return Some(Intent::Action {
                    action_id: "text_size".to_string(),
                    label: "Text size".to_string(),
                    icon: "Aa".to_string(),
                    direction: Some(dir.to_string()),
                    step: Some(12),
                    target_value: None,
                    params: Vec::new(),
                    followup: None,
                    app_label: None,
                    undoable: true,
                });
            }
        }

        // K. Close / Open app
        for prefix in ["close ", "quit ", "exit ", "shut "] {
            if let Some(rest) = low.strip_prefix(prefix) {
                let clean = rest
                    .trim()
                    .trim_start_matches("the ")
                    .trim_end_matches(" app")
                    .trim();
                if let Some(app) = find_app_exact(clean, apps) {
                    return Some(Intent::Action {
                        action_id: "close_app".to_string(),
                        label: format!("Close {}", app.label),
                        icon: "✕".to_string(),
                        direction: None,
                        step: None,
                        target_value: Some(Value::from(app.name.as_str())),
                        params: Vec::new(),
                        followup: None,
                        app_label: Some(app.label.clone()),
                        undoable: true,
                    });
                }
            }
        }

        None
    }

    // --- File search ---------------------------------------------------------

    pub(crate) fn parse_file_query(&self, q: &str) -> FileSpec {
        let low = tidy(q).to_lowercase();
        let mut spec = FileSpec::default();
        if low.is_empty() {
            return spec;
        }
        let tokens = tokenize(&low.replace('\'', ""));
        let tset: HashSet<&str> = tokens.iter().map(String::as_str).collect();

        let fkinds = self.registry.get("file_kinds");
        for k in [
            "pdf", "video", "image", "audio", "archive", "blend", "code", "doc",
        ] {
            if let Some(words) = fkinds
                .and_then(|fk| fk.get(k))
                .and_then(|s| s.get("words"))
                .and_then(Value::as_array)
            {
                if words
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|w| tset.contains(w))
                {
                    spec.file_kind = Some(k.to_string());
                    spec.has_constraint = true;
                    if k == "video" && (tset.contains("render") || tset.contains("renders")) {
                        spec.folder_hint = Some("renders".to_string());
                    }
                    break;
                }
            }
        }
        if tset.contains("markdown") || tset.contains("md") {
            spec.ext = Some("md".to_string());
            spec.file_kind = Some("doc".to_string());
            spec.has_constraint = true;
        }

        // Time / recency / unopened
        let has_neg_open = low.contains("haven't")
            || low.contains("havent")
            || low.contains("not opened")
            || low.contains("unused")
            || low.contains("older than");
        if has_word(&low, "today") {
            spec.newer_days = Some(1.5);
            spec.has_constraint = true;
        } else if has_word(&low, "yesterday") {
            spec.newer_days = Some(2.5);
            spec.older_days = Some(0.2);
            spec.has_constraint = true;
        } else if low.contains("this week")
            || low.contains("last week")
            || low.contains("past week")
        {
            spec.newer_days = Some(10.0);
            spec.has_constraint = true;
        } else if !has_neg_open
            && (low.contains("this month")
                || low.contains("last month")
                || low.contains("past month"))
        {
            spec.newer_days = Some(35.0);
            spec.has_constraint = true;
        }

        if has_neg_open {
            let days = if low.contains("year") {
                365.0
            } else if low.contains("month") {
                30.0
            } else if low.contains("week") {
                7.0
            } else {
                extract_first_int(&low).map(|n| n as f64).unwrap_or(30.0)
            };
            if low.contains("open") || low.contains("touch") || low.contains("use") {
                spec.unopened_days = Some(days);
            } else {
                spec.older_days = Some(days);
            }
            spec.has_constraint = true;
        } else if has_word(&low, "old") {
            spec.older_days = Some(30.0);
            spec.has_constraint = true;
        }

        // Size & sort
        if has_any_word(
            &low,
            &[
                "big", "large", "huge", "massive", "heavy", "biggest", "largest", "heaviest",
                "bigger",
            ],
        ) {
            spec.want_big = true;
            spec.has_constraint = true;
        }
        if has_any_word(
            &low,
            &[
                "small", "tiny", "little", "light", "smallest", "lightest", "smaller",
            ],
        ) {
            spec.want_small = true;
            spec.has_constraint = true;
        }
        if has_any_word(&low, &["newest", "latest", "recent"]) {
            spec.sort = Some("mtime".to_string());
            spec.dir = Some("desc".to_string());
            spec.has_constraint = true;
        } else if has_any_word(&low, &["oldest", "earliest"]) {
            spec.sort = Some("mtime".to_string());
            spec.dir = Some("asc".to_string());
            spec.has_constraint = true;
        } else if has_any_word(&low, &["biggest", "largest", "heaviest"])
            || low.contains("bigger first")
            || low.contains("by size")
        {
            spec.sort = Some("size".to_string());
            spec.dir = Some("desc".to_string());
            spec.has_constraint = true;
        } else if has_any_word(&low, &["smallest", "lightest"]) || low.contains("smaller first") {
            spec.sort = Some("size".to_string());
            spec.dir = Some("asc".to_string());
            spec.has_constraint = true;
        }

        // Remaining topic keywords
        let mut kind_words: HashSet<String> = HashSet::new();
        if let Some(obj) = fkinds.and_then(Value::as_object) {
            for (_, v) in obj {
                for w in v.get("words").and_then(Value::as_array).unwrap_or(&[]) {
                    if let Some(s) = w.as_str() {
                        kind_words.insert(s.to_lowercase());
                    }
                }
            }
        }
        let mut seen_kw = HashSet::new();
        for t in tokens {
            if t.len() >= 2
                && !FILE_STOP.contains(&t.as_str())
                && !kind_words.contains(&t)
                && !t.chars().all(|c| c.is_ascii_digit())
                && seen_kw.insert(t.clone())
            {
                spec.keywords.push(t);
            }
        }
        spec
    }

    pub(crate) fn search_files(
        &self,
        q: &str,
        limit: usize,
        override_sort: Option<(&str, &str)>,
        override_kind: Option<&str>,
    ) -> (Vec<FileHit>, usize) {
        let now = self.now_secs();
        let mut spec = self.parse_file_query(q);
        if let Some(k) = override_kind {
            spec.file_kind = Some(k.to_string());
            spec.has_constraint = true;
        }
        if let Some((s, d)) = override_sort {
            spec.sort = Some(s.to_string());
            spec.dir = Some(d.to_string());
            spec.has_constraint = true;
        }
        let fkinds = self.registry.get("file_kinds");
        let mut ext_to_kind: HashMap<String, String> = HashMap::new();
        if let Some(obj) = fkinds.and_then(Value::as_object) {
            for (k, v) in obj {
                for e in v.get("exts").and_then(Value::as_array).unwrap_or(&[]) {
                    if let Some(es) = e.as_str() {
                        ext_to_kind.insert(es.to_lowercase(), k.clone());
                    }
                }
            }
        }

        let mut scored: Vec<FileHit> = Vec::new();
        for rec in &self.files {
            let rec_kind = ext_to_kind
                .get(&rec.ext)
                .cloned()
                .unwrap_or_else(|| "other".to_string());
            if let Some(want_ext) = &spec.ext {
                if &rec.ext != want_ext {
                    continue;
                }
            }
            if let Some(want_k) = &spec.file_kind {
                let allowed: Vec<&str> = fkinds
                    .and_then(|f| f.get(want_k))
                    .and_then(|s| s.get("exts"))
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                if !allowed.contains(&rec.ext.as_str()) && &rec_kind != want_k {
                    continue;
                }
            }
            if let Some(min_b) = spec.min_bytes {
                if rec.size < min_b {
                    continue;
                }
            }
            if let Some(max_b) = spec.max_bytes {
                if rec.size > max_b {
                    continue;
                }
            }
            let age_days = ((now - rec.mtime) / 86400.0).max(0.0);
            let unopen_days = ((now - rec.atime) / 86400.0).max(0.0);
            if let Some(nd) = spec.newer_days {
                if age_days > nd {
                    continue;
                }
            }
            if let Some(od) = spec.older_days {
                if age_days < od {
                    continue;
                }
            }
            if let Some(ud) = spec.unopened_days {
                if unopen_days < ud {
                    continue;
                }
            }

            let parent = Path::new(&rec.path)
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("");
            let hay = format!("{} {} {}", rec.name, rec.folder, parent).to_lowercase();
            let name_low = rec.name.to_lowercase();
            let (kw_score, name_bonus) = if !spec.keywords.is_empty() {
                let matched = spec
                    .keywords
                    .iter()
                    .filter(|kw| hay.contains(kw.as_str()))
                    .count();
                if matched == 0 {
                    continue;
                }
                let nb: f64 = spec
                    .keywords
                    .iter()
                    .filter(|kw| name_low.contains(kw.as_str()))
                    .count() as f64
                    * 0.35;
                (matched as f64 / spec.keywords.len() as f64, nb)
            } else if spec.has_constraint {
                (0.5, 0.0)
            } else {
                continue;
            };

            let mut score = 1.0 + kw_score * 2.0 + name_bonus;
            if let Some(fh) = &spec.folder_hint {
                if hay.contains(fh.as_str()) {
                    score += 1.2;
                }
            }
            if spec.want_big {
                if rec.size >= 50_000_000 {
                    score += 1.0 + (rec.size as f64 / 2_000_000_000.0).min(2.0);
                } else {
                    score -= 0.4;
                }
            }
            if spec.want_small {
                if rec.size <= 2_000_000 {
                    score += 1.2 + (0.5 - rec.size as f64 / 4_000_000.0).max(0.0);
                } else {
                    score -= 0.6;
                }
            }
            if spec.unopened_days.is_some() {
                score += (unopen_days / 60.0).min(1.0);
            }
            if let Some(nd) = spec.newer_days {
                score += (1.0 - age_days / nd.max(1.0)).max(0.0);
            }

            let size_text = human_size(rec.size);
            let age_text = human_age(rec.mtime, now);
            let detail = format!("{} · {size_text} · {age_text}", rec.folder);
            scored.push(FileHit {
                name: rec.name.clone(),
                path: rec.path.clone(),
                folder: rec.folder.clone(),
                size: rec.size,
                detail,
                score,
            });
        }

        let sort_by = spec.sort.as_deref();
        let asc = spec.dir.as_deref() == Some("asc");
        match sort_by {
            Some("size") => scored.sort_by(|a, b| {
                let ord = a.size.cmp(&b.size);
                if asc { ord } else { ord.reverse() }.then_with(|| b.score.total_cmp(&a.score))
            }),
            Some("mtime") => {
                let mtimes: HashMap<&str, f64> = self
                    .files
                    .iter()
                    .map(|f| (f.path.as_str(), f.mtime))
                    .collect();
                scored.sort_by(|a, b| {
                    let ma = mtimes.get(a.path.as_str()).copied().unwrap_or(0.0);
                    let mb = mtimes.get(b.path.as_str()).copied().unwrap_or(0.0);
                    let ord = ma.total_cmp(&mb);
                    if asc {
                        ord
                    } else {
                        ord.reverse()
                    }
                });
            }
            _ if spec.want_big => scored.sort_by(|a, b| {
                b.score
                    .total_cmp(&a.score)
                    .then_with(|| b.size.cmp(&a.size))
            }),
            _ if spec.want_small => scored.sort_by(|a, b| {
                b.score
                    .total_cmp(&a.score)
                    .then_with(|| a.size.cmp(&b.size))
            }),
            _ => scored.sort_by(|a, b| b.score.total_cmp(&a.score)),
        }

        let total = scored.len();
        scored.truncate(limit);
        (scored, total)
    }

    // --- Execution & Undo ----------------------------------------------------

    fn screen_is_off(&self) -> bool {
        if let Some(ov) = self.screen_off_override {
            return ov;
        }
        if self.dry_run {
            return false;
        }
        // Check GNOME/Mutter PowerSaveMode (1..=3 = standby/suspend/off) without waking it
        let out = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.gnome.Mutter.DisplayConfig",
                "--object-path",
                "/org/gnome/Mutter/DisplayConfig",
                "--method",
                "org.freedesktop.DBus.Properties.Get",
                "org.gnome.Mutter.DisplayConfig",
                "PowerSaveMode",
            ])
            .output();
        if let Ok(res) = out {
            if res.status.success() {
                let s = String::from_utf8_lossy(&res.stdout);
                if let Some(mode) = parse_gvariant_int(&s) {
                    return (1..=3).contains(&mode);
                }
            }
        }
        // Fallback on Hyprland: check dpmsStatus
        if let Ok(res) = Command::new("hyprctl").args(["monitors", "-j"]).output() {
            if res.status.success() {
                let s = String::from_utf8_lossy(&res.stdout);
                if s.contains("\"dpmsStatus\": false") || s.contains("\"dpmsStatus\":false") {
                    return true;
                }
            }
        }
        false
    }

    fn run_cmd(&self, prog: &str, args: &[&str]) -> Result<String, String> {
        if self.dry_run {
            return Ok(String::new());
        }
        let out = Command::new(prog)
            .args(args)
            .output()
            .map_err(|e| format!("{prog} could not run: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let msg = err.lines().last().unwrap_or("command failed").trim();
            return Err(format!("{prog}: {msg}"));
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }

    /// Executes a plain-words query directly (never executes destructive file ops).
    pub fn run_query(&mut self, query: &str, apps: &[App]) -> Value {
        self.ensure_files();
        let Some(intent) = self.parse_intent(query, apps) else {
            return json::obj([
                ("ok", Value::Bool(false)),
                ("kind", Value::from("none")),
                ("summary", Value::from("No matching direct action")),
                ("context", self.context_json()),
            ]);
        };
        match intent {
            Intent::Confirm {
                summary,
                detail,
                files,
            } => {
                let arr: Vec<Value> = files
                    .iter()
                    .map(|f| {
                        json::obj([
                            ("name", Value::from(f.name.as_str())),
                            ("path", Value::from(f.path.as_str())),
                            ("detail", Value::from(f.detail.as_str())),
                        ])
                    })
                    .collect();
                json::obj([
                    ("ok", Value::Bool(false)),
                    ("kind", Value::from("confirm")),
                    ("confirm_required", Value::Bool(true)),
                    ("executed", Value::Bool(false)),
                    ("summary", Value::from(summary)),
                    ("detail", Value::from(detail)),
                    ("files", Value::Arr(arr)),
                    ("context", self.context_json()),
                ])
            }
            Intent::Undo { .. } => self.undo_last(),
            Intent::Action {
                action_id,
                label,
                icon,
                direction,
                step,
                target_value,
                params,
                followup,
                app_label,
                undoable,
            } => self.execute_action(
                &action_id,
                &label,
                &icon,
                direction.as_deref(),
                step,
                target_value,
                &params,
                followup.as_deref(),
                app_label.as_deref(),
                undoable,
            ),
            Intent::Files { hits, total } => {
                let arr: Vec<Value> = hits
                    .iter()
                    .map(|f| {
                        json::obj([
                            ("name", Value::from(f.name.as_str())),
                            ("path", Value::from(f.path.as_str())),
                            ("detail", Value::from(f.detail.as_str())),
                        ])
                    })
                    .collect();
                json::obj([
                    ("ok", Value::Bool(true)),
                    ("kind", Value::from("file")),
                    ("total", Value::Num(total as f64)),
                    ("files", Value::Arr(arr)),
                    ("context", self.context_json()),
                ])
            }
            Intent::Apps { apps: hits } => {
                let arr: Vec<Value> = hits
                    .iter()
                    .map(|(k, l, t, _)| {
                        json::obj([
                            ("key", Value::from(k.as_str())),
                            ("label", Value::from(l.as_str())),
                            ("tagline", Value::from(t.as_str())),
                        ])
                    })
                    .collect();
                json::obj([
                    ("ok", Value::Bool(true)),
                    ("kind", Value::from("app")),
                    ("apps", Value::Arr(arr)),
                    ("context", self.context_json()),
                ])
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_action(
        &mut self,
        aid: &str,
        label: &str,
        icon: &str,
        direction: Option<&str>,
        step: Option<i64>,
        target_value: Option<Value>,
        params: &[(String, Value)],
        followup: Option<&str>,
        app_label: Option<&str>,
        undoable: bool,
    ) -> Value {
        let guard = self
            .action_spec(aid)
            .and_then(|s| s.str_of("screen_guard"))
            .unwrap_or("")
            .to_string();
        if !guard.is_empty() && self.screen_is_off() {
            return json::obj([
                ("ok", Value::Bool(false)),
                ("kind", Value::from("action")),
                ("action_id", Value::from(aid)),
                ("executed", Value::Bool(false)),
                ("blocked_by_screen_guard", Value::Bool(true)),
                (
                    "summary",
                    Value::from(format!(
                        "Skipped {label}: laptop screen is off (PowerSaveMode 3)"
                    )),
                ),
                ("context", self.context_json()),
            ]);
        }

        let kind = self
            .action_spec(aid)
            .and_then(|s| s.str_of("kind"))
            .unwrap_or("setting")
            .to_string();
        let hint = self
            .action_spec(aid)
            .and_then(|s| s.str_of("follow_up_hint"))
            .unwrap_or("more, less or undo")
            .to_string();

        let mut dir_used = direction.map(String::from);
        let mut ui_effect: Vec<(String, Value)> = Vec::new();
        let (before, after, summary): (Value, Value, String) = match aid {
            "brightness" => {
                if !self.dry_run {
                    if let Ok(out) = self.run_cmd("brightnessctl", &["-m", "-c", "backlight"]) {
                        if let Some(pct) = parse_brightness_csv(&out) {
                            self.sys.brightness = pct;
                        }
                    }
                }
                let prev = self.sys.brightness;
                let next = if let Some(Value::Num(v)) = target_value {
                    let n = (v.round() as i64).clamp(5, 100);
                    dir_used = Some(if n < prev { "down" } else { "up" }.to_string());
                    n
                } else {
                    let st = step.unwrap_or(15);
                    let delta = if direction == Some("down") { -st } else { st };
                    (prev + delta).clamp(5, 100)
                };
                let arg = format!("{next}%");
                if let Err(e) =
                    self.run_cmd("brightnessctl", &["-q", "-c", "backlight", "set", &arg])
                {
                    return self.err_json(aid, label, &e);
                }
                self.sys.brightness = next;
                (
                    Value::Num(prev as f64),
                    Value::Num(next as f64),
                    format!("Brightness {prev}% → {next}%"),
                )
            }
            "volume" => {
                if !self.dry_run {
                    if let Ok(out) = self.run_cmd("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"])
                    {
                        if let Some((vol, on)) = parse_wpctl_volume(&out) {
                            self.sys.volume = vol;
                            self.sys.volume_on = on;
                        }
                    }
                }
                if let Some(Value::Bool(on)) = target_value {
                    let prev = self.sys.volume_on;
                    let arg = if on { "0" } else { "1" };
                    if let Err(e) =
                        self.run_cmd("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", arg])
                    {
                        return self.err_json(aid, label, &e);
                    }
                    self.sys.volume_on = on;
                    let msg = if on {
                        format!("Volume unmuted ({}%)", self.sys.volume)
                    } else {
                        "Volume muted".to_string()
                    };
                    (Value::Bool(prev), Value::Bool(on), msg)
                } else {
                    let prev = self.sys.volume;
                    let next = if let Some(Value::Num(v)) = target_value {
                        let n = (v.round() as i64).clamp(0, 100);
                        dir_used = Some(if n < prev { "down" } else { "up" }.to_string());
                        n
                    } else {
                        let st = step.unwrap_or(10);
                        let delta = if direction == Some("down") { -st } else { st };
                        (prev + delta).clamp(0, 100)
                    };
                    let arg = format!("{next}%");
                    if let Err(e) = self.run_cmd(
                        "wpctl",
                        &["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", &arg],
                    ) {
                        return self.err_json(aid, label, &e);
                    }
                    self.sys.volume = next;
                    self.sys.volume_on = true;
                    (
                        Value::Num(prev as f64),
                        Value::Num(next as f64),
                        format!("Volume {prev}% → {next}%"),
                    )
                }
            }
            "night_light" => {
                if !self.dry_run {
                    if let Ok(out) = self.run_cmd(
                        "gsettings",
                        &[
                            "get",
                            "org.gnome.settings-daemon.plugins.color",
                            "night-light-enabled",
                        ],
                    ) {
                        self.sys.night_light = out.contains("true");
                    }
                }
                let prev = self.sys.night_light;
                let next = target_value.as_ref() == Some(&Value::Bool(true));
                let arg = if next { "true" } else { "false" };
                if let Err(e) = self.run_cmd(
                    "gsettings",
                    &[
                        "set",
                        "org.gnome.settings-daemon.plugins.color",
                        "night-light-enabled",
                        arg,
                    ],
                ) {
                    return self.err_json(aid, label, &e);
                }
                self.sys.night_light = next;
                (
                    Value::Bool(prev),
                    Value::Bool(next),
                    format!("Night light turned {}", if next { "on" } else { "off" }),
                )
            }
            "wifi" => {
                if !self.dry_run {
                    if let Ok(out) = self.run_cmd("nmcli", &["-t", "radio", "wifi"]) {
                        self.sys.wifi = out.trim().starts_with("enabled");
                    }
                }
                let prev = self.sys.wifi;
                let next = target_value.as_ref() == Some(&Value::Bool(true));
                let arg = if next { "on" } else { "off" };
                if let Err(e) = self.run_cmd("nmcli", &["radio", "wifi", arg]) {
                    return self.err_json(aid, label, &e);
                }
                self.sys.wifi = next;
                (
                    Value::Bool(prev),
                    Value::Bool(next),
                    format!("Wi-Fi turned {}", if next { "on" } else { "off" }),
                )
            }
            "bluetooth" => {
                if !self.dry_run {
                    if let Ok(out) = self.run_cmd("bluetoothctl", &["show"]) {
                        self.sys.bluetooth = out.contains("Powered: yes");
                    }
                }
                let prev = self.sys.bluetooth;
                let next = target_value.as_ref() == Some(&Value::Bool(true));
                let arg = if next { "on" } else { "off" };
                if let Err(e) = self.run_cmd("bluetoothctl", &["power", arg]) {
                    return self.err_json(aid, label, &e);
                }
                self.sys.bluetooth = next;
                (
                    Value::Bool(prev),
                    Value::Bool(next),
                    format!("Bluetooth turned {}", if next { "on" } else { "off" }),
                )
            }
            "dnd" => {
                if !self.dry_run {
                    if let Ok(out) = self.run_cmd(
                        "gsettings",
                        &["get", "org.gnome.desktop.notifications", "show-banners"],
                    ) {
                        self.sys.dnd = out.contains("false");
                    }
                }
                let prev = self.sys.dnd;
                let next = target_value.as_ref() == Some(&Value::Bool(true));
                // GNOME show-banners is inverted relative to DND
                let arg = if next { "false" } else { "true" };
                if let Err(e) = self.run_cmd(
                    "gsettings",
                    &[
                        "set",
                        "org.gnome.desktop.notifications",
                        "show-banners",
                        arg,
                    ],
                ) {
                    return self.err_json(aid, label, &e);
                }
                self.sys.dnd = next;
                (
                    Value::Bool(prev),
                    Value::Bool(next),
                    format!("Do not disturb turned {}", if next { "on" } else { "off" }),
                )
            }
            "mic" => {
                if !self.dry_run {
                    if let Ok(out) =
                        self.run_cmd("wpctl", &["get-volume", "@DEFAULT_AUDIO_SOURCE@"])
                    {
                        self.sys.mic = !out.contains("MUTED");
                    }
                }
                let prev = self.sys.mic;
                let next = target_value.as_ref() == Some(&Value::Bool(true));
                let arg = if next { "0" } else { "1" };
                if let Err(e) = self.run_cmd("wpctl", &["set-mute", "@DEFAULT_AUDIO_SOURCE@", arg])
                {
                    return self.err_json(aid, label, &e);
                }
                self.sys.mic = next;
                (
                    Value::Bool(prev),
                    Value::Bool(next),
                    format!("Microphone {}", if next { "unmuted" } else { "muted" }),
                )
            }
            "airplane" => {
                let prev = self.sys.airplane;
                let next = target_value.as_ref() == Some(&Value::Bool(true));
                let arg = if next { "block" } else { "unblock" };
                if let Err(e) = self.run_cmd("rfkill", &[arg, "all"]) {
                    return self.err_json(aid, label, &e);
                }
                self.sys.airplane = next;
                (
                    Value::Bool(prev),
                    Value::Bool(next),
                    format!("Airplane mode turned {}", if next { "on" } else { "off" }),
                )
            }
            "power_mode" => {
                if !self.dry_run {
                    if let Ok(out) = self.run_cmd("powerprofilesctl", &["get"]) {
                        let cur = out.trim();
                        self.sys.power_mode = match cur {
                            "power-saver" => "quiet".to_string(),
                            "performance" => "performance".to_string(),
                            _ => "balanced".to_string(),
                        };
                    }
                }
                let prev = self.sys.power_mode.clone();
                let next = target_value
                    .as_ref()
                    .and_then(Value::as_str)
                    .unwrap_or("balanced")
                    .to_string();
                let profile = match next.as_str() {
                    "quiet" => "power-saver",
                    "performance" => "performance",
                    _ => "balanced",
                };
                if let Err(e) = self.run_cmd("powerprofilesctl", &["set", profile]) {
                    return self.err_json(aid, label, &e);
                }
                self.sys.power_mode = next.clone();
                (
                    Value::from(prev),
                    Value::from(next.as_str()),
                    format!("Power mode set to {next}"),
                )
            }
            "morning_brief" => {
                let unit = self
                    .action_spec(aid)
                    .and_then(|s| s.str_of("unit_name"))
                    .unwrap_or("forge-morning-brief.timer")
                    .to_string();
                if !self.dry_run {
                    if let Ok(out) = self.run_cmd("systemctl", &["--user", "is-enabled", &unit]) {
                        self.sys.morning_brief = out.contains("enabled");
                    }
                }
                let prev = self.sys.morning_brief;
                let next = target_value.as_ref() == Some(&Value::Bool(true));
                let verb = if next { "enable" } else { "disable" };
                if let Err(e) = self.run_cmd("systemctl", &["--user", verb, "--now", &unit]) {
                    return self.err_json(aid, label, &e);
                }
                self.sys.morning_brief = next;
                (
                    Value::Bool(prev),
                    Value::Bool(next),
                    format!("Morning brief turned {}", if next { "on" } else { "off" }),
                )
            }
            "window_move_workspace" | "workspace_switch" => {
                if !self.dry_run {
                    if let Ok(out) = self.run_cmd("hyprctl", &["-j", "activeworkspace"]) {
                        if let Ok(v) = json::parse(&out) {
                            if let Some(id) = v.get("id").and_then(Value::as_f64) {
                                self.sys.workspace = (id.round() as i64).clamp(1, 10);
                            }
                        }
                    }
                }
                let prev = self.sys.workspace;
                let next = if let Some(Value::Num(n)) = target_value {
                    (n.round() as i64).clamp(1, 10)
                } else {
                    let delta = if direction == Some("down") { -1 } else { 1 };
                    (prev + delta).clamp(1, 10)
                };
                let dispatch = if aid == "window_move_workspace" {
                    "movetoworkspace"
                } else {
                    "workspace"
                };
                let arg = next.to_string();
                if let Err(e) = self.run_cmd("hyprctl", &["dispatch", dispatch, &arg]) {
                    return self.err_json(aid, label, &e);
                }
                self.sys.workspace = next;
                let verb = if aid == "window_move_workspace" {
                    "Moved window to"
                } else {
                    "Switched to"
                };
                (
                    Value::Num(prev as f64),
                    Value::Num(next as f64),
                    format!("{verb} workspace {next}"),
                )
            }
            "window_fullscreen" => {
                let prev = self.sys.fullscreen;
                let next = target_value.as_ref() == Some(&Value::Bool(true));
                if let Err(e) = self.run_cmd("hyprctl", &["dispatch", "fullscreen", "1"]) {
                    return self.err_json(aid, label, &e);
                }
                self.sys.fullscreen = next;
                (
                    Value::Bool(prev),
                    Value::Bool(next),
                    if next {
                        "Fullscreen on".to_string()
                    } else {
                        "Exited fullscreen".to_string()
                    },
                )
            }
            "timer" => {
                if followup.is_some() && !self.sys.timers.is_empty() {
                    let prev = *self.sys.timers.last().unwrap_or(&300);
                    let st = step.unwrap_or(60);
                    let delta = if direction == Some("down") { -st } else { st };
                    let next = (prev + delta).max(30);
                    if let Some(last) = self.sys.timers.last_mut() {
                        *last = next;
                    }
                    ui_effect.push(("timer_seconds".to_string(), Value::Num(next as f64)));
                    (
                        Value::Num(prev as f64),
                        Value::Num(next as f64),
                        format!("Timer updated to {}", fmt_duration(next)),
                    )
                } else {
                    let secs = target_value
                        .as_ref()
                        .and_then(Value::as_f64)
                        .map(|n| n as i64)
                        .unwrap_or(300);
                    self.sys.timers.push(secs);
                    ui_effect.push(("timer_seconds".to_string(), Value::Num(secs as f64)));
                    (
                        Value::Null,
                        Value::Num(secs as f64),
                        format!("Started {} timer", fmt_duration(secs)),
                    )
                }
            }
            "theme_mode" => {
                let prev = self.sys.theme_mode.clone();
                let next = target_value
                    .as_ref()
                    .and_then(Value::as_str)
                    .unwrap_or("dark")
                    .to_string();
                self.sys.theme_mode = next.clone();
                ui_effect.push(("setting".to_string(), Value::from("look.mode")));
                ui_effect.push(("value".to_string(), Value::from(next.as_str())));
                (
                    Value::from(prev),
                    Value::from(next.as_str()),
                    format!("Colour mode set to {next}"),
                )
            }
            "text_size" => {
                let prev = self.sys.text_size;
                let steps = [100_i64, 112, 125, 150];
                let idx = steps.iter().position(|&v| v == prev).unwrap_or(0);
                let next_idx = if direction == Some("down") {
                    idx.saturating_sub(1)
                } else {
                    (idx + 1).min(steps.len() - 1)
                };
                let next = steps[next_idx];
                self.sys.text_size = next;
                ui_effect.push(("setting".to_string(), Value::from("look.text")));
                ui_effect.push(("value".to_string(), Value::from(next.to_string())));
                (
                    Value::from(prev.to_string()),
                    Value::from(next.to_string()),
                    format!("Text size {prev}% → {next}%"),
                )
            }
            "animations" => {
                let prev = self.sys.animations;
                let next = target_value.as_ref() == Some(&Value::Bool(true));
                self.sys.animations = next;
                let motion_val = if next { "system" } else { "off" };
                ui_effect.push(("setting".to_string(), Value::from("look.motion")));
                ui_effect.push(("value".to_string(), Value::from(motion_val)));
                (
                    Value::Bool(prev),
                    Value::Bool(next),
                    format!("Motion set to {motion_val}"),
                )
            }
            "close_app" => {
                let key = target_value
                    .as_ref()
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let lbl = app_label.unwrap_or(&key);
                ui_effect.push(("close_app".to_string(), Value::from(key.as_str())));
                (
                    Value::from("open"),
                    Value::from("closed"),
                    format!("Closed {lbl}"),
                )
            }
            "file_sort" => {
                let prev = json::obj([
                    ("sort", Value::from(self.sys.file_sort.as_str())),
                    ("dir", Value::from(self.sys.file_dir.as_str())),
                ]);
                let sort = params
                    .iter()
                    .find(|(k, _)| k == "sort")
                    .and_then(|(_, v)| v.as_str())
                    .unwrap_or("mtime")
                    .to_string();
                let dir = params
                    .iter()
                    .find(|(k, _)| k == "dir")
                    .and_then(|(_, v)| v.as_str())
                    .unwrap_or("desc")
                    .to_string();
                self.sys.file_sort = sort.clone();
                self.sys.file_dir = dir.clone();
                let after = json::obj([
                    ("sort", Value::from(sort.as_str())),
                    ("dir", Value::from(dir.as_str())),
                ]);
                let desc = match (sort.as_str(), dir.as_str()) {
                    ("mtime", "desc") => "newest first",
                    ("mtime", "asc") => "oldest first",
                    ("size", "desc") => "largest first",
                    ("size", "asc") => "smallest first",
                    _ => "name A–Z",
                };
                ui_effect.push(("file_sort".to_string(), after.clone()));
                (prev, after, format!("Sorted files by {desc}"))
            }
            "file_filter" => {
                let prev = self
                    .sys
                    .file_kind
                    .clone()
                    .map(Value::from)
                    .unwrap_or(Value::Null);
                let fk = params
                    .iter()
                    .find(|(k, _)| k == "file_kind")
                    .and_then(|(_, v)| v.as_str())
                    .map(String::from);
                self.sys.file_kind = fk.clone();
                let after = fk.clone().map(Value::from).unwrap_or(Value::Null);
                let msg = match fk {
                    Some(ref k) => format!("Showing only {k} files"),
                    None => "Cleared file filter".to_string(),
                };
                ui_effect.push(("file_filter".to_string(), after.clone()));
                (prev, after, msg)
            }
            _ => return self.err_json(aid, label, "unsupported action"),
        };

        let entry = HistoryEntry {
            action_id: aid.to_string(),
            kind,
            label: label.to_string(),
            icon: icon.to_string(),
            before: before.clone(),
            after: after.clone(),
            direction: dir_used.clone(),
            step,
            summary: summary.clone(),
            hint,
            app_key: if aid == "close_app" {
                target_value
                    .as_ref()
                    .and_then(Value::as_str)
                    .map(String::from)
            } else {
                None
            },
            at_secs: self.now_secs(),
        };
        self.history.push(entry.clone());
        if self.history.len() > HISTORY_LIMIT {
            self.history.remove(0);
        }
        self.last_context = Some(entry);

        let mut resp = json::obj([
            ("ok", Value::Bool(true)),
            ("kind", Value::from("action")),
            ("action_id", Value::from(aid)),
            ("label", Value::from(label)),
            ("executed", Value::Bool(true)),
            ("undoable", Value::Bool(undoable)),
            ("before", before),
            ("after", after),
            ("summary", Value::from(summary)),
            ("ui_effect", Value::Obj(ui_effect)),
            ("context", self.context_json()),
        ]);
        if let Some(d) = dir_used {
            resp.set("direction", Value::from(d));
        }
        if let Some(tv) = target_value {
            resp.set("target_value", tv);
        }
        if !params.is_empty() {
            resp.set("params", Value::Obj(params.to_vec()));
        }
        resp
    }

    /// Undoes the most recent executed NL action.
    pub fn undo_last(&mut self) -> Value {
        let Some(peek) = self.history.last() else {
            return json::obj([
                ("ok", Value::Bool(false)),
                ("kind", Value::from("undo")),
                ("undone_action", Value::Null),
                ("summary", Value::from("Nothing to undo")),
                ("context", self.context_json()),
            ]);
        };
        let guard = self
            .action_spec(&peek.action_id)
            .and_then(|s| s.str_of("screen_guard"))
            .unwrap_or("")
            .to_string();
        if !guard.is_empty() && self.screen_is_off() {
            return json::obj([
                ("ok", Value::Bool(false)),
                ("kind", Value::from("undo")),
                ("blocked_by_screen_guard", Value::Bool(true)),
                ("undone_action", Value::Null),
                (
                    "summary",
                    Value::from(format!(
                        "Skipped undo of {}: laptop screen is off (PowerSaveMode 3)",
                        peek.label
                    )),
                ),
                ("context", self.context_json()),
            ]);
        }
        let Some(last) = self.history.pop() else {
            return json::obj([
                ("ok", Value::Bool(false)),
                ("kind", Value::from("undo")),
                ("undone_action", Value::Null),
                ("summary", Value::from("Nothing to undo")),
                ("context", self.context_json()),
            ]);
        };
        let mut ui_effect: Vec<(String, Value)> = Vec::new();
        match last.action_id.as_str() {
            "brightness" => {
                if let Some(v) = last.before.as_f64() {
                    let prev = v.round() as i64;
                    let arg = format!("{prev}%");
                    let _ = self.run_cmd("brightnessctl", &["-q", "-c", "backlight", "set", &arg]);
                    self.sys.brightness = prev;
                }
            }
            "volume" => match last.before {
                Value::Bool(on) => {
                    let _ = self.run_cmd(
                        "wpctl",
                        &[
                            "set-mute",
                            "@DEFAULT_AUDIO_SINK@",
                            if on { "0" } else { "1" },
                        ],
                    );
                    self.sys.volume_on = on;
                }
                Value::Num(v) => {
                    let prev = v.round() as i64;
                    let arg = format!("{prev}%");
                    let _ = self.run_cmd(
                        "wpctl",
                        &["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", &arg],
                    );
                    self.sys.volume = prev;
                }
                _ => {}
            },
            "night_light" => {
                let on = last.before == Value::Bool(true);
                let _ = self.run_cmd(
                    "gsettings",
                    &[
                        "set",
                        "org.gnome.settings-daemon.plugins.color",
                        "night-light-enabled",
                        if on { "true" } else { "false" },
                    ],
                );
                self.sys.night_light = on;
            }
            "wifi" => {
                let on = last.before == Value::Bool(true);
                let _ = self.run_cmd("nmcli", &["radio", "wifi", if on { "on" } else { "off" }]);
                self.sys.wifi = on;
            }
            "bluetooth" => {
                let on = last.before == Value::Bool(true);
                let _ = self.run_cmd("bluetoothctl", &["power", if on { "on" } else { "off" }]);
                self.sys.bluetooth = on;
            }
            "dnd" => {
                let on = last.before == Value::Bool(true);
                let _ = self.run_cmd(
                    "gsettings",
                    &[
                        "set",
                        "org.gnome.desktop.notifications",
                        "show-banners",
                        if on { "false" } else { "true" },
                    ],
                );
                self.sys.dnd = on;
            }
            "mic" => {
                let on = last.before == Value::Bool(true);
                let _ = self.run_cmd(
                    "wpctl",
                    &[
                        "set-mute",
                        "@DEFAULT_AUDIO_SOURCE@",
                        if on { "0" } else { "1" },
                    ],
                );
                self.sys.mic = on;
            }
            "airplane" => {
                let on = last.before == Value::Bool(true);
                let _ = self.run_cmd("rfkill", &[if on { "block" } else { "unblock" }, "all"]);
                self.sys.airplane = on;
            }
            "power_mode" => {
                if let Some(m) = last.before.as_str() {
                    let profile = match m {
                        "quiet" => "power-saver",
                        "performance" => "performance",
                        _ => "balanced",
                    };
                    let _ = self.run_cmd("powerprofilesctl", &["set", profile]);
                    self.sys.power_mode = m.to_string();
                }
            }
            "morning_brief" => {
                let on = last.before == Value::Bool(true);
                let _ = self.run_cmd(
                    "systemctl",
                    &[
                        "--user",
                        if on { "enable" } else { "disable" },
                        "--now",
                        "forge-morning-brief.timer",
                    ],
                );
                self.sys.morning_brief = on;
            }
            "window_move_workspace" | "workspace_switch" => {
                if let Some(v) = last.before.as_f64() {
                    let prev = v.round() as i64;
                    let arg = prev.to_string();
                    let dispatch = if last.action_id == "window_move_workspace" {
                        "movetoworkspace"
                    } else {
                        "workspace"
                    };
                    let _ = self.run_cmd("hyprctl", &["dispatch", dispatch, &arg]);
                    self.sys.workspace = prev;
                }
            }
            "window_fullscreen" => {
                let on = last.before == Value::Bool(true);
                let _ = self.run_cmd("hyprctl", &["dispatch", "fullscreen", "1"]);
                self.sys.fullscreen = on;
            }
            "timer" => {
                if last.before == Value::Null {
                    self.sys.timers.pop();
                    ui_effect.push(("cancel_timer".to_string(), Value::Bool(true)));
                } else if let Some(v) = last.before.as_f64() {
                    if let Some(t) = self.sys.timers.last_mut() {
                        *t = v.round() as i64;
                    }
                }
            }
            "theme_mode" => {
                if let Some(m) = last.before.as_str() {
                    self.sys.theme_mode = m.to_string();
                    ui_effect.push(("setting".to_string(), Value::from("look.mode")));
                    ui_effect.push(("value".to_string(), Value::from(m)));
                }
            }
            "text_size" => {
                let prev_str = last
                    .before
                    .as_str()
                    .map(String::from)
                    .or_else(|| last.before.as_f64().map(|v| (v.round() as i64).to_string()));
                if let Some(s) = prev_str {
                    if let Ok(p) = s.parse::<i64>() {
                        self.sys.text_size = p;
                    }
                    ui_effect.push(("setting".to_string(), Value::from("look.text")));
                    ui_effect.push(("value".to_string(), Value::from(s)));
                }
            }
            "animations" => {
                let on = last.before == Value::Bool(true);
                self.sys.animations = on;
                ui_effect.push(("setting".to_string(), Value::from("look.motion")));
                ui_effect.push((
                    "value".to_string(),
                    Value::from(if on { "system" } else { "off" }),
                ));
            }
            "close_app" => {
                if let Some(k) = last.app_key.as_deref() {
                    ui_effect.push(("open_app".to_string(), Value::from(k)));
                }
            }
            "file_sort" => {
                if let Some(s) = last.before.str_of("sort") {
                    self.sys.file_sort = s.to_string();
                }
                if let Some(d) = last.before.str_of("dir") {
                    self.sys.file_dir = d.to_string();
                }
                ui_effect.push(("file_sort".to_string(), last.before.clone()));
            }
            "file_filter" => {
                self.sys.file_kind = last.before.as_str().map(String::from);
                ui_effect.push(("file_filter".to_string(), last.before.clone()));
            }
            _ => {}
        }
        self.last_context = self.history.last().cloned();
        json::obj([
            ("ok", Value::Bool(true)),
            ("kind", Value::from("undo")),
            ("undone_action", Value::from(last.action_id.as_str())),
            (
                "summary",
                Value::from(format!("Undid {} ({})", last.label, last.summary)),
            ),
            ("ui_effect", Value::Obj(ui_effect)),
            ("context", self.context_json()),
        ])
    }

    fn err_json(&self, aid: &str, label: &str, err: &str) -> Value {
        json::obj([
            ("ok", Value::Bool(false)),
            ("kind", Value::from("action")),
            ("action_id", Value::from(aid)),
            ("executed", Value::Bool(false)),
            ("error", Value::from(err)),
            (
                "summary",
                Value::from(format!("Could not run {label}: {err}")),
            ),
            ("context", self.context_json()),
        ])
    }
}

// --- Pure helpers ------------------------------------------------------------

/// Normalises whitespace and curly apostrophes.
pub fn tidy(s: &str) -> String {
    s.trim()
        .replace(['\u{2019}', '\u{2018}'], "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn tokenize(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            cur.push(ch.to_ascii_lowercase());
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn has_word(hay: &str, word: &str) -> bool {
    tokenize(hay).iter().any(|t| t == word)
}

fn has_any_word(hay: &str, words: &[&str]) -> bool {
    let toks = tokenize(hay);
    words.iter().any(|w| toks.iter().any(|t| t == w))
}

fn has_phrase(hay: &str, phrase: &str) -> bool {
    if !phrase.contains(' ') {
        return has_word(hay, phrase);
    }
    let norm = tokenize(hay).join(" ");
    let needle = tokenize(phrase).join(" ");
    if needle.is_empty() {
        return false;
    }
    norm == needle
        || norm.starts_with(&format!("{needle} "))
        || norm.ends_with(&format!(" {needle}"))
        || norm.contains(&format!(" {needle} "))
}

fn extract_percent(low: &str) -> Option<i64> {
    for tok in low.split_whitespace() {
        let clean = tok.trim_end_matches('%');
        if let Ok(n) = clean.parse::<i64>() {
            if (0..=100).contains(&n) {
                return Some(n);
            }
        }
    }
    None
}

fn extract_first_int(low: &str) -> Option<i64> {
    for tok in tokenize(low) {
        if let Ok(n) = tok.parse::<i64>() {
            return Some(n);
        }
    }
    None
}

fn parse_timer_seconds(low: &str) -> Option<i64> {
    if low.contains("half an hour") || low.contains("half a hour") {
        return Some(1800);
    }
    let toks = tokenize(low);
    let mut total = 0_i64;
    for i in 0..toks.len() {
        let num = toks[i]
            .parse::<i64>()
            .ok()
            .or_else(|| match toks[i].as_str() {
                "a" | "an" | "one" => Some(1),
                "two" => Some(2),
                "three" => Some(3),
                "four" => Some(4),
                "five" => Some(5),
                "ten" => Some(10),
                "fifteen" => Some(15),
                "twenty" => Some(20),
                "thirty" => Some(30),
                _ => None,
            });
        if let Some(n) = num {
            if let Some(u) = toks.get(i + 1) {
                let mult = if u.starts_with("hour") || u == "hr" || u == "hrs" || u == "h" {
                    3600
                } else if u.starts_with("min") || u == "m" {
                    60
                } else if u.starts_with("sec") || u == "s" {
                    1
                } else {
                    0
                };
                if mult > 0 {
                    total += n * mult;
                }
            }
        }
    }
    (total > 0).then_some(total)
}

fn parse_gvariant_int(text: &str) -> Option<i64> {
    let mut cleaned = text.to_string();
    for tag in ["uint64", "uint32", "uint16", "int64", "int32", "int16"] {
        cleaned = cleaned.replace(tag, " ");
    }
    let mut num = String::new();
    for ch in cleaned.chars() {
        if ch.is_ascii_digit() || (ch == '-' && num.is_empty()) {
            num.push(ch);
        } else if !num.is_empty() && num != "-" {
            break;
        } else {
            num.clear();
        }
    }
    num.parse::<i64>().ok()
}

fn parse_wpctl_volume(out: &str) -> Option<(i64, bool)> {
    let on = !out.contains("MUTED");
    let after = out.split("Volume:").nth(1)?;
    let first = after.split_whitespace().next()?;
    let f = first.parse::<f64>().ok()?;
    Some(((f * 100.0).round() as i64, on))
}

fn is_file_explorer_query(low: &str, spec: &FileSpec) -> bool {
    const APP_STARTS: &[&str] = &[
        "play ",
        "watch ",
        "listen ",
        "read ",
        "write ",
        "make ",
        "create ",
        "generate ",
        "edit ",
        "cut ",
        "trim ",
        "draw ",
        "paint ",
        "download ",
        "pull ",
        "take ",
        "track ",
        "change ",
        "how ",
        "what ",
        "which ",
        "where ",
        "look up ",
        "search all ",
        "i want to ",
        "i need to ",
    ];
    if APP_STARTS.iter().any(|p| low.starts_with(p)) {
        return false;
    }
    let has_file_noun = spec.file_kind.is_some()
        || spec.folder_hint.is_some()
        || has_any_word(
            low,
            &["file", "files", "folder", "folders", "render", "renders"],
        );
    if !has_file_noun {
        return false;
    }
    spec.newer_days.is_some()
        || spec.older_days.is_some()
        || spec.unopened_days.is_some()
        || spec.min_bytes.is_some()
        || spec.max_bytes.is_some()
        || spec.want_big
        || spec.want_small
        || spec.sort.is_some()
        || spec.folder_hint.is_some()
}

fn parse_brightness_csv(out: &str) -> Option<i64> {
    for part in out.split(',') {
        if let Some(num) = part.trim().strip_suffix('%') {
            if let Ok(v) = num.parse::<i64>() {
                return Some(v);
            }
        }
    }
    None
}

fn find_app_exact<'a>(name: &str, apps: &'a [App]) -> Option<&'a App> {
    let want = tokenize(name).join(" ");
    if want.is_empty() {
        return None;
    }
    apps.iter()
        .find(|a| a.name.eq_ignore_ascii_case(&want) || tokenize(&a.label).join(" ") == want)
}

fn app_synonyms(tok: &str) -> &'static [&'static str] {
    match tok {
        "pack" | "packs" | "packing" => &["pack", "compress", "zip", "archive", "fpack", "vault"],
        "zip" | "compress" => &["pack", "compress", "archive", "zip"],
        "edit" | "editing" => &["edit", "cut", "trim", "editor"],
        "video" | "videos" => &["video", "videos", "clip", "amv", "cutroom", "mediaforge"],
        "novel" | "book" => &["novel", "book", "story", "write", "novelforge"],
        "wallpaper" | "wallpapers" => &["wallpaper", "wallpapers", "background", "theme"],
        "note" | "notes" => &["note", "notes", "markdown", "write"],
        _ => &[],
    }
}

/// Plain-words app matcher for descriptive queries ("the thing that packs files",
/// "something to edit videos", "app for writing a novel", "where do I change the wallpaper").
pub(crate) fn match_apps_nl(
    q: &str,
    apps: &[App],
    limit: usize,
) -> Vec<(String, String, String, f64)> {
    let low = tidy(q).to_lowercase();
    let descriptive = low.starts_with("the thing ")
        || low.starts_with("thing that ")
        || low.starts_with("something to ")
        || low.starts_with("something for ")
        || low.starts_with("something that ")
        || low.starts_with("app for ")
        || low.starts_with("app to ")
        || low.starts_with("where do i ")
        || low.starts_with("open ")
        || low.starts_with("launch ");
    if !descriptive {
        return Vec::new();
    }
    let skip: HashSet<&str> = [
        "the",
        "a",
        "an",
        "my",
        "to",
        "for",
        "that",
        "which",
        "with",
        "files",
        "file",
        "in",
        "on",
        "of",
        "do",
        "i",
        "use",
        "thing",
        "something",
        "app",
        "tool",
        "where",
        "change",
        "open",
        "launch",
    ]
    .into_iter()
    .collect();
    let raw_toks: Vec<String> = tokenize(&low)
        .into_iter()
        .filter(|t| !skip.contains(t.as_str()))
        .collect();
    if raw_toks.is_empty() {
        return Vec::new();
    }
    let mut expanded: HashSet<String> = HashSet::new();
    for tok in &raw_toks {
        expanded.insert(tok.clone());
        if tok.ends_with('s') && tok.len() > 3 {
            expanded.insert(tok[..tok.len() - 1].to_string());
        }
        if tok.ends_with("ing") && tok.len() > 5 {
            expanded.insert(tok[..tok.len() - 3].to_string());
        }
        for s in app_synonyms(tok) {
            expanded.insert((*s).to_string());
        }
    }

    let mut scored: Vec<(f64, &App)> = Vec::new();
    for app in apps {
        let key = app.name.to_lowercase();
        let label = app.label.to_lowercase();
        let tag = app.tagline.to_lowercase();
        let kw = app.keywords.to_lowercase();
        let mut score = 0.0;
        if expanded.contains(&key) || expanded.contains(&label) {
            score += 4.5;
        }
        for tok in &raw_toks {
            let stem = tok.strip_suffix('s').unwrap_or(tok);
            if tok == &key || tok == &label || stem == key {
                score += 4.0;
            } else if kw.contains(tok.as_str()) {
                score += 2.4;
            } else if tag.contains(tok.as_str()) {
                score += 1.8;
            }
        }
        for syn in &expanded {
            if raw_toks.contains(syn) {
                continue;
            }
            if syn == &key || syn == &label {
                score += 3.2;
            } else if kw.contains(syn.as_str()) {
                score += 1.5;
            } else if tag.contains(syn.as_str()) {
                score += 1.0;
            }
        }
        if score >= 1.8 {
            scored.push((score, app));
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.label.cmp(&b.1.label)));
    scored
        .into_iter()
        .take(limit)
        .map(|(sc, a)| (a.name.clone(), a.label.clone(), a.tagline.clone(), sc))
        .collect()
}

/// Formats a byte count in plain units.
pub fn human_size(size: u64) -> String {
    let mut v = size as f64;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if v < 1000.0 || unit == "TB" {
            return if unit == "B" || unit == "KB" {
                format!("{v:.0} {unit}")
            } else {
                format!("{v:.1} {unit}")
            };
        }
        v /= 1000.0;
    }
    format!("{v:.1} TB")
}

/// Formats an elapsed timestamp in plain units.
pub fn human_age(stamp: f64, now: f64) -> String {
    let delta = (now - stamp).max(0.0);
    let days = (delta / 86400.0) as u64;
    if days == 0 {
        let hours = (delta / 3600.0) as u64;
        if hours < 1 {
            "just now".to_string()
        } else {
            format!("{hours}h ago")
        }
    } else if days == 1 {
        "yesterday".to_string()
    } else if days < 14 {
        format!("{days}d ago")
    } else if days < 60 {
        format!("{}w ago", days / 7)
    } else {
        format!("{}mo ago", days / 30)
    }
}

fn fmt_duration(secs: i64) -> String {
    let s = secs.max(0);
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let rem = s % 60;
    let mut parts = Vec::new();
    if h > 0 {
        parts.push(format!("{h}h"));
    }
    if m > 0 {
        parts.push(format!("{m}m"));
    }
    if rem > 0 || parts.is_empty() {
        parts.push(format!("{rem}s"));
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn load_test_state() -> NlState {
        let reg_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("registry")
            .join("nl-actions.json");
        let reg = json::parse(&fs::read_to_string(reg_path).unwrap()).unwrap();
        let mut st = NlState::new(reg);
        st.dry_run = true;
        st.now_override = Some(1_795_752_000.0);
        st.fixture_loaded = true;
        let now = 1_795_752_000.0;
        st.files = vec![
            FileRecord {
                name: "sunset-city-v2.mp4".into(),
                path: "/fake/Videos/sunset-city-v2.mp4".into(),
                folder: "Videos".into(),
                ext: "mp4".into(),
                size: 148_000_000,
                mtime: now - 5.0 * 86400.0,
                atime: now - 4.0 * 86400.0,
            },
            FileRecord {
                name: "huge-backup-archive.iso".into(),
                path: "/fake/Downloads/huge-backup-archive.iso".into(),
                folder: "Downloads".into(),
                ext: "iso".into(),
                size: 4_200_000_000,
                mtime: now - 50.0 * 86400.0,
                atime: now - 45.0 * 86400.0,
            },
            FileRecord {
                name: "zenith-architecture-manual.pdf".into(),
                path: "/fake/Documents/zenith-architecture-manual.pdf".into(),
                folder: "Documents".into(),
                ext: "pdf".into(),
                size: 85_000_000,
                mtime: now - 14.0 * 86400.0,
                atime: now - 10.0 * 86400.0,
            },
        ];
        st
    }

    #[test]
    fn dimmer_followups_and_undo() {
        let mut st = load_test_state();
        assert_eq!(st.sys.brightness, 70);
        let r1 = st.run_query("make the screen dimmer", &[]);
        assert_eq!(r1.get("ok"), Some(&Value::Bool(true)));
        assert_eq!(st.sys.brightness, 55);

        let r2 = st.run_query("more", &[]);
        assert_eq!(r2.get("ok"), Some(&Value::Bool(true)));
        assert_eq!(st.sys.brightness, 40);

        let r3 = st.run_query("a bit more", &[]);
        assert_eq!(r3.get("ok"), Some(&Value::Bool(true)));
        assert_eq!(st.sys.brightness, 35);

        let r4 = st.run_query("less", &[]);
        assert_eq!(r4.get("ok"), Some(&Value::Bool(true)));
        assert_eq!(st.sys.brightness, 50);

        let u = st.run_query("undo", &[]);
        assert_eq!(u.str_of("undone_action"), Some("brightness"));
        assert_eq!(st.sys.brightness, 35);
    }

    #[test]
    fn screen_guard_blocks_wake_and_input_when_screen_off() {
        let mut st = load_test_state();
        st.screen_off_override = Some(true);
        let r = st.run_query("make the screen dimmer", &[]);
        assert_eq!(r.get("ok"), Some(&Value::Bool(false)));
        assert_eq!(r.get("blocked_by_screen_guard"), Some(&Value::Bool(true)));
        assert_eq!(st.sys.brightness, 70);

        let r2 = st.run_query("move window to workspace 2", &[]);
        assert_eq!(r2.get("blocked_by_screen_guard"), Some(&Value::Bool(true)));
        assert_eq!(st.sys.workspace, 1);

        // Non-screen service toggle still succeeds
        let r3 = st.run_query("turn off the morning brief", &[]);
        assert_eq!(r3.get("ok"), Some(&Value::Bool(true)));
        assert!(!st.sys.morning_brief);
    }

    #[test]
    fn destructive_file_queries_never_execute() {
        let mut st = load_test_state();
        for q in ["delete my old videos", "move my old videos to trash"] {
            let r = st.run_query(q, &[]);
            assert_eq!(r.str_of("kind"), Some("confirm"));
            assert_eq!(r.get("confirm_required"), Some(&Value::Bool(true)));
            assert_eq!(r.get("executed"), Some(&Value::Bool(false)));
        }
    }

    #[test]
    fn nl_file_queries_and_context_expiry() {
        let mut st = load_test_state();
        let (hits1, _) = st.search_files("the sunset video I made last week", 5, None, None);
        assert_eq!(
            hits1.first().map(|h| h.name.as_str()),
            Some("sunset-city-v2.mp4")
        );

        let (hits2, _) = st.search_files("big files I haven't opened in a month", 5, None, None);
        assert_eq!(
            hits2.first().map(|h| h.name.as_str()),
            Some("huge-backup-archive.iso")
        );

        let (hits3, _) = st.search_files("largest pdfs", 5, None, None);
        assert_eq!(
            hits3.first().map(|h| h.name.as_str()),
            Some("zenith-architecture-manual.pdf")
        );

        st.run_query("louder", &[]);
        assert_eq!(st.context_json().get("active"), Some(&Value::Bool(true)));
        st.now_override = Some(1_795_752_000.0 + 130.0);
        assert_eq!(st.context_json().get("active"), Some(&Value::Bool(false)));
    }

    #[test]
    fn critic_regressions_gvariant_undo_guard_and_hijacks() {
        // #1: GNOME PowerSaveMode 0 contains "int32" which must NOT look like mode 3
        assert_eq!(parse_gvariant_int("(<int32 0>,)"), Some(0));
        assert_eq!(parse_gvariant_int("(<int32 3>,)"), Some(3));
        assert_eq!(parse_wpctl_volume("Volume: 0.65"), Some((65, true)));
        assert_eq!(
            parse_wpctl_volume("Volume: 0.40 [MUTED]"),
            Some((40, false))
        );

        // #2: Screen guard blocks undo of brightness when screen is blanked
        let mut st = load_test_state();
        st.run_query("make the screen dimmer", &[]);
        assert_eq!(st.sys.brightness, 55);
        st.screen_off_override = Some(true);
        let u = st.undo_last();
        assert_eq!(u.get("ok"), Some(&Value::Bool(false)));
        assert_eq!(u.get("blocked_by_screen_guard"), Some(&Value::Bool(true)));
        assert_eq!(st.sys.brightness, 55);
        st.screen_off_override = Some(false);

        // #3: look.text uses string choice and look.motion uses "off"/"system"
        let t = st.run_query("make text bigger", &[]);
        assert_eq!(
            t.get("ui_effect").and_then(|e| e.str_of("value")),
            Some("112")
        );
        let a = st.run_query("turn off animations", &[]);
        assert_eq!(
            a.get("ui_effect").and_then(|e| e.str_of("value")),
            Some("off")
        );

        // #8 & #9: Bare nouns don't hijack; "move my old videos to desktop" stays destructive
        assert!(st.parse_intent("wifi", &[]).is_none());
        assert!(st.parse_intent("music", &[]).is_none());
        assert!(st.parse_intent("light", &[]).is_none());
        assert!(st.parse_intent("start a dnd campaign", &[]).is_none());
        let mv = st.run_query("move my old videos to desktop", &[]);
        assert_eq!(mv.str_of("kind"), Some("confirm"));
        assert_eq!(mv.get("confirm_required"), Some(&Value::Bool(true)));

        // #10: Muted volume follow-up unmutes on "less", and non-steppable actions set supports_step=false
        let m = st.run_query("mute audio", &[]);
        assert_eq!(
            m.get("context").and_then(|c| c.get("supports_step")),
            Some(&Value::Bool(false))
        );
        let unm = st.run_query("less", &[]);
        assert_eq!(unm.get("ok"), Some(&Value::Bool(true)));
        assert!(st.sys.volume_on);
    }
}
