//! Native Rust Calendar & Life Timeline app (`calendar`).
//!
//! Stores events, reminders, milestones and daily mood/journal lines in
//! `$ZENITH_HOME/apps/calendar/state.json` (mode `0600`), folds Hub app-open
//! activity by hour, supports standard `.ics` (RFC 5545) import/export, and
//! provides one-move undo/redo.

use crate::hub::ActivityEvent;
use crate::json::{self, Value};
use crate::util::{
    json_err, json_ok, next_id, now_ms, parse_query, read_json_file, valid_iso_date, write_atomic,
};
use crate::AppContext;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const MAX_STATE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_EVENTS: usize = 2000;
const MAX_JOURNALS: usize = 1500;
const MAX_UNDO: usize = 40;

/// One calendar event, reminder or milestone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalEvent {
    /// Unique identifier.
    pub id: String,
    /// Event title (1..=160 chars).
    pub title: String,
    /// ISO date `YYYY-MM-DD`.
    pub date: String,
    /// Optional 24h start `HH:MM` (empty for all-day).
    pub start_time: String,
    /// Optional 24h end `HH:MM`.
    pub end_time: String,
    /// `"event"`, `"reminder"`, or `"milestone"`.
    pub kind: String,
    /// Optional notes (up to 600 chars).
    pub notes: String,
    /// Completion flag (used especially by reminders).
    pub done: bool,
    /// Creation timestamp (ms).
    pub created_at: u64,
}

impl CalEvent {
    fn to_json(&self) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("title", Value::from(self.title.as_str())),
            ("date", Value::from(self.date.as_str())),
            ("startTime", Value::from(self.start_time.as_str())),
            ("endTime", Value::from(self.end_time.as_str())),
            ("kind", Value::from(self.kind.as_str())),
            ("notes", Value::from(self.notes.as_str())),
            ("done", Value::from(self.done)),
            ("createdAt", Value::from(self.created_at)),
        ])
    }

    fn from_json(v: &Value) -> Option<CalEvent> {
        let id = v.str_of("id")?.trim();
        let title = v.str_of("title")?.trim();
        let date = v.str_of("date")?.trim();
        if id.is_empty() || title.is_empty() || !valid_iso_date(date) {
            return None;
        }
        let start = normalize_time(v.str_of("startTime").unwrap_or("")).unwrap_or_default();
        let end = normalize_time(v.str_of("endTime").unwrap_or("")).unwrap_or_default();
        let kind = match v.str_of("kind").unwrap_or("event") {
            "reminder" => "reminder",
            "milestone" => "milestone",
            _ => "event",
        };
        Some(CalEvent {
            id: id.chars().take(64).collect(),
            title: mask_secrets(title, 160),
            date: date.to_string(),
            start_time: start,
            end_time: end,
            kind: kind.to_string(),
            notes: mask_secrets(v.str_of("notes").unwrap_or(""), 600),
            done: v.bool_of("done").unwrap_or(false),
            created_at: v.u64_of("createdAt").unwrap_or(0),
        })
    }
}

/// One daily reflection line ("How was today?").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalLine {
    /// ISO date `YYYY-MM-DD`.
    pub date: String,
    /// Mood 0..=5 (`0` none, `1` Rough .. `5` Great).
    pub mood: u8,
    /// Short reflection sentence (up to 300 chars).
    pub text: String,
    /// Last updated timestamp (ms).
    pub updated_at: u64,
}

impl JournalLine {
    fn to_json(&self) -> Value {
        json::obj([
            ("date", Value::from(self.date.as_str())),
            ("mood", Value::from(usize::from(self.mood))),
            ("text", Value::from(self.text.as_str())),
            ("updatedAt", Value::from(self.updated_at)),
        ])
    }

    fn from_json(v: &Value) -> Option<JournalLine> {
        let date = v.str_of("date")?.trim();
        if !valid_iso_date(date) {
            return None;
        }
        let mood = v.u64_of("mood").unwrap_or(0).min(5) as u8;
        let text = mask_secrets(v.str_of("text").unwrap_or("").trim(), 300);
        if mood == 0 && text.is_empty() {
            return None;
        }
        Some(JournalLine {
            date: date.to_string(),
            mood,
            text,
            updated_at: v.u64_of("updatedAt").unwrap_or(0),
        })
    }
}

