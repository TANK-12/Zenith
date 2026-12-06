//! Search across what `registry/search-sources.json` names: file sources
//! (a list inside a repo JSON file) and built-in ones (an answer for maths
//! and units, things to do, settings, apps, music, wishes, asks).
//!
//! Matching forgives typos (`fuzzy.rs`); guesses show only when nothing
//! matched as typed, and then the answer says `near`. A result picked
//! before for the same text ranks higher, and after two picks it is found
//! by that text even when the words do not match (`picks.rs`). Something
//! that changes a setting or runs an action shows only when the query names
//! it in whole words: the value, and the setting too unless the registry
//! lists the word as naming the value alone ("dark", "mute"). Never on a
//! guess, a word start, a stray word inside, or a learned shortcut alone.
//! Groups come best match first; the registry order breaks ties, and the
//! answer group always leads.

use crate::calc;
use crate::core::Core;
use crate::fuzzy::{self, How, Text};
use crate::json::{self, Value};
use crate::nl::Intent;
use crate::picks;
use crate::server::LOCAL_ONLY_SETTINGS;
use crate::settings::{self, Entry, Kind};
use std::collections::HashMap;
use std::fs;

/// The most results shown per group.
pub const PER_GROUP: usize = 6;
/// The most guesses shown per group when nothing matched as typed.
pub const GUESSES_PER_GROUP: usize = 3;
/// The longest query searched, in characters.
pub const LONGEST: usize = 200;
/// The shortest start of a setting's name that counts as naming it, as the
/// last word while it is being typed ("dark mod").
const SHORTEST_START: usize = 3;
/// The most a learned result's score grows by.
const MOST_BOOST: f64 = 150.0;

struct Item {
    title: String,
    detail: String,
    words: String,
    open: Value,
    /// The id a pick is learned under, such as `app:files` (empty: never).
    target: String,
    /// Picking it changes something (a setting, an undo).
    acts: bool,
    /// For a setting value: the words naming the value, one of which the
    /// query must hold.
    value_words: Option<String>,
    /// For a setting value: the setting's id, the words naming the setting
    /// (its label and the last part of its id) and the words that name the
    /// value by themselves (the option's `alone` list).
    setting: Option<(String, String, String)>,
    /// What picking it does, for a face to show ("Set", "Undo"); empty
    /// when it only opens.
    verb: String,
    /// For an action that changes something: words one of which the query
    /// must hold whole (`names` in actions.json), so a word it only shares,
    /// such as zenith in Lock Zenith, never offers it.
    needs: Vec<String>,
}

struct Hit {
    score: u32,
    how: How,
    learned: u32,
    /// For a setting value: whether the query named the setting itself.
    named: bool,
    item: Item,
}

/// Whether searching `query` on this machine shows a result learned as
/// `target` (so only real results are learnt).
pub fn finds(core: &Core, query: &str, target: &str) -> bool {
    let answer = search(core, query, false);
    !target.is_empty()
        && answer
            .get("groups")
            .and_then(Value::as_array)
            .unwrap_or(&[])
            .iter()
            .flat_map(|g| g.get("items").and_then(Value::as_array).unwrap_or(&[]))
            .any(|it| it.str_of("target") == Some(target))
}

