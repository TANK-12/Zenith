//! Scrimmage: Decide · Practise · Trade skill map and timestamp-locked
//! "By hand -> AI -> Compare" judgement drills (Creed 5: Honest).
//!
//! Plain JSON files under `ZENITH_HOME/scrimmage/`, outside the undo store:
//! `skills.json` holds the skill map, and `drills/<id>.json` holds each drill.
//! Once a human first pass is locked, its text and lock timestamp stay
//! immutable so the comparison against AI stays honest. Withdrawing a drill
//! marks its state rather than deleting the file.

use crate::json::{self, Value};
use crate::util::{now_ms, random_u64, write_atomic};
use std::fs;
use std::path::{Path, PathBuf};

/// Longest skill name, in characters.
pub const MAX_NAME: usize = 80;
/// Longest prompt, pass or note field, in characters.
pub const MAX_TEXT: usize = 4000;
/// Longest short principle or reason, in characters.
pub const MAX_SHORT: usize = 600;
/// Maximum drills returned per listing.
pub const MAX_DRILLS: usize = 100;
/// Maximum skills kept in the skill map.
pub const MAX_SKILLS: usize = 60;

/// Valid lanes in Decide · Practise · Trade.
pub const LANES: [&str; 3] = ["keep", "review", "trade"];
/// Valid quiet-alarm comparison verdicts.
pub const VERDICTS: [&str; 4] = ["alarm_caught", "both_learned", "blind_spot", "aligned"];

/// Scrimmage store rooted at `home/scrimmage`.
#[derive(Clone, Debug)]
pub struct Scrimmage {
    root: PathBuf,
}

impl Scrimmage {
    /// Opens a scrimmage store under `home/scrimmage`.
    pub fn new(home: &Path) -> Scrimmage {
        Scrimmage {
            root: home.join("scrimmage"),
        }
    }

    fn skills_path(&self) -> PathBuf {
        self.root.join("skills.json")
    }

    fn drills_dir(&self) -> PathBuf {
        self.root.join("drills")
    }

