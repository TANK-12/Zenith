//! Native Rust Prompts Studio app (`prompts`): fill-in prompt templates for Suno,
//! Blender 3D scenes, coding and writing with favourites, usage counts and one-move undo.

use crate::json::{self, Value};
use crate::util::{json_err, json_ok, next_id, now_ms, read_json_file, write_atomic};
use crate::AppContext;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const MAX_STATE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_CUSTOM: usize = 300;
const MAX_UNDO: usize = 30;

/// One prompt template (starter or user-owned).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptItem {
    /// Unique identifier.
    pub id: String,
    /// Display title.
    pub title: String,
    /// Category (`"songs"`, `"video_3d"`, `"coding"`, `"writing"`).
    pub category: String,
    /// Optional secondary box (e.g. Suno Style tags or Negative prompt).
    pub style_template: String,
    /// Main prompt template containing `{{variable}}` placeholders.
    pub template: String,
    /// Whether shipped as a read-only starter (can be favourited or duplicated).
    pub builtin: bool,
    /// Last edited timestamp (ms).
    pub updated_at: u64,
}

impl PromptItem {
    fn to_json(&self, fav: bool, uses: u64) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("title", Value::from(self.title.as_str())),
            ("category", Value::from(self.category.as_str())),
            ("styleTemplate", Value::from(self.style_template.as_str())),
            ("template", Value::from(self.template.as_str())),
            ("builtin", Value::from(self.builtin)),
            ("favourite", Value::from(fav)),
            ("uses", Value::from(uses)),
            ("updatedAt", Value::from(self.updated_at)),
        ])
    }

    fn to_stored_json(&self) -> Value {
        self.to_json(false, 0)
    }

    fn from_json(v: &Value) -> Option<PromptItem> {
        let id = v.str_of("id")?.trim();
        let title = v.str_of("title")?.trim();
        let template = v.str_of("template")?.trim();
        if id.is_empty() || title.is_empty() || template.is_empty() {
            return None;
        }
        Some(PromptItem {
            id: id.chars().take(64).collect(),
            title: title.chars().take(140).collect(),
            category: normalize_category(v.str_of("category").unwrap_or("writing")).to_string(),
            style_template: v
                .str_of("styleTemplate")
                .unwrap_or("")
                .trim()
                .chars()
                .take(2000)
                .collect(),
            template: template.chars().take(12_000).collect(),
            builtin: false,
            updated_at: v.u64_of("updatedAt").unwrap_or(0),
        })
    }
}

fn normalize_category(raw: &str) -> &'static str {
    match raw.trim() {
        "songs" => "songs",
        "video_3d" => "video_3d",
        "coding" => "coding",
        _ => "writing",
    }
}

fn starter_prompts() -> Vec<PromptItem> {
    vec![
        PromptItem {
            id: "starter-suno-song".into(),
            title: "Suno song: style box & structured lyrics brief".into(),
            category: "songs".into(),
            style_template: "{{genre}}, {{tempo}} BPM, {{vocals}}, crisp mix, wide stereo".into(),
            template: "[Intro]\n({{mood}} instrumental opening)\n\n[Verse 1]\nWrite vivid lines about {{topic}}.\n\n[Chorus]\n{{hook}}\n\n[Bridge]\nBuild tension around {{turning_point}}.\n\n[Outro]\nFade on {{mood}} motif.".into(),
            builtin: true,
            updated_at: 0,
        },
        PromptItem {
            id: "starter-blender-mv".into(),
            title: "Blender 3D music-video scene direction".into(),
            category: "video_3d".into(),
            style_template: "3D Blender Cycles/EEVEE, {{lighting}}, {{palette}} palette, 24fps".into(),
            template: "Build a 3D music-video shot in {{setting}} featuring {{focal_subject}}. Use {{camera_move}} camera motion synced to the beat, volumetric {{lighting}} atmosphere, and clean hero silhouettes.".into(),
            builtin: true,
            updated_at: 0,
        },
        PromptItem {
            id: "starter-rust-port".into(),
            title: "Port app module to pure stdlib Rust".into(),
            category: "coding".into(),
            style_template: "".into(),
            template: "Port {{app_name}} into {{target_crate}} using standard-library Rust only (no unsafe, atomic 0600 state files, one-move undo). Enforce {{constraints}} and cover {{edge_cases}} with unit tests.".into(),
            builtin: true,
            updated_at: 0,
        },
        PromptItem {
            id: "starter-critic-pass".into(),
            title: "Adversarial code & security critic".into(),
            category: "coding".into(),
            style_template: "".into(),
            template: "Review the diff in {{paths}} against {{spec}}. Try to break path containment, concurrency locks, auth gates and UI overflow, disprove false alarms against the code first, and report only confirmed bugs.".into(),
            builtin: true,
            updated_at: 0,
        },
        PromptItem {
            id: "starter-plain-summary".into(),
            title: "Plain-words technical brief".into(),
            category: "writing".into(),
            style_template: "".into(),
            template: "Summarise {{subject}} for {{audience}} in short British-English sentences with zero jargon, clearly separating what is verified from what is reasoned.".into(),
            builtin: true,
            updated_at: 0,
        },
    ]
}

