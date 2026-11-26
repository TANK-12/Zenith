//! Settings: the registry (what may be set, as data) and the saved values
//! with their one-move undo and redo.
//!
//! The registry is built from the files that `registry/settings-sources.json`
//! names (zenith-ui's `src/settings.json` first). Values live in one plain
//! file, `settings.json`, in the settings unit's data folder: the values, a
//! log of the last changes and a cursor. One gesture is one change; undo
//! puts that change's earlier values back in one move, redo puts them
//! forward again. Each save keeps the file it replaces as
//! `settings.prev.json`, so a damaged file costs at most one change.

use crate::json::{self, Value};
use crate::util::{now_ms, write_atomic};
use std::fs;
use std::path::{Path, PathBuf};

/// How many changes the log keeps for undo.
pub const LOG_LIMIT: usize = 200;
const FORMAT: &str = "zenith-settings";

/// What kind of value a setting takes.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// One of these values.
    Choice(Vec<Value>),
    /// On or off.
    Toggle,
    /// A number from `min` to `max` in steps of `step`.
    Range {
        /// The lowest value.
        min: f64,
        /// The highest value.
        max: f64,
        /// The step between values.
        step: f64,
    },
    /// A list of folders, each absolute or under `~/`, at most `max`.
    Folders {
        /// The most folders it holds.
        max: usize,
    },
    /// Shown but not built yet: it cannot be set.
    Planned,
}

/// The longest folder path a folders setting keeps, in bytes.
pub const FOLDER_MAX_LEN: usize = 1024;

/// One setting the registry allows.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Its id, such as `look.mode`.
    pub id: String,
    /// Its label.
    pub label: String,
    /// Its group.
    pub group: String,
    /// Its help line.
    pub help: String,
    /// What it takes.
    pub kind: Kind,
    /// Its default (null for planned settings).
    pub default: Value,
    /// The registry item as the faces get it, with `optionsFrom` turned
    /// into `options`, so a face draws what this version of the registry
    /// says rather than what the repo says now.
    pub raw: Value,
}

impl Entry {
    /// The value to store for `v`, or why it is refused.
    pub fn check(&self, v: &Value) -> Result<Value, String> {
        match &self.kind {
            Kind::Planned => Err(format!("{} is planned, not built yet", self.id)),
            Kind::Toggle => match v {
                Value::Bool(_) => Ok(v.clone()),
                _ => Err(format!("{} takes true or false", self.id)),
            },
            Kind::Choice(options) => {
                if options.contains(v) {
                    Ok(v.clone())
                } else {
                    Err(format!("{} does not offer {}", self.id, v.to_json()))
                }
            }
            Kind::Folders { max } => {
                let list = v
                    .as_array()
                    .ok_or_else(|| format!("{} takes a list of folders", self.id))?;
                let mut out: Vec<Value> = Vec::new();
                for item in list {
                    let mut text = item
                        .as_str()
                        .ok_or_else(|| format!("{} takes folders as text", self.id))?
                        .trim();
                    if text.is_empty() {
                        continue;
                    }
                    if text.len() > FOLDER_MAX_LEN {
                        return Err(format!(
                            "{}: a folder path is longer than {FOLDER_MAX_LEN} characters",
                            self.id
                        ));
                    }
                    while text.len() > 1 && (text.ends_with('/') || text.ends_with('\\')) {
                        if text.len() == 3
                            && text.as_bytes()[0].is_ascii_alphabetic()
                            && text.as_bytes()[1] == b':'
                        {
                            break;
                        }
                        text = &text[..text.len() - 1];
                    }
                    let bytes = text.as_bytes();
                    let drive = bytes.len() >= 3
                        && bytes[0].is_ascii_alphabetic()
                        && bytes[1] == b':'
                        && matches!(bytes[2], b'/' | b'\\');
                    let shaped = text == "~"
                        || text.starts_with('/')
                        || text.starts_with("~/")
                        || text.starts_with("~\\")
                        || drive;
                    if !shaped || text.chars().any(char::is_control) {
                        return Err(format!(
                            "{}: {text:?} is not a folder path (start it with /, ~/ or a drive such as D:\\)",
                            self.id
                        ));
                    }
                    let one = Value::from(text);
                    if !out.contains(&one) {
                        out.push(one);
                    }
                }
                if out.len() > *max {
                    return Err(format!("{} holds at most {max} folders", self.id));
                }
                Ok(Value::Arr(out))
            }
            Kind::Range { min, max, step } => {
                let n = v
                    .as_f64()
                    .ok_or_else(|| format!("{} takes a number", self.id))?;
                if n < *min || n > *max {
                    return Err(format!("{} goes from {min} to {max}", self.id));
                }
                let snapped = if *step > 0.0 {
                    (min + ((n - min) / step).round() * step).clamp(*min, *max)
                } else {
                    n
                };
                Ok(Value::Num(snapped))
            }
        }
    }
}

/// The settings registry, and any problems found while building it.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    /// The settings, in registry order.
    pub entries: Vec<Entry>,
    /// Entries left out and why.
    pub problems: Vec<String>,
}

impl Registry {
    /// The entry with this id.
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }
}

/// The repo files the registry is built from, as (repo path, bytes), in
/// the order `sources` names them.
pub fn registry_files(repo: &Path, sources: &Value) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut paths: Vec<String> = Vec::new();
    for s in sources
        .get("sources")
        .and_then(Value::as_array)
        .unwrap_or(&[])
    {
        if let Some(f) = s.str_of("file") {
            paths.push(f.to_string());
        }
    }
    for (_, o) in sources
        .get("optionsFrom")
        .and_then(Value::as_object)
        .unwrap_or(&[])
    {
        if let Some(f) = o.str_of("file") {
            paths.push(f.to_string());
        }
    }
    paths.dedup();
    if paths.is_empty() {
        return Err("settings-sources.json names no files".into());
    }
    let mut out = Vec::new();
    for p in paths {
        if p.split('/').any(|part| part.is_empty() || part == "..") {
            return Err(format!("{p} is not a plain repo path"));
        }
        let bytes = fs::read(repo.join(&p)).map_err(|e| format!("could not read {p}: {e}"))?;
        out.push((p, bytes));
    }
    Ok(out)
}

