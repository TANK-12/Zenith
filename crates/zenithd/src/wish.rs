//! Wishes that come true, first rung: a wish in plain words becomes the
//! settings changes it names, shown before anything changes ("Ready now"),
//! and the rest is kept as a wish ("Saved for later"). Apply writes every
//! ready change as one settings change, so one undo takes it all back.
//!
//! A wish is cut into parts at commas, full stops and the joining words of
//! `registry/wishes.json` ("and", "then"). A part sets a value when every
//! word in it, past that registry's filler words, names the value or its
//! setting, as Ask's Do group asks ("dark", "text size 125%"), or it steps
//! a setting through its options in registry order with the words in the
//! setting's `steps` ("text bigger", "quieter", "less motion"). Whole words
//! only: nothing that acts is ever a guess. Two parts setting one setting
//! two ways are a conflict, and Apply waits until it is gone; a value
//! already in use is said ("Mode is already Dark") and writes nothing.

use crate::core::Core;
use crate::fuzzy;
use crate::json::{self, Value};
use crate::search::{options, plain, value_label};
use crate::server::LOCAL_ONLY_SETTINGS;
use crate::settings::{self, Entry, Kind};

/// The longest wish planned, in characters.
pub const LONGEST: usize = 2000;

/// One settings change a wish asks for.
pub struct Ready {
    /// The setting's id.
    pub id: String,
    label: String,
    from_label: String,
    /// The value it would get.
    pub to: Value,
    to_label: String,
    said: String,
}

/// What a wish would do: the changes, what is already so, the clashes and
/// the rest, kept for later.
#[derive(Default)]
pub struct Plan {
    /// The changes Apply would write, in the order the wish said them.
    pub ready: Vec<Ready>,
    already: Vec<String>,
    conflicts: Vec<String>,
    /// The parts no setting answers, as typed: saved as a wish.
    pub later: Vec<String>,
}

impl Plan {
    /// Whether Apply may write it: something to change and nothing clashing.
    pub fn can_apply(&self) -> bool {
        !self.ready.is_empty() && self.conflicts.is_empty()
    }

    /// Whether two parts set one setting two ways.
    pub fn conflicted(&self) -> bool {
        !self.conflicts.is_empty()
    }

    /// The ready changes as one settings change.
    pub fn changes(&self) -> Vec<(String, Value)> {
        self.ready
            .iter()
            .map(|r| (r.id.clone(), r.to.clone()))
            .collect()
    }

    /// The plan as the faces read it (`ready`, `already`, `conflicts`,
    /// `later`, `canApply`).
    pub fn to_json(&self) -> Value {
        let ready = self
            .ready
            .iter()
            .map(|r| {
                json::obj([
                    ("id", Value::from(r.id.as_str())),
                    ("label", Value::from(r.label.as_str())),
                    ("from", Value::from(r.from_label.as_str())),
                    ("to", Value::from(r.to_label.as_str())),
                    ("value", r.to.clone()),
                    ("said", Value::from(r.said.as_str())),
                ])
            })
            .collect();
        let strings =
            |v: &[String]| Value::Arr(v.iter().map(|s| Value::from(s.as_str())).collect());
        json::obj([
            ("ready", Value::Arr(ready)),
            ("already", strings(&self.already)),
            ("conflicts", strings(&self.conflicts)),
            ("later", strings(&self.later)),
            ("canApply", Value::Bool(self.can_apply())),
        ])
    }
}

/// One setting a wish may change, with the words that name it.
struct Target<'a> {
    entry: &'a Entry,
    now: Value,
    naming: Vec<String>,
}

/// What one part of a wish asks.
enum Ask {
    /// Set this setting (index into the targets) to this value.
    Set(usize, Value),
    /// Step it through its options: +1 toward the end of the list, -1 back.
    Step(usize, i32),
}