    fn read_skills(&self) -> (Vec<Value>, usize) {
        let path = self.skills_path();
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Vec::new(), 0),
            Err(_) => return (Vec::new(), 1),
        };
        let Ok(v) = json::parse(&text) else {
            return (Vec::new(), 1);
        };
        let Some(items) = v.get("skills").and_then(Value::as_array) else {
            return (Vec::new(), 1);
        };
        let list = items
            .iter()
            .filter(|s| s.str_of("id").is_some_and(valid_slug) && s.str_of("name").is_some())
            .cloned()
            .collect();
        (list, 0)
    }

    fn write_skills(&self, skills: &[Value]) -> Result<(), String> {
        let path = self.skills_path();
        if path.exists() {
            let readable = fs::read_to_string(&path)
                .ok()
                .and_then(|t| json::parse(&t).ok())
                .and_then(|v| v.get("skills").and_then(Value::as_array).map(|_| ()))
                .is_some();
            if !readable {
                let aside = self.root.join(format!(
                    "skills.json.unreadable-{}-{:x}",
                    now_ms(),
                    random_u64() & 0xffff
                ));
                fs::rename(&path, &aside)
                    .map_err(|e| format!("could not keep damaged skill map aside: {e}"))?;
            }
        }
        let body = json::obj([("skills", Value::Arr(skills.to_vec()))]);
        write_atomic(&path, body.to_pretty().as_bytes())
            .map_err(|e| format!("could not save the skill map: {e}"))
    }

    /// Lists all active drills (newest first) plus count of unreadable files.
    pub fn list_drills(&self, limit: usize) -> (Vec<Value>, usize) {
        let dir = self.drills_dir();
        let mut names: Vec<String> = match fs::read_dir(&dir) {
            Ok(rd) => rd
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".json") && valid_drill_id(n.trim_end_matches(".json")))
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
                Some(v) if valid_drill_value(&v) => {
                    if v.str_of("state") != Some("withdrawn") {
                        out.push(v);
                    }
                }
                _ => unreadable += 1,
            }
        }
        (out, unreadable)
    }

    /// Full snapshot for `GET /api/scrimmage`.
    pub fn snapshot(&self, registry: &Value) -> Value {
        let (skills, bad_skills) = self.read_skills();
        let (drills, bad_drills) = self.list_drills(MAX_DRILLS);
        let kept = skills
            .iter()
            .filter(|s| s.str_of("lane") == Some("keep"))
            .count() as u64;
        let completed = drills
            .iter()
            .filter(|d| d.str_of("state") == Some("completed"))
            .count() as u64;
        let open_locked = drills
            .iter()
            .filter(|d| d.str_of("state") == Some("human_locked"))
            .count() as u64;
        let alarms_caught = drills
            .iter()
            .filter(|d| {
                d.str_of("state") == Some("completed")
                    && matches!(
                        d.str_of("verdict"),
                        Some("alarm_caught") | Some("both_learned")
                    )
            })
            .count() as u64;

        json::obj([
            ("skills", Value::Arr(skills)),
            ("drills", Value::Arr(drills)),
            (
                "lanes",
                registry
                    .get("lanes")
                    .cloned()
                    .unwrap_or_else(|| Value::Arr(Vec::new())),
            ),
            (
                "verdicts",
                registry
                    .get("verdicts")
                    .cloned()
                    .unwrap_or_else(|| Value::Arr(Vec::new())),
            ),
            (
                "starters",
                registry
                    .get("starters")
                    .cloned()
                    .unwrap_or_else(|| Value::Arr(Vec::new())),
            ),
            (
                "stats",
                json::obj([
                    ("keptSkills", Value::from(kept)),
                    ("completedDrills", Value::from(completed)),
                    ("openDrills", Value::from(open_locked)),
                    ("alarmsCaught", Value::from(alarms_caught)),
                ]),
            ),
            ("unreadable", Value::from((bad_skills + bad_drills) as u64)),
        ])
    }

    /// Adds or updates a skill in the Decide · Practise · Trade map.
    pub fn save_skill(
        &self,
        id: Option<&str>,
        name: &str,
        lane: &str,
        cadence_days: u64,
        why: &str,
    ) -> Result<Value, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("name the skill first".into());
        }
        if name.chars().count() > MAX_NAME {
            return Err(format!("keep the skill name under {MAX_NAME} characters"));
        }
        if !LANES.contains(&lane) {
            return Err("lane must be keep, review or trade".into());
        }
        let why = why.trim();
        if why.chars().count() > MAX_SHORT {
            return Err(format!("keep the note under {MAX_SHORT} characters"));
        }
        let cadence = cadence_days.clamp(1, 365);
        let (mut skills, _) = self.read_skills();
        let now = now_ms();

        if let Some(given_id) = id.filter(|s| !s.is_empty()) {
            if !valid_slug(given_id) {
                return Err("that is not a valid skill id".into());
            }
            let Some(existing) = skills.iter_mut().find(|s| s.str_of("id") == Some(given_id))
            else {
                return Err("there is no skill with that id".into());
            };
            existing.set("name", Value::from(name));
            existing.set("lane", Value::from(lane));
            existing.set("cadenceDays", Value::from(cadence));
            existing.set("why", Value::from(why));
            existing.set("updatedAt", Value::from(now));
            let saved = existing.clone();
            self.write_skills(&skills)?;
            return Ok(saved);
        }

        if skills.len() >= MAX_SKILLS {
            return Err(format!(
                "keep at most {MAX_SKILLS} skills in the map so it stays focused"
            ));
        }
        let taken: Vec<String> = skills
            .iter()
            .filter_map(|s| s.str_of("id").map(str::to_string))
            .collect();
        let slug = unique_slug(name, &taken);
        let skill = json::obj([
            ("id", Value::from(slug.as_str())),
            ("name", Value::from(name)),
            ("lane", Value::from(lane)),
            ("cadenceDays", Value::from(cadence)),
            ("why", Value::from(why)),
            ("updatedAt", Value::from(now)),
            ("lastPractisedAt", Value::Null),
        ]);
        skills.insert(0, skill.clone());
        self.write_skills(&skills)?;
        Ok(skill)
    }

    /// Removes a skill from the skill map (drills referencing it keep its name).
    pub fn remove_skill(&self, id: &str) -> Result<(), String> {
        if !valid_slug(id) {
            return Err("that is not a valid skill id".into());
        }
        let (mut skills, _) = self.read_skills();
        let before = skills.len();
        skills.retain(|s| s.str_of("id") != Some(id));
        if skills.len() == before {
            return Err("there is no skill with that id".into());
        }
        self.write_skills(&skills)
    }

    /// Step 1: locks the user's manual first pass with a server timestamp before AI is seen.
    pub fn start_drill(
        &self,
        skill_id: &str,
        skill_name: &str,
        prompt: &str,
        human_pass: &str,
    ) -> Result<Value, String> {
        let prompt = prompt.trim();
        let human_pass = human_pass.trim();
        let skill_name = skill_name.trim();
        if prompt.is_empty() {
            return Err("describe the task or question for this scrimmage".into());
        }
        if human_pass.is_empty() {
            return Err("write your own first pass before locking it".into());
        }
        if prompt.chars().count() > MAX_SHORT {
            return Err(format!("keep the prompt under {MAX_SHORT} characters"));
        }
        if human_pass.chars().count() > MAX_TEXT {
            return Err(format!("keep your first pass under {MAX_TEXT} characters"));
        }
        let clean_skill_id = if valid_slug(skill_id) { skill_id } else { "" };
        let clean_skill_name: String = if skill_name.is_empty() {
            "General judgement".into()
        } else {
            skill_name.chars().take(MAX_NAME).collect()
        };

        let at = now_ms();
        let id = format!("{at:013}-{:06x}", random_u64() & 0xff_ffff);
        let drill = json::obj([
            ("id", Value::from(id.as_str())),
            ("skillId", Value::from(clean_skill_id)),
            ("skillName", Value::from(clean_skill_name.as_str())),
            ("prompt", Value::from(prompt)),
            ("humanPass", Value::from(human_pass)),
            ("humanLockedAt", Value::from(at)),
            ("aiPass", Value::from("")),
            ("humanCaught", Value::from("")),
            ("aiCaught", Value::from("")),
            ("verdict", Value::Null),
            ("principle", Value::from("")),
            ("completedAt", Value::Null),
            ("state", Value::from("human_locked")),
        ]);
        let path = self.drills_dir().join(format!("{id}.json"));
        write_atomic(&path, drill.to_pretty().as_bytes())
            .map_err(|e| format!("could not save the scrimmage drill: {e}"))?;
        Ok(drill)
    }

    /// Step 2: compares AI's output against the locked human pass without altering
    /// `humanPass` or `humanLockedAt`.
    pub fn complete_drill(
        &self,
        id: &str,
        ai_pass: &str,
        human_caught: &str,
        ai_caught: &str,
        verdict: &str,
        principle: &str,
    ) -> Result<Value, String> {
        if !valid_drill_id(id) {
            return Err("that is not a scrimmage drill id".into());
        }
        if !VERDICTS.contains(&verdict) {
            return Err("choose a valid quiet-alarm verdict".into());
        }
        let ai_pass = ai_pass.trim();
        let human_caught = human_caught.trim();
        let ai_caught = ai_caught.trim();
        let principle = principle.trim();
        if ai_pass.is_empty() {
            return Err("paste or summarise the AI output to compare against".into());
        }
        if ai_pass.chars().count() > MAX_TEXT {
            return Err(format!("keep the AI pass under {MAX_TEXT} characters"));
        }
        for (val, label) in [
            (human_caught, "what you caught"),
            (ai_caught, "what AI caught"),
            (principle, "the principle"),
        ] {
            if val.chars().count() > MAX_SHORT {
                return Err(format!("keep {label} under {MAX_SHORT} characters"));
            }
        }

        let path = self.drills_dir().join(format!("{id}.json"));
        let text = fs::read_to_string(&path)
            .map_err(|_| "there is no scrimmage drill with that id".to_string())?;
        let mut drill =
            json::parse(&text).map_err(|e| format!("that scrimmage drill is damaged: {e}"))?;
        if drill.as_object().is_none() {
            return Err("that scrimmage drill is damaged".into());
        }
        match drill.str_of("state") {
            Some("human_locked") => {}
            Some("completed") => return Err("that scrimmage drill is already completed".into()),
            Some("withdrawn") => return Err("that scrimmage drill was withdrawn".into()),
            _ => return Err("that scrimmage drill is damaged".into()),
        }

        let completed_at = now_ms();
        // `humanPass` and `humanLockedAt` are deliberately never modified here.
        drill.set("aiPass", Value::from(ai_pass));
        drill.set("humanCaught", Value::from(human_caught));
        drill.set("aiCaught", Value::from(ai_caught));
        drill.set("verdict", Value::from(verdict));
        drill.set("principle", Value::from(principle));
        drill.set("completedAt", Value::from(completed_at));
        drill.set("state", Value::from("completed"));

        write_atomic(&path, drill.to_pretty().as_bytes())
            .map_err(|e| format!("could not save the completed drill: {e}"))?;

        if let Some(sid) = drill.str_of("skillId").filter(|s| valid_slug(s)) {
            let (mut skills, _) = self.read_skills();
            if let Some(sk) = skills.iter_mut().find(|s| s.str_of("id") == Some(sid)) {
                sk.set("lastPractisedAt", Value::from(completed_at));
                let _ = self.write_skills(&skills);
            }
        }
        Ok(drill)
    }

    /// Marks a drill withdrawn without deleting the file on disk (Creed 1).
    pub fn withdraw_drill(&self, id: &str) -> Result<Value, String> {
        if !valid_drill_id(id) {
            return Err("that is not a scrimmage drill id".into());
        }
        let path = self.drills_dir().join(format!("{id}.json"));
        let text = fs::read_to_string(&path)
            .map_err(|_| "there is no scrimmage drill with that id".to_string())?;
        let mut drill =
            json::parse(&text).map_err(|e| format!("that scrimmage drill is damaged: {e}"))?;
        if drill.as_object().is_none() {
            return Err("that scrimmage drill is damaged".into());
        }
        drill.set("state", Value::from("withdrawn"));
        write_atomic(&path, drill.to_pretty().as_bytes())
            .map_err(|e| format!("could not update that drill: {e}"))?;
        Ok(drill)
    }
}

