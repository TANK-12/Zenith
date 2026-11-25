//! What Ask learns from your picks: which result you chose for a query.
//! The query is kept only as a keyed hash (HMAC-SHA256 under a random key of
//! this install, cut to 16 bytes), never as text, so the file shows no
//! words you typed. Someone holding the whole file could still test guesses
//! against it: it keeps words out of sight, it is not encryption. After two
//! picks of the same result for the same query, that query finds it even
//! when its words do not match: your own shortcut. `forget` wipes it all and
//! makes a new key. File: `learned/search.json` under zenithd's home.

use crate::crypto::{hex, Hmac};
use crate::devices::write_private;
use crate::json::{self, Value};
use crate::util::now_ms;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The most queries kept (the least recently used go first), and the most
/// results kept per query.
pub const MOST_QUERIES: usize = 500;
/// The most results kept per query.
pub const MOST_RESULTS: usize = 8;
/// Picks of one result for one query before it is a shortcut.
pub const SHORTCUT: u32 = 2;
/// The longest result id kept.
const LONGEST_TARGET: usize = 300;

struct Pick {
    target: String,
    count: u32,
    last: u64,
}

/// The learned picks, as loaded.
pub struct Picks {
    path: PathBuf,
    key: Vec<u8>,
    queries: Vec<(String, Vec<Pick>)>,
}