/// Builds the registry from its files.
pub fn build_registry(files: &[(String, Vec<u8>)], sources: &Value) -> Registry {
    let mut reg = Registry::default();
    let parsed: Vec<(String, Result<Value, String>)> = files
        .iter()
        .map(|(p, b)| {
            let v = std::str::from_utf8(b)
                .map_err(|_| "not UTF-8".to_string())
                .and_then(|t| json::parse(t).map_err(|e| e.to_string()));
            (p.clone(), v)
        })
        .collect();
    let doc = |path: &str| -> Option<&Value> {
        parsed
            .iter()
            .find(|(p, _)| p == path)
            .and_then(|(_, v)| v.as_ref().ok())
    };
    for (p, v) in &parsed {
        if let Err(e) = v {
            reg.problems.push(format!("{p} does not parse: {e}"));
        }
    }
    for source in sources
        .get("sources")
        .and_then(Value::as_array)
        .unwrap_or(&[])
    {
        let (Some(file), Some(list)) = (source.str_of("file"), source.str_of("list")) else {
            reg.problems.push("a source lacks file or list".into());
            continue;
        };
        let Some(items) = doc(file)
            .and_then(|d| d.get(list))
            .and_then(Value::as_array)
        else {
            reg.problems.push(format!("{file} has no list {list}"));
            continue;
        };
        for item in items {
            match entry_from(item, sources, &doc) {
                Ok(e) if reg.entry(&e.id).is_some() => {
                    reg.problems.push(format!("{} is listed twice", e.id));
                }
                Ok(e) => reg.entries.push(e),
                Err(why) => reg.problems.push(why),
            }
        }
    }
    reg
}

fn entry_from<'a>(
    item: &Value,
    sources: &Value,
    doc: &dyn Fn(&str) -> Option<&'a Value>,
) -> Result<Entry, String> {
    let id = item.str_of("id").ok_or("a setting has no id")?.to_string();
    let mut options_from: Option<Value> = None;
    let kind = match item.str_of("type") {
        Some("toggle") => Kind::Toggle,
        Some("planned") => Kind::Planned,
        Some("folders") => Kind::Folders {
            max: item
                .get("max")
                .and_then(Value::as_f64)
                .filter(|m| *m >= 1.0 && *m <= 64.0)
                .map_or(8, |m| m as usize),
        },
        Some("range") => {
            let num = |k: &str| item.get(k).and_then(Value::as_f64);
            match (num("min"), num("max")) {
                (Some(min), Some(max)) if min <= max => Kind::Range {
                    min,
                    max,
                    step: num("step").unwrap_or(0.0).max(0.0),
                },
                _ => return Err(format!("{id}: a range needs min and max")),
            }
        }
        Some("choice") => {
            let mut values = Vec::new();
            let mut labels = Vec::new();
            if let Some(from) = item.str_of("optionsFrom") {
                let spec = sources
                    .get("optionsFrom")
                    .and_then(|o| o.get(from))
                    .ok_or_else(|| format!("{id}: unknown optionsFrom {from}"))?;
                let file = spec.str_of("file").unwrap_or("");
                let key = spec.str_of("value").unwrap_or("id");
                let d = doc(file).ok_or_else(|| format!("{id}: cannot read {file}"))?;
                for name in spec.get("items").and_then(Value::as_array).unwrap_or(&[]) {
                    let part = name.as_str().and_then(|n| d.get(n));
                    let found: Vec<&Value> = match part {
                        Some(Value::Arr(list)) => list.iter().collect(),
                        Some(one @ Value::Obj(_)) => vec![one],
                        _ => Vec::new(),
                    };
                    for x in found {
                        if let Some(v) = x.get(key) {
                            let label = x.get("label").cloned().unwrap_or_else(|| {
                                Value::from(v.as_str().map_or_else(|| v.to_json(), String::from))
                            });
                            values.push(v.clone());
                            labels.push(json::obj([("value", v.clone()), ("label", label)]));
                        }
                    }
                }
            } else {
                for o in item.get("options").and_then(Value::as_array).unwrap_or(&[]) {
                    values.extend(o.get("value").cloned());
                }
            }
            if values.is_empty() {
                return Err(format!("{id}: a choice with no options"));
            }
            if !labels.is_empty() {
                options_from = Some(Value::Arr(labels));
            }
            Kind::Choice(values)
        }
        other => return Err(format!("{id}: unknown type {other:?}")),
    };
    let mut raw = item.clone();
    if let (Some(options), Value::Obj(pairs)) = (options_from, &mut raw) {
        pairs.retain(|(k, _)| k != "optionsFrom" && k != "options");
        pairs.push(("options".into(), options));
    }
    let mut entry = Entry {
        raw,
        label: item.str_of("label").unwrap_or(&id).to_string(),
        group: item.str_of("group").unwrap_or("").to_string(),
        help: item.str_of("help").unwrap_or("").to_string(),
        id,
        kind,
        default: Value::Null,
    };
    if entry.kind != Kind::Planned {
        let d = item.get("default").cloned().unwrap_or(Value::Null);
        entry.default = entry
            .check(&d)
            .map_err(|why| format!("{}: its default is refused ({why})", entry.id))?;
    }
    Ok(entry)
}

/// Setting ids with their values, in registry order.
pub type Values = Vec<(String, Value)>;
/// Saved values left out, with why.
pub type Ignored = Vec<(String, String)>;

