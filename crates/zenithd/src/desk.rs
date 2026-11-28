//! Today, Focus, Habits and Snippets store (`ZENITH_HOME/desk/state.json`).
//!
//! Keeps daily tasks, 7-day habits, focus sessions and saved snippets in one
//! plain, human-readable atomic JSON file with an in-memory one-move undo/redo
//! stack (Creed 1: every change undoes in one move; Creed 7: plain files).

use crate::json::{self, Value};
use crate::util::{now_ms, random_u64, write_atomic};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_TITLE: usize = 160;
const MAX_TAG: usize = 32;
const MAX_BODY: usize = 8000;
const MAX_TASKS_DEFAULT: usize = 500;
const MAX_HABITS_DEFAULT: usize = 40;
const MAX_SNIPPETS_DEFAULT: usize = 300;
const MAX_SESSIONS_DEFAULT: usize = 500;
const MAX_UNDO_DEFAULT: usize = 40;

const LANES: [&str; 3] = ["today", "next", "someday"];
const SNIPPET_KINDS: [&str; 4] = ["command", "prompt", "link", "note"];

/// Configurable item limits loaded from `registry/desk.json`.
#[derive(Clone, Debug)]
pub struct Rules {
    /// Maximum tasks retained.
    pub max_tasks: usize,
    /// Maximum daily habits retained.
    pub max_habits: usize,
    /// Maximum snippets retained.
    pub max_snippets: usize,
    /// Maximum focus sessions retained.
    pub max_sessions: usize,
    /// Maximum undo steps kept in memory.
    pub max_undo: usize,
}

impl Rules {
    /// Parses limits from `registry/desk.json`, falling back to safe defaults.
    pub fn from(v: &Value) -> Rules {
        let lim = v.get("limits");
        let num = |k: &str, def: usize| -> usize {
            lim.and_then(|l| l.get(k))
                .and_then(Value::as_f64)
                .map(|n| n.clamp(1.0, 5000.0) as usize)
                .unwrap_or(def)
        };
        Rules {
            max_tasks: num("maxTasks", MAX_TASKS_DEFAULT),
            max_habits: num("maxHabits", MAX_HABITS_DEFAULT),
            max_snippets: num("maxSnippets", MAX_SNIPPETS_DEFAULT),
            max_sessions: num("maxSessions", MAX_SESSIONS_DEFAULT),
            max_undo: num("maxUndo", MAX_UNDO_DEFAULT),
        }
    }
}

/// One daily task in Today, Next or Later.
#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    /// Unique task identifier.
    pub id: String,
    /// Plain task title.
    pub title: String,
    /// Whether the task has been completed.
    pub done: bool,
    /// Priority lane (`today`, `next` or `someday`).
    pub lane: String,
    /// Optional short tag without `#`.
    pub tag: String,
    /// Creation time in Unix milliseconds.
    pub created_at: u64,
    /// Completion time in Unix milliseconds, if done.
    pub done_at: Option<u64>,
}

/// One daily habit tracked across calendar days.
#[derive(Clone, Debug, PartialEq)]
pub struct Habit {
    /// Unique habit identifier.
    pub id: String,
    /// Habit display name.
    pub name: String,
    /// Sorted `YYYY-MM-DD` dates checked off.
    pub days: Vec<String>,
    /// Creation time in Unix milliseconds.
    pub created_at: u64,
}

/// One completed focus timer block.
#[derive(Clone, Debug, PartialEq)]
pub struct FocusSession {
    /// Unique session identifier.
    pub id: String,
    /// What the session focused on.
    pub label: String,
    /// Duration in minutes.
    pub minutes: u32,
    /// Completion time in Unix milliseconds.
    pub completed_at: u64,
}

/// One saved snippet, command, prompt or bookmark.
#[derive(Clone, Debug, PartialEq)]
pub struct Snippet {
    /// Unique snippet identifier.
    pub id: String,
    /// Snippet title.
    pub title: String,
    /// Category (`command`, `prompt`, `link` or `note`).
    pub kind: String,
    /// Snippet body text.
    pub body: String,
    /// Lowercase tags for search and filtering.
    pub tags: Vec<String>,
    /// Whether pinned to the top of the list.
    pub pinned: bool,
    /// Last update time in Unix milliseconds.
    pub updated_at: u64,
}