/// Whether a parsed JSON value is a structurally valid drill object.
fn valid_drill_value(v: &Value) -> bool {
    v.as_object().is_some()
        && v.str_of("id").is_some_and(valid_drill_id)
        && matches!(
            v.str_of("state"),
            Some("human_locked" | "completed" | "withdrawn")
        )
        && v.str_of("prompt").is_some()
        && v.str_of("humanPass").is_some()
}

/// Drill ids are 13 digits, a dash and 6 lowercase hex digits (matching `records.rs`).
pub fn valid_drill_id(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 20
        && b[..13].iter().all(u8::is_ascii_digit)
        && b[13] == b'-'
        && b[14..]
            .iter()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

/// Skill slugs are lowercase ASCII letters, digits and hyphens, 1 to 48 chars.
pub fn valid_slug(id: &str) -> bool {
    let b = id.as_bytes();
    !b.is_empty()
        && b.len() <= 48
        && b[0].is_ascii_alphanumeric()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

fn unique_slug(name: &str, taken: &[String]) -> String {
    let mut base = String::new();
    let mut prev_dash = false;
    for c in name.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            base.push(c);
            prev_dash = false;
        } else if !prev_dash && !base.is_empty() {
            base.push('-');
            prev_dash = true;
        }
        if base.len() >= 40 {
            break;
        }
    }
    let base = base.trim_end_matches('-');
    let base = if base.is_empty() { "skill" } else { base };
    if !taken.iter().any(|t| t == base) {
        return base.to_string();
    }
    let mut n = 2u32;
    loop {
        let candidate = format!("{base}-{n}");
        if !taken.iter().any(|t| t == &candidate) {
            return candidate;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::random_token;

    #[test]
    fn skill_map_and_locked_human_pass_stay_honest() {
        let home = std::env::temp_dir().join(format!("zenithd-scrimmage-{}", random_token()));
        let s = Scrimmage::new(&home);
        let sk = s
            .save_skill(
                None,
                "System architecture",
                "keep",
                7,
                "Keep core intuition",
            )
            .unwrap();
        let sid = sk.str_of("id").unwrap().to_string();
        assert_eq!(sid, "system-architecture");

        let d = s
            .start_drill(
                &sid,
                "System architecture",
                "Design the offline cache invalidation rule",
                "Use versioned folders with atomic rename",
            )
            .unwrap();
        let did = d.str_of("id").unwrap().to_string();
        let locked_at = d.get("humanLockedAt").and_then(Value::as_f64).unwrap();
        assert_eq!(d.str_of("state"), Some("human_locked"));

        let done = s
            .complete_drill(
                &did,
                "AI suggested in-place overwrite with a temp lock file",
                "In-place overwrite risks partial writes on crash",
                "AI reminded me to fsync the parent directory",
                "alarm_caught",
                "Never accept in-place writes for persistent state.",
            )
            .unwrap();
        assert_eq!(done.str_of("state"), Some("completed"));
        assert_eq!(
            done.str_of("humanPass"),
            Some("Use versioned folders with atomic rename")
        );
        assert_eq!(
            done.get("humanLockedAt").and_then(Value::as_f64),
            Some(locked_at)
        );

        let snap = s.snapshot(&Value::Null);
        let stats = snap.get("stats").unwrap();
        assert_eq!(stats.get("keptSkills").and_then(Value::as_f64), Some(1.0));
        assert_eq!(
            stats.get("completedDrills").and_then(Value::as_f64),
            Some(1.0)
        );
        assert_eq!(stats.get("alarmsCaught").and_then(Value::as_f64), Some(1.0));

        let skills = snap.get("skills").and_then(Value::as_array).unwrap();
        assert!(skills[0]
            .get("lastPractisedAt")
            .and_then(Value::as_f64)
            .is_some());

        // Re-completing an already completed drill must be refused.
        assert!(s
            .complete_drill(&did, "second pass", "", "", "aligned", "")
            .is_err());

        // Updating a non-existent skill id must return an error, not create a new one.
        assert!(s
            .save_skill(Some("missing-skill"), "Ghost", "keep", 7, "")
            .is_err());

        // A non-object drill JSON file counts as unreadable and never reaches drills.
        let bad_id = "1700000000000-abcdef";
        fs::write(s.drills_dir().join(format!("{bad_id}.json")), "null").unwrap();
        let snap_bad = s.snapshot(&Value::Null);
        assert_eq!(
            snap_bad.get("unreadable").and_then(Value::as_f64),
            Some(1.0)
        );
        assert!(s.withdraw_drill(bad_id).is_err());

        s.withdraw_drill(&did).unwrap();
        let snap2 = s.snapshot(&Value::Null);
        assert_eq!(
            snap2.get("drills").and_then(Value::as_array).unwrap().len(),
            0
        );
        let _ = fs::remove_dir_all(&home);
    }
}