/// Who can make a change, as History names them: you (the settings
/// controls), a phone, Ask's Do group, a wish, Restore to here, Reset to
/// defaults. A file from before names nobody: those were yours.
pub const BY: [&str; 6] = ["you", "phone", "ask", "wish", "restore", "reset"];

/// The name in `BY` that `name` is; anything else counts as "you".
pub fn by_name(name: &str) -> &'static str {
    BY.iter().find(|b| **b == name).copied().unwrap_or(BY[0])
}

/// One change: each setting it touched, with the value before and after.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// Counts up across the file's life.
    pub seq: u64,
    /// When, in milliseconds since the epoch.
    pub at: u64,
    /// (id, before, after) for each setting.
    pub set: Vec<(String, Value, Value)>,
    /// Who made it (one of `BY`).
    pub by: &'static str,
}

type Saved = (Values, Vec<Change>, usize, u64);

/// The saved values and their undo log.
#[derive(Debug)]
pub struct Settings {
    path: PathBuf,
    values: Vec<(String, Value)>,
    log: Vec<Change>,
    cursor: usize,
    next_seq: u64,
}

impl Settings {
    /// Loads `settings.json` from `dir`. A damaged file falls back to the
    /// copy kept before the last save; if that is damaged too, both are
    /// set aside (never deleted) and values start from the defaults. Each
    /// such step is returned as a notice.
    pub fn load(dir: &Path) -> (Settings, Vec<String>) {
        let path = dir.join("settings.json");
        let prev = dir.join("settings.prev.json");
        let mut notices = Vec::new();
        let mut s = Settings {
            path: path.clone(),
            values: Vec::new(),
            log: Vec::new(),
            cursor: 0,
            next_seq: 1,
        };
        if !path.exists() {
            if let Ok(state) = read_state(&prev) {
                notices.push(
                    "Your settings file was missing, so Zenith used the copy from just before the last change.".into(),
                );
                s.take(state);
                let _ = s.save();
            }
            return (s, notices);
        }
        match read_state(&path) {
            Ok(state) => s.take(state),
            Err(why) => match read_state(&prev) {
                Ok(state) => {
                    notices.push(format!(
                        "Your settings file was damaged ({why}). Zenith used the copy from just before the last change; the damaged file is kept as {}.",
                        set_aside(&path)
                    ));
                    s.take(state);
                    let _ = s.save();
                }
                Err(_) => {
                    notices.push(format!(
                        "Your settings file and its spare copy were damaged ({why}). Settings are back to their defaults; the damaged files are kept as {} and {}.",
                        set_aside(&path),
                        set_aside(&prev)
                    ));
                }
            },
        }
        (s, notices)
    }

    fn take(&mut self, state: Settings) {
        self.values = state.values;
        self.log = state.log;
        self.cursor = state.cursor;
        self.next_seq = state.next_seq;
    }

    /// The effective value of every setting (default unless saved), and
    /// the saved values the registry no longer accepts, with why. Those
    /// stay in the file, so rolling the registry back finds them again.
    pub fn effective(&self, reg: &Registry) -> (Values, Ignored) {
        let mut out = Vec::new();
        for e in &reg.entries {
            let saved = self.values.iter().find(|(k, _)| *k == e.id).map(|(_, v)| v);
            let v = match saved {
                Some(v) if e.check(v).is_ok() => e.check(v).unwrap_or(Value::Null),
                _ => e.default.clone(),
            };
            out.push((e.id.clone(), v));
        }
        let mut ignored = Vec::new();
        for (k, v) in &self.values {
            match reg.entry(k) {
                None => ignored.push((k.clone(), "not in the registry now".to_string())),
                Some(e) => {
                    if let Err(why) = e.check(v) {
                        ignored.push((k.clone(), why));
                    }
                }
            }
        }
        (out, ignored)
    }

    fn current(&self, reg: &Registry, id: &str) -> Value {
        let (eff, _) = self.effective(reg);
        eff.into_iter()
            .find(|(k, _)| k == id)
            .map(|(_, v)| v)
            .unwrap_or(Value::Null)
    }

    /// Applies several settings as one change of yours (`apply_by`).
    pub fn apply(
        &mut self,
        reg: &Registry,
        changes: &[(String, Value)],
    ) -> Result<Option<u64>, String> {
        self.apply_by(reg, changes, BY[0])
    }

    /// Applies several settings as one change made by `by`. Every value is
    /// checked first; one refusal changes nothing. Returns the change's
    /// number, or `None` when nothing differed.
    pub fn apply_by(
        &mut self,
        reg: &Registry,
        changes: &[(String, Value)],
        by: &'static str,
    ) -> Result<Option<u64>, String> {
        let mut set = Vec::new();
        for (id, v) in changes {
            let e = reg
                .entry(id)
                .ok_or_else(|| format!("there is no setting {id}"))?;
            let after = e.check(v)?;
            if set.iter().any(|(k, _, _): &(String, Value, Value)| k == id) {
                return Err(format!("{id} is given twice"));
            }
            if self.current(reg, id) != after {
                // The log keeps what was saved before: null when nothing was, so
                // undo goes back to following the default rather than fixing it.
                let before = self.stored(id).cloned().unwrap_or(Value::Null);
                set.push((id.clone(), before, after));
            }
        }
        self.record(set, by)
    }

    /// Saved values put as given, in one change made by `by` (Restore to
    /// here, Reset to defaults): `Value::Null` goes back to following the
    /// default. A setting the registry no longer has or no longer accepts
    /// that value for is left as it is.
    pub fn apply_saved(
        &mut self,
        reg: &Registry,
        targets: &[(String, Value)],
        by: &'static str,
    ) -> Result<Option<u64>, String> {
        let set = self.saved_steps(reg, targets);
        self.record(set, by)
    }