#[derive(Clone, Debug, Default)]
struct CalData {
    events: Vec<CalEvent>,
    journals: Vec<JournalLine>,
    undo: Vec<(String, Vec<CalEvent>, Vec<JournalLine>)>,
    redo: Vec<(String, Vec<CalEvent>, Vec<JournalLine>)>,
}

impl CalData {
    fn state_path(home: &Path) -> PathBuf {
        home.join("apps").join("calendar").join("state.json")
    }

    fn load(home: &Path) -> Result<CalData, String> {
        let path = Self::state_path(home);
        let Some(v) = read_json_file(&path, MAX_STATE_BYTES)? else {
            return Ok(CalData::default());
        };
        let events = v
            .get("events")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(CalEvent::from_json)
                    .take(MAX_EVENTS)
                    .collect()
            })
            .unwrap_or_default();
        let journals = v
            .get("journals")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(JournalLine::from_json)
                    .take(MAX_JOURNALS)
                    .collect()
            })
            .unwrap_or_default();
        let undo = parse_history(v.get("undo"));
        let redo = parse_history(v.get("redo"));
        Ok(CalData {
            events,
            journals,
            undo,
            redo,
        })
    }

    fn save(&self, home: &Path) -> Result<(), String> {
        let doc = json::obj([
            (
                "events",
                Value::Arr(self.events.iter().map(CalEvent::to_json).collect()),
            ),
            (
                "journals",
                Value::Arr(self.journals.iter().map(JournalLine::to_json).collect()),
            ),
            ("undo", encode_history(&self.undo)),
            ("redo", encode_history(&self.redo)),
        ]);
        write_atomic(&Self::state_path(home), doc.to_pretty().as_bytes())
    }

    fn record_undo(&mut self, why: impl Into<String>, ev: Vec<CalEvent>, jn: Vec<JournalLine>) {
        self.undo.push((why.into(), ev, jn));
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn sort(&mut self) {
        self.events.sort_by(|a, b| {
            a.date
                .cmp(&b.date)
                .then_with(|| a.start_time.cmp(&b.start_time))
                .then_with(|| a.title.cmp(&b.title))
        });
        self.journals.sort_by(|a, b| b.date.cmp(&a.date));
    }
}

fn parse_history(v: Option<&Value>) -> Vec<(String, Vec<CalEvent>, Vec<JournalLine>)> {
    v.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let why = item.str_of("why").unwrap_or("Calendar change").to_string();
                    let ev = item
                        .get("events")
                        .and_then(Value::as_array)?
                        .iter()
                        .filter_map(CalEvent::from_json)
                        .take(MAX_EVENTS)
                        .collect();
                    let jn = item
                        .get("journals")
                        .and_then(Value::as_array)?
                        .iter()
                        .filter_map(JournalLine::from_json)
                        .take(MAX_JOURNALS)
                        .collect();
                    Some((why, ev, jn))
                })
                .take(MAX_UNDO)
                .collect()
        })
        .unwrap_or_default()
}

fn encode_history(hist: &[(String, Vec<CalEvent>, Vec<JournalLine>)]) -> Value {
    Value::Arr(
        hist.iter()
            .rev()
            .take(15)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|(why, ev, jn)| {
                json::obj([
                    ("why", Value::from(why.as_str())),
                    (
                        "events",
                        Value::Arr(ev.iter().map(CalEvent::to_json).collect()),
                    ),
                    (
                        "journals",
                        Value::Arr(jn.iter().map(JournalLine::to_json).collect()),
                    ),
                ])
            })
            .collect(),
    )
}

/// Validates `"HH:MM"` (or `""` for all-day).
pub fn normalize_time(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    let Some((hh, mm)) = t.split_once(':') else {
        return Err("time must be HH:MM".into());
    };
    let (Ok(h), Ok(m)) = (hh.parse::<u32>(), mm.parse::<u32>()) else {
        return Err("time must be HH:MM".into());
    };
    if h > 23 || m > 59 {
        return Err("time must be between 00:00 and 23:59".into());
    }
    Ok(format!("{h:02}:{m:02}"))
}