/// All persisted desk collections.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeskData {
    /// Saved tasks.
    pub tasks: Vec<Task>,
    /// Saved daily habits.
    pub habits: Vec<Habit>,
    /// Completed focus sessions, newest first.
    pub sessions: Vec<FocusSession>,
    /// Saved snippets, newest first.
    pub snippets: Vec<Snippet>,
}

#[derive(Clone, Debug)]
struct UndoStep {
    what: String,
    before: DeskData,
    after: DeskData,
}

/// Fields to update on an existing snippet.
#[derive(Clone, Debug, Default)]
pub struct SnippetPatch<'a> {
    /// New title, if provided.
    pub title: Option<&'a str>,
    /// New category (`command`, `prompt`, `link` or `note`), if provided.
    pub kind: Option<&'a str>,
    /// New body text, if provided.
    pub body: Option<&'a str>,
    /// New tag list, if provided.
    pub tags: Option<Vec<String>>,
    /// New pinned state, if provided.
    pub pinned: Option<bool>,
}

/// Persisted Desk store rooted at `ZENITH_HOME/desk`.
#[derive(Clone, Debug)]
pub struct Desk {
    root: PathBuf,
    /// Current desk data in memory and on disk.
    pub data: DeskData,
    undo_stack: Vec<UndoStep>,
    redo_stack: Vec<UndoStep>,
    unreadable: bool,
}