/// Searches for `query`; an empty query gives no groups. `remote` leaves
/// out what another device may not change.
pub fn search(core: &Core, query: &str, remote: bool) -> Value {
    let shown = query.trim();
    let q = shown.to_lowercase();
    let mut answer = None;
    let mut found: Vec<(usize, &Value, Vec<Hit>)> = Vec::new();
    if !q.is_empty() && q.chars().count() <= LONGEST {
        // Words as the matcher splits them, so "mission-control" finds Mission Control.
        let terms: Vec<&str> = fuzzy::words(&q);
        let raw: Vec<&str> = q.split_whitespace().collect();
        let learned = if core.learning() {
            core.picks.for_query(&q)
        } else {
            HashMap::new()
        };
        let sources = core
            .search_sources
            .get("sources")
            .and_then(Value::as_array)
            .unwrap_or(&[]);
        for (order, source) in sources.iter().enumerate() {
            let hits = match source.str_of("builtin") {
                Some("calc") => {
                    if answer.is_none() {
                        answer = calc::answer(shown, &core.calc_units).map(|a| (source, a));
                    }
                    continue;
                }
                Some("do") => {
                    let optional = list_of(source, "optional");
                    let mut hard: Vec<&str> = terms
                        .iter()
                        .copied()
                        .filter(|t| !optional.iter().any(|o| o == t))
                        .collect();
                    hard.dedup();
                    if hard.is_empty() {
                        continue;
                    }
                    let hq = hard.join(" ");
                    let soft: Vec<&str> = terms
                        .iter()
                        .copied()
                        .filter(|t| optional.iter().any(|o| o == t))
                        .collect();
                    let mut hits: Vec<Hit> = do_items(core, source, remote, &raw)
                        .into_iter()
                        .filter_map(|it| hit(it, &hq, &hard, &soft, &learned))
                        .collect();
                    unambiguous(&mut hits, &hard);
                    hits
                }
                _ => items(core, source, remote)
                    .into_iter()
                    .filter_map(|it| hit(it, &q, &terms, &[], &learned))
                    .collect::<Vec<_>>(),
            };
            if !hits.is_empty() {
                found.push((order, source, hits));
            }
        }
    }
    // Guesses (letters in order, typos) only when nothing matched as typed;
    // an answer counts as matched, so it never sits under the guess line.
    let shortcut = |h: &Hit| h.learned >= picks::SHORTCUT;
    let typed = answer.is_some()
        || found
            .iter()
            .flat_map(|(_, _, hits)| hits)
            .any(|h| !h.how.is_close() || shortcut(h));
    let mut groups: Vec<(u32, usize, Value)> = Vec::new();
    for (order, source, mut hits) in found {
        if typed {
            hits.retain(|h| !h.how.is_close() || shortcut(h));
        }
        if hits.is_empty() {
            continue;
        }
        hits.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.item.title.cmp(&b.item.title))
        });
        let total = hits.len();
        let best = hits[0].score;
        let most = if typed { PER_GROUP } else { GUESSES_PER_GROUP };
        let items = hits.into_iter().take(most).map(hit_json).collect();
        groups.push((best, order, group_json(source, total, Value::Arr(items))));
    }
    groups.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let near = !typed && !groups.is_empty();
    let mut out: Vec<Value> = Vec::new();
    if let Some((source, a)) = answer {
        let item = match a {
            Ok(a) => json::obj([
                ("title", Value::from(a.text.as_str())),
                ("detail", Value::from(a.detail)),
                ("open", json::obj([("answer", Value::from(a.text))])),
                ("target", Value::from("")),
                ("match", Value::from("answer")),
                ("verb", Value::from("Copy")),
            ]),
            Err(why) => json::obj([
                ("title", Value::from("No answer")),
                ("detail", Value::from(why.as_str())),
                ("open", json::obj([("note", Value::from(why))])),
                ("target", Value::from("")),
                ("match", Value::from("answer")),
            ]),
        };
        out.push(group_json(source, 1, Value::Arr(vec![item])));
    }
    let mut nl_matched = false;
    if !q.is_empty() && q.chars().count() <= LONGEST {
        if let Some(nl_group) = nl_search_group(core, shown, remote) {
            nl_matched = true;
            out.push(nl_group);
        }
    }
    out.extend(groups.into_iter().map(|(_, _, g)| g));
    let near = near && !nl_matched;
    let ctx_val = if remote {
        json::obj([("active", Value::Bool(false))])
    } else {
        core.nl.context_json()
    };
    json::obj([
        ("query", Value::from(shown)),
        ("near", Value::from(near)),
        ("context", ctx_val),
        ("groups", Value::Arr(out)),
    ])
}

