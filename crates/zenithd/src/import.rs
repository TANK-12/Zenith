//! `zenithd import --dry-run`: what would come over from Forge's settings,
//! each value checked against Zenith's settings registry. It reads Forge's
//! file and the repo's registry and writes nothing. ADR-008 (fresh copies,
//! checked and redone) is still proposed, so only the dry run exists.

use crate::config::Config;
use crate::json::{self, Value};
use crate::settings::{self, Entry, Registry};
use std::fs;

/// What would happen to one item.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// It would set the setting to this value (shown in words).
    Would(Value, String),
    /// It stays as it is, and why.
    Left(String),
}

/// One line of the dry run.
#[derive(Debug)]
pub struct Line {
    /// The Zenith setting's label (or the item's own `what`).
    pub what: String,
    /// The Forge key it reads.
    pub from: String,
    /// Forge's value, as JSON (control characters escaped).
    pub forge: Option<String>,
    /// What would happen.
    pub outcome: Outcome,
}

/// The whole dry run.
#[derive(Debug)]
pub struct Report {
    /// One line per item, in registry order.
    pub lines: Vec<Line>,
    /// How many other Forge keys have no item (their values are not shown).
    pub unmapped: usize,
}

/// The repo's settings registry, read without opening the store.
pub fn repo_registry(config: &Config) -> Result<Registry, String> {
    let dir = config.repo.join("crates").join("zenithd").join("registry");
    let read = |name: &str| -> Result<Value, String> {
        let p = dir.join(name);
        let t = fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        json::parse(&t).map_err(|e| format!("{}: {e}", p.display()))
    };
    let sources = read("settings-sources.json")?;
    let files = settings::registry_files(&config.repo, &sources)?;
    Ok(settings::build_registry(&files, &sources))
}

/// An sRGB `#rrggbb` colour's OKLCH hue in whole degrees.
pub fn hue_of_hex(hex: &str) -> Option<f64> {
    let h = hex.strip_prefix('#')?;
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let ch = |i: usize| {
        let v = f64::from(u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0)) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (ch(0), ch(2), ch(4));
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    let a = 1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s;
    let bb = 0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s;
    if (a * a + bb * bb).sqrt() < 0.02 {
        return None;
    }
    Some(bb.atan2(a).to_degrees().rem_euclid(360.0).round() % 360.0)
}

fn words(entry: &Entry, v: &Value) -> String {
    let label = entry
        .raw
        .get("options")
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .find(|o| o.get("value") == Some(v))
        .and_then(|o| o.str_of("label").map(String::from));
    label.unwrap_or_else(|| match v {
        Value::Bool(true) => "on".into(),
        Value::Bool(false) => "off".into(),
        Value::Str(s) => s.clone(),
        Value::Arr(list) => list
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        other => other.to_json(),
    })
}

/// Turns Forge's value into the value Zenith's setting would take.
fn convert(item: &Value, entry: &Entry, forge: &Value) -> Result<Value, String> {
    if let Some(map) = item.get("map").and_then(Value::as_object) {
        let key = match forge {
            Value::Str(s) => s.clone(),
            other => other.to_json(),
        };
        // "*" catches other words only, never a missing, empty or odd value.
        let hit = map.iter().find(|(k, _)| *k == key).or_else(|| match forge {
            Value::Str(s) if !s.is_empty() => map.iter().find(|(k, _)| k == "*"),
            _ => None,
        });
        return hit
            .map(|(_, v)| v.clone())
            .ok_or_else(|| format!("Forge's {} has no Zenith counterpart", forge.to_json()));
    }
    match item.str_of("as") {
        Some("bool") => match forge {
            Value::Bool(_) => Ok(forge.clone()),
            _ => Err("Forge's value is not on or off".into()),
        },
        Some("nearest") => {
            let by = item.get("scaleBy").and_then(Value::as_f64).unwrap_or(1.0);
            let n = forge.as_f64().ok_or("Forge's value is not a number")? * by;
            let options: Vec<Value> = entry
                .raw
                .get("options")
                .and_then(Value::as_array)
                .unwrap_or(&[])
                .iter()
                .filter_map(|o| o.get("value").cloned())
                .collect();
            let number = |v: &Value| match v {
                Value::Num(x) => Some(*x),
                Value::Str(s) => s.parse::<f64>().ok(),
                _ => None,
            };
            options
                .iter()
                .filter_map(|v| number(v).map(|x| ((x - n).abs(), v)))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, v)| v.clone())
                .ok_or_else(|| "the Zenith setting has no numbered options".into())
        }
        Some("folder-list") => match forge {
            Value::Str(s) if !s.trim().is_empty() => Ok(Value::Arr(vec![Value::from(s.trim())])),
            Value::Arr(_) => Ok(forge.clone()),
            _ => Err("Forge names no folder".into()),
        },
        Some("hue-from-hex") => match forge.as_str() {
            Some("") => Err("Forge has no accent set".into()),
            Some(hex) => hue_of_hex(hex)
                .map(Value::Num)
                .ok_or_else(|| format!("{} is not a colour with a hue", forge.to_json())),
            None => Err("Forge's value is not a colour".into()),
        },
        Some(other) => Err(format!("the importer does not know how to read {other:?}")),
        None => Ok(forge.clone()),
    }
}

