//! Wishes (from Change this) and asks, kept as plain files.
//!
//! Each record is one JSON file under `records/<kind>/` in zenithd's home,
//! outside the undo store: recording a wish is not a change to Zenith, so
//! no rollback should hide it. Withdrawing a record is one move and can be
//! put back; nothing is ever deleted.

use crate::json::{self, Value};
use crate::util::{now_ms, random_u64, write_atomic};
use std::fs;
use std::path::{Path, PathBuf};

/// The kinds of record.
pub const KINDS: [&str; 2] = ["wishes", "asks"];
/// The longest text a record keeps, in characters.
pub const MAX_TEXT: usize = 2000;
/// The longest screen or place name kept, in characters.
pub const MAX_LABEL: usize = 200;

/// The records folder.
#[derive(Clone, Debug)]
pub struct Records {
    root: PathBuf,
}

impl Records {
    /// Records kept under `home/records`.
    pub fn new(home: &Path) -> Records {
        Records {
            root: home.join("records"),
        }
    }

    fn dir(&self, kind: &str) -> Result<PathBuf, String> {
        if KINDS.contains(&kind) {
            Ok(self.root.join(kind))
        } else {
            Err(format!("there are no records of kind {kind}"))
        }
    }

    /// Records a wish or ask. `text` is required; `screen` and `place` say
    /// where it was made.
    pub fn add(&self, kind: &str, text: &str, screen: &str, place: &str) -> Result<Value, String> {
        let dir = self.dir(kind)?;
        let text = text.trim();
        if text.is_empty() {
            return Err("there is nothing to record".into());
        }
        if text.chars().count() > MAX_TEXT {
            return Err(format!("keep it under {MAX_TEXT} characters"));
        }
        let clip = |s: &str| s.trim().chars().take(MAX_LABEL).collect::<String>();
        let at = now_ms();
        let id = format!("{at:013}-{:06x}", random_u64() & 0xff_ffff);
        let mut record = json::obj([
            ("id", Value::from(id.as_str())),
            ("kind", Value::from(kind)),
            ("at", Value::from(at)),
            ("text", Value::from(text)),
            ("screen", Value::from(clip(screen))),
            ("place", Value::from(clip(place))),
            ("state", Value::from("recorded")),
        ]);
        if kind == "asks" {
            record.set("answer", Value::Null);
            record.set(
                "note",
                Value::from(
                    "Recorded. No AI answers inside Zenith yet; answering comes in a later phase.",
                ),
            );
        }
        write_atomic(
            &dir.join(format!("{id}.json")),
            record.to_pretty().as_bytes(),
        )
        .map_err(|e| format!("could not save it: {e}"))?;
        Ok(record)
    }

    /// The newest records first, at most `limit`, and how many files could
    /// not be read.
    pub fn list(&self, kind: &str, limit: usize) -> Result<(Vec<Value>, usize), String> {
        let dir = self.dir(kind)?;
        let mut names: Vec<String> = match fs::read_dir(&dir) {
            Ok(rd) => rd
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".json") && valid_id(n.trim_end_matches(".json")))
                .collect(),
            Err(_) => Vec::new(),
        };
        names.sort_unstable_by(|a, b| b.cmp(a));
        let mut out = Vec::new();
        let mut unreadable = 0;
        for n in names {
            if out.len() >= limit {
                break;
            }
            match fs::read_to_string(dir.join(&n))
                .ok()
                .and_then(|t| json::parse(&t).ok())
            {
                Some(v) => out.push(v),
                None => unreadable += 1,
            }
        }
        Ok((out, unreadable))
    }

    /// Sets a record's state to "withdrawn" or back to "recorded".
    pub fn set_state(&self, kind: &str, id: &str, state: &str) -> Result<Value, String> {
        if !["recorded", "withdrawn"].contains(&state) {
            return Err(format!("{state} is not a record state"));
        }
        if !valid_id(id) {
            return Err("that is not a record id".into());
        }
        let path = self.dir(kind)?.join(format!("{id}.json"));
        let text = fs::read_to_string(&path).map_err(|_| "there is no such record".to_string())?;
        let mut v = json::parse(&text).map_err(|e| format!("that record is damaged: {e}"))?;
        v.set("state", Value::from(state));
        write_atomic(&path, v.to_pretty().as_bytes())
            .map_err(|e| format!("could not save it: {e}"))?;
        Ok(v)
    }
}

/// Record ids are 13 digits, a dash and 6 hex digits; nothing else may
/// reach a file name.
pub fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 20
        && b[..13].iter().all(u8::is_ascii_digit)
        && b[13] == b'-'
        && b[14..]
            .iter()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::random_token;

    #[test]
    fn records_lists_and_withdraws() {
        let home = std::env::temp_dir().join(format!("zenithd-records-{}", random_token()));
        let r = Records::new(&home);
        let a = r
            .add("wishes", "  Make the rail wider ", "Home", "home")
            .unwrap();
        let id = a.str_of("id").unwrap().to_string();
        assert!(valid_id(&id));
        assert_eq!(a.str_of("text"), Some("Make the rail wider"));
        std::thread::sleep(std::time::Duration::from_millis(2));
        r.add("wishes", "second", "", "").unwrap();
        let (list, bad) = r.list("wishes", 10).unwrap();
        assert_eq!((list.len(), bad), (2, 0));
        assert_eq!(list[0].str_of("text"), Some("second"));
        assert_eq!(
            r.set_state("wishes", &id, "withdrawn")
                .unwrap()
                .str_of("state"),
            Some("withdrawn")
        );
        assert_eq!(
            r.set_state("wishes", &id, "recorded")
                .unwrap()
                .str_of("state"),
            Some("recorded")
        );
        let ask = r.add("asks", "what is playing?", "", "").unwrap();
        assert_eq!(ask.get("answer"), Some(&Value::Null));
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn refuses_bad_input() {
        let home = std::env::temp_dir().join(format!("zenithd-records-{}", random_token()));
        let r = Records::new(&home);
        assert!(r.add("wishes", "   ", "", "").is_err());
        assert!(r.add("wishes", &"x".repeat(MAX_TEXT + 1), "", "").is_err());
        assert!(r.add("secrets", "x", "", "").is_err());
        assert!(r
            .set_state("wishes", "../../etc/passwd", "withdrawn")
            .is_err());
        assert!(r
            .set_state("wishes", "0000000000000-abcdef", "deleted")
            .is_err());
        assert!(!valid_id("0000000000000-ABCDEF"));
        let _ = fs::remove_dir_all(&home);
    }
}