/// Plans `text` against the settings in use; `remote`: asked by another
/// device, which is never offered the settings kept for this machine.
pub fn plan(core: &Core, text: &str, remote: bool) -> Plan {
    let mut out = Plan::default();
    let joins = list(&core.wishes, "joins");
    let Some(s) = &core.settings else {
        out.later = parts(text, &joins, &[])
            .into_iter()
            .map(String::from)
            .collect();
        return out;
    };
    let (values, _) = s.effective(&core.registry);
    let hide = list(&core.wishes, "hide_modules");
    let filler = list(&core.wishes, "filler");
    let targets: Vec<Target> = core
        .registry
        .entries
        .iter()
        .filter(|e| {
            let module = e.raw.str_of("module").unwrap_or("");
            e.raw.get("drawnIn").is_none()
                && !hide.iter().any(|m| module.starts_with(m.as_str()))
                && !(remote && LOCAL_ONLY_SETTINGS.contains(&e.id.as_str()))
                && settings::when_holds(e.raw.str_of("when").unwrap_or(""), &values)
                && matches!(e.kind, Kind::Choice(_) | Kind::Toggle | Kind::Range { .. })
        })
        .map(|e| {
            let leaf = e.id.rsplit('.').next().unwrap_or(&e.id);
            let label = e.label.to_lowercase();
            let naming = fuzzy::words(&label)
                .into_iter()
                .chain([leaf])
                .map(str::to_lowercase)
                .collect();
            let now = values
                .iter()
                .find(|(k, _)| *k == e.id)
                .map_or(Value::Null, |(_, v)| v.clone());
            Target {
                entry: e,
                now,
                naming,
            }
        })
        .collect();
    // Labels that hold a joining word ("Icons and words") are never cut inside.
    let keep: Vec<String> = targets
        .iter()
        .flat_map(|t| {
            std::iter::once(t.entry.label.clone())
                .chain(options(t.entry).into_iter().map(|o| o.label))
        })
        .map(|l| l.to_ascii_lowercase())
        .filter(|l| fuzzy::words(l).iter().any(|w| joins.iter().any(|j| j == w)))
        .collect();
    // (target, value, the part as typed, the end a step stopped at), in the
    // order said. A step past the end wants the value as it is, so another
    // part stepping the other way still clashes with it.
    let mut wanted: Vec<(usize, Value, String, Option<&str>)> = Vec::new();
    for part in parts(text, &joins, &keep) {
        let lower = part.to_lowercase();
        let words: Vec<&str> = fuzzy::words(&lower);
        if words.iter().all(|w| filler.iter().any(|f| f == w)) {
            continue;
        }
        let asks = asks(&targets, &words, part, &filler);
        let owners: Vec<usize> = asks
            .iter()
            .map(|a| match a {
                Ask::Set(t, _) | Ask::Step(t, _) => *t,
            })
            .fold(Vec::new(), |mut v, t| {
                if !v.contains(&t) {
                    v.push(t);
                }
                v
            });
        // Nothing named, or several settings at once: kept for later as typed.
        if owners.len() != 1 {
            out.later.push(part.to_string());
            continue;
        }
        let t = &targets[owners[0]];
        let mut to: Vec<(Value, Option<&str>)> = Vec::new();
        for a in asks {
            let (v, end) = match a {
                Ask::Set(_, v) => (v, None),
                Ask::Step(_, dir) => match stepped(t, dir) {
                    Some(v) => (v, None),
                    None if dir > 0 => (t.now.clone(), Some("the furthest it goes")),
                    None => (t.now.clone(), Some("the least it goes")),
                },
            };
            if !to.iter().any(|(w, _)| *w == v) {
                to.push((v, end));
            }
        }
        // One part naming one setting two ways is unclear, never a clash: kept for later.
        if to.len() != 1 {
            out.later.push(part.to_string());
            continue;
        }
        for (v, end) in to {
            wanted.push((owners[0], v, part.to_string(), end));
        }
    }
    // One value per setting: two different ones clash, the same one twice is one.
    let mut done: Vec<usize> = Vec::new();
    for (i, (t, v, said, _)) in wanted.iter().enumerate() {
        if done.contains(t) {
            continue;
        }
        done.push(*t);
        let target = &targets[*t];
        let mut clash: Vec<&str> = wanted
            .iter()
            .skip(i)
            .filter(|(u, w, _, _)| u == t && w != v)
            .map(|(_, _, s, _)| s.as_str())
            .collect();
        if !clash.is_empty() {
            clash.insert(0, said);
            let quoted: Vec<String> = clash.iter().map(|s| format!("“{s}”")).collect();
            out.conflicts.push(format!(
                "{} both set {}. Keep one to apply it.",
                quoted.join(" and "),
                target.entry.label
            ));
            continue;
        }
        if *v == target.now {
            let end = wanted
                .iter()
                .find_map(|(u, _, _, end)| if u == t { *end } else { None });
            out.already.push(match end {
                Some(end) => format!(
                    "{} is already {}, {end}",
                    target.entry.label,
                    value_label(target.entry, v)
                ),
                None => format!(
                    "{} is already {}",
                    target.entry.label,
                    value_label(target.entry, v)
                ),
            });
            continue;
        }
        out.ready.push(Ready {
            id: target.entry.id.clone(),
            label: target.entry.label.clone(),
            from_label: value_label(target.entry, &target.now),
            to: v.clone(),
            to_label: value_label(target.entry, v),
            said: said.clone(),
        });
    }
    out
}