/// Natural-language explorer group (direct actions, follow-ups, safe file queries,
/// destructive confirmation guard, or descriptive app picks).
fn nl_search_group(core: &Core, shown: &str, remote: bool) -> Option<Value> {
    let intent = core.nl.parse_intent(shown, &core.forge.apps)?;
    match intent {
        Intent::Confirm {
            summary,
            detail,
            files,
        } => {
            if remote {
                return None;
            }
            let mut items = vec![json::obj([
                ("title", Value::from(summary)),
                ("detail", Value::from(detail)),
                (
                    "open",
                    json::obj([
                        ("nl_confirm", Value::from(shown)),
                        ("count", Value::Num(files.len() as f64)),
                    ]),
                ),
                ("target", Value::from("")),
                ("match", Value::from("exact")),
                ("verb", Value::from("Review")),
            ])];
            for f in files.into_iter().take(4) {
                items.push(json::obj([
                    ("title", Value::from(f.name)),
                    ("detail", Value::from(f.detail)),
                    ("open", json::obj([("file", Value::from(f.path))])),
                    ("target", Value::from("")),
                    ("match", Value::from("exact")),
                    ("verb", Value::from("Review")),
                ]));
            }
            Some(json::obj([
                ("id", Value::from("nl-confirm")),
                ("label", Value::from("Safety check")),
                ("total", Value::Num(items.len() as f64)),
                ("items", Value::Arr(items)),
            ]))
        }
        Intent::Undo {
            undoes,
            label,
            summary,
        } => {
            if remote {
                return None;
            }
            let item = json::obj([
                ("title", Value::from(label)),
                ("detail", Value::from(summary)),
                (
                    "open",
                    json::obj([
                        ("nl_undo", Value::Bool(true)),
                        ("undoes", Value::from(undoes)),
                    ]),
                ),
                ("target", Value::from("")),
                ("match", Value::from("exact")),
                ("verb", Value::from("Undo")),
            ]);
            Some(json::obj([
                ("id", Value::from("nl-do")),
                ("label", Value::from("Do now")),
                ("total", Value::Num(1.0)),
                ("items", Value::Arr(vec![item])),
            ]))
        }
        Intent::Action {
            action_id,
            label,
            direction,
            target_value,
            followup,
            ..
        } => {
            if remote {
                return None;
            }
            let title = match (direction.as_deref(), target_value.as_ref()) {
                (Some("down"), _) => format!("Lower {}", label.to_lowercase()),
                (Some("up"), _) => format!("Raise {}", label.to_lowercase()),
                (_, Some(Value::Bool(true))) => format!("Turn on {}", label.to_lowercase()),
                (_, Some(Value::Bool(false))) => format!("Turn off {}", label.to_lowercase()),
                (_, Some(Value::Str(s))) => format!("{label}: {s}"),
                (_, Some(Value::Num(n))) => format!("{label}: {}", calc::show(*n, 4)),
                _ => label.clone(),
            };
            let detail = match followup.as_deref() {
                Some("small_more") => {
                    "Follow-up (a bit more) · Press Enter to run · Undoable".to_string()
                }
                Some("small_less") => {
                    "Follow-up (a bit less) · Press Enter to run · Undoable".to_string()
                }
                Some(f) => format!("Follow-up ({f}) · Press Enter to run · Undoable"),
                None => "Runs straight away · Undoable".to_string(),
            };
            let item = json::obj([
                ("title", Value::from(title)),
                ("detail", Value::from(detail)),
                (
                    "open",
                    json::obj([
                        ("nl_run", Value::from(shown)),
                        ("action_id", Value::from(action_id)),
                    ]),
                ),
                ("target", Value::from("")),
                ("match", Value::from("exact")),
                ("verb", Value::from("Do")),
            ]);
            Some(json::obj([
                ("id", Value::from("nl-do")),
                ("label", Value::from("Do now")),
                ("total", Value::Num(1.0)),
                ("items", Value::Arr(vec![item])),
            ]))
        }
        Intent::Files { hits, total } => {
            if remote {
                return None;
            }
            let items: Vec<Value> = hits
                .into_iter()
                .map(|f| {
                    json::obj([
                        ("title", Value::from(f.name)),
                        ("detail", Value::from(f.detail)),
                        (
                            "open",
                            json::obj([
                                ("file", Value::from(f.path)),
                                ("folder", Value::from(f.folder)),
                            ]),
                        ),
                        ("target", Value::from("")),
                        ("match", Value::from("exact")),
                        ("verb", Value::from("Open")),
                    ])
                })
                .collect();
            Some(json::obj([
                ("id", Value::from("files")),
                ("label", Value::from("Files")),
                ("total", Value::Num(total as f64)),
                ("items", Value::Arr(items)),
            ]))
        }
        Intent::Apps { apps } => {
            let items: Vec<Value> = apps
                .into_iter()
                .map(|(key, label, tagline, _)| {
                    json::obj([
                        ("title", Value::from(label)),
                        ("detail", Value::from(tagline)),
                        ("open", json::obj([("app", Value::from(key.as_str()))])),
                        ("target", Value::from(format!("app:{key}"))),
                        ("match", Value::from("exact")),
                        ("verb", Value::from("Open")),
                    ])
                })
                .collect();
            Some(json::obj([
                ("id", Value::from("apps")),
                ("label", Value::from("Apps")),
                ("total", Value::Num(items.len() as f64)),
                ("items", Value::Arr(items)),
            ]))
        }
    }
}

fn group_json(source: &Value, total: usize, items: Value) -> Value {
    json::obj([
        ("id", Value::from(source.str_of("id").unwrap_or(""))),
        ("label", Value::from(source.str_of("label").unwrap_or(""))),
        ("total", Value::from(total)),
        ("items", items),
    ])
}