impl Desk {
    /// Loads existing desk data from `home/desk/state.json`, or starts empty.
    pub fn open(home: &Path) -> (Desk, Option<String>) {
        let root = home.join("desk");
        let path = root.join("state.json");
        let mut desk = Desk {
            root,
            data: DeskData::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            unreadable: false,
        };
        match fs::read_to_string(&path) {
            Ok(text) => match parse_data(&text) {
                Some(data) => {
                    desk.data = data;
                    (desk, None)
                }
                None => {
                    desk.unreadable = true;
                    (
                        desk,
                        Some(format!(
                            "Could not read {}; it will be set aside before saving a fresh copy.",
                            path.display()
                        )),
                    )
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (desk, None),
            Err(e) => {
                desk.unreadable = true;
                (
                    desk,
                    Some(format!("Could not open {}: {e}.", path.display())),
                )
            }
        }
    }

    fn state_path(&self) -> PathBuf {
        self.root.join("state.json")
    }

    fn persist(&mut self) -> Result<(), String> {
        let path = self.state_path();
        if self.unreadable && path.exists() {
            let aside = self.root.join(format!(
                "state.json.unreadable-{}-{:x}",
                now_ms(),
                random_u64() & 0xffff
            ));
            fs::rename(&path, &aside)
                .map_err(|e| format!("could not move unreadable desk file aside: {e}"))?;
            self.unreadable = false;
        }
        let body = data_to_json(&self.data).to_pretty();
        write_atomic(&path, body.as_bytes()).map_err(|e| format!("could not save desk state: {e}"))
    }

    fn commit(&mut self, what: String, next: DeskData, max_undo: usize) -> Result<(), String> {
        let before = self.data.clone();
        self.data = next.clone();
        if let Err(e) = self.persist() {
            self.data = before;
            return Err(e);
        }
        self.undo_stack.push(UndoStep {
            what,
            before,
            after: next,
        });
        while self.undo_stack.len() > max_undo.max(1) {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
        Ok(())
    }

    /// Adds a new task at the top of the list.
    pub fn add_task(
        &mut self,
        title: &str,
        lane: &str,
        tag: &str,
        rules: &Rules,
    ) -> Result<Task, String> {
        let title = clean_line(title, MAX_TITLE);
        if title.is_empty() {
            return Err("task title cannot be empty".into());
        }
        if self.data.tasks.len() >= rules.max_tasks {
            return Err(format!("at most {} tasks are kept", rules.max_tasks));
        }
        let lane = if LANES.contains(&lane) { lane } else { "today" };
        let tag = clean_line(tag, MAX_TAG);
        let task = Task {
            id: make_id("t"),
            title: title.clone(),
            done: false,
            lane: lane.to_string(),
            tag,
            created_at: now_ms(),
            done_at: None,
        };
        let mut next = self.data.clone();
        next.tasks.insert(0, task.clone());
        self.commit(format!("Added task “{title}”"), next, rules.max_undo)?;
        Ok(task)
    }

    /// Toggles a task between active and completed.
    pub fn toggle_task(&mut self, id: &str, rules: &Rules) -> Result<Task, String> {
        let mut next = self.data.clone();
        let Some(t) = next.tasks.iter_mut().find(|t| t.id == id) else {
            return Err("there is no task with that id".into());
        };
        t.done = !t.done;
        t.done_at = if t.done { Some(now_ms()) } else { None };
        let out = t.clone();
        let verb = if out.done { "Completed" } else { "Reopened" };
        self.commit(format!("{verb} “{}”", out.title), next, rules.max_undo)?;
        Ok(out)
    }

    /// Updates a task's title, lane or tag.
    pub fn update_task(
        &mut self,
        id: &str,
        title: Option<&str>,
        lane: Option<&str>,
        tag: Option<&str>,
        rules: &Rules,
    ) -> Result<Task, String> {
        let mut next = self.data.clone();
        let Some(t) = next.tasks.iter_mut().find(|t| t.id == id) else {
            return Err("there is no task with that id".into());
        };
        if let Some(raw) = title {
            let clean = clean_line(raw, MAX_TITLE);
            if clean.is_empty() {
                return Err("task title cannot be empty".into());
            }
            t.title = clean;
        }
        if let Some(l) = lane {
            if !LANES.contains(&l) {
                return Err("lane must be today, next or someday".into());
            }
            t.lane = l.to_string();
        }
        if let Some(tg) = tag {
            t.tag = clean_line(tg, MAX_TAG);
        }
        let out = t.clone();
        self.commit(format!("Updated “{}”", out.title), next, rules.max_undo)?;
        Ok(out)
    }

    /// Removes a task by id.
    pub fn delete_task(&mut self, id: &str, rules: &Rules) -> Result<(), String> {
        let mut next = self.data.clone();
        let Some(idx) = next.tasks.iter().position(|t| t.id == id) else {
            return Err("there is no task with that id".into());
        };
        let removed = next.tasks.remove(idx);
        self.commit(format!("Removed “{}”", removed.title), next, rules.max_undo)
    }

    /// Removes all completed tasks as one undoable step.
    pub fn clear_done_tasks(&mut self, rules: &Rules) -> Result<usize, String> {
        let mut next = self.data.clone();
        let before_len = next.tasks.len();
        next.tasks.retain(|t| !t.done);
        let removed = before_len - next.tasks.len();
        if removed == 0 {
            return Ok(0);
        }
        self.commit(
            format!("Cleared {removed} completed tasks"),
            next,
            rules.max_undo,
        )?;
        Ok(removed)
    }

    /// Adds a daily habit.
    pub fn add_habit(&mut self, name: &str, rules: &Rules) -> Result<Habit, String> {
        let name = clean_line(name, 80);
        if name.is_empty() {
            return Err("habit name cannot be empty".into());
        }
        if self.data.habits.len() >= rules.max_habits {
            return Err(format!("at most {} habits are kept", rules.max_habits));
        }
        let habit = Habit {
            id: make_id("h"),
            name: name.clone(),
            days: Vec::new(),
            created_at: now_ms(),
        };
        let mut next = self.data.clone();
        next.habits.push(habit.clone());
        self.commit(format!("Added habit “{name}”"), next, rules.max_undo)?;
        Ok(habit)
    }

    /// Toggles a calendar day (`YYYY-MM-DD`) on a habit.
    pub fn toggle_habit_day(
        &mut self,
        id: &str,
        day: &str,
        rules: &Rules,
    ) -> Result<Habit, String> {
        if !valid_day(day) {
            return Err("day must be YYYY-MM-DD".into());
        }
        let mut next = self.data.clone();
        let Some(h) = next.habits.iter_mut().find(|h| h.id == id) else {
            return Err("there is no habit with that id".into());
        };
        let checked = if let Some(pos) = h.days.iter().position(|d| d == day) {
            h.days.remove(pos);
            false
        } else {
            h.days.push(day.to_string());
            h.days.sort();
            h.days.dedup();
            // Keep up to the most recent 180 check-in days.
            if h.days.len() > 180 {
                let drop_n = h.days.len() - 180;
                h.days.drain(0..drop_n);
            }
            true
        };
        let out = h.clone();
        let verb = if checked { "Checked" } else { "Unchecked" };
        self.commit(
            format!("{verb} “{}” for {day}", out.name),
            next,
            rules.max_undo,
        )?;
        Ok(out)
    }

    /// Removes a habit by id.
    pub fn delete_habit(&mut self, id: &str, rules: &Rules) -> Result<(), String> {
        let mut next = self.data.clone();
        let Some(idx) = next.habits.iter().position(|h| h.id == id) else {
            return Err("there is no habit with that id".into());
        };
        let removed = next.habits.remove(idx);
        self.commit(
            format!("Removed habit “{}”", removed.name),
            next,
            rules.max_undo,
        )
    }

    /// Records a completed focus block.
    pub fn log_focus(
        &mut self,
        label: &str,
        minutes: u32,
        rules: &Rules,
    ) -> Result<FocusSession, String> {
        let mins = minutes.clamp(1, 240);
        let label = clean_line(label, 100);
        let label = if label.is_empty() {
            "Focus session".to_string()
        } else {
            label
        };
        let session = FocusSession {
            id: make_id("f"),
            label: label.clone(),
            minutes: mins,
            completed_at: now_ms(),
        };
        let mut next = self.data.clone();
        next.sessions.insert(0, session.clone());
        next.sessions.truncate(rules.max_sessions);
        self.commit(
            format!("Logged {mins} min focus: {label}"),
            next,
            rules.max_undo,
        )?;
        Ok(session)
    }

    /// Saves a new snippet or bookmark.
    pub fn add_snippet(
        &mut self,
        title: &str,
        kind: &str,
        body: &str,
        tags: Vec<String>,
        rules: &Rules,
    ) -> Result<Snippet, String> {
        let title = clean_line(title, MAX_TITLE);
        let body = clean_body(body, MAX_BODY);
        if title.is_empty() {
            return Err("snippet title cannot be empty".into());
        }
        if body.is_empty() {
            return Err("snippet content cannot be empty".into());
        }
        if self.data.snippets.len() >= rules.max_snippets {
            return Err(format!("at most {} snippets are kept", rules.max_snippets));
        }
        let kind = if SNIPPET_KINDS.contains(&kind) {
            kind
        } else {
            "note"
        };
        let tags = clean_tags(tags);
        let snippet = Snippet {
            id: make_id("s"),
            title: title.clone(),
            kind: kind.to_string(),
            body,
            tags,
            pinned: false,
            updated_at: now_ms(),
        };
        let mut next = self.data.clone();
        next.snippets.insert(0, snippet.clone());
        self.commit(format!("Saved snippet “{title}”"), next, rules.max_undo)?;
        Ok(snippet)
    }

    /// Edits or pins an existing snippet.
    pub fn update_snippet(
        &mut self,
        id: &str,
        patch: SnippetPatch<'_>,
        rules: &Rules,
    ) -> Result<Snippet, String> {
        let mut next = self.data.clone();
        let Some(s) = next.snippets.iter_mut().find(|s| s.id == id) else {
            return Err("there is no snippet with that id".into());
        };
        if let Some(raw) = patch.title {
            let clean = clean_line(raw, MAX_TITLE);
            if clean.is_empty() {
                return Err("snippet title cannot be empty".into());
            }
            s.title = clean;
        }
        if let Some(k) = patch.kind {
            if !SNIPPET_KINDS.contains(&k) {
                return Err("kind must be command, prompt, link or note".into());
            }
            s.kind = k.to_string();
        }
        if let Some(raw) = patch.body {
            let clean = clean_body(raw, MAX_BODY);
            if clean.is_empty() {
                return Err("snippet content cannot be empty".into());
            }
            s.body = clean;
        }
        if let Some(ts) = patch.tags {
            s.tags = clean_tags(ts);
        }
        if let Some(pin) = patch.pinned {
            s.pinned = pin;
        }
        s.updated_at = now_ms();
        let out = s.clone();
        self.commit(
            format!("Updated snippet “{}”", out.title),
            next,
            rules.max_undo,
        )?;
        Ok(out)
    }

    /// Removes a snippet by id.
    pub fn delete_snippet(&mut self, id: &str, rules: &Rules) -> Result<(), String> {
        let mut next = self.data.clone();
        let Some(idx) = next.snippets.iter().position(|s| s.id == id) else {
            return Err("there is no snippet with that id".into());
        };
        let removed = next.snippets.remove(idx);
        self.commit(
            format!("Removed snippet “{}”", removed.title),
            next,
            rules.max_undo,
        )
    }

    /// Undoes the last desk change in one move.
    pub fn undo(&mut self) -> Result<Option<String>, String> {
        let Some(step) = self.undo_stack.pop() else {
            return Ok(None);
        };
        let current = self.data.clone();
        self.data = step.before.clone();
        if let Err(e) = self.persist() {
            self.data = current;
            self.undo_stack.push(step);
            return Err(e);
        }
        let what = step.what.clone();
        self.redo_stack.push(step);
        Ok(Some(what))
    }

    /// Redoes the last undone desk change.
    pub fn redo(&mut self) -> Result<Option<String>, String> {
        let Some(step) = self.redo_stack.pop() else {
            return Ok(None);
        };
        let current = self.data.clone();
        self.data = step.after.clone();
        if let Err(e) = self.persist() {
            self.data = current;
            self.redo_stack.push(step);
            return Err(e);
        }
        let what = step.what.clone();
        self.undo_stack.push(step);
        Ok(Some(what))
    }

    /// Serialises the desk snapshot along with declarative presets from `registry/desk.json`.
    pub fn snapshot_json(&self, registry: &Value) -> Value {
        let undo = json::obj([
            ("canUndo", Value::Bool(!self.undo_stack.is_empty())),
            ("canRedo", Value::Bool(!self.redo_stack.is_empty())),
            (
                "undoWhat",
                self.undo_stack
                    .last()
                    .map(|s| Value::from(s.what.as_str()))
                    .unwrap_or(Value::Null),
            ),
            (
                "redoWhat",
                self.redo_stack
                    .last()
                    .map(|s| Value::from(s.what.as_str()))
                    .unwrap_or(Value::Null),
            ),
        ]);
        let mut out = data_to_json(&self.data);
        out.set("undo", undo);
        out.set("unreadable", Value::Bool(self.unreadable));
        if let Some(lanes) = registry.get("lanes") {
            out.set("lanes", lanes.clone());
        }
        if let Some(presets) = registry.get("focusPresets") {
            out.set("focusPresets", presets.clone());
        }
        if let Some(kinds) = registry.get("snippetKinds") {
            out.set("snippetKinds", kinds.clone());
        }
        if let Some(starters) = registry.get("starterTasks") {
            out.set("starterTasks", starters.clone());
        }
        if let Some(starters) = registry.get("starterHabits") {
            out.set("starterHabits", starters.clone());
        }
        out
    }
}

fn make_id(prefix: &str) -> String {
    format!("{prefix}-{:x}-{:04x}", now_ms(), random_u64() & 0xffff)
}

fn clean_line(s: &str, max_chars: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(max_chars)
        .collect()
}

fn clean_body(s: &str, max_chars: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect::<String>()
        .trim()
        .chars()
        .take(max_chars)
        .collect()
}

fn clean_tags(tags: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for raw in tags {
        let t = clean_line(&raw, MAX_TAG).to_lowercase();
        if !t.is_empty() && !out.contains(&t) {
            out.push(t);
            if out.len() >= 8 {
                break;
            }
        }
    }
    out
}

/// Validates a `YYYY-MM-DD` calendar date string.
pub fn valid_day(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let digits = |r: std::ops::Range<usize>| {
        let part = &s[r];
        part.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| part.parse::<u32>().ok())
            .flatten()
    };
    let (Some(y), Some(m), Some(d)) = (digits(0..4), digits(5..7), digits(8..10)) else {
        return false;
    };
    if !(2000..=2100).contains(&y) || !(1..=12).contains(&m) || d == 0 {
        return false;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0);
    let max_d = match m {
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    d <= max_d
}

fn data_to_json(d: &DeskData) -> Value {
    let tasks = d
        .tasks
        .iter()
        .map(|t| {
            json::obj([
                ("id", Value::from(t.id.as_str())),
                ("title", Value::from(t.title.as_str())),
                ("done", Value::Bool(t.done)),
                ("lane", Value::from(t.lane.as_str())),
                ("tag", Value::from(t.tag.as_str())),
                ("createdAt", Value::from(t.created_at)),
                ("doneAt", t.done_at.map(Value::from).unwrap_or(Value::Null)),
            ])
        })
        .collect();
    let habits = d
        .habits
        .iter()
        .map(|h| {
            json::obj([
                ("id", Value::from(h.id.as_str())),
                ("name", Value::from(h.name.as_str())),
                (
                    "days",
                    Value::Arr(h.days.iter().map(|s| Value::from(s.as_str())).collect()),
                ),
                ("createdAt", Value::from(h.created_at)),
            ])
        })
        .collect();
    let sessions = d
        .sessions
        .iter()
        .map(|f| {
            json::obj([
                ("id", Value::from(f.id.as_str())),
                ("label", Value::from(f.label.as_str())),
                ("minutes", Value::from(u64::from(f.minutes))),
                ("completedAt", Value::from(f.completed_at)),
            ])
        })
        .collect();
    let snippets = d
        .snippets
        .iter()
        .map(|s| {
            json::obj([
                ("id", Value::from(s.id.as_str())),
                ("title", Value::from(s.title.as_str())),
                ("kind", Value::from(s.kind.as_str())),
                ("body", Value::from(s.body.as_str())),
                (
                    "tags",
                    Value::Arr(s.tags.iter().map(|t| Value::from(t.as_str())).collect()),
                ),
                ("pinned", Value::Bool(s.pinned)),
                ("updatedAt", Value::from(s.updated_at)),
            ])
        })
        .collect();
    json::obj([
        ("version", Value::from(1u64)),
        ("tasks", Value::Arr(tasks)),
        ("habits", Value::Arr(habits)),
        ("sessions", Value::Arr(sessions)),
        ("snippets", Value::Arr(snippets)),
    ])
}

fn parse_data(text: &str) -> Option<DeskData> {
    let v = json::parse(text).ok()?;
    if !matches!(v, Value::Obj(_)) {
        return None;
    }
    let mut data = DeskData::default();
    if let Some(arr) = v.get("tasks").and_then(Value::as_array) {
        for it in arr {
            let (Some(id), Some(title)) = (it.str_of("id"), it.str_of("title")) else {
                continue;
            };
            let lane = it
                .str_of("lane")
                .filter(|l| LANES.contains(l))
                .unwrap_or("today");
            data.tasks.push(Task {
                id: id.to_string(),
                title: title.to_string(),
                done: matches!(it.get("done"), Some(Value::Bool(true))),
                lane: lane.to_string(),
                tag: it.str_of("tag").unwrap_or("").to_string(),
                created_at: it.get("createdAt").and_then(Value::as_f64).unwrap_or(0.0) as u64,
                done_at: it.get("doneAt").and_then(Value::as_f64).map(|n| n as u64),
            });
        }
    }
    if let Some(arr) = v.get("habits").and_then(Value::as_array) {
        for it in arr {
            let (Some(id), Some(name)) = (it.str_of("id"), it.str_of("name")) else {
                continue;
            };
            let days = it
                .get("days")
                .and_then(Value::as_array)
                .map(|ds| {
                    ds.iter()
                        .filter_map(Value::as_str)
                        .filter(|d| valid_day(d))
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            data.habits.push(Habit {
                id: id.to_string(),
                name: name.to_string(),
                days,
                created_at: it.get("createdAt").and_then(Value::as_f64).unwrap_or(0.0) as u64,
            });
        }
    }
    if let Some(arr) = v.get("sessions").and_then(Value::as_array) {
        for it in arr {
            let (Some(id), Some(label)) = (it.str_of("id"), it.str_of("label")) else {
                continue;
            };
            let minutes = it
                .get("minutes")
                .and_then(Value::as_f64)
                .map(|n| n.clamp(1.0, 240.0) as u32)
                .unwrap_or(25);
            data.sessions.push(FocusSession {
                id: id.to_string(),
                label: label.to_string(),
                minutes,
                completed_at: it.get("completedAt").and_then(Value::as_f64).unwrap_or(0.0) as u64,
            });
        }
    }
    if let Some(arr) = v.get("snippets").and_then(Value::as_array) {
        for it in arr {
            let (Some(id), Some(title), Some(body)) =
                (it.str_of("id"), it.str_of("title"), it.str_of("body"))
            else {
                continue;
            };
            let kind = it
                .str_of("kind")
                .filter(|k| SNIPPET_KINDS.contains(k))
                .unwrap_or("note");
            let tags = it
                .get("tags")
                .and_then(Value::as_array)
                .map(|ts| {
                    ts.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            data.snippets.push(Snippet {
                id: id.to_string(),
                title: title.to_string(),
                kind: kind.to_string(),
                body: body.to_string(),
                tags,
                pinned: matches!(it.get("pinned"), Some(Value::Bool(true))),
                updated_at: it.get("updatedAt").and_then(Value::as_f64).unwrap_or(0.0) as u64,
            });
        }
    }
    Some(data)
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    fn temp_home(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "zenith-desk-test-{name}-{}-{}",
            std::process::id(),
            random_u64() & 0xffff
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn tasks_habits_focus_snippets_roundtrip_and_undo() {
        let home = temp_home("roundtrip");
        let rules = Rules::from(&Value::Null);
        let (mut desk, note) = Desk::open(&home);
        assert!(note.is_none());

        let t = desk
            .add_task("Ship living Home", "today", "zenith", &rules)
            .unwrap();
        assert_eq!(desk.data.tasks.len(), 1);
        desk.toggle_task(&t.id, &rules).unwrap();
        assert!(desk.data.tasks[0].done);

        // Undo reopens it in one move; redo completes it again.
        assert!(desk.undo().unwrap().is_some());
        assert!(!desk.data.tasks[0].done);
        assert!(desk.redo().unwrap().is_some());
        assert!(desk.data.tasks[0].done);

        let h = desk.add_habit("Walk outside", &rules).unwrap();
        desk.toggle_habit_day(&h.id, "2026-11-28", &rules).unwrap();
        assert_eq!(desk.data.habits[0].days, vec!["2026-11-28"]);

        desk.log_focus("Deep build", 25, &rules).unwrap();
        assert_eq!(desk.data.sessions.len(), 1);

        let s = desk
            .add_snippet(
                "Zenith check",
                "command",
                "bin/zenith-dev check --tests",
                vec!["dev".into()],
                &rules,
            )
            .unwrap();
        desk.update_snippet(
            &s.id,
            SnippetPatch {
                pinned: Some(true),
                ..Default::default()
            },
            &rules,
        )
        .unwrap();
        assert!(desk.data.snippets[0].pinned);

        // Reload from disk and verify everything survived.
        let (reloaded, note2) = Desk::open(&home);
        assert!(note2.is_none());
        assert_eq!(reloaded.data, desk.data);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn corrupt_desk_file_is_set_aside_before_saving() {
        let home = temp_home("corrupt");
        let desk_dir = home.join("desk");
        fs::create_dir_all(&desk_dir).unwrap();
        fs::write(desk_dir.join("state.json"), "{broken json").unwrap();

        let (mut desk, note) = Desk::open(&home);
        assert!(note.is_some());
        assert!(desk.unreadable);

        let rules = Rules::from(&Value::Null);
        desk.add_task("Fresh task", "today", "", &rules).unwrap();
        assert!(!desk.unreadable);
        let kept: Vec<_> = fs::read_dir(&desk_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("state.json.unreadable-")
            })
            .collect();
        assert_eq!(kept.len(), 1);
        let _ = fs::remove_dir_all(&home);
    }
}
