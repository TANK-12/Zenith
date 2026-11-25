//! Behaviour sign-in's one file, `signin/behaviour.json` (0600, its folder
//! 0700, never through a symbolic link): whether it is on or paused, and
//! each keyboard's and pointer's windows as numbers. No keys, text,
//! positions, times of day, weights or trust. A file that cannot be read is
//! set aside as `behaviour.json.damaged.<ms>` and behaviour sign-in stays
//! off until it is turned on again; the passcode lock is not touched.

use super::{Cluster, Modality, Side, State, MAX_CLUSTERS, MAX_WINDOWS};
use crate::devices::write_private;
use crate::json::{self, Value};
use crate::signin::private_dir;
use crate::util::now_ms;
use std::fs;
use std::path::{Path, PathBuf};

const VERSION: f64 = 1.0;
const DAMAGED: &str = "behaviour.json.damaged.";

/// The file under zenithd's home.
pub fn file(home: &Path) -> PathBuf {
    home.join("signin").join("behaviour.json")
}

/// Damaged copies set aside beside the file, oldest first.
fn damaged_beside(file: &Path) -> Vec<PathBuf> {
    let Some(dir) = file.parent() else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter(|e| e.file_name().to_string_lossy().starts_with(DAMAGED))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

/// Sets a file that cannot be read aside (renamed, never deleted).
fn set_aside(file: &Path) -> Option<PathBuf> {
    let to = file.with_file_name(format!("{DAMAGED}{}", now_ms()));
    fs::rename(file, &to).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&to, fs::Permissions::from_mode(0o600));
    }
    Some(to)
}

fn rounded(x: f64) -> Value {
    Value::Num((x * 1e4).round() / 1e4)
}