fn hit_json(h: Hit) -> Value {
    let mut v = json::obj([
        ("title", Value::from(h.item.title)),
        ("detail", Value::from(h.item.detail)),
        ("open", h.item.open),
        ("target", Value::from(h.item.target)),
        ("match", Value::from(h.how.name())),
    ]);
    if h.learned > 0 {
        v.set("learned", Value::Num(f64::from(h.learned)));
    }
    if !h.item.verb.is_empty() {
        v.set("verb", Value::from(h.item.verb));
    }
    v
}

/// Scores one item; `soft` words (the do source's optional ones) count
/// only where they name a setting's value ("tint on").
fn hit(
    item: Item,
    q: &str,
    terms: &[&str],
    soft: &[&str],
    learned: &HashMap<String, u32>,
) -> Option<Hit> {
    let n = if item.target.is_empty() {
        0
    } else {
        learned.get(&item.target).copied().unwrap_or(0)
    };
    let boost = (50.0 * f64::from(n).ln_1p()).min(MOST_BOOST) as u32;
    if item.setting.is_some() {
        let (score, how, named) = names_value(&item, terms, soft)?;
        return Some(Hit {
            score: score + boost,
            how,
            learned: n,
            named,
            item,
        });
    }
    let text = Text {
        title: &item.title,
        words: &item.words,
        detail: &item.detail,
    };
    let (score, mut how) = match fuzzy::score(q, terms, &text) {
        Some(m) => m,
        // A learned shortcut finds what only opens, never what acts.
        None if n >= picks::SHORTCUT && !item.acts => (100, How::Exact),
        None => return None,
    };
    // An action that changes something wants its name in whole words ("undo"),
    // and one of the words it needs when it names them (lock, not zenith).
    if item.acts && how != How::Exact {
        return None;
    }
    if item.acts
        && !item.needs.is_empty()
        && !terms.iter().any(|t| item.needs.iter().any(|w| w == t))
    {
        return None;
    }
    if n >= picks::SHORTCUT {
        how = How::Exact;
    }
    Some(Hit {
        score: score + boost,
        how,
        learned: n,
        named: false,
        item,
    })
}

/// How a query names a setting's value: every word names the value or the
/// setting as a whole word (the last may be the start of the setting's name,
/// three letters or more, while it is still being typed); the value must be
/// named, and the setting too unless a word names the value alone. Returns
/// the score, how it matched and whether the setting was named.
fn names_value(item: &Item, terms: &[&str], soft: &[&str]) -> Option<(u32, How, bool)> {
    let (_, setting, alone) = item.setting.as_ref()?;
    let value = item.value_words.as_deref()?;
    let (mut by_value, mut by_alone, mut by_setting) = (false, false, false);
    let mut how = How::Exact;
    let mut score = 0;
    for (i, t) in terms.iter().enumerate() {
        // A word of the setting's own name names the setting, even when a value
        // lists it too ("show disabled" is the setting, not its Off).
        if whole(alone, t) {
            by_alone = true;
            by_value = true;
        } else if whole(setting, t) {
            by_setting = true;
        } else if whole(value, t) {
            by_value = true;
        } else if i + 1 == terms.len() && t.chars().count() >= SHORTEST_START && starts(setting, t)
        {
            by_setting = true;
            how = How::Prefix;
            score += 70;
            continue;
        } else {
            return None;
        }
        score += 100;
    }
    for t in soft {
        if whole(value, t) {
            by_value = true;
            score += 20;
        }
    }
    (by_value && (by_setting || by_alone)).then_some((score, how, by_setting))
}

/// Whether `t` is one of `words`, whole.
fn whole(words: &str, t: &str) -> bool {
    let words = words.to_lowercase();
    fuzzy::words(&words).contains(&t)
}

/// Whether one of `words` starts with `t`.
fn starts(words: &str, t: &str) -> bool {
    let words = words.to_lowercase();
    fuzzy::words(&words).iter().any(|w| w.starts_with(t))
}

