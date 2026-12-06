//! Native Rust Reps app (`reps`): workouts, lifting sets, cardio and daily
//! habits with real calendar streaks, Epley 1RM estimates, 14-day charts and
//! one-move undo.

use crate::json::{self, Value};
use crate::util::{
    json_err, json_ok, next_id, now_ms, parse_query, read_json_file, valid_iso_date, write_atomic,
};
use crate::AppContext;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const MAX_STATE_BYTES: u64 = 6 * 1024 * 1024;
const MAX_TRACKERS: usize = 60;
const MAX_ENTRIES: usize = 4000;
const MAX_UNDO: usize = 30;

#[derive(Clone, Debug)]
struct Tracker {
    id: String,
    name: String,
    kind: String, // "strength" | "cardio" | "habit"
    unit: String,
    target: f64,
    remind: String,
    created_at: u64,
}

impl Tracker {
    fn to_stored_json(&self) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("name", Value::from(self.name.as_str())),
            ("kind", Value::from(self.kind.as_str())),
            ("unit", Value::from(self.unit.as_str())),
            ("target", Value::Num(self.target)),
            ("remind", Value::from(self.remind.as_str())),
            ("createdAt", Value::from(self.created_at)),
        ])
    }

    fn from_json(v: &Value) -> Option<Self> {
        let id = v.str_of("id")?.trim();
        let name = v.str_of("name")?.trim();
        if id.is_empty() || name.is_empty() {
            return None;
        }
        let kind = normalize_kind(v.str_of("kind").unwrap_or("habit")).to_string();
        let default_unit = match kind.as_str() {
            "strength" => "kg",
            "cardio" => "km",
            _ => "done",
        };
        Some(Self {
            id: id.chars().take(64).collect(),
            name: name.chars().take(80).collect(),
            kind,
            unit: v
                .str_of("unit")
                .unwrap_or(default_unit)
                .trim()
                .chars()
                .take(16)
                .collect(),
            target: v
                .f64_of("target")
                .filter(|n| n.is_finite() && *n >= 0.0)
                .unwrap_or(1.0),
            remind: v
                .str_of("remind")
                .unwrap_or("")
                .trim()
                .chars()
                .take(8)
                .collect(),
            created_at: v.u64_of("createdAt").unwrap_or(0),
        })
    }
}

#[derive(Clone, Debug)]
struct RepEntry {
    id: String,
    tracker_id: String,
    date: String,
    reps: u32,
    weight_kg: f64,
    minutes: f64,
    distance_km: f64,
    amount: f64,
    note: String,
    created_at: u64,
}

impl RepEntry {
    fn volume_kg(&self) -> f64 {
        (self.reps as f64) * self.weight_kg.max(0.0)
    }

    /// Epley 1RM formula: `weight * (1 + reps / 30)` when weight > 0 and reps >= 1.
    fn est_1rm_kg(&self) -> f64 {
        if self.weight_kg <= 0.0 || self.reps == 0 {
            return 0.0;
        }
        if self.reps == 1 {
            self.weight_kg
        } else {
            (self.weight_kg * (1.0 + (self.reps.min(30) as f64) / 30.0) * 10.0).round() / 10.0
        }
    }