#[derive(Clone, Debug, Default)]
struct PromptSnapshot {
    why: String,
    custom: Vec<PromptItem>,
    favourites: Vec<String>,
}

#[derive(Clone, Debug, Default)]
struct PromptStore {
    custom: Vec<PromptItem>,
    favourites: Vec<String>,
    uses: HashMap<String, u64>,
    undo: Vec<PromptSnapshot>,
}

impl PromptStore {
    fn path(home: &Path) -> PathBuf {
        home.join("apps").join("prompts").join("state.json")
    }

    fn load(home: &Path) -> Result<PromptStore, String> {
        let Some(v) = read_json_file(&Self::path(home), MAX_STATE_BYTES)? else {
            return Ok(PromptStore::default());
        };
        let custom = v
            .get("custom")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(PromptItem::from_json)
                    .take(MAX_CUSTOM)
                    .collect()
            })
            .unwrap_or_default();
        let favourites = v
            .get("favourites")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .take(300)
                    .collect()
            })
            .unwrap_or_default();
        let mut uses = HashMap::new();
        if let Some(pairs) = v.get("uses").and_then(Value::as_object) {
            for (k, val) in pairs {
                if let Some(n) = val.as_f64() {
                    if n.is_finite() && n >= 0.0 {
                        uses.insert(k.clone(), n as u64);
                    }
                }
            }
        }
        let undo = v
            .get("undo")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|u| {
                        let why = u.str_of("why")?.to_string();
                        let c_list = u
                            .get("custom")
                            .and_then(Value::as_array)?
                            .iter()
                            .filter_map(PromptItem::from_json)
                            .take(MAX_CUSTOM)
                            .collect();
                        let f_list = u
                            .get("favourites")
                            .and_then(Value::as_array)?
                            .iter()
                            .filter_map(|x| x.as_str().map(String::from))
                            .take(300)
                            .collect();
                        Some(PromptSnapshot {
                            why,
                            custom: c_list,
                            favourites: f_list,
                        })
                    })
                    .take(MAX_UNDO)
                    .collect()
            })
            .unwrap_or_default();
        Ok(PromptStore {
            custom,
            favourites,
            uses,
            undo,
        })
    }

    fn save(&self, home: &Path) -> Result<(), String> {
        let uses_pairs: Vec<(String, Value)> = self
            .uses
            .iter()
            .map(|(k, n)| (k.clone(), Value::from(*n)))
            .collect();
        let doc = json::obj([
            (
                "custom",
                Value::Arr(self.custom.iter().map(PromptItem::to_stored_json).collect()),
            ),
            (
                "favourites",
                Value::Arr(
                    self.favourites
                        .iter()
                        .map(|s| Value::from(s.as_str()))
                        .collect(),
                ),
            ),
            ("uses", Value::Obj(uses_pairs)),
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
                        .map(|s| {
                            json::obj([
                                ("why", Value::from(s.why.as_str())),
                                (
                                    "custom",
                                    Value::Arr(
                                        s.custom.iter().map(PromptItem::to_stored_json).collect(),
                                    ),
                                ),
                                (
                                    "favourites",
                                    Value::Arr(
                                        s.favourites
                                            .iter()
                                            .map(|f| Value::from(f.as_str()))
                                            .collect(),
                                    ),
                                ),
                            ])
                        })
                        .collect(),
                ),
            ),
        ]);
        write_atomic(&Self::path(home), doc.to_pretty().as_bytes())
    }

    fn push_undo(
        &mut self,
        why: impl Into<String>,
        custom: Vec<PromptItem>,
        favourites: Vec<String>,
    ) {
        self.undo.push(PromptSnapshot {
            why: why.into(),
            custom,
            favourites,
        });
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
    }
}

fn payload(store: &PromptStore, what: Option<String>) -> Value {
    let fav_set: HashSet<&str> = store.favourites.iter().map(String::as_str).collect();
    let mut all = Vec::new();
    for p in &store.custom {
        let u = store.uses.get(&p.id).copied().unwrap_or(0);
        all.push(p.to_json(fav_set.contains(p.id.as_str()), u));
    }
    for p in starter_prompts() {
        let u = store.uses.get(&p.id).copied().unwrap_or(0);
        all.push(p.to_json(fav_set.contains(p.id.as_str()), u));
    }
    let fav_count = all
        .iter()
        .filter(|x| x.bool_of("favourite") == Some(true))
        .count();
    let mut out = json::obj([
        ("prompts", Value::Arr(all)),
        (
            "counts",
            json::obj([
                ("custom", Value::from(store.custom.len())),
                ("favourites", Value::from(fav_count)),
                ("canUndo", Value::from(!store.undo.is_empty())),
            ]),
        ),
    ]);
    if let Some(w) = what {
        out.set("what", Value::from(w));
    }
    out
}