/// A value named by a word alone ("off" in some registry where two settings
/// list it) stays only when the query names the setting too; a word that
/// names one setting's value alone ("dark", "mute") is enough.
fn unambiguous(hits: &mut Vec<Hit>, terms: &[&str]) {
    let mut owners: HashMap<&str, Vec<&str>> = HashMap::new();
    for h in hits.iter() {
        if let Some((id, _, alone)) = &h.item.setting {
            for t in terms.iter().filter(|t| whole(alone, t)) {
                let list = owners.entry(t).or_default();
                if !list.contains(&id.as_str()) {
                    list.push(id.as_str());
                }
            }
        }
    }
    let keep: Vec<bool> = hits
        .iter()
        .map(|h| match &h.item.setting {
            Some((_, _, alone)) if !h.named => terms
                .iter()
                .any(|t| whole(alone, t) && owners.get(t).is_some_and(|o| o.len() == 1)),
            _ => true,
        })
        .collect();
    let mut keep = keep.into_iter();
    hits.retain(|_| keep.next().unwrap_or(true));
}

fn list_of(source: &Value, key: &str) -> Vec<String> {
    source
        .get(key)
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .filter_map(|w| w.as_str().map(str::to_lowercase))
        .collect()
}

/// Whether a registry entry belongs to a module the source leaves out
/// (`hide_modules`: prefixes such as "showcase.", the showcase's own settings).
fn hidden(source: &Value, e: &Entry) -> bool {
    let module = e.raw.str_of("module").unwrap_or("");
    list_of(source, "hide_modules")
        .iter()
        .any(|m| module.starts_with(m.as_str()))
}