    fn to_json(&self) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("trackerId", Value::from(self.tracker_id.as_str())),
            ("date", Value::from(self.date.as_str())),
            ("reps", Value::from(self.reps as u64)),
            ("weightKg", Value::Num(self.weight_kg)),
            ("minutes", Value::Num(self.minutes)),
            ("distanceKm", Value::Num(self.distance_km)),
            ("amount", Value::Num(self.amount)),
            (
                "volumeKg",
                Value::Num((self.volume_kg() * 10.0).round() / 10.0),
            ),
            ("est1RmKg", Value::Num(self.est_1rm_kg())),
            ("note", Value::from(self.note.as_str())),
            ("createdAt", Value::from(self.created_at)),
        ])
    }

    fn from_json(v: &Value) -> Option<Self> {
        let id = v.str_of("id")?.trim();
        let tracker_id = v.str_of("trackerId")?.trim();
        let date = v.str_of("date")?.trim();
        if id.is_empty() || tracker_id.is_empty() || !valid_iso_date(date) {
            return None;
        }
        Some(Self {
            id: id.chars().take(64).collect(),
            tracker_id: tracker_id.chars().take(64).collect(),
            date: date.to_string(),
            reps: v.u64_of("reps").unwrap_or(0).min(10_000) as u32,
            weight_kg: v
                .f64_of("weightKg")
                .filter(|n| n.is_finite() && *n >= 0.0 && *n <= 2000.0)
                .unwrap_or(0.0),
            minutes: v
                .f64_of("minutes")
                .filter(|n| n.is_finite() && *n >= 0.0 && *n <= 1440.0)
                .unwrap_or(0.0),
            distance_km: v
                .f64_of("distanceKm")
                .filter(|n| n.is_finite() && *n >= 0.0 && *n <= 1000.0)
                .unwrap_or(0.0),
            amount: v
                .f64_of("amount")
                .filter(|n| n.is_finite() && *n >= 0.0 && *n <= 100_000.0)
                .unwrap_or(1.0),
            note: v
                .str_of("note")
                .unwrap_or("")
                .trim()
                .chars()
                .take(180)
                .collect(),
            created_at: v.u64_of("createdAt").unwrap_or(0),
        })
    }
}

#[derive(Clone, Debug)]
struct Snapshot {
    what: String,
    trackers: Vec<Tracker>,
    entries: Vec<RepEntry>,
}

struct RepsState {
    trackers: Vec<Tracker>,
    entries: Vec<RepEntry>,
    undo: Vec<Snapshot>,
}

fn normalize_kind(raw: &str) -> &'static str {
    match raw.trim() {
        "strength" => "strength",
        "cardio" => "cardio",
        _ => "habit",
    }
}

fn starter_trackers() -> Vec<Tracker> {
    vec![
        Tracker {
            id: "trk-push".into(),
            name: "Upper body & bench".into(),
            kind: "strength".into(),
            unit: "kg".into(),
            target: 3.0,
            remind: "".into(),
            created_at: 0,
        },
        Tracker {
            id: "trk-legs".into(),
            name: "Squat & deadlift".into(),
            kind: "strength".into(),
            unit: "kg".into(),
            target: 3.0,
            remind: "".into(),
            created_at: 0,
        },
        Tracker {
            id: "trk-cardio".into(),
            name: "Run or brisk walk".into(),
            kind: "cardio".into(),
            unit: "km".into(),
            target: 3.0,
            remind: "".into(),
            created_at: 0,
        },
        Tracker {
            id: "trk-mobility".into(),
            name: "Daily mobility & stretch".into(),
            kind: "habit".into(),
            unit: "done".into(),
            target: 1.0,
            remind: "19:30".into(),
            created_at: 0,
        },
    ]
}

fn state_path(home: &Path) -> PathBuf {
    home.join("apps").join("reps").join("state.json")
}