/// Works out what would come over. Reads only.
pub fn dry_run(config: &Config, registry: &Registry, rules: &Value) -> Result<Report, String> {
    let path = &config.forge_config;
    let max = rules
        .get("maxBytes")
        .and_then(Value::as_f64)
        .map_or(1_048_576, |n| n as u64);
    let meta = fs::metadata(path)
        .map_err(|_| format!("There is no Forge settings file at {}", path.display()))?;
    if !meta.is_file() || meta.len() > max {
        return Err(format!(
            "{} is not a file of at most {max} bytes",
            path.display()
        ));
    }
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let forge = json::parse(&text).map_err(|e| format!("{} is not JSON: {e}", path.display()))?;
    let keys = forge
        .as_object()
        .ok_or_else(|| format!("{} is not a list of settings", path.display()))?;
    let items = rules.get("items").and_then(Value::as_array).unwrap_or(&[]);
    let mut lines = Vec::new();
    for item in items {
        let (Some(from), Some(to)) = (item.str_of("from"), item.str_of("to")) else {
            continue;
        };
        let entry = registry.entry(to);
        let what = item
            .str_of("what")
            .map(String::from)
            .or_else(|| entry.map(|e| e.label.clone()))
            .unwrap_or_else(|| to.to_string());
        let value = keys.iter().find(|(k, _)| k == from).map(|(_, v)| v);
        let outcome = match (entry, value) {
            (None, _) => Outcome::Left(format!("Zenith has no setting {to} yet")),
            (Some(_), None) => Outcome::Left("Forge has not set it".into()),
            (Some(e), Some(v)) => match convert(item, e, v).and_then(|z| e.check(&z)) {
                Ok(z) => {
                    let shown = words(e, &z);
                    Outcome::Would(z, shown)
                }
                Err(why) => Outcome::Left(why),
            },
        };
        lines.push(Line {
            what,
            from: from.to_string(),
            forge: value.map(Value::to_json),
            outcome,
        });
    }
    let mapped: Vec<&str> = items.iter().filter_map(|i| i.str_of("from")).collect();
    let unmapped = keys
        .iter()
        .filter(|(k, _)| !mapped.contains(&k.as_str()))
        .count();
    Ok(Report { lines, unmapped })
}

