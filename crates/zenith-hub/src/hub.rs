//! Hub state, pinned dock, recent opens, activity feed and merged Rust + Python app view.

use crate::json::{self, Value};
use crate::util::{json_err, json_ok, now_ms, read_json_file, write_atomic};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const MAX_STATE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_PINS: usize = 18;
const MAX_RECENTS: usize = 40;
const MAX_ACTIVITY: usize = 250;
const MAX_UNDO: usize = 40;

/// One recent app launch record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentEntry {
    /// App identifier (`calendar`, `files`, or bridged Forge name).
    pub id: String,
    /// Display label.
    pub label: String,
    /// `"rust"` or `"python-bridge"`.
    pub runtime: String,
    /// Last open timestamp (ms).
    pub opened_at: u64,
    /// Total open count.
    pub opens: u64,
}

/// One timestamped app-open event exposed to Calendar's timeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityEvent {
    /// App identifier.
    pub id: String,
    /// App display label.
    pub label: String,
    /// `"rust"` or `"python-bridge"`.
    pub runtime: String,
    /// Timestamp in ms since epoch.
    pub at: u64,
}

#[derive(Clone, Debug)]
struct HubSnapshot {
    why: String,
    pinned: Vec<String>,
    recents: Vec<RecentEntry>,
    initialized_pins: bool,
}

/// Persistent hub launcher state under `$ZENITH_HOME/hub/state.json`.
#[derive(Clone, Debug)]
pub struct HubStore {
    path: PathBuf,
    corrupt: Option<String>,
    initialized_pins: bool,
    pinned: Vec<String>,
    recents: Vec<RecentEntry>,
    activity: Vec<ActivityEvent>,
    undo_stack: Vec<HubSnapshot>,
    redo_stack: Vec<HubSnapshot>,
}