    /// What `apply_saved(targets)` would change, as (id, saved before, saved
    /// after). Skipped: a setting the registry no longer has, a value it no
    /// longer accepts, and a step that leaves the value in effect as it is
    /// (a saved "off" against following an "off" default), so nothing is
    /// recorded that changes nothing. The phone and careful checks use the
    /// same list, so they judge what would really change.
    pub fn saved_steps(
        &self,
        reg: &Registry,
        targets: &[(String, Value)],
    ) -> Vec<(String, Value, Value)> {
        let mut set: Vec<(String, Value, Value)> = Vec::new();
        for (id, v) in targets {
            let Some(e) = reg.entry(id) else {
                continue;
            };
            let after = match v {
                Value::Null => Value::Null,
                v => match e.check(v) {
                    Ok(v) => v,
                    Err(_) => continue,
                },
            };
            let before = self.stored(id).cloned().unwrap_or(Value::Null);
            let in_effect = |v: &Value| {
                let v = if matches!(v, Value::Null) {
                    &e.default
                } else {
                    v
                };
                e.check(v).unwrap_or_else(|_| e.default.clone())
            };
            if before != after
                && in_effect(&before) != in_effect(&after)
                && !set.iter().any(|(k, _, _)| k == id)
            {
                set.push((id.clone(), before, after));
            }
        }
        set
    }

    /// The saved values as they stood right after change `seq`: every
    /// setting a later kept change touched, with its saved value then
    /// (`Value::Null`: it followed the default). An undone change cannot
    /// be gone back to (Redo brings it); one pushed out of the log is gone.
    pub fn values_after(&self, seq: u64) -> Result<Vec<(String, Value)>, String> {
        let Some(i) = self.log[..self.cursor].iter().position(|c| c.seq == seq) else {
            return Err(if self.log[self.cursor..].iter().any(|c| c.seq == seq) {
                "That change is undone: Redo brings it back".into()
            } else {
                "That change is no longer kept".into()
            });
        };
        let mut back: Vec<(String, Value)> = Vec::new();
        // Newest first, so the oldest later change's "before" is what stays.
        for c in self.log[i + 1..self.cursor].iter().rev() {
            for (id, before, _) in &c.set {
                match back.iter_mut().find(|(k, _)| k == id) {
                    Some(slot) => slot.1 = before.clone(),
                    None => back.push((id.clone(), before.clone())),
                }
            }
        }
        Ok(back)
    }

    /// What Reset to defaults clears: each saved value whose setting is
    /// not at its default now, in the registry's order.
    pub fn reset_targets(&self, reg: &Registry) -> Vec<(String, Value)> {
        let (eff, _) = self.effective(reg);
        reg.entries
            .iter()
            .filter(|e| {
                self.stored(&e.id).is_some()
                    && eff.iter().any(|(k, v)| *k == e.id && *v != e.default)
            })
            .map(|e| (e.id.clone(), Value::Null))
            .collect()
    }

    /// The kept changes, oldest first, and how many of them are in force
    /// (the rest are undone).
    pub fn log_view(&self) -> (&[Change], usize) {
        (&self.log, self.cursor)
    }

    /// Records one change and saves it; `None` when it changes nothing.
    fn record(
        &mut self,
        set: Vec<(String, Value, Value)>,
        by: &'static str,
    ) -> Result<Option<u64>, String> {
        if set.is_empty() {
            return Ok(None);
        }
        let seq = self.next_seq;
        let change = Change {
            seq,
            at: now_ms(),
            set,
            by,
        };
        let saved = self.snapshot();
        for (id, _, after) in &change.set {
            self.put(id, after.clone());
        }
        self.log.truncate(self.cursor);
        self.log.push(change);
        self.next_seq += 1;
        if self.log.len() > LOG_LIMIT {
            let extra = self.log.len() - LOG_LIMIT;
            self.log.drain(..extra);
        }
        self.cursor = self.log.len();
        self.commit(saved).map(|_| Some(seq))
    }

    /// Undoes the latest change in one move. `Ok(None)` when there is
    /// nothing to undo.
    pub fn undo(&mut self) -> Result<Option<Change>, String> {
        if self.cursor == 0 {
            return Ok(None);
        }
        let saved = self.snapshot();
        let change = self.log[self.cursor - 1].clone();
        for (id, before, _) in &change.set {
            self.put(id, before.clone());
        }
        self.cursor -= 1;
        self.commit(saved).map(|_| Some(change))
    }

    /// Redoes the change undone last, in one move.
    pub fn redo(&mut self) -> Result<Option<Change>, String> {
        if self.cursor >= self.log.len() {
            return Ok(None);
        }
        let saved = self.snapshot();
        let change = self.log[self.cursor].clone();
        for (id, _, after) in &change.set {
            self.put(id, after.clone());
        }
        self.cursor += 1;
        self.commit(saved).map(|_| Some(change))
    }

    /// The change undo would undo.
    pub fn undo_next(&self) -> Option<&Change> {
        self.cursor.checked_sub(1).and_then(|i| self.log.get(i))
    }

    /// The change redo would redo.
    pub fn redo_next(&self) -> Option<&Change> {
        self.log.get(self.cursor)
    }

    /// The latest changes, newest first, with whether each is undone.
    pub fn recent(&self, n: usize) -> Vec<(&Change, bool)> {
        self.log
            .iter()
            .enumerate()
            .rev()
            .take(n)
            .map(|(i, c)| (c, i >= self.cursor))
            .collect()
    }

    fn stored(&self, id: &str) -> Option<&Value> {
        self.values.iter().find(|(k, _)| k == id).map(|(_, v)| v)
    }