impl Report {
    /// The report in plain words, one line each.
    pub fn text(&self, source: &str) -> String {
        let mut out = format!("Forge settings: {source} (read only; nothing is written)\n");
        let (would, left): (Vec<&Line>, Vec<&Line>) = self
            .lines
            .iter()
            .partition(|l| matches!(l.outcome, Outcome::Would(..)));
        out.push_str(if would.is_empty() {
            "Nothing would come over.\n"
        } else {
            "Would come over:\n"
        });
        for l in would {
            if let Outcome::Would(_, shown) = &l.outcome {
                let forge = l.forge.as_deref().unwrap_or("");
                out.push_str(&format!(
                    "  {}: {shown} (Forge {} = {forge})\n",
                    l.what, l.from
                ));
            }
        }
        if !left.is_empty() {
            out.push_str("Left as they are:\n");
        }
        for l in left {
            if let Outcome::Left(why) = &l.outcome {
                out.push_str(&format!("  {}: {why}\n", l.what));
            }
        }
        out.push_str(&format!(
            "{} other Forge settings have no Zenith counterpart yet (not shown).\n",
            self.unmapped
        ));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::random_token;
    use std::path::PathBuf;

    fn scratch() -> PathBuf {
        let d = std::env::temp_dir().join(format!("zenithd-import-{}", random_token()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn registry() -> Registry {
        let s = br#"{"settings":[
            {"id":"look.text","label":"Text size","type":"choice","default":"100","options":[{"value":"100","label":"100%"},{"value":"112","label":"112%"},{"value":"125","label":"125%"}]},
            {"id":"look.motion","label":"Motion","type":"choice","default":"system","options":[{"value":"system","label":"System"},{"value":"calm","label":"Calm"},{"value":"off","label":"Off"}]},
            {"id":"look.tint","label":"Wallpaper tint","type":"toggle","default":false},
            {"id":"look.hue","label":"Fixed hue","type":"range","default":250,"min":0,"max":359,"step":1},
            {"id":"look.style","label":"Style","type":"choice","default":"zenith","options":[{"value":"zenith"}]},
            {"id":"music.folders","label":"Music folders","type":"folders","default":["~/Music"]}
        ]}"#;
        let sources = json::parse(r#"{"sources":[{"file":"s.json","list":"settings"}]}"#).unwrap();
        settings::build_registry(&[("s.json".into(), s.to_vec())], &sources)
    }

    fn config(root: &std::path::Path) -> Config {
        Config {
            home: root.join("home"),
            repo: root.join("repo"),
            port: 0,
            reach_port: 0,
            user_home: root.to_path_buf(),
            forge_root: root.join("forge"),
            forge_store: root.join("store"),
            forge_socket: root.join("forge.sock"),
            forge_config: root.join("forge.json"),
            safe_mode: false,
            seed_url: None,
        }
    }

    #[test]
    fn each_item_is_converted_checked_or_left_with_a_reason() {
        let root = scratch();
        fs::write(
            root.join("forge.json"),
            r#"{"text_scale":1.15,"motion":"glide","wall_tint":true,"accent":"","theme":"forge",
                "music_folder":"~/Tunes","secret_token":"abc\u001b[31m","pinned":["notes"]}"#,
        )
        .unwrap();
        let rules = json::parse(include_str!("../registry/import-forge.json")).unwrap();
        let r = dry_run(&config(&root), &registry(), &rules).unwrap();
        let get = |what: &str| &r.lines.iter().find(|l| l.what == what).unwrap().outcome;
        assert_eq!(
            get("Text size"),
            &Outcome::Would(Value::from("112"), "112%".into())
        );
        assert_eq!(
            get("Motion"),
            &Outcome::Would(Value::from("system"), "System".into())
        );
        assert_eq!(
            get("Wallpaper tint"),
            &Outcome::Would(Value::Bool(true), "on".into())
        );
        assert_eq!(
            get("Fixed hue"),
            &Outcome::Left("Forge has no accent set".into())
        );
        assert!(matches!(get("Style"), Outcome::Left(w) if w.contains("no Zenith counterpart")));
        assert!(matches!(get("Music folders"), Outcome::Would(_, w) if w == "~/Tunes"));
        assert!(
            matches!(get("Pinned apps"), Outcome::Left(w) if w.contains("no setting shell.favourites"))
        );
        let text = r.text("forge.json");
        assert!(
            !text.contains("abc"),
            "unmapped values are never shown: {text}"
        );
        assert!(
            !text.contains('\u{1b}'),
            "no control characters reach the terminal"
        );
        assert!(text.contains("1 other Forge settings"), "{text}");
        assert!(!root.join("home").exists(), "the dry run writes nothing");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_or_damaged_forge_file_is_said_plainly() {
        let root = scratch();
        let rules = json::parse(include_str!("../registry/import-forge.json")).unwrap();
        let e = dry_run(&config(&root), &registry(), &rules).unwrap_err();
        assert!(e.contains("There is no Forge settings file"), "{e}");
        fs::write(root.join("forge.json"), "{not json").unwrap();
        assert!(dry_run(&config(&root), &registry(), &rules)
            .unwrap_err()
            .contains("is not JSON"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn hues_come_out_as_oklch_degrees() {
        assert_eq!(hue_of_hex("#ff0000"), Some(29.0));
        assert_eq!(hue_of_hex("#0000ff"), Some(264.0));
        assert_eq!(hue_of_hex("#808080"), None, "a grey has no hue");
        assert_eq!(hue_of_hex("red"), None);
    }
}