fn load_state(home: &Path) -> Result<RepsState, String> {
    let Some(v) = read_json_file(&state_path(home), MAX_STATE_BYTES)? else {
        return Ok(RepsState {
            trackers: starter_trackers(),
            entries: Vec::new(),
            undo: Vec::new(),
        });
    };
    let trackers = v
        .get("trackers")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Tracker::from_json).collect())
        .unwrap_or_else(starter_trackers);
    let entries = v
        .get("entries")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(RepEntry::from_json).collect())
        .unwrap_or_default();
    let undo = v
        .get("undo")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|u| {
                    Some(Snapshot {
                        what: u.str_of("what")?.to_string(),
                        trackers: u
                            .get("trackers")
                            .and_then(Value::as_array)
                            .map(|a| a.iter().filter_map(Tracker::from_json).collect())
                            .unwrap_or_default(),
                        entries: u
                            .get("entries")
                            .and_then(Value::as_array)
                            .map(|a| a.iter().filter_map(RepEntry::from_json).collect())
                            .unwrap_or_default(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(RepsState {
        trackers,
        entries,
        undo,
    })
}

fn save_state(home: &Path, st: &RepsState) -> Result<(), String> {
    let val = json::obj([
        (
            "trackers",
            Value::Arr(st.trackers.iter().map(Tracker::to_stored_json).collect()),
        ),
        (
            "entries",
            Value::Arr(st.entries.iter().map(RepEntry::to_json).collect()),
        ),
        (
            "undo",
            Value::Arr(
                st.undo
                    .iter()
                    .map(|u| {
                        json::obj([
                            ("what", Value::from(u.what.as_str())),
                            (
                                "trackers",
                                Value::Arr(
                                    u.trackers.iter().map(Tracker::to_stored_json).collect(),
                                ),
                            ),
                            (
                                "entries",
                                Value::Arr(u.entries.iter().map(RepEntry::to_json).collect()),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
    ]);
    write_atomic(&state_path(home), val.to_json().as_bytes())
}

fn push_undo(st: &mut RepsState, what: impl Into<String>) {
    st.undo.push(Snapshot {
        what: what.into(),
        trackers: st.trackers.clone(),
        entries: st.entries.clone(),
    });
    if st.undo.len() > MAX_UNDO {
        st.undo.remove(0);
    }
}

/// Converts `YYYY-MM-DD` to days since 1970-01-01 (Howard Hinnant civil algorithm).
pub fn iso_to_epoch_days(iso: &str) -> Option<i64> {
    if !valid_iso_date(iso) {
        return None;
    }
    let mut parts = iso.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    let y_adj = y - if m <= 2 { 1 } else { 0 };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Converts days since 1970-01-01 back to `YYYY-MM-DD`.
pub fn epoch_days_to_iso(days: i64) -> String {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}")
}

fn default_today_iso() -> String {
    let days = (now_ms() / 86_400_000) as i64;
    epoch_days_to_iso(days)
}

/// Computes `(current_streak, best_streak, logged_today)` from logged day numbers.
fn compute_streaks(day_set: &HashSet<i64>, today_day: i64) -> (u32, u32, bool) {
    if day_set.is_empty() {
        return (0, 0, false);
    }
    let logged_today = day_set.contains(&today_day);
    let mut cur = 0u32;
    let mut cursor = if logged_today {
        today_day
    } else if day_set.contains(&(today_day - 1)) {
        today_day - 1
    } else {
        i64::MIN
    };
    if cursor != i64::MIN {
        while day_set.contains(&cursor) {
            cur += 1;
            cursor -= 1;
        }
    }

    let mut sorted: Vec<i64> = day_set.iter().copied().collect();
    sorted.sort_unstable();
    let mut best = 1u32;
    let mut run = 1u32;
    for pair in sorted.windows(2) {
        if pair[1] == pair[0] + 1 {
            run += 1;
            if run > best {
                best = run;
            }
        } else {
            run = 1;
        }
    }
    (cur, best, logged_today)
}

fn build_overview(st: &RepsState, today_iso: &str, what: Option<&str>) -> Value {
    let today_day = iso_to_epoch_days(today_iso).unwrap_or_else(|| (now_ms() / 86_400_000) as i64);
    let all_days: HashSet<i64> = st
        .entries
        .iter()
        .filter_map(|e| iso_to_epoch_days(&e.date))
        .collect();
    let (overall_streak, overall_best, any_today) = compute_streaks(&all_days, today_day);

    let mut at_risk_count = 0u64;
    let mut logged_trackers_today = 0u64;

    let trackers_json: Vec<Value> = st
        .trackers
        .iter()
        .map(|t| {
            let t_entries: Vec<&RepEntry> =
                st.entries.iter().filter(|e| e.tracker_id == t.id).collect();
            let day_set: HashSet<i64> = t_entries
                .iter()
                .filter_map(|e| iso_to_epoch_days(&e.date))
                .collect();
            let (cur_streak, best_streak, logged_today) = compute_streaks(&day_set, today_day);
            if logged_today {
                logged_trackers_today += 1;
            }
            let at_risk = cur_streak >= 2 && !logged_today;
            if at_risk {
                at_risk_count += 1;
            }
            let today_chips: Vec<Value> = t_entries
                .iter()
                .filter(|e| e.date == today_iso)
                .map(|e| e.to_json())
                .collect();
            let best_1rm = t_entries
                .iter()
                .map(|e| e.est_1rm_kg())
                .fold(0.0_f64, f64::max);
            let total_volume = t_entries.iter().map(|e| e.volume_kg()).sum::<f64>();
            let total_km = t_entries.iter().map(|e| e.distance_km).sum::<f64>();
            json::obj([
                ("id", Value::from(t.id.as_str())),
                ("name", Value::from(t.name.as_str())),
                ("kind", Value::from(t.kind.as_str())),
                ("unit", Value::from(t.unit.as_str())),
                ("target", Value::Num(t.target)),
                ("remind", Value::from(t.remind.as_str())),
                ("currentStreak", Value::from(cur_streak as u64)),
                ("bestStreak", Value::from(best_streak as u64)),
                ("loggedToday", Value::Bool(logged_today)),
                ("atRisk", Value::Bool(at_risk)),
                ("totalEntries", Value::from(t_entries.len() as u64)),
                ("best1RmKg", Value::Num(best_1rm)),
                (
                    "totalVolumeKg",
                    Value::Num((total_volume * 10.0).round() / 10.0),
                ),
                (
                    "totalDistanceKm",
                    Value::Num((total_km * 100.0).round() / 100.0),
                ),
                ("todayEntries", Value::Arr(today_chips)),
            ])
        })
        .collect();

    let mut daily14 = Vec::with_capacity(14);
    for offset in (0..14).rev() {
        let day = today_day - offset;
        let iso = epoch_days_to_iso(day);
        let day_entries: Vec<&RepEntry> = st.entries.iter().filter(|e| e.date == iso).collect();
        let vol = day_entries.iter().map(|e| e.volume_kg()).sum::<f64>();
        let mins = day_entries.iter().map(|e| e.minutes).sum::<f64>();
        daily14.push(json::obj([
            ("date", Value::from(iso.as_str())),
            ("count", Value::from(day_entries.len() as u64)),
            ("volumeKg", Value::Num((vol * 10.0).round() / 10.0)),
            ("minutes", Value::Num((mins * 10.0).round() / 10.0)),
        ]));
    }

    let mut recent = st.entries.clone();
    recent.sort_by(|a, b| {
        b.date
            .cmp(&a.date)
            .then_with(|| b.created_at.cmp(&a.created_at))
    });
    let recent_json: Vec<Value> = recent.iter().take(120).map(RepEntry::to_json).collect();

    let summary = json::obj([
        ("today", Value::from(today_iso)),
        ("overallStreak", Value::from(overall_streak as u64)),
        ("overallBestStreak", Value::from(overall_best as u64)),
        ("anyLoggedToday", Value::Bool(any_today)),
        ("loggedTrackersToday", Value::from(logged_trackers_today)),
        ("totalTrackers", Value::from(st.trackers.len() as u64)),
        ("atRiskCount", Value::from(at_risk_count)),
        ("totalEntries", Value::from(st.entries.len() as u64)),
    ]);

    let mut out = json::obj([
        ("summary", summary),
        ("trackers", Value::Arr(trackers_json)),
        ("daily14", Value::Arr(daily14)),
        ("recentEntries", Value::Arr(recent_json)),
        ("canUndo", Value::Bool(!st.undo.is_empty())),
        (
            "undoWhat",
            match st.undo.last() {
                Some(u) => Value::from(u.what.as_str()),
                None => Value::Null,
            },
        ),
    ]);
    if let Some(w) = what {
        out.set("what", Value::from(w));
    }
    out
}

/// HTTP entry point for `/api/app/reps` and `/api/app/reps/<subpath>`.
pub fn handle(
    ctx: &AppContext<'_>,
    method: &str,
    subpath: &str,
    query: &str,
    body: &str,
) -> (u16, String) {
    let mut st = match load_state(ctx.home) {
        Ok(s) => s,
        Err(e) => return json_err(500, format!("Reps state could not open: {e}")),
    };
    let qmap = parse_query(query);
    let query_today = qmap
        .get("today")
        .filter(|d| valid_iso_date(d))
        .cloned()
        .unwrap_or_else(default_today_iso);

    match (method, subpath) {
        ("GET", "") => json_ok(&build_overview(&st, &query_today, None)),
        ("POST", "log") => {
            let Ok(v) = json::parse(body) else {
                return json_err(400, "invalid JSON body");
            };
            let tracker_id = v.str_of("trackerId").unwrap_or("").trim();
            let Some(tracker) = st.trackers.iter().find(|t| t.id == tracker_id).cloned() else {
                return json_err(404, "tracker not found");
            };
            let date = v
                .str_of("date")
                .map(str::trim)
                .filter(|d| valid_iso_date(d))
                .map(str::to_string)
                .unwrap_or_else(|| query_today.clone());
            let reps = v.u64_of("reps").unwrap_or(0).min(10_000) as u32;
            let weight_kg = v
                .f64_of("weightKg")
                .filter(|n| n.is_finite() && *n >= 0.0 && *n <= 2000.0)
                .unwrap_or(0.0);
            let minutes = v
                .f64_of("minutes")
                .filter(|n| n.is_finite() && *n >= 0.0 && *n <= 1440.0)
                .unwrap_or(0.0);
            let distance_km = v
                .f64_of("distanceKm")
                .filter(|n| n.is_finite() && *n >= 0.0 && *n <= 1000.0)
                .unwrap_or(0.0);
            let amount = v
                .f64_of("amount")
                .filter(|n| n.is_finite() && *n >= 0.0 && *n <= 100_000.0)
                .unwrap_or(1.0);
            if tracker.kind == "strength" && reps == 0 {
                return json_err(400, "enter at least 1 rep");
            }
            if tracker.kind == "cardio" && minutes <= 0.0 && distance_km <= 0.0 {
                return json_err(400, "enter minutes or distance");
            }
            let note: String = v
                .str_of("note")
                .unwrap_or("")
                .trim()
                .chars()
                .take(180)
                .collect();

            push_undo(&mut st, format!("log {}", tracker.name));
            st.entries.push(RepEntry {
                id: next_id("rep"),
                tracker_id: tracker.id.clone(),
                date: date.clone(),
                reps,
                weight_kg,
                minutes,
                distance_km,
                amount,
                note,
                created_at: now_ms(),
            });
            if st.entries.len() > MAX_ENTRIES {
                let drop_n = st.entries.len() - MAX_ENTRIES;
                st.entries.drain(0..drop_n);
            }
            if let Err(e) = save_state(ctx.home, &st) {
                return json_err(500, e);
            }
            let msg = format!("Logged {}", tracker.name);
            json_ok(&build_overview(&st, &query_today, Some(&msg)))
        }
        ("POST", "delete-entry") => {
            let Ok(v) = json::parse(body) else {
                return json_err(400, "invalid JSON body");
            };
            let id = v.str_of("id").unwrap_or("").trim();
            let Some(pos) = st.entries.iter().position(|e| e.id == id) else {
                return json_err(404, "entry not found");
            };
            push_undo(&mut st, "remove logged entry");
            st.entries.remove(pos);
            if let Err(e) = save_state(ctx.home, &st) {
                return json_err(500, e);
            }
            json_ok(&build_overview(&st, &query_today, Some("Removed entry")))
        }
        ("POST", "tracker") => {
            let Ok(v) = json::parse(body) else {
                return json_err(400, "invalid JSON body");
            };
            let name: String = v
                .str_of("name")
                .unwrap_or("")
                .trim()
                .chars()
                .take(80)
                .collect();
            if name.is_empty() {
                return json_err(400, "tracker name cannot be empty");
            }
            let kind = normalize_kind(v.str_of("kind").unwrap_or("habit")).to_string();
            let default_unit = match kind.as_str() {
                "strength" => "kg",
                "cardio" => "km",
                _ => "done",
            };
            let unit: String = v
                .str_of("unit")
                .unwrap_or(default_unit)
                .trim()
                .chars()
                .take(16)
                .collect();
            let target = v
                .f64_of("target")
                .filter(|n| n.is_finite() && *n >= 0.0)
                .unwrap_or(1.0);
            let remind: String = v
                .str_of("remind")
                .unwrap_or("")
                .trim()
                .chars()
                .take(8)
                .collect();
            let existing_id = v.str_of("id").map(str::trim).filter(|s| !s.is_empty());

            if let Some(eid) = existing_id {
                let Some(idx) = st.trackers.iter().position(|t| t.id == eid) else {
                    return json_err(404, "tracker not found");
                };
                push_undo(&mut st, format!("update {name}"));
                st.trackers[idx].name = name.clone();
                st.trackers[idx].kind = kind;
                st.trackers[idx].unit = if unit.is_empty() {
                    default_unit.to_string()
                } else {
                    unit
                };
                st.trackers[idx].target = target;
                st.trackers[idx].remind = remind;
            } else {
                if st.trackers.len() >= MAX_TRACKERS {
                    return json_err(400, "maximum number of trackers reached");
                }
                push_undo(&mut st, format!("add tracker {name}"));
                st.trackers.push(Tracker {
                    id: next_id("trk"),
                    name: name.clone(),
                    kind,
                    unit: if unit.is_empty() {
                        default_unit.to_string()
                    } else {
                        unit
                    },
                    target,
                    remind,
                    created_at: now_ms(),
                });
            }
            if let Err(e) = save_state(ctx.home, &st) {
                return json_err(500, e);
            }
            let msg = format!("Saved tracker {name}");
            json_ok(&build_overview(&st, &query_today, Some(&msg)))
        }
        ("POST", "delete-tracker") => {
            let Ok(v) = json::parse(body) else {
                return json_err(400, "invalid JSON body");
            };
            let id = v.str_of("id").unwrap_or("").trim();
            let Some(pos) = st.trackers.iter().position(|t| t.id == id) else {
                return json_err(404, "tracker not found");
            };
            let removed_name = st.trackers[pos].name.clone();
            push_undo(&mut st, format!("remove tracker {removed_name}"));
            st.trackers.remove(pos);
            st.entries.retain(|e| e.tracker_id != id);
            if let Err(e) = save_state(ctx.home, &st) {
                return json_err(500, e);
            }
            let msg = format!("Removed {removed_name}");
            json_ok(&build_overview(&st, &query_today, Some(&msg)))
        }
        ("POST", "undo") => {
            let Some(snap) = st.undo.pop() else {
                return json_err(400, "nothing to undo");
            };
            st.trackers = snap.trackers;
            st.entries = snap.entries;
            if let Err(e) = save_state(ctx.home, &st) {
                return json_err(500, e);
            }
            let msg = format!("Undone: {}", snap.what);
            json_ok(&build_overview(&st, &query_today, Some(&msg)))
        }
        _ => json_err(404, "unknown Reps route"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn tracks_leap_year_streaks_1rm_at_risk_and_undo() {
        let dir = std::env::temp_dir().join(format!(
            "zenith-reps-test-{}-{}",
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

        // Leap year 2024-02-28 -> 2024-02-29 -> 2024-03-01 should be a 3-day streak!
        for (date, reps, weight) in [
            ("2024-02-28", 5u64, 80.0),
            ("2024-02-29", 5u64, 82.5),
            ("2024-03-01", 5u64, 85.0),
        ] {
            let (c, _) = handle(
                &ctx,
                "POST",
                "log",
                "today=2024-03-01",
                &json::obj([
                    ("trackerId", Value::from("trk-push")),
                    ("date", Value::from(date)),
                    ("reps", Value::from(reps)),
                    ("weightKg", Value::Num(weight)),
                ])
                .to_json(),
            );
            assert_eq!(c, 200);
        }

        // Check on 2024-03-02 before logging: streak stays 3, and atRisk is true!
        let (gc, body) = handle(&ctx, "GET", "", "today=2024-03-02", "");
        assert_eq!(gc, 200);
        let v = json::parse(&body).unwrap();
        let push = &v.get("trackers").unwrap().as_array().unwrap()[0];
        assert_eq!(push.u64_of("currentStreak"), Some(3));
        assert_eq!(push.bool_of("atRisk"), Some(true));
        // Epley 1RM for 85 kg x 5 = 85 * (1 + 5/30) = 99.2 kg
        assert_eq!(push.f64_of("best1RmKg"), Some(99.2));

        // Undo removes the 2024-03-01 log cleanly.
        let (uc, _) = handle(&ctx, "POST", "undo", "today=2024-03-01", "{}");
        assert_eq!(uc, 200);
        let (_, body2) = handle(&ctx, "GET", "", "today=2024-03-01", "");
        let v2 = json::parse(&body2).unwrap();
        let push2 = &v2.get("trackers").unwrap().as_array().unwrap()[0];
        assert_eq!(push2.u64_of("currentStreak"), Some(2));

        let _ = fs::remove_dir_all(&dir);
    }
}