/// Masks accidental inline passwords/pins in event or journal text.
fn mask_secrets(raw: &str, max_chars: usize) -> String {
    let mut out = Vec::new();
    let tokens: Vec<&str> = raw.split_whitespace().collect();
    let mut mask_next = false;
    for tok in tokens {
        if mask_next {
            out.push("[masked]".to_string());
            mask_next = false;
            continue;
        }
        let lower = tok.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "password:" | "passwd:" | "passcode:" | "pin:" | "secret:"
        ) {
            out.push(tok.to_string());
            mask_next = true;
        } else if let Some((k, _)) = tok.split_once('=') {
            let kl = k.to_ascii_lowercase();
            if matches!(
                kl.as_str(),
                "password" | "passwd" | "pin" | "token" | "secret"
            ) {
                out.push(format!("{k}=[masked]"));
            } else {
                out.push(tok.to_string());
            }
        } else {
            out.push(tok.to_string());
        }
    }
    let joined = if raw.contains('\n') && !out.iter().any(|s| s.contains("[masked]")) {
        raw.trim().to_string()
    } else {
        out.join(" ")
    };
    joined.chars().take(max_chars).collect()
}

/// Folds Hub app-open activity into day + hour entries (3+ opens in one hour fold into one line).
fn fold_activity(activity: &[ActivityEvent]) -> Value {
    // Convert ms epoch to UTC ISO date + HH:00 bucket using civil-from-days formula.
    let mut buckets: BTreeMap<(String, u32), Vec<String>> = BTreeMap::new();
    for ev in activity {
        if ev.at == 0 {
            continue;
        }
        let (date, hour, _) = ms_to_utc_parts(ev.at);
        buckets
            .entry((date, hour))
            .or_default()
            .push(ev.label.clone());
    }
    let mut rows = Vec::new();
    for ((date, hour), names) in buckets.into_iter().rev().take(120) {
        let count = names.len();
        let mut unique = Vec::new();
        for n in &names {
            if !unique.contains(n) {
                unique.push(n.clone());
            }
        }
        let summary = if count >= 3 {
            format!("{} app opens: {}", count, unique.join(", "))
        } else {
            format!("Opened {}", unique.join(", "))
        };
        rows.push(json::obj([
            ("date", Value::from(date)),
            ("time", Value::from(format!("{hour:02}:00"))),
            ("count", Value::from(count)),
            ("folded", Value::from(count >= 3)),
            ("summary", Value::from(summary)),
        ]));
    }
    Value::Arr(rows)
}

fn ms_to_utc_parts(ms: u64) -> (String, u32, u32) {
    let total_secs = (ms / 1000) as i64;
    let days = total_secs.div_euclid(86_400);
    let rem = total_secs.rem_euclid(86_400) as u32;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (format!("{year:04}-{m:02}-{d:02}"), hour, min)
}

/// Renders all events as a standard RFC 5545 `.ics` calendar string.
pub fn export_ics(events: &[CalEvent]) -> String {
    let mut out = String::from(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Zenith//Rust Hub Calendar//EN\r\nCALSCALE:GREGORIAN\r\n",
    );
    for ev in events {
        let d_compact = ev.date.replace('-', "");
        out.push_str("BEGIN:VEVENT\r\n");
        out.push_str(&format!("UID:{}@zenith.local\r\n", ev.id));
        if ev.start_time.is_empty() {
            out.push_str(&format!("DTSTART;VALUE=DATE:{d_compact}\r\n"));
        } else {
            let t_compact = ev.start_time.replace(':', "");
            out.push_str(&format!("DTSTART:{d_compact}T{t_compact}00\r\n"));
            if !ev.end_time.is_empty() {
                let e_compact = ev.end_time.replace(':', "");
                out.push_str(&format!("DTEND:{d_compact}T{e_compact}00\r\n"));
            }
        }
        out.push_str(&format!("SUMMARY:{}\r\n", escape_ics(&ev.title)));
        if !ev.notes.is_empty() {
            out.push_str(&format!("DESCRIPTION:{}\r\n", escape_ics(&ev.notes)));
        }
        out.push_str(&format!("CATEGORIES:{}\r\n", ev.kind.to_ascii_uppercase()));
        out.push_str("END:VEVENT\r\n");
    }
    out.push_str("END:VCALENDAR\r\n");
    out
}