/// What the words of one part ask of the targets, every reading found. Of
/// the values of one setting that fit, only those whose own label the part
/// covers most ("rail icons" is Icons, not "Icons and words").
fn asks(targets: &[Target], words: &[&str], part: &str, filler: &[String]) -> Vec<Ask> {
    let mut out = Vec::new();
    let is_filler = |w: &str| filler.iter().any(|f| f == w);
    for (ti, t) in targets.iter().enumerate() {
        let names = |w: &str| t.naming.iter().any(|n| n == w);
        // Steps: one of the setting's step phrases, and nothing else but its name.
        if let Some(steps) = t.entry.raw.get("steps") {
            for (key, dir) in [("next", 1), ("prev", -1)] {
                for phrase in list(steps, key) {
                    let pw: Vec<&str> = fuzzy::words(&phrase);
                    let Some(at) = find_run(words, &pw) else {
                        continue;
                    };
                    let rest_ok = words
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| *i < at || *i >= at + pw.len())
                        .all(|(_, w)| is_filler(w) || names(w));
                    if rest_ok {
                        out.push(Ask::Step(ti, dir));
                    }
                }
            }
        }
        // Values: every word names the value or the setting; the value named,
        // and the setting too unless a word names the value alone.
        let mut fitting: Vec<(Value, f64)> = Vec::new();
        for (value, value_words, alone, label) in values_of(t.entry, words, part) {
            let (mut by_value, mut by_setting, mut by_alone) = (false, false, false);
            let fits = words.iter().all(|w| {
                if alone.iter().any(|a| a == w) {
                    by_alone = true;
                    by_value = true;
                } else if names(w) {
                    by_setting = true;
                } else if value_words.iter().any(|v| v == w) {
                    by_value = true;
                } else if !is_filler(w) {
                    return false;
                }
                true
            });
            if fits && by_value && (by_setting || by_alone) {
                let covered = label.iter().filter(|l| words.contains(&l.as_str())).count();
                fitting.push((value, covered as f64 / label.len().max(1) as f64));
            }
        }
        let best = fitting.iter().map(|(_, c)| *c).fold(0.0, f64::max);
        for (value, covered) in fitting {
            if covered >= best {
                out.push(Ask::Set(ti, value));
            }
        }
    }
    out
}

/// One value a part may name: the value, the words that name it, those that
/// name it alone and its own label's words.
type Named = (Value, Vec<String>, Vec<String>, Vec<String>);