impl HubStore {
    /// Loads hub state from `$ZENITH_HOME/hub/state.json`, recording any corruption
    /// without overwriting the file.
    pub fn open(home: &Path) -> (HubStore, Option<String>) {
        let path = home.join("hub").join("state.json");
        match read_json_file(&path, MAX_STATE_BYTES) {
            Ok(None) => (
                HubStore {
                    path,
                    corrupt: None,
                    initialized_pins: false,
                    pinned: Vec::new(),
                    recents: Vec::new(),
                    activity: Vec::new(),
                    undo_stack: Vec::new(),
                    redo_stack: Vec::new(),
                },
                None,
            ),
            Ok(Some(v)) => {
                let initialized_pins = v.bool_of("initializedPins").unwrap_or(true);
                let pinned = v
                    .get("pinned")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        let mut out = Vec::new();
                        for x in arr {
                            if let Some(s) = x.as_str() {
                                if valid_app_id(s)
                                    && !out.iter().any(|e| e == s)
                                    && out.len() < MAX_PINS
                                {
                                    out.push(s.to_string());
                                }
                            }
                        }
                        out
                    })
                    .unwrap_or_default();
                let recents = v
                    .get("recents")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|r| {
                                let id = r.str_of("id")?;
                                if !valid_app_id(id) {
                                    return None;
                                }
                                Some(RecentEntry {
                                    id: id.to_string(),
                                    label: r
                                        .str_of("label")
                                        .unwrap_or(id)
                                        .chars()
                                        .take(80)
                                        .collect(),
                                    runtime: r
                                        .str_of("runtime")
                                        .unwrap_or("rust")
                                        .chars()
                                        .take(24)
                                        .collect(),
                                    opened_at: r.u64_of("openedAt").unwrap_or(0),
                                    opens: r.u64_of("opens").unwrap_or(1).max(1),
                                })
                            })
                            .take(MAX_RECENTS)
                            .collect()
                    })
                    .unwrap_or_default();
                let activity = v
                    .get("activity")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|a| {
                                let id = a.str_of("id")?;
                                if !valid_app_id(id) {
                                    return None;
                                }
                                Some(ActivityEvent {
                                    id: id.to_string(),
                                    label: a
                                        .str_of("label")
                                        .unwrap_or(id)
                                        .chars()
                                        .take(80)
                                        .collect(),
                                    runtime: a
                                        .str_of("runtime")
                                        .unwrap_or("rust")
                                        .chars()
                                        .take(24)
                                        .collect(),
                                    at: a.u64_of("at").unwrap_or(0),
                                })
                            })
                            .take(MAX_ACTIVITY)
                            .collect()
                    })
                    .unwrap_or_default();
                (
                    HubStore {
                        path,
                        corrupt: None,
                        initialized_pins,
                        pinned,
                        recents,
                        activity,
                        undo_stack: Vec::new(),
                        redo_stack: Vec::new(),
                    },
                    None,
                )
            }
            Err(why) => {
                let note = format!(
                    "Hub state could not be read ({why}); pins and recents are read-only until repaired."
                );
                (
                    HubStore {
                        path,
                        corrupt: Some(why),
                        initialized_pins: false,
                        pinned: Vec::new(),
                        recents: Vec::new(),
                        activity: Vec::new(),
                        undo_stack: Vec::new(),
                        redo_stack: Vec::new(),
                    },
                    Some(note),
                )
            }
        }
    }

    /// Recent app-open activity log for Calendar's timeline.
    pub fn activity(&self) -> &[ActivityEvent] {
        &self.activity
    }

    fn effective_pins(&self, registry: &Value) -> Vec<String> {
        if self.initialized_pins {
            return self.pinned.clone();
        }
        default_pins_from_registry(registry)
    }

    fn save(&self) -> Result<(), String> {
        if let Some(why) = &self.corrupt {
            return Err(format!(
                "hub state file is damaged ({why}); refusing to overwrite"
            ));
        }
        let doc = json::obj([
            ("initializedPins", Value::from(self.initialized_pins)),
            (
                "pinned",
                Value::Arr(
                    self.pinned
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
                        .map(|r| {
                            json::obj([
                                ("id", Value::from(r.id.as_str())),
                                ("label", Value::from(r.label.as_str())),
                                ("runtime", Value::from(r.runtime.as_str())),
                                ("openedAt", Value::from(r.opened_at)),
                                ("opens", Value::from(r.opens)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "activity",
                Value::Arr(
                    self.activity
                        .iter()
                        .map(|a| {
                            json::obj([
                                ("id", Value::from(a.id.as_str())),
                                ("label", Value::from(a.label.as_str())),
                                ("runtime", Value::from(a.runtime.as_str())),
                                ("at", Value::from(a.at)),
                            ])
                        })
                        .collect(),
                ),
            ),
        ]);
        write_atomic(&self.path, doc.to_pretty().as_bytes())
    }

    fn snapshot(&self, why: impl Into<String>) -> HubSnapshot {
        HubSnapshot {
            why: why.into(),
            pinned: self.pinned.clone(),
            recents: self.recents.clone(),
            initialized_pins: self.initialized_pins,
        }
    }

    fn commit_undo(&mut self, snap: HubSnapshot) -> Result<(), String> {
        self.save()?;
        self.undo_stack.push(snap);
        if self.undo_stack.len() > MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
        Ok(())
    }

    /// Toggles whether `id` is pinned in the hub dock (with one-move undo).
    pub fn toggle_pin(
        &mut self,
        registry: &Value,
        id: &str,
        label: &str,
    ) -> Result<String, String> {
        if !valid_app_id(id) {
            return Err("invalid app id".into());
        }
        let prev_pins = self.pinned.clone();
        let prev_init = self.initialized_pins;
        let current = self.effective_pins(registry);
        let shown = if label.trim().is_empty() {
            id
        } else {
            label.trim()
        };
        let (next, action) = if current.iter().any(|x| x == id) {
            (
                current.into_iter().filter(|x| x != id).collect::<Vec<_>>(),
                format!("Unpinned {shown}"),
            )
        } else {
            if current.len() >= MAX_PINS {
                return Err(format!("At most {MAX_PINS} apps may be pinned at once"));
            }
            let mut v = current;
            v.push(id.to_string());
            (v, format!("Pinned {shown}"))
        };
        let snap = HubSnapshot {
            why: action.clone(),
            pinned: prev_pins,
            recents: self.recents.clone(),
            initialized_pins: prev_init,
        };
        self.initialized_pins = true;
        self.pinned = next;
        if let Err(e) = self.commit_undo(snap) {
            self.pinned = prev_init
                .then_some(())
                .map(|()| Vec::new())
                .unwrap_or_default();
            self.initialized_pins = prev_init;
            return Err(e);
        }
        Ok(action)
    }

    /// Records that an app was opened in the hub, updating recents and activity.
    pub fn record_open(&mut self, id: &str, label: &str, runtime: &str) -> Result<(), String> {
        if !valid_app_id(id) {
            return Err("invalid app id".into());
        }
        let now = now_ms();
        let clean_label: String = if label.trim().is_empty() {
            id.to_string()
        } else {
            label.trim().chars().take(80).collect()
        };
        let clean_rt = if runtime == "python-bridge" {
            "python-bridge"
        } else {
            "rust"
        };
        let prev_recents = self.recents.clone();
        let prev_act = self.activity.clone();

        let opens = self
            .recents
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.opens.saturating_add(1))
            .unwrap_or(1);
        self.recents.retain(|r| r.id != id);
        self.recents.insert(
            0,
            RecentEntry {
                id: id.to_string(),
                label: clean_label.clone(),
                runtime: clean_rt.to_string(),
                opened_at: now,
                opens,
            },
        );
        self.recents.truncate(MAX_RECENTS);

        self.activity.insert(
            0,
            ActivityEvent {
                id: id.to_string(),
                label: clean_label,
                runtime: clean_rt.to_string(),
                at: now,
            },
        );
        self.activity.truncate(MAX_ACTIVITY);

        if let Err(e) = self.save() {
            self.recents = prev_recents;
            self.activity = prev_act;
            return Err(e);
        }
        Ok(())
    }

    /// Clears recent opens (undoable).
    pub fn clear_recents(&mut self) -> Result<String, String> {
        if self.recents.is_empty() {
            return Ok("No recent apps to clear".into());
        }
        let snap = self.snapshot("Cleared recent apps");
        let prev = self.recents.clone();
        self.recents.clear();
        if let Err(e) = self.commit_undo(snap) {
            self.recents = prev;
            return Err(e);
        }
        Ok("Cleared recent apps".into())
    }

    /// Undoes the last hub pin or recents change.
    pub fn undo(&mut self) -> Result<Option<String>, String> {
        let Some(snap) = self.undo_stack.pop() else {
            return Ok(None);
        };
        let redo_snap = self.snapshot(snap.why.clone());
        let prev = (
            self.pinned.clone(),
            self.recents.clone(),
            self.initialized_pins,
        );
        self.pinned = snap.pinned;
        self.recents = snap.recents;
        self.initialized_pins = snap.initialized_pins;
        if let Err(e) = self.save() {
            self.pinned = prev.0;
            self.recents = prev.1;
            self.initialized_pins = prev.2;
            return Err(e);
        }
        let what = redo_snap.why.clone();
        self.redo_stack.push(redo_snap);
        Ok(Some(what))
    }

    /// Redoes the last undone hub change.
    pub fn redo(&mut self) -> Result<Option<String>, String> {
        let Some(snap) = self.redo_stack.pop() else {
            return Ok(None);
        };
        let undo_snap = self.snapshot(snap.why.clone());
        let prev = (
            self.pinned.clone(),
            self.recents.clone(),
            self.initialized_pins,
        );
        self.pinned = snap.pinned;
        self.recents = snap.recents;
        self.initialized_pins = snap.initialized_pins;
        if let Err(e) = self.save() {
            self.pinned = prev.0;
            self.recents = prev.1;
            self.initialized_pins = prev.2;
            return Err(e);
        }
        let what = undo_snap.why.clone();
        self.undo_stack.push(undo_snap);
        Ok(Some(what))
    }

    /// Builds the complete merged Hub JSON from `hub-apps.json` and `forge_apps_json`.
    pub fn overview(&self, registry: &Value, forge_apps_json: &Value, remote: bool) -> Value {
        let pins = self.effective_pins(registry);
        let pin_set: HashSet<&str> = pins.iter().map(String::as_str).collect();
        let recent_map: HashMap<&str, &RecentEntry> =
            self.recents.iter().map(|r| (r.id.as_str(), r)).collect();

        let sections = registry
            .get("sections")
            .and_then(Value::as_array)
            .map(<[Value]>::to_vec)
            .unwrap_or_default();

        // Map every Forge app name superseded by a native Rust app -> (rust_id, rust_label).
        let mut ported_by: HashMap<String, (String, String)> = HashMap::new();
        let mut native_apps = Vec::new();
        let mut app_lookup: HashMap<String, Value> = HashMap::new();

        for raw in registry
            .get("apps")
            .and_then(Value::as_array)
            .unwrap_or(&[])
        {
            let Some(id) = raw.str_of("id") else {
                continue;
            };
            let label = raw.str_of("label").unwrap_or(id);
            let local_only = raw.bool_of("localOnly").unwrap_or(false);
            if let Some(rep) = raw.get("replaces").and_then(Value::as_array) {
                for r in rep.iter().filter_map(Value::as_str) {
                    ported_by
                        .entry(r.to_string())
                        .or_insert_with(|| (id.to_string(), label.to_string()));
                }
            }
            let rec = recent_map.get(id);
            let mut item = raw.clone();
            item.set("runtime", Value::from("rust"));
            item.set(
                "state",
                Value::from(if remote && local_only {
                    "on-main-machine"
                } else {
                    "ready"
                }),
            );
            item.set("pinned", Value::from(pin_set.contains(id)));
            item.set("opens", Value::from(rec.map_or(0, |r| r.opens)));
            item.set("lastOpenedAt", Value::from(rec.map_or(0, |r| r.opened_at)));
            app_lookup.insert(id.to_string(), item.clone());
            native_apps.push(item);
        }

        let mut bridge_apps = Vec::new();
        let mut running_bridge = 0usize;
        let mut ported_bridge = 0usize;
        for raw in forge_apps_json
            .get("apps")
            .and_then(Value::as_array)
            .unwrap_or(&[])
        {
            let Some(name) = raw.str_of("name") else {
                continue;
            };
            let state = raw.str_of("state").unwrap_or("stopped");
            if state == "running" {
                running_bridge += 1;
            }
            let rec = recent_map.get(name);
            let mut item = raw.clone();
            item.set("id", Value::from(name));
            item.set("runtime", Value::from("python-bridge"));
            item.set("pinned", Value::from(pin_set.contains(name)));
            item.set("opens", Value::from(rec.map_or(0, |r| r.opens)));
            item.set("lastOpenedAt", Value::from(rec.map_or(0, |r| r.opened_at)));
            if let Some((rust_id, rust_label)) = ported_by.get(name) {
                ported_bridge += 1;
                item.set("portedTo", Value::from(rust_id.as_str()));
                item.set("portedLabel", Value::from(rust_label.as_str()));
            }
            app_lookup
                .entry(name.to_string())
                .or_insert_with(|| item.clone());
            bridge_apps.push(item);
        }

        let pinned_items: Vec<Value> = pins
            .iter()
            .enumerate()
            .filter_map(|(idx, id)| {
                let mut v = app_lookup.get(id)?.clone();
                if idx < 9 {
                    v.set("shortcut", Value::from(format!("Alt+{}", idx + 1)));
                }
                Some(v)
            })
            .collect();

        let recent_items: Vec<Value> = self
            .recents
            .iter()
            .filter_map(|r| {
                let mut v = app_lookup.get(&r.id)?.clone();
                v.set("openedAt", Value::from(r.opened_at));
                v.set("opens", Value::from(r.opens));
                Some(v)
            })
            .take(10)
            .collect();

        json::obj([
            ("sections", Value::Arr(sections)),
            ("nativeApps", Value::Arr(native_apps.clone())),
            ("bridgeApps", Value::Arr(bridge_apps.clone())),
            ("pinned", Value::Arr(pinned_items)),
            ("recents", Value::Arr(recent_items)),
            (
                "forge",
                forge_apps_json
                    .get("forge")
                    .cloned()
                    .unwrap_or_else(|| Value::from("not open")),
            ),
            (
                "counts",
                json::obj([
                    ("native", Value::from(native_apps.len())),
                    ("bridge", Value::from(bridge_apps.len())),
                    ("runningBridge", Value::from(running_bridge)),
                    ("portedBridge", Value::from(ported_bridge)),
                    ("canUndo", Value::from(!self.undo_stack.is_empty())),
                    ("canRedo", Value::from(!self.redo_stack.is_empty())),
                ]),
            ),
        ])
    }
}

/// Handles `POST /api/hub/<action>` mutations (`pin`, `open`, `clear-recents`, `undo`, `redo`).
pub fn handle_hub_post(
    store: &mut HubStore,
    registry: &Value,
    forge_apps: &Value,
    remote: bool,
    action: &str,
    body_str: &str,
) -> (u16, String) {
    let body = if body_str.trim().is_empty() {
        Value::Obj(Vec::new())
    } else {
        match json::parse(body_str) {
            Ok(v) => v,
            Err(e) => return json_err(400, format!("invalid JSON: {e}")),
        }
    };
    let result: Result<String, String> = match action {
        "pin" => {
            let id = body.str_of("id").unwrap_or("");
            let label = body.str_of("label").unwrap_or(id);
            store.toggle_pin(registry, id, label)
        }
        "open" => {
            let id = body.str_of("id").unwrap_or("");
            let label = body.str_of("label").unwrap_or(id);
            let runtime = body.str_of("runtime").unwrap_or("rust");
            store
                .record_open(id, label, runtime)
                .map(|()| format!("Opened {label}"))
        }
        "clear-recents" => store.clear_recents(),
        "undo" => store
            .undo()
            .map(|w| w.unwrap_or_else(|| "Nothing to undo".into())),
        "redo" => store
            .redo()
            .map(|w| w.unwrap_or_else(|| "Nothing to redo".into())),
        _ => return json_err(404, "unknown hub action"),
    };
    match result {
        Ok(what) => {
            let mut out = store.overview(registry, forge_apps, remote);
            out.set("what", Value::from(what));
            json_ok(&out)
        }
        Err(e) => json_err(400, e),
    }
}

fn default_pins_from_registry(registry: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for a in registry
        .get("apps")
        .and_then(Value::as_array)
        .unwrap_or(&[])
    {
        if a.bool_of("defaultPinned").unwrap_or(false) {
            if let Some(id) = a.str_of("id") {
                if valid_app_id(id) && !out.iter().any(|x| x == id) && out.len() < MAX_PINS {
                    out.push(id.to_string());
                }
            }
        }
    }
    out
}

/// Validates a plain app identifier (`a-z`, `0-9`, `-`, `_`, up to 64 chars).
pub fn valid_app_id(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit())
        && id.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}