fn escape_ics(s: &str) -> String {
    let normalised = s.replace("\r\n", "\n").replace('\r', "\n");
    normalised
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace(',', "\\,")
        .replace(';', "\\;")
}

fn unescape_ics(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(',') => out.push(','),
                Some(';') => out.push(';'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Parses RFC 5545 `VEVENT` blocks into `CalEvent` items.
pub fn parse_ics(text: &str) -> Vec<CalEvent> {
    // Unfold RFC 5545 continuation lines starting with space or tab.
    let mut lines: Vec<String> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        lines.push(line.to_string());
    }

    let mut out = Vec::new();
    let mut in_event = false;
    let mut summary = String::new();
    let mut desc = String::new();
    let mut date = String::new();
    let mut start_time = String::new();
    let mut end_time = String::new();
    let mut kind = "event".to_string();

    for line in lines {
        let upper = line.to_ascii_uppercase();
        if upper == "BEGIN:VEVENT" {
            in_event = true;
            summary.clear();
            desc.clear();
            date.clear();
            start_time.clear();
            end_time.clear();
            kind = "event".into();
            continue;
        }
        if upper == "END:VEVENT" {
            if in_event && !summary.trim().is_empty() && valid_iso_date(&date) {
                out.push(CalEvent {
                    id: next_id("ev"),
                    title: mask_secrets(summary.trim(), 160),
                    date: date.clone(),
                    start_time: start_time.clone(),
                    end_time: end_time.clone(),
                    kind: kind.clone(),
                    notes: mask_secrets(desc.trim(), 600),
                    done: false,
                    created_at: now_ms(),
                });
            }
            in_event = false;
            continue;
        }
        if !in_event {
            continue;
        }
        let Some((k, val)) = line.split_once(':') else {
            continue;
        };
        let key_base = k.split(';').next().unwrap_or(k).to_ascii_uppercase();
        match key_base.as_str() {
            "SUMMARY" => summary = unescape_ics(val),
            "DESCRIPTION" => desc = unescape_ics(val),
            "DTSTART" => {
                if let Some((d, t)) = parse_ics_dt(val) {
                    date = d;
                    start_time = t;
                }
            }
            "DTEND" => {
                if let Some((_, t)) = parse_ics_dt(val) {
                    end_time = t;
                }
            }
            "CATEGORIES" => {
                let low = val.trim().to_ascii_lowercase();
                if low.contains("reminder") || low.contains("alarm") {
                    kind = "reminder".into();
                } else if low.contains("milestone") {
                    kind = "milestone".into();
                }
            }
            _ => {}
        }
    }
    out
}

fn parse_ics_dt(val: &str) -> Option<(String, String)> {
    let clean = val.trim().trim_end_matches('Z');
    let bytes = clean.as_bytes();
    if bytes.len() < 8 || !bytes[..8].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let d_part = std::str::from_utf8(&bytes[..8]).ok()?;
    let iso = format!("{}-{}-{}", &d_part[0..4], &d_part[4..6], &d_part[6..8]);
    if !valid_iso_date(&iso) {
        return None;
    }
    let time = if bytes.get(8) == Some(&b'T')
        && bytes.len() >= 13
        && bytes[9..13].iter().all(u8::is_ascii_digit)
    {
        let hh = std::str::from_utf8(&bytes[9..11]).unwrap_or("");
        let mm = std::str::from_utf8(&bytes[11..13]).unwrap_or("");
        let hhmm = format!("{hh}:{mm}");
        normalize_time(&hhmm).unwrap_or_default()
    } else {
        String::new()
    };
    Some((iso, time))
}

fn response_payload(
    data: &CalData,
    ctx: &AppContext<'_>,
    today: &str,
    what: Option<String>,
) -> Value {
    let missed = data
        .events
        .iter()
        .filter(|e| e.kind == "reminder" && !e.done && e.date.as_str() < today)
        .count();
    let upcoming = data
        .events
        .iter()
        .filter(|e| !e.done && e.date.as_str() >= today)
        .count();
    let mut obj = json::obj([
        (
            "events",
            Value::Arr(data.events.iter().map(CalEvent::to_json).collect()),
        ),
        (
            "journals",
            Value::Arr(data.journals.iter().map(JournalLine::to_json).collect()),
        ),
        ("activity", fold_activity(ctx.activity)),
        (
            "counts",
            json::obj([
                ("totalEvents", Value::from(data.events.len())),
                ("upcoming", Value::from(upcoming)),
                ("missed", Value::from(missed)),
                ("journals", Value::from(data.journals.len())),
                ("canUndo", Value::from(!data.undo.is_empty())),
                ("canRedo", Value::from(!data.redo.is_empty())),
            ]),
        ),
    ]);
    if let Some(w) = what {
        obj.set("what", Value::from(w));
    }
    obj
}

/// Dispatches `/api/app/calendar/*` requests.
pub fn handle(
    ctx: &AppContext<'_>,
    method: &str,
    subpath: &str,
    query: &str,
    body_str: &str,
) -> (u16, String) {
    let mut data = match CalData::load(ctx.home) {
        Ok(d) => d,
        Err(e) => return json_err(500, format!("could not load calendar: {e}")),
    };
    let qmap = parse_query(query);
    let today = qmap
        .get("today")
        .filter(|d| valid_iso_date(d))
        .cloned()
        .unwrap_or_else(|| ms_to_utc_parts(now_ms()).0);
    match (method, subpath) {
        ("GET", "") => json_ok(&response_payload(&data, ctx, &today, None)),
        ("GET", "ics") => json_ok(&json::obj([("ics", Value::from(export_ics(&data.events)))])),
        ("POST", "event") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let action = body.str_of("action").unwrap_or("add");
            let prev_ev = data.events.clone();
            let prev_jn = data.journals.clone();
            let what = match action {
                "add" => {
                    if data.events.len() >= MAX_EVENTS {
                        return json_err(400, "calendar has reached its maximum event limit");
                    }
                    let title = body.str_of("title").unwrap_or("").trim();
                    let date = body.str_of("date").unwrap_or("").trim();
                    if title.is_empty() {
                        return json_err(400, "enter a title for the event");
                    }
                    if !valid_iso_date(date) {
                        return json_err(400, "date must be a valid YYYY-MM-DD calendar date");
                    }
                    let start = match normalize_time(body.str_of("startTime").unwrap_or("")) {
                        Ok(t) => t,
                        Err(e) => return json_err(400, e),
                    };
                    let end = match normalize_time(body.str_of("endTime").unwrap_or("")) {
                        Ok(t) => t,
                        Err(e) => return json_err(400, e),
                    };
                    let kind = match body.str_of("kind").unwrap_or("event") {
                        "reminder" => "reminder",
                        "milestone" => "milestone",
                        _ => "event",
                    };
                    let clean_title = mask_secrets(title, 160);
                    let said = format!("Added {clean_title}");
                    data.events.push(CalEvent {
                        id: next_id("ev"),
                        title: clean_title,
                        date: date.to_string(),
                        start_time: start,
                        end_time: end,
                        kind: kind.to_string(),
                        notes: mask_secrets(body.str_of("notes").unwrap_or(""), 600),
                        done: false,
                        created_at: now_ms(),
                    });
                    data.sort();
                    said
                }
                "update" => {
                    let id = body.str_of("id").unwrap_or("");
                    let Some(ev) = data.events.iter_mut().find(|e| e.id == id) else {
                        return json_err(404, "event not found");
                    };
                    if let Some(t) = body.str_of("title") {
                        let t = t.trim();
                        if t.is_empty() {
                            return json_err(400, "title may not be empty");
                        }
                        ev.title = mask_secrets(t, 160);
                    }
                    if let Some(d) = body.str_of("date") {
                        if !valid_iso_date(d.trim()) {
                            return json_err(400, "invalid date");
                        }
                        ev.date = d.trim().to_string();
                    }
                    if let Some(st) = body.str_of("startTime") {
                        ev.start_time = match normalize_time(st) {
                            Ok(v) => v,
                            Err(e) => return json_err(400, e),
                        };
                    }
                    if let Some(et) = body.str_of("endTime") {
                        ev.end_time = match normalize_time(et) {
                            Ok(v) => v,
                            Err(e) => return json_err(400, e),
                        };
                    }
                    if let Some(k) = body.str_of("kind") {
                        ev.kind = match k {
                            "reminder" => "reminder".into(),
                            "milestone" => "milestone".into(),
                            _ => "event".into(),
                        };
                    }
                    if let Some(n) = body.str_of("notes") {
                        ev.notes = mask_secrets(n, 600);
                    }
                    let said = format!("Updated {}", ev.title);
                    data.sort();
                    said
                }
                "toggle_done" => {
                    let id = body.str_of("id").unwrap_or("");
                    let Some(ev) = data.events.iter_mut().find(|e| e.id == id) else {
                        return json_err(404, "event not found");
                    };
                    ev.done = !ev.done;
                    format!(
                        "{}: {}",
                        if ev.done { "Marked done" } else { "Reopened" },
                        ev.title
                    )
                }
                "delete" => {
                    let id = body.str_of("id").unwrap_or("");
                    let Some(pos) = data.events.iter().position(|e| e.id == id) else {
                        return json_err(404, "event not found");
                    };
                    let removed = data.events.remove(pos);
                    format!("Removed {}", removed.title)
                }
                _ => return json_err(400, "unknown event action"),
            };
            data.record_undo(what.clone(), prev_ev, prev_jn);
            if let Err(e) = data.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&response_payload(&data, ctx, &today, Some(what)))
        }
        ("POST", "journal") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let date = body.str_of("date").unwrap_or("").trim();
            if !valid_iso_date(date) {
                return json_err(400, "date must be YYYY-MM-DD");
            }
            let mood = body.u64_of("mood").unwrap_or(0).min(5) as u8;
            let text = mask_secrets(body.str_of("text").unwrap_or("").trim(), 300);
            let prev_ev = data.events.clone();
            let prev_jn = data.journals.clone();
            data.journals.retain(|j| j.date != date);
            let what = if mood == 0 && text.is_empty() {
                format!("Cleared journal for {date}")
            } else {
                if data.journals.len() >= MAX_JOURNALS {
                    data.journals.pop();
                }
                data.journals.push(JournalLine {
                    date: date.to_string(),
                    mood,
                    text,
                    updated_at: now_ms(),
                });
                data.sort();
                format!("Saved journal for {date}")
            };
            data.record_undo(what.clone(), prev_ev, prev_jn);
            if let Err(e) = data.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&response_payload(&data, ctx, &today, Some(what)))
        }
        ("POST", "import-ics") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let ics = body.str_of("ics").unwrap_or("");
            if ics.len() > 1_000_000 {
                return json_err(413, "ICS text exceeds 1 MB limit");
            }
            let parsed = parse_ics(ics);
            if parsed.is_empty() {
                return json_err(400, "no valid VEVENT entries found in .ics text");
            }
            let prev_ev = data.events.clone();
            let prev_jn = data.journals.clone();
            let mut added = 0usize;
            for item in parsed {
                if data.events.len() >= MAX_EVENTS {
                    break;
                }
                let dup = data.events.iter().any(|e| {
                    e.date == item.date && e.start_time == item.start_time && e.title == item.title
                });
                if !dup {
                    data.events.push(item);
                    added += 1;
                }
            }
            data.sort();
            let what = format!("Imported {added} calendar event(s)");
            data.record_undo(what.clone(), prev_ev, prev_jn);
            if let Err(e) = data.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&response_payload(&data, ctx, &today, Some(what)))
        }
        ("POST", "undo") => {
            let Some((why, ev, jn)) = data.undo.pop() else {
                return json_ok(&response_payload(
                    &data,
                    ctx,
                    &today,
                    Some("Nothing to undo".into()),
                ));
            };
            let cur_ev = data.events.clone();
            let cur_jn = data.journals.clone();
            data.events = ev;
            data.journals = jn;
            data.redo.push((why.clone(), cur_ev, cur_jn));
            if let Err(e) = data.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&response_payload(
                &data,
                ctx,
                &today,
                Some(format!("Undid: {why}")),
            ))
        }
        ("POST", "redo") => {
            let Some((why, ev, jn)) = data.redo.pop() else {
                return json_ok(&response_payload(
                    &data,
                    ctx,
                    &today,
                    Some("Nothing to redo".into()),
                ));
            };
            let cur_ev = data.events.clone();
            let cur_jn = data.journals.clone();
            data.events = ev;
            data.journals = jn;
            data.undo.push((why.clone(), cur_ev, cur_jn));
            if let Err(e) = data.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&response_payload(
                &data,
                ctx,
                &today,
                Some(format!("Redid: {why}")),
            ))
        }
        _ => json_err(404, "unknown calendar endpoint"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn calendar_crud_journal_ics_and_undo_work() {
        let dir = std::env::temp_dir().join(format!(
            "zenith-cal-test-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let act = vec![
            ActivityEvent {
                id: "studio".into(),
                label: "Studio".into(),
                runtime: "rust".into(),
                at: 1_796_545_600_000,
            },
            ActivityEvent {
                id: "media".into(),
                label: "Media".into(),
                runtime: "rust".into(),
                at: 1_796_545_700_000,
            },
            ActivityEvent {
                id: "today".into(),
                label: "Today".into(),
                runtime: "rust".into(),
                at: 1_796_545_800_000,
            },
        ];
        let ctx = AppContext {
            home: &dir,
            user_home: &dir,
            forge_root: &dir,
            repo_root: &dir,
            remote: false,
            activity: &act,
            notices: &[],
        };

        // Reject invalid date, accept valid event + secret masking.
        let (c_bad, _) = handle(
            &ctx,
            "POST",
            "event",
            "",
            r#"{"action":"add","title":"Bad","date":"2026-02-30"}"#,
        );
        assert_eq!(c_bad, 400);

        let (c_ok, b_ok) = handle(
            &ctx,
            "POST",
            "event",
            "",
            r#"{"action":"add","title":"Morning shift","date":"2026-12-06","startTime":"07:00","endTime":"15:20","kind":"reminder","notes":"door pin=9999"}"#,
        );
        assert_eq!(c_ok, 200);
        assert!(!b_ok.contains("9999"));
        assert!(b_ok.contains("[masked]"));

        // Save daily journal and check folded activity.
        let (cj, bj) = handle(
            &ctx,
            "POST",
            "journal",
            "",
            r#"{"date":"2026-12-06","mood":5,"text":"Shipped Zenith Rust Hub"}"#,
        );
        assert_eq!(cj, 200);
        let vj = json::parse(&bj).unwrap();
        assert_eq!(vj.get("journals").unwrap().as_array().unwrap().len(), 1);
        assert!(bj.contains("3 app opens:"));

        // Export .ics and re-import into a second home.
        let (_, ics_body) = handle(&ctx, "GET", "ics", "", "");
        let ics_str = json::parse(&ics_body)
            .unwrap()
            .str_of("ics")
            .unwrap()
            .to_string();
        assert!(ics_str.contains("SUMMARY:Morning shift"));

        let parsed = parse_ics(&ics_str);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].start_time, "07:00");

        // Local ?today= overrides UTC date for upcoming/missed reminder counts.
        let (ct1, bt1) = handle(&ctx, "GET", "", "today=2026-12-06", "");
        assert_eq!(ct1, 200);
        let vt1 = json::parse(&bt1).unwrap();
        assert_eq!(vt1.get("counts").unwrap().u64_of("upcoming"), Some(1));
        assert_eq!(vt1.get("counts").unwrap().u64_of("missed"), Some(0));

        let (ct2, bt2) = handle(&ctx, "GET", "", "today=2026-12-07", "");
        assert_eq!(ct2, 200);
        let vt2 = json::parse(&bt2).unwrap();
        assert_eq!(vt2.get("counts").unwrap().u64_of("upcoming"), Some(0));
        assert_eq!(vt2.get("counts").unwrap().u64_of("missed"), Some(1));
        assert!(!valid_iso_date("2026-+1-+1"));

        // Undo removes journal while keeping event.
        let (cu, bu) = handle(&ctx, "POST", "undo", "", "{}");
        assert_eq!(cu, 200);
        let vu = json::parse(&bu).unwrap();
        assert_eq!(vu.get("journals").unwrap().as_array().unwrap().len(), 0);
        assert_eq!(vu.get("events").unwrap().as_array().unwrap().len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