    fn put(&mut self, id: &str, v: Value) {
        if v == Value::Null {
            self.values.retain(|(k, _)| k != id);
            return;
        }
        if let Some(slot) = self.values.iter_mut().find(|(k, _)| k == id) {
            slot.1 = v;
        } else {
            self.values.push((id.to_string(), v));
        }
    }

    fn snapshot(&self) -> Saved {
        (
            self.values.clone(),
            self.log.clone(),
            self.cursor,
            self.next_seq,
        )
    }

    /// Saves; on failure puts the in-memory state back as it was, so memory
    /// never runs ahead of the file.
    fn commit(
        &mut self,
        saved: (Vec<(String, Value)>, Vec<Change>, usize, u64),
    ) -> Result<(), String> {
        if let Err(e) = self.save() {
            (self.values, self.log, self.cursor, self.next_seq) = saved;
            return Err(format!("could not save settings: {e}"));
        }
        Ok(())
    }

    fn save(&self) -> std::io::Result<()> {
        if let Ok(old) = fs::read(&self.path) {
            write_atomic(&self.path.with_file_name("settings.prev.json"), &old)?;
        }
        write_atomic(&self.path, self.to_value().to_pretty().as_bytes())
    }

    fn to_value(&self) -> Value {
        let log = self
            .log
            .iter()
            .map(|c| {
                json::obj([
                    ("seq", Value::from(c.seq)),
                    ("at", Value::from(c.at)),
                    ("by", Value::from(c.by)),
                    (
                        "set",
                        Value::Arr(
                            c.set
                                .iter()
                                .map(|(id, b, a)| {
                                    Value::Arr(vec![Value::from(id.as_str()), b.clone(), a.clone()])
                                })
                                .collect(),
                        ),
                    ),
                ])
            })
            .collect();
        json::obj([
            ("format", Value::from(FORMAT)),
            ("version", Value::from(1u64)),
            ("values", Value::Obj(self.values.clone())),
            ("log", Value::Arr(log)),
            ("cursor", Value::from(self.cursor)),
            ("next", Value::from(self.next_seq)),
        ])
    }
}

/// Whether a registry `when` rule holds for `values`, as zenith-ui's
/// `whenMatches` reads it: "a" (truthy), "!a" (falsy), "a=b" and "a!=b"
/// (equal as text), terms joined by "&" that must all hold, alternatives
/// joined by "|" ("&" binds first). No rule always holds.
pub fn when_holds(rule: &str, values: &[(String, Value)]) -> bool {
    if rule.trim().is_empty() {
        return true;
    }
    let get = |id: &str| values.iter().find(|(k, _)| k == id).map(|(_, v)| v);
    let truthy = |v: Option<&Value>| match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Num(n)) => *n != 0.0 && !n.is_nan(),
        Some(Value::Str(s)) => !s.is_empty(),
        Some(_) => true,
    };
    let text = |v: Option<&Value>| match v {
        None => "undefined".to_string(),
        Some(Value::Str(s)) => s.clone(),
        Some(other) => other.to_json(),
    };
    let term = |part: &str| {
        let p = part.trim();
        if let Some(id) = p.strip_prefix('!') {
            return !truthy(get(id));
        }
        if let Some((id, not)) = p.split_once("!=") {
            return text(get(id)) != not;
        }
        match p.split_once('=') {
            Some((id, want)) => text(get(id)) == want,
            None => truthy(get(p)),
        }
    };
    rule.split('|').any(|alt| alt.split('&').all(term))
}