fn side_json(side: &Side) -> Value {
    json::obj([
        ("nextId", Value::from(u64::from(side.next_id))),
        (
            "clusters",
            Value::Arr(
                side.clusters
                    .iter()
                    .map(|c| {
                        json::obj([
                            ("id", Value::from(u64::from(c.id))),
                            ("label", Value::from(c.label.as_str())),
                            ("accepted", Value::from(c.accepted)),
                            (
                                "windows",
                                Value::Arr(
                                    c.windows
                                        .iter()
                                        .map(|w| {
                                            Value::Arr(w.iter().map(|&x| rounded(x)).collect())
                                        })
                                        .collect(),
                                ),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

/// The file's text for this state.
pub(super) fn to_text(s: &State) -> String {
    json::obj([
        ("version", Value::Num(VERSION)),
        ("enabled", Value::Bool(s.enabled)),
        ("paused", Value::Bool(s.paused)),
        ("typing", side_json(&s.typing)),
        ("pointer", side_json(&s.pointer)),
    ])
    .to_json()
}

/// Writes the file (its folder made private first).
pub(super) fn save(s: &State) -> Result<(), String> {
    let dir = s.file.parent().unwrap_or(Path::new("."));
    private_dir(dir).map_err(|e| format!("Could not make {}: {e}", dir.display()))?;
    if fs::symlink_metadata(&s.file).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!("{} is a symbolic link", s.file.display()));
    }
    write_private(&s.file, to_text(s).as_bytes())
        .map_err(|e| format!("Could not save {}: {e}", s.file.display()))
}

/// Deletes the file and every damaged copy; says what could not go.
pub(super) fn delete(s: &mut State) -> Result<(), String> {
    let mut left = Vec::new();
    let mut gone = |p: &Path| match fs::remove_file(p) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => left.push(format!("{}: {e}", p.display())),
    };
    gone(&s.file);
    for p in damaged_beside(&s.file) {
        gone(&p);
    }
    s.damaged = damaged_beside(&s.file);
    if left.is_empty() {
        Ok(())
    } else {
        Err(format!("Could not delete {}", left.join("; ")))
    }
}

fn side_from(v: Option<&Value>, m: Modality) -> Result<Side, String> {
    let v = v.ok_or("a part is missing")?;
    let next_id = v
        .get("nextId")
        .and_then(Value::as_f64)
        .filter(|x| x.fract() == 0.0 && (1.0..=1e6).contains(x))
        .ok_or("nextId is not right")? as u32;
    let list = v
        .get("clusters")
        .and_then(Value::as_array)
        .ok_or("clusters is not a list")?;
    if list.len() > MAX_CLUSTERS {
        return Err("too many keyboards or pointers".into());
    }
    let d = m.spec().d;
    let mut clusters = Vec::new();
    for c in list {
        let id = c
            .get("id")
            .and_then(Value::as_f64)
            .filter(|x| x.fract() == 0.0 && *x >= 1.0 && *x < f64::from(next_id))
            .ok_or("a cluster id is not right")? as u32;
        if clusters.iter().any(|x: &Cluster| x.id == id) {
            return Err("a cluster id is repeated".into());
        }
        let label = c
            .str_of("label")
            .filter(|l| !l.is_empty() && l.chars().count() <= 40)
            .ok_or("a label is not right")?;
        let accepted = c
            .get("accepted")
            .and_then(Value::as_f64)
            .filter(|x| x.fract() == 0.0 && *x >= 0.0 && *x < 9.0e15)
            .ok_or("accepted is not right")? as u64;
        let rows = c
            .get("windows")
            .and_then(Value::as_array)
            .ok_or("windows is not a list")?;
        if rows.len() > MAX_WINDOWS {
            return Err("too many windows".into());
        }
        let mut windows = Vec::with_capacity(rows.len());
        for r in rows {
            let xs = r
                .as_array()
                .filter(|a| a.len() == d)
                .ok_or("a window is not right")?;
            let w: Option<Vec<f64>> = xs
                .iter()
                .map(|x| x.as_f64().filter(|x| x.is_finite() && x.abs() <= 1000.0))
                .collect();
            windows.push(w.ok_or("a window holds something that is not a number")?);
        }
        let mut cl = Cluster::new(id, label.to_string());
        cl.accepted = accepted.max(windows.len() as u64);
        cl.windows = windows;
        clusters.push(cl);
    }
    Ok(Side {
        next_id,
        clusters,
        learning: None,
        pending: Vec::new(),
        at_lock: Vec::new(),
    })
}

fn state_from(text: &str, file: &Path) -> Result<State, String> {
    let v = json::parse(text).map_err(|e| format!("it is not JSON ({e})"))?;
    if v.get("version").and_then(Value::as_f64) != Some(VERSION) {
        return Err("its version is not one this zenithd reads".into());
    }
    let flag = |k: &str| match v.get(k) {
        Some(Value::Bool(b)) => Ok(*b),
        _ => Err(format!("{k} is not true or false")),
    };
    let mut s = State::blank(file.to_path_buf());
    s.enabled = flag("enabled")?;
    s.paused = flag("paused")?;
    s.typing = side_from(v.get("typing"), Modality::Typing)?;
    s.pointer = side_from(v.get("pointer"), Modality::Pointer)?;
    Ok(s)
}

/// Loads the file; when it cannot be read, a blank (off) state and a note,
/// with the file set aside.
pub(super) fn load(file: &Path) -> (State, Option<String>) {
    let blank = |damaged: Vec<PathBuf>| {
        let mut s = State::blank(file.to_path_buf());
        s.damaged = damaged;
        s
    };
    let meta = match fs::symlink_metadata(file) {
        Ok(m) => m,
        Err(_) => return (blank(damaged_beside(file)), None),
    };
    let why = if meta.file_type().is_symlink() {
        Err("it is a symbolic link".to_string())
    } else if meta.len() > 8 * 1024 * 1024 {
        Err("it is far too big".to_string())
    } else {
        fs::read_to_string(file)
            .map_err(|e| e.to_string())
            .and_then(|t| state_from(&t, file))
    };
    match why {
        Ok(mut s) => {
            s.damaged = damaged_beside(file);
            (s, None)
        }
        Err(why) => {
            let to = set_aside(file);
            let note = match &to {
                Some(p) => format!(
                    "Behaviour sign-in's file could not be read ({why}), so it is off. The file was set aside as {}; the passcode lock still works.",
                    p.display()
                ),
                None => format!(
                    "Behaviour sign-in's file could not be read ({why}) or set aside, so it is off; the passcode lock still works."
                ),
            };
            let mut damaged = damaged_beside(file);
            if to.is_none() {
                damaged.push(file.to_path_buf());
            }
            (blank(damaged), Some(note))
        }
    }
}