fn items(core: &Core, source: &Value, remote: bool) -> Vec<Item> {
    match source.str_of("builtin") {
        Some("settings") => core
            .registry
            .entries
            .iter()
            .filter(|e| !hidden(source, e))
            .map(|e| Item {
                title: e.label.clone(),
                detail: if e.group.is_empty() {
                    e.help.clone()
                } else {
                    format!("{}: {}", e.group, e.help)
                },
                words: e.id.clone(),
                open: json::obj([("setting", Value::from(e.id.as_str()))]),
                target: format!("setting:{}", e.id),
                acts: false,
                value_words: None,
                setting: None,
                verb: String::new(),
                needs: Vec::new(),
            })
            .collect(),
        Some("apps") => core
            .forge
            .apps
            .iter()
            .map(|a| Item {
                title: a.label.clone(),
                detail: a.tagline.clone(),
                words: format!("{} {} {} {}", a.name, a.section, a.source, a.keywords),
                open: json::obj([("app", Value::from(a.name.as_str()))]),
                target: format!("app:{}", a.name),
                acts: false,
                value_words: None,
                setting: None,
                verb: String::new(),
                needs: Vec::new(),
            })
            .collect(),
        Some("hub-apps") => core
            .hub_registry
            .get("apps")
            .and_then(Value::as_array)
            .unwrap_or(&[])
            .iter()
            .filter_map(|a| {
                let id = a.str_of("id")?;
                let local_only = a.get("localOnly") == Some(&Value::Bool(true));
                if remote && local_only {
                    return None;
                }
                let label = a.str_of("label")?;
                let tagline = a.str_of("tagline").unwrap_or("");
                let section = a.str_of("section").unwrap_or("");
                let keywords = a.str_of("keywords").unwrap_or("");
                let kind = a.str_of("kind").unwrap_or("app");
                let place = a.str_of("place").unwrap_or("apps");
                let view = a.str_of("view").unwrap_or("");
                let dialog = a.str_of("dialog").unwrap_or("");
                let replaces = a
                    .get("replaces")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                Some(Item {
                    title: label.to_string(),
                    detail: format!("Rust app · {tagline}"),
                    words: format!("{id} {section} {keywords} {replaces} rust native"),
                    open: json::obj([
                        ("hubApp", Value::from(id)),
                        ("kind", Value::from(kind)),
                        ("place", Value::from(place)),
                        ("view", Value::from(view)),
                        ("dialog", Value::from(dialog)),
                    ]),
                    target: format!("hub:{id}"),
                    acts: false,
                    value_words: None,
                    setting: None,
                    verb: "Open".to_string(),
                    needs: Vec::new(),
                })
            })
            .collect(),
        Some("app-groups") => core
            .app_groups
            .get("groups")
            .and_then(Value::as_array)
            .unwrap_or(&[])
            .iter()
            .filter_map(|g| {
                let id = g.str_of("id")?;
                let label = g.str_of("label")?;
                let summary = g.str_of("summary").unwrap_or("");
                let place = g.str_of("place").unwrap_or("apps");
                let apps_words = g
                    .get("forgeApps")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                Some(Item {
                    title: label.to_string(),
                    detail: summary.to_string(),
                    words: format!("{id} {apps_words}"),
                    open: json::obj([("group", Value::from(id)), ("place", Value::from(place))]),
                    target: format!("group:{id}"),
                    acts: false,
                    value_words: None,
                    setting: None,
                    verb: "Open".to_string(),
                    needs: Vec::new(),
                })
            })
            .collect(),
        Some("media") => core
            .media
            .videos
            .iter()
            .chain(core.media.reads.iter())
            .chain(core.media.images.iter())
            .map(|m| Item {
                title: m.title.clone(),
                detail: format!("{} · {}/{}", m.kind, m.folder.trim_end_matches('/'), m.rel),
                words: format!("{} {}", m.kind, m.ext),
                open: json::obj([
                    ("media", Value::from(m.id.as_str())),
                    ("kind", Value::from(m.kind.as_str())),
                ]),
                target: format!("media:{}", m.id),
                acts: false,
                value_words: None,
                setting: None,
                verb: String::new(),
                needs: Vec::new(),
            })
            .collect(),
        Some("studio") => {
            let mut out: Vec<Item> = core
                .studio
                .notes
                .iter()
                .map(|n| Item {
                    title: n.title.clone(),
                    detail: if n.snippet.is_empty() {
                        format!("Note · {}", n.folder)
                    } else {
                        format!("Note · {}", n.snippet)
                    },
                    words: format!("note markdown write studio {}", n.filename),
                    open: json::obj([
                        ("studio", Value::from(n.id.as_str())),
                        ("view", Value::from("write")),
                    ]),
                    target: format!("studio:note:{}", n.id),
                    acts: false,
                    value_words: None,
                    setting: None,
                    verb: "Open".to_string(),
                    needs: Vec::new(),
                })
                .collect();
            for s in &core.studio.sketches {
                out.push(Item {
                    title: s.title.clone(),
                    detail: format!("Sketch · {} strokes", s.strokes),
                    words: format!("sketch canvas draw studio {}", s.id),
                    open: json::obj([
                        ("studio", Value::from(s.id.as_str())),
                        ("view", Value::from("canvas")),
                    ]),
                    target: format!("studio:sketch:{}", s.id),
                    acts: false,
                    value_words: None,
                    setting: None,
                    verb: "Open".to_string(),
                    needs: Vec::new(),
                });
            }
            out
        }
        Some("desk") => {
            let mut out: Vec<Item> = core
                .desk
                .data
                .tasks
                .iter()
                .map(|t| Item {
                    title: t.title.clone(),
                    detail: format!(
                        "{} · {}{}",
                        if t.done { "Done" } else { "Task" },
                        t.lane,
                        if t.tag.is_empty() {
                            String::new()
                        } else {
                            format!(" · #{}", t.tag)
                        }
                    ),
                    words: format!("task today focus {} {}", t.lane, t.tag),
                    open: json::obj([
                        ("desk", Value::from(t.id.as_str())),
                        ("view", Value::from("tasks")),
                    ]),
                    target: format!("desk:task:{}", t.id),
                    acts: false,
                    value_words: None,
                    setting: None,
                    verb: "Open".to_string(),
                    needs: Vec::new(),
                })
                .collect();
            for s in &core.desk.data.snippets {
                out.push(Item {
                    title: s.title.clone(),
                    detail: format!("Snippet ({}) · {}", s.kind, s.tags.join(", ")),
                    words: format!("snippet toolbox {} {}", s.kind, s.tags.join(" ")),
                    open: json::obj([
                        ("toolbox", Value::from(s.id.as_str())),
                        ("view", Value::from("snippets")),
                    ]),
                    target: format!("desk:snippet:{}", s.id),
                    acts: false,
                    value_words: None,
                    setting: None,
                    verb: "Open".to_string(),
                    needs: Vec::new(),
                });
            }
            out
        }
        Some("music") => core
            .music
            .tracks
            .iter()
            .map(|t| Item {
                title: t.title.clone(),
                detail: format!("{}/{}", t.folder.trim_end_matches('/'), t.rel),
                words: String::new(),
                open: json::obj([("track", Value::from(t.id.as_str()))]),
                target: format!("track:{}", t.id),
                acts: false,
                value_words: None,
                setting: None,
                verb: String::new(),
                needs: Vec::new(),
            })
            .collect(),
        Some(kind @ ("wishes" | "asks")) => core
            .records
            .list(kind, 500)
            .map(|(list, _)| list)
            .unwrap_or_default()
            .into_iter()
            .filter(|r| r.str_of("state") != Some("withdrawn"))
            .map(|r| {
                let key = if kind == "wishes" { "wish" } else { "ask" };
                let id = r.str_of("id").unwrap_or("");
                Item {
                    title: r.str_of("text").unwrap_or("").to_string(),
                    detail: r.str_of("screen").unwrap_or("").to_string(),
                    words: String::new(),
                    open: json::obj([(key, Value::from(id))]),
                    target: format!("{key}:{id}"),
                    acts: false,
                    value_words: None,
                    setting: None,
                    verb: String::new(),
                    needs: Vec::new(),
                }
            })
            .collect(),
        Some(_) => Vec::new(),
        None => file_items(core, source),
    }
}