/// A setting's values with the words that name each and those that name it
/// alone, as Ask's Do group offers them. A range takes the one number the
/// part holds as typed ("12.5"); two different numbers name nothing.
fn values_of(e: &Entry, words: &[&str], part: &str) -> Vec<Named> {
    let split = |s: &str| -> Vec<String> {
        let lower = s.to_lowercase();
        fuzzy::words(&lower).into_iter().map(String::from).collect()
    };
    match &e.kind {
        Kind::Choice(_) => options(e)
            .into_iter()
            .map(|o| {
                let named = split(&format!("{} {} {}", o.label, o.words, plain(&o.value)));
                let label = split(&o.label);
                (o.value, named, split(&o.alone), label)
            })
            .collect(),
        Kind::Toggle => vec![
            (
                Value::Bool(true),
                split("on enable enabled yes"),
                Vec::new(),
                split("on"),
            ),
            (
                Value::Bool(false),
                split("off disable disabled no"),
                Vec::new(),
                split("off"),
            ),
        ],
        Kind::Range { min, max, step } => {
            let [n] = numbers(part)[..] else {
                return Vec::new();
            };
            if !(n.is_finite() && (*min..=*max).contains(&n)) {
                return Vec::new();
            }
            let n = if *step > 0.0 {
                (min + ((n - min) / step).round() * step).min(*max)
            } else {
                n
            };
            let typed: Vec<String> = words
                .iter()
                .filter(|w| w.parse::<f64>().is_ok())
                .map(|w| w.to_string())
                .collect();
            vec![(Value::Num(n), typed.clone(), Vec::new(), typed)]
        }
        _ => Vec::new(),
    }
}

/// The numbers written in `text` ("12", "12.5"), each once, in order.
fn numbers(text: &str) -> Vec<f64> {
    let b = text.as_bytes();
    let mut out: Vec<f64> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i + 1 < b.len() && b[i] == b'.' && b[i + 1].is_ascii_digit() {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
        }
        if let Ok(n) = text[start..i].parse::<f64>() {
            if !out.contains(&n) {
                out.push(n);
            }
        }
    }
    out
}

/// The value one step along a choice's options, if there is one.
fn stepped(t: &Target, dir: i32) -> Option<Value> {
    let opts = options(t.entry);
    let at = opts.iter().position(|o| o.value == t.now)?;
    let next = at as i64 + i64::from(dir);
    usize::try_from(next)
        .ok()
        .and_then(|i| opts.get(i))
        .map(|o| o.value.clone())
}

/// Where `run` appears in `words`, word for word.
fn find_run(words: &[&str], run: &[&str]) -> Option<usize> {
    if run.is_empty() || run.len() > words.len() {
        return None;
    }
    (0..=words.len() - run.len()).find(|&i| words[i..i + run.len()] == *run)
}

/// The parts of a wish as typed: cut at , ; ! ? a new line, a full stop
/// before a space or the end, and each joining word standing as a whole word
/// (between any spaces, cuts or the ends), except inside a phrase of `keep`
/// (lower case labels that hold one, such as "icons and words").
pub fn parts<'a>(text: &'a str, joins: &[String], keep: &[String]) -> Vec<&'a str> {
    // ASCII lower case keeps every byte where it was, so cuts found in it fit `text`.
    let lower = text.to_ascii_lowercase();
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    let bytes = lower.as_bytes();
    for (i, c) in lower.char_indices() {
        let end = i + c.len_utf8();
        let stop = c == '.' && bytes.get(end).is_none_or(|b| b.is_ascii_whitespace());
        if matches!(c, ',' | ';' | '!' | '?' | '\n') || stop {
            cuts.push((i, end));
        }
    }
    let kept: Vec<(usize, usize)> = keep.iter().flat_map(|k| spans_of(&lower, k)).collect();
    let mut word_start = None;
    for (i, c) in lower.char_indices().chain([(lower.len(), ' ')]) {
        if !c.is_whitespace() {
            word_start.get_or_insert(i);
            continue;
        }
        let Some(s) = word_start.take() else {
            continue;
        };
        let raw = &lower[s..i];
        let edge = |c: char| matches!(c, ',' | ';' | '!' | '?' | '.');
        let word = raw.trim_matches(edge);
        let a = s + (raw.len() - raw.trim_start_matches(edge).len());
        let b = a + word.len();
        if joins.iter().any(|j| j == word) && !kept.iter().any(|&(ka, kb)| ka <= a && b <= kb) {
            cuts.push((a, b));
        }
    }
    cuts.sort_unstable();
    let mut out = Vec::new();
    let mut start = 0;
    for (a, b) in cuts {
        if a < start {
            continue;
        }
        let p = text[start..a].trim();
        if !p.is_empty() {
            out.push(p);
        }
        start = b;
    }
    let p = text[start..].trim();
    if !p.is_empty() {
        out.push(p);
    }
    out
}