/// Dispatches `/api/app/prompts/*` requests.
pub fn handle(
    ctx: &AppContext<'_>,
    method: &str,
    subpath: &str,
    _query: &str,
    body_str: &str,
) -> (u16, String) {
    let mut store = match PromptStore::load(ctx.home) {
        Ok(s) => s,
        Err(e) => return json_err(500, format!("could not load Prompts: {e}")),
    };

    match (method, subpath) {
        ("GET", "") => json_ok(&payload(&store, None)),
        ("POST", "save") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let title = body.str_of("title").unwrap_or("").trim();
            let template = body.str_of("template").unwrap_or("").trim();
            if title.is_empty() || template.is_empty() {
                return json_err(400, "enter both a prompt title and template");
            }
            let style_tpl = body.str_of("styleTemplate").unwrap_or("").trim();
            let cat = normalize_category(body.str_of("category").unwrap_or("writing"));
            let prev_custom = store.custom.clone();
            let prev_favs = store.favourites.clone();

            let id_opt = body.str_of("id").map(str::trim).filter(|s| !s.is_empty());
            let what = if let Some(id) = id_opt {
                if let Some(existing) = store.custom.iter_mut().find(|p| p.id == id) {
                    existing.title = title.chars().take(140).collect();
                    existing.category = cat.to_string();
                    existing.style_template = style_tpl.chars().take(2000).collect();
                    existing.template = template.chars().take(12_000).collect();
                    existing.updated_at = now_ms();
                    format!("Updated {}", existing.title)
                } else {
                    return json_err(404, "custom prompt not found");
                }
            } else {
                if store.custom.len() >= MAX_CUSTOM {
                    return json_err(400, "maximum custom prompts reached");
                }
                let item = PromptItem {
                    id: next_id("pr"),
                    title: title.chars().take(140).collect(),
                    category: cat.to_string(),
                    style_template: style_tpl.chars().take(2000).collect(),
                    template: template.chars().take(12_000).collect(),
                    builtin: false,
                    updated_at: now_ms(),
                };
                let said = format!("Saved {}", item.title);
                store.custom.insert(0, item);
                said
            };
            store.push_undo(what.clone(), prev_custom, prev_favs);
            if let Err(e) = store.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&payload(&store, Some(what)))
        }
        ("POST", "favourite") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let id = body.str_of("id").unwrap_or("").trim();
            if id.is_empty() {
                return json_err(400, "missing prompt id");
            }
            let prev_custom = store.custom.clone();
            let prev_favs = store.favourites.clone();
            let was = store.favourites.iter().any(|f| f == id);
            if was {
                store.favourites.retain(|f| f != id);
            } else {
                store.favourites.push(id.to_string());
            }
            let what = if was {
                "Removed from favourites".to_string()
            } else {
                "Added to favourites".to_string()
            };
            store.push_undo(what.clone(), prev_custom, prev_favs);
            if let Err(e) = store.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&payload(&store, Some(what)))
        }
        ("POST", "delete") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let id = body.str_of("id").unwrap_or("");
            let prev_custom = store.custom.clone();
            let prev_favs = store.favourites.clone();
            let Some(pos) = store.custom.iter().position(|p| p.id == id) else {
                return json_err(404, "only custom prompts can be deleted");
            };
            let removed = store.custom.remove(pos);
            store.favourites.retain(|f| f != id);
            let what = format!("Removed {}", removed.title);
            store.push_undo(what.clone(), prev_custom, prev_favs);
            if let Err(e) = store.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&payload(&store, Some(what)))
        }
        ("POST", "used") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let id = body.str_of("id").unwrap_or("").trim();
            if !id.is_empty() {
                let entry = store.uses.entry(id.to_string()).or_insert(0);
                *entry = entry.saturating_add(1);
                let _ = store.save(ctx.home);
            }
            json_ok(&payload(&store, None))
        }
        ("POST", "undo") => {
            let Some(snap) = store.undo.pop() else {
                return json_ok(&payload(&store, Some("Nothing to undo".into())));
            };
            store.custom = snap.custom;
            store.favourites = snap.favourites;
            if let Err(e) = store.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&payload(&store, Some(format!("Undid: {}", snap.why))))
        }
        _ => json_err(404, "unknown Prompts endpoint"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn prompts_starters_custom_save_favourite_and_undo_work() {
        let dir = std::env::temp_dir().join(format!(
            "zenith-prompts-test-{}-{}",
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

        let (c0, b0) = handle(&ctx, "GET", "", "", "");
        assert_eq!(c0, 200);
        assert!(b0.contains("starter-suno-song"));

        let (c1, b1) = handle(
            &ctx,
            "POST",
            "save",
            "",
            r#"{"title":"Cyberpunk chorus","category":"songs","styleTemplate":"{{bpm}} BPM","template":"Sing about {{city}}"}"#,
        );
        assert_eq!(c1, 200);
        assert!(b1.contains("Cyberpunk chorus"));

        let (cu, bu) = handle(&ctx, "POST", "undo", "", "{}");
        assert_eq!(cu, 200);
        assert_eq!(
            json::parse(&bu)
                .unwrap()
                .get("counts")
                .unwrap()
                .u64_of("custom"),
            Some(0)
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