/// The same text for the same query, whatever its case and spacing.
pub fn normal(query: &str) -> String {
    query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl Picks {
    /// Loads `learned/search.json` under `home`; a missing or unreadable
    /// file starts empty with a new key (saved with the first pick).
    pub fn load(home: &Path) -> Picks {
        let path = home.join("learned").join("search.json");
        let doc = fs::read_to_string(&path)
            .ok()
            .and_then(|t| json::parse(&t).ok());
        let key = doc
            .as_ref()
            .and_then(|d| d.str_of("key"))
            .and_then(unhex)
            .filter(|k| k.len() == 32);
        let Some(key) = key else {
            return Picks {
                path,
                key: new_key(),
                queries: Vec::new(),
            };
        };
        let queries = doc
            .as_ref()
            .and_then(|d| d.get("picks"))
            .and_then(Value::as_array)
            .unwrap_or(&[])
            .iter()
            .filter_map(|q| {
                let hash = q.str_of("q")?.to_string();
                let picks = q
                    .get("t")?
                    .as_array()?
                    .iter()
                    .filter_map(|t| {
                        let t = t.as_array()?;
                        Some(Pick {
                            target: t.first()?.as_str()?.to_string(),
                            count: t.get(1)?.as_f64()? as u32,
                            last: t.get(2)?.as_f64()? as u64,
                        })
                    })
                    .collect();
                Some((hash, picks))
            })
            .collect();
        Picks { path, key, queries }
    }

    fn hash(&self, query: &str) -> String {
        hex(&Hmac::new(&self.key).mac(normal(query).as_bytes())[..16])
    }

    /// How often each result was picked for `query`.
    pub fn for_query(&self, query: &str) -> HashMap<String, u32> {
        let hash = self.hash(query);
        self.queries
            .iter()
            .find(|(h, _)| *h == hash)
            .map(|(_, picks)| picks.iter().map(|p| (p.target.clone(), p.count)).collect())
            .unwrap_or_default()
    }

    /// Counts one pick of `target` for `query` and saves.
    pub fn add(&mut self, query: &str, target: &str) -> Result<(), String> {
        if normal(query).is_empty() || target.is_empty() || target.len() > LONGEST_TARGET {
            return Err("send a query and the id of the result picked".into());
        }
        let hash = self.hash(query);
        let now = now_ms();
        let at = match self.queries.iter().position(|(h, _)| *h == hash) {
            Some(i) => i,
            None => {
                self.queries.push((hash, Vec::new()));
                self.queries.len() - 1
            }
        };
        let picks = &mut self.queries[at].1;
        match picks.iter_mut().find(|p| p.target == target) {
            Some(p) => {
                p.count = p.count.saturating_add(1);
                p.last = now;
            }
            None => picks.push(Pick {
                target: target.to_string(),
                count: 1,
                last: now,
            }),
        }
        picks.sort_by(|a, b| b.count.cmp(&a.count).then(b.last.cmp(&a.last)));
        // When full, the least picked and oldest other result goes, never the
        // one just picked, so a new favourite can still grow.
        while picks.len() > MOST_RESULTS {
            let drop = picks
                .iter()
                .enumerate()
                .filter(|(_, p)| p.target != target)
                .min_by(|(_, a), (_, b)| a.count.cmp(&b.count).then(a.last.cmp(&b.last)))
                .map(|(i, _)| i);
            match drop {
                Some(i) => {
                    picks.remove(i);
                }
                None => break,
            }
        }
        if self.queries.len() > MOST_QUERIES {
            let last = |p: &[Pick]| p.iter().map(|x| x.last).max().unwrap_or(0);
            self.queries
                .sort_by_key(|(_, p)| std::cmp::Reverse(last(p)));
            self.queries.truncate(MOST_QUERIES);
        }
        self.save()
    }

    /// Forgets every pick and makes a new key.
    pub fn forget(&mut self) -> Result<(), String> {
        self.queries.clear();
        self.key = new_key();
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Could not remove {}: {e}", self.path.display())),
        }
    }

    /// What is kept, in numbers, for the page that shows what Zenith learnt.
    pub fn summary(&self) -> Value {
        let shortcuts = self
            .queries
            .iter()
            .flat_map(|(_, p)| p)
            .filter(|p| p.count >= SHORTCUT)
            .count();
        let bytes = fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        json::obj([
            ("queries", Value::from(self.queries.len())),
            ("shortcuts", Value::from(shortcuts)),
            ("bytes", Value::Num(bytes as f64)),
            ("file", Value::from(self.path.display().to_string())),
        ])
    }

    fn save(&self) -> Result<(), String> {
        let picks = self
            .queries
            .iter()
            .map(|(hash, picks)| {
                json::obj([
                    ("q", Value::from(hash.as_str())),
                    (
                        "t",
                        Value::Arr(
                            picks
                                .iter()
                                .map(|p| {
                                    Value::Arr(vec![
                                        Value::from(p.target.as_str()),
                                        Value::Num(f64::from(p.count)),
                                        Value::Num(p.last as f64),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                ])
            })
            .collect();
        let doc = json::obj([
            (
                "about",
                Value::from("Ask's learned picks: queries as keyed hashes, never text"),
            ),
            ("key", Value::from(hex(&self.key))),
            ("picks", Value::Arr(picks)),
        ]);
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)
                .map_err(|e| format!("Could not make {}: {e}", dir.display()))?;
            // Only this account reads what search learnt (the file itself is 0600).
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
            }
        }
        write_private(&self.path, doc.to_pretty().as_bytes())
            .map_err(|e| format!("Could not save {}: {e}", self.path.display()))
    }
}

fn new_key() -> Vec<u8> {
    crate::devices::random_bytes::<32>()
        .map(|k| k.to_vec())
        .unwrap_or_else(|_| {
            // No random source: a key from the clock still keeps words out of the file.
            crate::crypto::sha256(format!("{}", now_ms()).as_bytes()).to_vec()
        })
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zenithd-picks-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn picks_are_counted_kept_across_loads_and_never_written_as_text() {
        let home = scratch("keep");
        let mut p = Picks::load(&home);
        p.add("Zz  Canary", "app:calendar").unwrap();
        p.add("zz canary", "app:calendar").unwrap();
        p.add("zz canary", "address:zenith://music").unwrap();
        let again = Picks::load(&home);
        let found = again.for_query("ZZ CANARY");
        assert_eq!(found.get("app:calendar"), Some(&2));
        assert_eq!(found.get("address:zenith://music"), Some(&1));
        assert!(again.for_query("other").is_empty());
        let file = fs::read_to_string(home.join("learned/search.json")).unwrap();
        assert!(!file.to_lowercase().contains("canary"), "{file}");
        assert_eq!(
            again.summary().get("shortcuts").and_then(Value::as_f64),
            Some(1.0)
        );
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn forget_wipes_the_file_and_the_old_hashes_stop_matching() {
        let home = scratch("forget");
        let mut p = Picks::load(&home);
        p.add("mc", "app:mission-control").unwrap();
        let old = p.hash("mc");
        p.forget().unwrap();
        assert!(!home.join("learned/search.json").exists());
        assert!(p.for_query("mc").is_empty());
        assert_ne!(p.hash("mc"), old, "a new key");
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn lists_stay_bounded_and_bad_input_is_refused() {
        let home = scratch("bounds");
        let mut p = Picks::load(&home);
        for i in 0..(MOST_RESULTS + 3) {
            p.add("q", &format!("app:{i}")).unwrap();
        }
        assert_eq!(p.for_query("q").len(), MOST_RESULTS);
        assert!(p.add("  ", "app:x").is_err());
        assert!(p.add("q", "").is_err());
        assert!(p.add("q", &"x".repeat(LONGEST_TARGET + 1)).is_err());
        fs::write(home.join("learned/search.json"), "not json").unwrap();
        assert!(
            Picks::load(&home).queries.is_empty(),
            "a broken file starts empty"
        );
        fs::remove_dir_all(&home).unwrap();
    }
}