/// Where `phrase` stands in `text` as whole words.
fn spans_of(text: &str, phrase: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let Some(first) = phrase.chars().next() else {
        return out;
    };
    let mut from = 0;
    while let Some(k) = text[from..].find(phrase) {
        let (a, b) = (from + k, from + k + phrase.len());
        let open = text[..a]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let shut = text[b..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric());
        if open && shut {
            out.push((a, b));
        }
        from = a + first.len_utf8();
    }
    out
}

/// A registry list of strings, lower case.
fn list(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .filter_map(|w| w.as_str().map(str::to_lowercase))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wish_is_cut_at_commas_and_joining_words() {
        let joins: Vec<String> = ["and", "then"].iter().map(|s| s.to_string()).collect();
        let none: &[String] = &[];
        assert_eq!(
            parts(
                "Make it dark, text bigger and add a weather card",
                &joins,
                none
            ),
            vec!["Make it dark", "text bigger", "add a weather card"]
        );
        assert_eq!(parts("dark and light", &joins, none), vec!["dark", "light"]);
        // A full stop inside a number stays; one at the end of a sentence cuts.
        assert_eq!(
            parts("hue 12.5. Then calm", &joins, none),
            vec!["hue 12.5", "calm"]
        );
        assert_eq!(parts(" , and ,", &joins, none), Vec::<&str>::new());
        assert_eq!(
            parts("Ünïcode café, dark", &joins, none),
            vec!["Ünïcode café", "dark"]
        );
        // A join is a whole word between any spaces; two together leave no empty part.
        assert_eq!(
            parts("dark and\nlight", &joins, none),
            vec!["dark", "light"]
        );
        assert_eq!(
            parts("dark\tand  and light", &joins, none),
            vec!["dark", "light"]
        );
        assert_eq!(
            parts("dark and, light", &joins, none),
            vec!["dark", "light"]
        );
        assert_eq!(
            parts("sandy, andante", &joins, none),
            vec!["sandy", "andante"]
        );
        // Never inside a label that holds one.
        let keep = vec!["icons and words".to_string()];
        assert_eq!(
            parts("rail icons and words and dark", &joins, &keep),
            vec!["rail icons and words", "dark"]
        );
    }

    #[test]
    fn numbers_are_read_as_typed() {
        assert_eq!(numbers("hue 12.5"), vec![12.5]);
        assert_eq!(numbers("hue 12 200"), vec![12.0, 200.0]);
        assert_eq!(numbers("hue 12 and 12"), vec![12.0]);
        assert_eq!(numbers("1e2"), vec![1.0, 2.0]);
        assert_eq!(numbers("text 112%."), vec![112.0]);
        assert_eq!(numbers("no numbers"), Vec::<f64>::new());
    }

    #[test]
    fn runs_are_found_word_for_word() {
        assert_eq!(
            find_run(&["less", "motion", "please"], &["less", "motion"]),
            Some(0)
        );
        assert_eq!(find_run(&["motion", "less"], &["less", "motion"]), None);
        assert_eq!(find_run(&["a"], &[]), None);
    }
}