/// Describes a change in plain words, such as "Mode: Auto to Dark": values as the
/// registry shows them (a value cleared to its default shows the default), raw for a
/// setting the registry no longer knows.
pub fn describe(change: &Change, reg: &Registry) -> String {
    change
        .set
        .iter()
        .map(|(id, b, a)| match reg.entry(id) {
            Some(e) => {
                let say = |v: &Value| {
                    crate::core::shown(
                        e,
                        if matches!(v, Value::Null) {
                            &e.default
                        } else {
                            v
                        },
                    )
                };
                format!("{}: {} to {}", e.label, say(b), say(a))
            }
            None => format!("{id}: {} to {}", show(b), show(a)),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn show(v: &Value) -> String {
    match v {
        Value::Null => "the default".into(),
        Value::Str(s) => s.clone(),
        Value::Bool(true) => "on".into(),
        Value::Bool(false) => "off".into(),
        other => other.to_json(),
    }
}

fn read_state(path: &Path) -> Result<Settings, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let v = json::parse(&text).map_err(|e| e.to_string())?;
    if v.str_of("format") != Some(FORMAT) {
        return Err("not a Zenith settings file".into());
    }
    let values = v
        .get("values")
        .and_then(Value::as_object)
        .ok_or("no values")?
        .to_vec();
    let mut log = Vec::new();
    for c in v.get("log").and_then(Value::as_array).ok_or("no log")? {
        let num = |k: &str| c.get(k).and_then(Value::as_f64).map(|n| n as u64);
        let mut set = Vec::new();
        for s in c.get("set").and_then(Value::as_array).ok_or("bad log")? {
            match s.as_array() {
                Some([Value::Str(id), b, a]) => set.push((id.clone(), b.clone(), a.clone())),
                _ => return Err("bad log entry".into()),
            }
        }
        log.push(Change {
            seq: num("seq").ok_or("bad log entry")?,
            at: num("at").unwrap_or(0),
            set,
            by: by_name(c.str_of("by").unwrap_or("")),
        });
    }
    let cursor = v.get("cursor").and_then(Value::as_f64).ok_or("no cursor")? as usize;
    if cursor > log.len() {
        return Err("cursor past the log".into());
    }
    let next_seq = v
        .get("next")
        .and_then(Value::as_f64)
        .map(|n| n as u64)
        .unwrap_or(1)
        .max(log.last().map(|c| c.seq + 1).unwrap_or(1));
    Ok(Settings {
        path: path.to_path_buf(),
        values,
        log,
        cursor,
        next_seq,
    })
}

/// Renames a damaged file aside and returns its new name (or the old one
/// when even the rename fails).
fn set_aside(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let aside = path.with_file_name(format!(
        "{name}.damaged-{}-{:04x}",
        now_ms(),
        crate::util::random_u64() & 0xffff
    ));
    match fs::rename(path, &aside) {
        Ok(()) => aside
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(name),
        Err(_) => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::random_token;

    fn sources() -> Value {
        json::parse(
            r#"{"sources":[{"file":"s.json","list":"settings"}],
                "optionsFrom":{"looks":{"file":"l.json","items":["plain","looks"],"value":"id"}}}"#,
        )
        .unwrap()
    }

    fn registry() -> Registry {
        let s = br#"{"settings":[
            {"id":"look.mode","type":"choice","default":"auto","label":"Mode","options":[{"value":"auto"},{"value":"dark"},{"value":"light"}]},
            {"id":"look.style","type":"choice","default":"zenith","optionsFrom":"looks"},
            {"id":"look.tint","type":"toggle","default":false,"label":"Tint"},
            {"id":"look.hue","type":"range","default":250,"min":0,"max":359,"step":1},
            {"id":"look.text","type":"choice","default":100,"options":[{"value":100},{"value":125}]},
            {"id":"sound.player","type":"planned"},
            {"id":"music.folders","type":"folders","default":["~/Music"],"max":2},
            {"id":"bad.one","type":"choice","default":"x","options":[{"value":"y"}]},
            {"id":"look.mode","type":"toggle","default":true}
        ]}"#;
        let l = br#"{"plain":{"id":"zenith"},"looks":[{"id":"abyss"},{"id":"hive"}]}"#;
        build_registry(
            &[("s.json".into(), s.to_vec()), ("l.json".into(), l.to_vec())],
            &sources(),
        )
    }

    fn temp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("zenithd-settings-{}", random_token()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn val(s: &Settings, reg: &Registry, id: &str) -> Value {
        s.current(reg, id)
    }

    #[test]
    fn builds_the_registry_and_reports_problems() {
        let reg = registry();
        let ids: Vec<&str> = reg.entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "look.mode",
                "look.style",
                "look.tint",
                "look.hue",
                "look.text",
                "sound.player",
                "music.folders"
            ]
        );
        assert_eq!(reg.problems.len(), 2, "{:?}", reg.problems);
        assert_eq!(
            reg.entry("look.style").unwrap().kind,
            Kind::Choice(vec!["zenith".into(), "abyss".into(), "hive".into()])
        );
    }

    #[test]
    fn folders_are_checked_trimmed_and_kept_unique() {
        let reg = registry();
        let e = reg.entry("music.folders").unwrap();
        assert_eq!(e.default, Value::Arr(vec![Value::from("~/Music")]));
        let v = json::parse(r#"["/a"," ~/b ","/a","",  "~"]"#).unwrap();
        assert!(e.check(&v).is_err(), "three folders is more than max 2");
        let v = json::parse(r#"["/a"," ~/b/ ","/a/",""]"#).unwrap();
        assert_eq!(e.check(&v).unwrap().to_json(), r#"["/a","~/b"]"#);
        for bad in [r#"["music"]"#, r#""/a""#, r#"[1]"#, r#"["~user/x"]"#] {
            assert!(e.check(&json::parse(bad).unwrap()).is_err(), "{bad}");
        }
        let style = reg.entry("look.style").unwrap();
        assert_eq!(
            style.raw.get("options").unwrap().to_json(),
            r#"[{"value":"zenith","label":"zenith"},{"value":"abyss","label":"abyss"},{"value":"hive","label":"hive"}]"#
        );
    }

    #[test]
    fn checks_values_by_kind() {
        let reg = registry();
        let e = |id| reg.entry(id).unwrap();
        assert!(e("look.mode").check(&"dark".into()).is_ok());
        assert!(e("look.mode").check(&"blue".into()).is_err());
        assert!(e("look.tint").check(&"true".into()).is_err());
        assert_eq!(e("look.hue").check(&Value::Num(10.4)), Ok(Value::Num(10.0)));
        assert!(e("look.hue").check(&Value::Num(360.0)).is_err());
        assert!(e("look.text").check(&Value::Num(125.0)).is_ok());
        assert!(e("look.text").check(&"125".into()).is_err());
        assert!(e("sound.player").check(&Value::Null).is_err());
    }

    #[test]
    fn one_gesture_is_one_change_and_undo_redo_are_one_move_each() {
        let reg = registry();
        let dir = temp();
        let (mut s, _) = Settings::load(&dir);
        let both = [
            ("look.mode".to_string(), Value::from("dark")),
            ("look.tint".to_string(), Value::Bool(true)),
        ];
        assert_eq!(s.apply(&reg, &both).unwrap(), Some(1));
        assert_eq!(
            s.apply(&reg, &[("look.hue".into(), Value::Num(30.0))])
                .unwrap(),
            Some(2)
        );
        assert_eq!(
            s.apply(&reg, &[("look.hue".into(), Value::Num(30.0))])
                .unwrap(),
            None
        );
        assert_eq!(s.undo().unwrap().unwrap().seq, 2);
        assert_eq!(val(&s, &reg, "look.hue"), Value::Num(250.0));
        assert_eq!(s.undo().unwrap().unwrap().seq, 1);
        assert_eq!(val(&s, &reg, "look.mode"), Value::from("auto"));
        assert_eq!(val(&s, &reg, "look.tint"), Value::Bool(false));
        assert!(s.undo().unwrap().is_none());
        assert_eq!(s.redo().unwrap().unwrap().seq, 1);
        assert_eq!(val(&s, &reg, "look.mode"), Value::from("dark"));
        // A new change after an undo drops the redo tail.
        s.apply(&reg, &[("look.mode".into(), Value::from("light"))])
            .unwrap();
        assert!(s.redo().unwrap().is_none());
        // It all survives a reload.
        let (again, notes) = Settings::load(&dir);
        assert!(notes.is_empty());
        assert_eq!(val(&again, &reg, "look.mode"), Value::from("light"));
        assert_eq!(again.undo_next().unwrap().seq, 3);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn history_restores_and_resets_as_one_change_each() {
        let reg = registry();
        let dir = temp();
        let (mut s, _) = Settings::load(&dir);
        let one = |id: &str, v: Value| [(id.to_string(), v)];
        let first = s
            .apply_by(&reg, &one("look.mode", Value::from("dark")), "wish")
            .unwrap()
            .unwrap();
        s.apply(&reg, &one("look.tint", Value::Bool(true))).unwrap();
        s.apply_by(&reg, &one("look.mode", Value::from("light")), "ask")
            .unwrap();
        // Who made each is kept in the file; an old file without it reads as yours.
        let (again, _) = Settings::load(&dir);
        let by: Vec<&str> = again.log_view().0.iter().map(|c| c.by).collect();
        assert_eq!(by, ["wish", "you", "ask"]);
        let text = fs::read_to_string(dir.join("settings.json")).unwrap();
        let old = text.replace("\"by\": \"wish\",", "");
        assert_ne!(old, text);
        fs::write(dir.join("settings.json"), old).unwrap();
        let (again, _) = Settings::load(&dir);
        assert_eq!(again.log_view().0[0].by, "you");
        assert_eq!(by_name("constructor"), "you");
        // Restore to here: right after the first change, Mode was Dark and Tint off
        // (followed its default), as one new change that one undo takes back.
        let back = s.values_after(first).unwrap();
        assert_eq!(
            back,
            vec![
                ("look.mode".to_string(), Value::from("dark")),
                ("look.tint".to_string(), Value::Null),
            ]
        );
        s.apply_saved(&reg, &back, "restore").unwrap().unwrap();
        assert_eq!(val(&s, &reg, "look.mode"), Value::from("dark"));
        assert_eq!(val(&s, &reg, "look.tint"), Value::Bool(false));
        assert_eq!(s.undo_next().map(|c| c.by), Some("restore"));
        s.undo().unwrap();
        assert_eq!(val(&s, &reg, "look.mode"), Value::from("light"));
        assert_eq!(val(&s, &reg, "look.tint"), Value::Bool(true));
        // An undone change cannot be gone back to; one never kept is gone.
        let newest = s.redo_next().unwrap().seq;
        assert!(s.values_after(newest).unwrap_err().contains("undone"));
        assert!(s.values_after(999).unwrap_err().contains("no longer kept"));
        // Restoring to how it is now writes nothing.
        let now = s.undo_next().unwrap().seq;
        assert!(s.values_after(now).unwrap().is_empty());
        // Reset to defaults: only what differs from its default, as one change.
        s.apply(&reg, &one("look.hue", Value::Num(250.0))).unwrap();
        let reset = s.reset_targets(&reg);
        assert_eq!(
            reset,
            vec![
                ("look.mode".to_string(), Value::Null),
                ("look.tint".to_string(), Value::Null),
            ]
        );
        s.apply_saved(&reg, &reset, "reset").unwrap().unwrap();
        assert_eq!(val(&s, &reg, "look.mode"), Value::from("auto"));
        assert!(s.reset_targets(&reg).is_empty());
        assert_eq!(s.apply_saved(&reg, &reset, "reset").unwrap(), None);
        s.undo().unwrap();
        assert_eq!(val(&s, &reg, "look.mode"), Value::from("light"));
        // A value the registry no longer accepts is left alone, never written.
        assert_eq!(
            s.apply_saved(&reg, &one("look.mode", Value::from("plaid")), "restore")
                .unwrap(),
            None
        );
        assert_eq!(
            s.apply_saved(&reg, &one("nope", Value::Null), "restore")
                .unwrap(),
            None
        );
    }

    #[test]
    fn a_restore_skips_what_would_not_change_in_effect() {
        let reg = registry();
        let dir = temp();
        let (mut s, _) = Settings::load(&dir);
        let one = |id: &str, v: Value| [(id.to_string(), v)];
        // Mode set to Dark, then back to Auto by hand: "auto" is now saved, the same
        // in effect as following its "auto" default.
        s.apply(&reg, &[("look.mode".into(), Value::from("dark"))])
            .unwrap();
        s.apply(&reg, &[("look.mode".into(), Value::from("auto"))])
            .unwrap();
        assert_eq!(s.stored("look.mode"), Some(&Value::from("auto")));
        assert!(s
            .saved_steps(&reg, &one("look.mode", Value::Null))
            .is_empty());
        assert_eq!(
            s.apply_saved(&reg, &one("look.mode", Value::Null), "restore")
                .unwrap(),
            None,
            "no change is recorded that changes nothing"
        );
        // A real difference still goes through, and only it.
        let both = [
            ("look.mode".to_string(), Value::Null),
            ("look.hue".to_string(), Value::Num(40.0)),
        ];
        assert_eq!(
            s.saved_steps(&reg, &both),
            vec![("look.hue".to_string(), Value::Null, Value::Num(40.0))]
        );
    }

    #[test]
    fn undo_returns_to_following_the_default() {
        let reg = registry();
        let dir = temp();
        let (mut s, _) = Settings::load(&dir);
        s.apply(&reg, &[("look.hue".into(), Value::Num(10.0))])
            .unwrap();
        let undone = s.undo().unwrap().unwrap();
        // A value cleared to its default is said as the default's value.
        assert_eq!(describe(&undone, &reg), "look.hue: 250 to 10");
        assert!(
            s.stored("look.hue").is_none(),
            "undo leaves the default in charge"
        );
        assert_eq!(val(&s, &reg, "look.hue"), Value::Num(250.0));
        s.redo().unwrap();
        assert_eq!(s.stored("look.hue"), Some(&Value::Num(10.0)));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_file_falls_back_to_the_spare() {
        let reg = registry();
        let dir = temp();
        let (mut s, _) = Settings::load(&dir);
        s.apply(&reg, &[("look.mode".into(), Value::from("dark"))])
            .unwrap();
        s.apply(&reg, &[("look.mode".into(), Value::from("light"))])
            .unwrap();
        fs::remove_file(dir.join("settings.json")).unwrap();
        let (s2, notes) = Settings::load(&dir);
        assert_eq!(val(&s2, &reg, "look.mode"), Value::from("dark"));
        assert!(notes[0].contains("missing"), "{notes:?}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_refused_value_changes_nothing() {
        let reg = registry();
        let dir = temp();
        let (mut s, _) = Settings::load(&dir);
        let mixed = [
            ("look.mode".to_string(), Value::from("dark")),
            ("look.hue".to_string(), Value::Num(999.0)),
        ];
        assert!(s.apply(&reg, &mixed).is_err());
        assert!(s.apply(&reg, &[("nope".into(), Value::Null)]).is_err());
        assert_eq!(val(&s, &reg, "look.mode"), Value::from("auto"));
        assert!(!dir.join("settings.json").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_log_keeps_its_limit() {
        let reg = registry();
        let dir = temp();
        let (mut s, _) = Settings::load(&dir);
        for i in 0..(LOG_LIMIT + 5) {
            s.apply(&reg, &[("look.hue".into(), Value::Num((i % 300) as f64))])
                .unwrap();
        }
        assert_eq!(s.recent(usize::MAX).len(), LOG_LIMIT);
        let mut undone = 0;
        while s.undo().unwrap().is_some() {
            undone += 1;
        }
        assert_eq!(undone, LOG_LIMIT);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_damaged_file_falls_back_to_the_spare_then_to_defaults() {
        let reg = registry();
        let dir = temp();
        let (mut s, _) = Settings::load(&dir);
        s.apply(&reg, &[("look.mode".into(), Value::from("dark"))])
            .unwrap();
        s.apply(&reg, &[("look.mode".into(), Value::from("light"))])
            .unwrap();
        fs::write(dir.join("settings.json"), b"{\"format\":").unwrap();
        let (s2, notes) = Settings::load(&dir);
        assert_eq!(val(&s2, &reg, "look.mode"), Value::from("dark"));
        assert_eq!(notes.len(), 1, "{notes:?}");
        fs::write(dir.join("settings.json"), b"garbage").unwrap();
        fs::write(dir.join("settings.prev.json"), b"garbage").unwrap();
        let (s3, notes) = Settings::load(&dir);
        assert_eq!(val(&s3, &reg, "look.mode"), Value::from("auto"));
        assert!(notes[0].contains("defaults"));
        let kept = fs::read_dir(&dir)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains("damaged")
            })
            .count();
        assert_eq!(kept, 3, "every damaged file is kept");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn values_the_registry_no_longer_takes_are_ignored_but_kept() {
        let reg = registry();
        let dir = temp();
        fs::write(
            dir.join("settings.json"),
            br#"{"format":"zenith-settings","values":{"look.mode":"sepia","gone.one":1},"log":[],"cursor":0,"next":1}"#,
        )
        .unwrap();
        let (s, notes) = Settings::load(&dir);
        assert!(notes.is_empty());
        let (eff, ignored) = s.effective(&reg);
        assert!(eff.contains(&("look.mode".to_string(), Value::from("auto"))));
        assert_eq!(ignored.len(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn when_rules_read_as_the_faces_read_them() {
        let v = |pairs: &[(&str, Value)]| -> Vec<(String, Value)> {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect()
        };
        let vals = v(&[
            ("look.style", Value::from("zenith")),
            ("look.tint", Value::Bool(false)),
            ("look.hueSource", Value::from("fixed")),
            ("look.hue", Value::Num(250.0)),
        ]);
        assert!(when_holds("", &vals));
        assert!(when_holds("look.style=zenith", &vals));
        assert!(!when_holds("look.style!=zenith", &vals));
        assert!(!when_holds("look.tint", &vals));
        assert!(when_holds("!look.tint", &vals));
        assert!(!when_holds("look.tint&look.style=zenith", &vals));
        assert!(when_holds(
            "look.hueSource=fixed&look.style=zenith|!look.tint&look.style=zenith",
            &vals
        ));
        assert!(when_holds("look.tint|look.style!=abyss", &vals));
        assert!(when_holds("look.hue=250", &vals));
        assert!(!when_holds("missing", &vals));
        assert!(when_holds("missing!=x", &vals));
    }

    #[test]
    fn folder_entries_accept_unix_tilde_and_windows_drive_paths() {
        let entry = Entry {
            id: "music.folders".into(),
            label: "Music folders".into(),
            group: "Sound".into(),
            help: String::new(),
            kind: Kind::Folders { max: 4 },
            default: Value::Arr(vec![]),
            raw: Value::Null,
        };
        let got = entry
            .check(&Value::Arr(vec![
                Value::from(" ~/Music/ "),
                Value::from("~\\Music\\"),
                Value::from("D:\\Music\\"),
                Value::from("D:\\"),
            ]))
            .unwrap();
        assert_eq!(
            got,
            Value::Arr(vec![
                Value::from("~/Music"),
                Value::from("~\\Music"),
                Value::from("D:\\Music"),
                Value::from("D:\\"),
            ])
        );
        assert!(entry
            .check(&Value::Arr(vec![Value::from("D:relative")]))
            .is_err());
    }
}