fn file_items(core: &Core, source: &Value) -> Vec<Item> {
    let (Some(file), Some(list)) = (source.str_of("file"), source.str_of("list")) else {
        return Vec::new();
    };
    if file.split('/').any(|p| p.is_empty() || p == "..") {
        return Vec::new();
    }
    let Some(doc) = fs::read_to_string(core.config.repo.join(file))
        .ok()
        .and_then(|t| json::parse(&t).ok())
    else {
        return Vec::new();
    };
    let field = |item: &Value, key: &str| -> String {
        source
            .str_of(key)
            .and_then(|k| item.str_of(k))
            .unwrap_or("")
            .to_string()
    };
    let hide = source
        .get("hide_when")
        .and_then(Value::as_object)
        .unwrap_or(&[]);
    doc.get(list)
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .filter(|item| !hide.iter().any(|(k, v)| item.get(k) == Some(v)))
        .map(|item| {
            let words = source
                .get("words")
                .and_then(Value::as_array)
                .unwrap_or(&[])
                .iter()
                .filter_map(|k| k.as_str().and_then(|k| item.str_of(k)))
                .collect::<Vec<_>>()
                .join(" ");
            let open_key = source.str_of("open_as").unwrap_or("address");
            let open = field(item, "open");
            Item {
                title: field(item, "title"),
                detail: field(item, "detail"),
                words,
                target: format!("{open_key}:{open}"),
                open: json::obj([(open_key, Value::from(open))]),
                acts: false,
                value_words: None,
                setting: None,
                verb: String::new(),
                needs: Vec::new(),
            }
        })
        .filter(|it| !it.title.is_empty())
        .collect()
}

/// One option of a choice: its value, label and the other words for it.
pub(crate) struct Opt {
    pub value: Value,
    pub label: String,
    pub words: String,
    /// Words that name this value without the setting ("dark", "mute").
    pub alone: String,
}

pub(crate) fn options(e: &Entry) -> Vec<Opt> {
    e.raw
        .get("options")
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .filter_map(|o| {
            let value = o.get("value")?.clone();
            let label = o
                .str_of("label")
                .map_or_else(|| capitalised(&plain(&value)), String::from);
            let text = |key: &str| match o.get(key) {
                Some(Value::Arr(list)) => list
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" "),
                Some(Value::Str(s)) => s.clone(),
                _ => String::new(),
            };
            Some(Opt {
                value,
                label,
                words: text("words"),
                alone: text("alone"),
            })
        })
        .collect()
}

/// A value as text: strings as they are, the rest as JSON.
pub(crate) fn plain(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        other => other.to_json(),
    }
}

