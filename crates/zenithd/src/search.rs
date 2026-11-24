//! Search across what `registry/search-sources.json` names: file sources
//! (a list inside a repo JSON file) and built-in ones (settings, apps,
//! music, wishes, asks). Results come back grouped by source, in registry order.

use crate::core::Core;
use crate::json::{self, Value};
use std::fs;

/// The most results shown per group.
pub const PER_GROUP: usize = 6;

struct Item {
    title: String,
    detail: String,
    words: String,
    open: Value,
}

/// Searches for `query`; an empty query gives no groups.
pub fn search(core: &Core, query: &str) -> Value {
    let q = query.trim().to_lowercase();
    let mut groups = Vec::new();
    if !q.is_empty() && q.chars().count() <= 200 {
        let terms: Vec<&str> = q.split_whitespace().collect();
        let sources = core
            .search_sources
            .get("sources")
            .and_then(Value::as_array)
            .unwrap_or(&[]);
        for source in sources {
            let mut scored: Vec<(u32, Item)> = items(core, source)
                .into_iter()
                .filter_map(|it| score(&it, &terms).map(|s| (s, it)))
                .collect();
            if scored.is_empty() {
                continue;
            }
            scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));
            let total = scored.len();
            let shown = scored
                .into_iter()
                .take(PER_GROUP)
                .map(|(_, it)| {
                    json::obj([
                        ("title", Value::from(it.title)),
                        ("detail", Value::from(it.detail)),
                        ("open", it.open),
                    ])
                })
                .collect();
            groups.push(json::obj([
                ("id", Value::from(source.str_of("id").unwrap_or(""))),
                ("label", Value::from(source.str_of("label").unwrap_or(""))),
                ("total", Value::from(total)),
                ("items", Value::Arr(shown)),
            ]));
        }
    }
    json::obj([
        ("query", Value::from(query.trim())),
        ("groups", Value::Arr(groups)),
    ])
}

/// Every term must appear; the title starting with the query scores most,
/// then a word starting with a term, then a term anywhere.
fn score(it: &Item, terms: &[&str]) -> Option<u32> {
    let title = it.title.to_lowercase();
    let all = format!(
        "{title} {} {}",
        it.detail.to_lowercase(),
        it.words.to_lowercase()
    );
    let mut total = 0;
    for t in terms {
        if !all.contains(t) {
            return None;
        }
        total += if title.starts_with(t) {
            30
        } else if all
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| w.starts_with(t))
        {
            20
        } else {
            10
        };
    }
    Some(total)
}

fn items(core: &Core, source: &Value) -> Vec<Item> {
    match source.str_of("builtin") {
        Some("settings") => core
            .registry
            .entries
            .iter()
            .map(|e| Item {
                title: e.label.clone(),
                detail: if e.group.is_empty() {
                    e.help.clone()
                } else {
                    format!("{}: {}", e.group, e.help)
                },
                words: e.id.clone(),
                open: json::obj([("setting", Value::from(e.id.as_str()))]),
            })
            .collect(),
        Some("apps") => core
            .forge
            .apps
            .iter()
            .map(|a| Item {
                title: a.label.clone(),
                detail: a.tagline.clone(),
                words: format!("{} {} {}", a.name, a.section, a.source),
                open: json::obj([("app", Value::from(a.name.as_str()))]),
            })
            .collect(),
        Some("music") => core
            .music
            .tracks
            .iter()
            .map(|t| Item {
                title: t.title.clone(),
                detail: format!("{}/{}", t.folder.trim_end_matches('/'), t.rel),
                words: String::new(),
                open: json::obj([("track", Value::from(t.id.as_str()))]),
            })
            .collect(),
        Some(kind @ ("wishes" | "asks")) => core
            .records
            .list(kind, 500)
            .map(|(list, _)| list)
            .unwrap_or_default()
            .into_iter()
            .filter(|r| r.str_of("state") != Some("withdrawn"))
            .map(|r| Item {
                title: r.str_of("text").unwrap_or("").to_string(),
                detail: r.str_of("screen").unwrap_or("").to_string(),
                words: String::new(),
                open: json::obj([(
                    if kind == "wishes" { "wish" } else { "ask" },
                    Value::from(r.str_of("id").unwrap_or("")),
                )]),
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
            Item {
                title: field(item, "title"),
                detail: field(item, "detail"),
                words,
                open: json::obj([(open_key, Value::from(field(item, "open")))]),
            }
        })
        .filter(|it| !it.title.is_empty())
        .collect()
}