fn capitalised(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// A setting's value the way the Settings place labels it.
pub(crate) fn value_label(e: &Entry, v: &Value) -> String {
    match &e.kind {
        Kind::Toggle => String::from(if *v == Value::Bool(true) { "On" } else { "Off" }),
        Kind::Range { .. } => match v.as_f64() {
            Some(n) => format!(
                "{}{}",
                calc::show(n, 10),
                e.raw.str_of("unit").unwrap_or("")
            ),
            None => plain(v),
        },
        Kind::Choice(_) => options(e)
            .into_iter()
            .find(|o| o.value == *v)
            .map_or_else(|| plain(v), |o| o.label),
        _ => plain(v),
    }
}

/// The settings values a query can set, and the actions it can run.
/// Settings are offered only where the Settings place draws them now
/// (their `when` rule holds) and never for a setting a dialog draws.
fn do_items(core: &Core, source: &Value, remote: bool, terms: &[&str]) -> Vec<Item> {
    let mut out = Vec::new();
    if let Some(s) = &core.settings {
        let (values, _) = s.effective(&core.registry);
        for e in &core.registry.entries {
            let when = e.raw.str_of("when").unwrap_or("");
            if e.raw.get("drawnIn").is_some()
                || hidden(source, e)
                || (remote && LOCAL_ONLY_SETTINGS.contains(&e.id.as_str()))
                || !settings::when_holds(when, &values)
            {
                continue;
            }
            let now = values
                .iter()
                .find(|(k, _)| *k == e.id)
                .map_or(Value::Null, |(_, v)| v.clone());
            let leaf = e.id.rsplit('.').next().unwrap_or(&e.id);
            let naming = format!("{} {leaf}", e.label);
            let mut offer = |value: Value, label: String, words: &str, alone: &str| {
                if e.check(&value).is_err() {
                    return;
                }
                let in_use = value == now;
                out.push(Item {
                    title: format!("{}: {label}", e.label),
                    detail: if in_use {
                        "In use now".into()
                    } else {
                        format!("Now {}", value_label(e, &now))
                    },
                    verb: if in_use { String::new() } else { "Set".into() },
                    needs: Vec::new(),
                    words: format!("{} {words}", e.id),
                    target: format!("set:{}={}", e.id, plain(&value)),
                    open: json::obj([("set", Value::from(e.id.as_str())), ("value", value)]),
                    acts: true,
                    value_words: Some(format!("{label} {words}")),
                    setting: Some((e.id.clone(), naming.clone(), alone.to_string())),
                });
            };
            match &e.kind {
                Kind::Choice(_) => {
                    for o in options(e) {
                        offer(o.value, o.label, &o.words, &o.alone);
                    }
                }
                Kind::Toggle => {
                    offer(Value::Bool(true), "On".into(), "enable enabled yes", "");
                    offer(Value::Bool(false), "Off".into(), "disable disabled no", "");
                }
                Kind::Range { min, max, step } => {
                    let unit = e.raw.str_of("unit").unwrap_or("");
                    // The number as typed, sign and all ("hue -10" is out of range).
                    let typed = terms.iter().find_map(|t| {
                        t.trim_end_matches(|c: char| !c.is_ascii_digit())
                            .parse::<f64>()
                            .ok()
                    });
                    if let Some(n) = typed {
                        if n.is_finite() && (*min..=*max).contains(&n) {
                            let n = if *step > 0.0 {
                                (min + ((n - min) / step).round() * step).min(*max)
                            } else {
                                n
                            };
                            let text = calc::show(n, 10);
                            offer(Value::Num(n), format!("{text}{unit}"), &text, "");
                        }
                    }
                }
                Kind::Folders { .. } | Kind::Planned => {}
            }
        }
    }
    for a in core
        .actions
        .get("actions")
        .and_then(Value::as_array)
        .unwrap_or(&[])
    {
        let (Some(id), Some(title)) = (a.str_of("id"), a.str_of("title")) else {
            continue;
        };
        if remote && a.get("local_only") == Some(&Value::Bool(true)) {
            continue;
        }
        let (detail, ready) = action_detail(core, a);
        out.push(Item {
            title: title.to_string(),
            detail,
            words: list_of(a, "words").join(" "),
            open: json::obj([("action", Value::from(id))]),
            target: if a.get("learn") == Some(&Value::Bool(false)) {
                String::new()
            } else {
                format!("action:{id}")
            },
            acts: a.get("acts") == Some(&Value::Bool(true)),
            value_words: None,
            setting: None,
            verb: if ready {
                a.str_of("verb").unwrap_or("Open").to_string()
            } else {
                String::new()
            },
            needs: list_of(a, "names")
                .iter()
                .map(|w| w.to_lowercase())
                .collect(),
        });
    }
    out
}

/// An action's detail line, as the registry says or from what it would do,
/// and whether it has anything to do now (an undo with nothing to undo has not).
fn action_detail(core: &Core, a: &Value) -> (String, bool) {
    let fixed = a.str_of("detail").unwrap_or("").to_string();
    let line = match a.str_of("detail_from") {
        Some(step @ ("undo" | "redo")) => {
            let next = core.settings.as_ref().and_then(|s| {
                if step == "undo" {
                    s.undo_next()
                } else {
                    s.redo_next()
                }
            });
            match next {
                Some(c) if step == "undo" => {
                    format!("Last change: {}", settings::describe(c, &core.registry))
                }
                Some(c) => format!("Undone: {}", settings::describe(c, &core.registry)),
                None => return (format!("Nothing to {step} now"), false),
            }
        }
        Some("learned") => {
            let n = core
                .picks
                .summary()
                .get("queries")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            match n as u64 {
                0 => "Nothing learnt yet".into(),
                1 => "1 search learnt, kept on this machine".into(),
                n => format!("{n} searches learnt, kept on this machine"),
            }
        }
        _ => fixed,
    };
    (line, true)
}
