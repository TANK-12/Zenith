//! Health checks for versioned faces (Phase 2, the loop). Each time zenithd
//! serves a face's page it issues a boot id and writes it into the page's
//! health script tag; the script (`crates/zenithd/faces/health.js`, owned by
//! the core and not by any face version) is fetched with that id, which arms
//! the boot, so a bare fetch of the page (curl, a prefetch) is never judged.
//! The script says when the page is hidden, ready, in error or closed; the
//! unit and version always come from the boot, never from the page. A boot
//! that errors and does not recover, or is never ready, failed. The rules in
//! `registry/health.json` turn failed boots, errors and slow starts into
//! alarms; core.rs decides what an alarm does (roll back or note).
//!
//! Only counts, times and short error lines are kept: no page text, no
//! values. The log is one JSON line per event in `health/<unit>.jsonl`,
//! cut back to its newest half when it passes its size.

use crate::json::{self, Value};
use crate::util::write_atomic;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The most boots remembered; the oldest are dropped unjudged.
const MAX_BOOTS: usize = 512;
/// How long a served page has to fetch its health script.
const ARM_WITHIN_MS: u64 = 60_000;
/// The most reports one boot may send.
const MAX_REPORTS: u32 = 40;
/// A gap between ticks longer than this means the computer slept.
const SLEPT_AFTER_MS: u64 = 5_000;
/// The most events kept in memory for the rules.
const MAX_EVENTS: usize = 2000;

/// What a rule counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// A boot that hit an error and did not recover.
    FailedBoot,
    /// A boot that was never ready.
    NoReady,
    /// An error after the page was ready.
    RunningError,
    /// A boot slower than `slowStartMs`.
    SlowStart,
}

/// What an alarm asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Put the last good version back (only while the change is new).
    Rollback,
    /// Say so, nothing more.
    Note,
}

/// One rule from `registry/health.json`.
#[derive(Clone, Debug)]
pub struct Rule {
    /// Its id.
    pub id: String,
    /// What it counts.
    pub when: When,
    /// How many within the window raise it.
    pub count: usize,
    /// How far back it looks, in milliseconds.
    pub window_ms: u64,
    /// What its alarm asks for.
    pub action: Action,
    /// What it is called in Changes.
    pub label: String,
}

/// `registry/health.json`.
#[derive(Clone, Debug)]
pub struct Rules {
    /// How long a page in view has to get ready.
    pub ready_within_ms: u64,
    /// How long a page has to get over an error before it is ready.
    pub error_grace_ms: u64,
    /// A ready slower than this is a slow start.
    pub slow_start_ms: u64,
    /// The least time between two automatic rollbacks of one unit.
    pub cooldown_ms: u64,
    /// How big a health log grows before it is cut back.
    pub log_max_bytes: u64,
    /// The rules.
    pub rules: Vec<Rule>,
}

impl Rules {
    /// Reads the registry; anything missing takes a safe default.
    pub fn from(v: &Value) -> Rules {
        let num = |k: &str, d: u64| {
            v.get(k)
                .and_then(Value::as_f64)
                .filter(|n| *n >= 0.0)
                .map(|n| n as u64)
                .unwrap_or(d)
        };
        let mut rules = Vec::new();
        for r in v.get("rules").and_then(Value::as_array).unwrap_or(&[]) {
            let when = match r.str_of("when") {
                Some("failed-boot") => When::FailedBoot,
                Some("no-ready") => When::NoReady,
                Some("running-error") => When::RunningError,
                Some("slow-start") => When::SlowStart,
                _ => continue,
            };
            let action = match r.str_of("action") {
                Some("rollback") => Action::Rollback,
                _ => Action::Note,
            };
            rules.push(Rule {
                id: r.str_of("id").unwrap_or("rule").to_string(),
                when,
                count: r
                    .get("count")
                    .and_then(Value::as_f64)
                    .map(|n| n.max(1.0) as usize)
                    .unwrap_or(1),
                window_ms: r
                    .get("windowMs")
                    .and_then(Value::as_f64)
                    .map(|n| n.max(0.0) as u64)
                    .unwrap_or(600_000),
                action,
                label: r.str_of("label").unwrap_or("had a problem").to_string(),
            });
        }
        if rules.is_empty() {
            rules.push(Rule {
                id: "boot-failed".into(),
                when: When::FailedBoot,
                count: 1,
                window_ms: 600_000,
                action: Action::Rollback,
                label: "did not finish starting".into(),
            });
        }
        Rules {
            ready_within_ms: num("readyWithinMs", 15_000).max(100),
            error_grace_ms: num("errorGraceMs", 2_500),
            slow_start_ms: num("slowStartMs", 4_000),
            cooldown_ms: num("autoRollbackCooldownMs", 600_000),
            log_max_bytes: num("logMaxBytes", 262_144).max(4096),
            rules,
        }
    }
}

/// Where a boot is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// The page was served; its health script has not been fetched.
    Issued,
    /// The script runs: the clock is on.
    Armed,
    /// Hidden (a background tab): the clock waits.
    Hidden,
    /// Ready: later errors are running errors.
    Ready,
    /// Judged as failed, or closed before it was ready.
    Done,
}

/// One served page.
#[derive(Clone, Debug)]
struct Boot {
    id: String,
    unit: String,
    version: u64,
    stage: Stage,
    since: u64,
    first_error: Option<(u64, String)>,
    reports: u32,
}

/// One thing that happened to a version.
#[derive(Clone, Debug)]
struct Event {
    at: u64,
    unit: String,
    version: u64,
    kind: &'static str,
    ms: Option<u64>,
    detail: String,
}

/// An alarm a rule raised, for core.rs to act on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alarm {
    /// The unit.
    pub unit: String,
    /// The version.
    pub version: u64,
    /// The rule's id.
    pub rule: String,
    /// What it is called in Changes.
    pub label: String,
    /// What its alarm asks for.
    pub action: Action,
    /// The latest error line or reason behind it, plain words.
    pub why: String,
}

/// Health of every versioned face.
pub struct Health {
    dir: PathBuf,
    /// `registry/health.json`.
    pub rules: Rules,
    boots: Vec<Boot>,
    events: Vec<Event>,
    /// Versions that reached ready at least once: the only ones an
    /// automatic rollback may land on.
    good: Vec<(String, u64)>,
    /// Rules already raised, so one alarm is said once.
    raised: Vec<(String, String, u64)>,
    /// Since when each version is judged: events before it no longer count
    /// (a version you put back by hand starts with a clean slate).
    fresh_since: Vec<(String, u64, u64)>,
    /// When each unit was last rolled back by itself.
    last_auto: Vec<(String, u64)>,
    queued: Vec<Alarm>,
    /// When `tick` last ran: a long gap means the computer slept.
    last_tick: u64,
}

impl Health {
    /// Opens the health folder, reading back the log and the good versions.
    pub fn open(home: &Path, rules: Rules) -> (Health, Option<String>) {
        let dir = home.join("health");
        let mut h = Health {
            dir,
            rules,
            boots: Vec::new(),
            events: Vec::new(),
            good: Vec::new(),
            raised: Vec::new(),
            fresh_since: Vec::new(),
            last_auto: Vec::new(),
            queued: Vec::new(),
            last_tick: 0,
        };
        let mut note = None;
        if let Ok(text) = fs::read_to_string(h.dir.join("good.json")) {
            match json::parse(&text) {
                Ok(v) => {
                    for g in v.get("good").and_then(Value::as_array).unwrap_or(&[]) {
                        if let (Some(u), Some(n)) =
                            (g.str_of("unit"), g.get("version").and_then(Value::as_f64))
                        {
                            h.good.push((u.to_string(), n as u64));
                        }
                    }
                }
                Err(_) => {
                    note = Some(
                        "The list of versions that started well could not be read, so it starts again empty."
                            .to_string(),
                    );
                }
            }
        }
        if let Ok(list) = fs::read_dir(&h.dir) {
            for entry in list.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.ends_with(".jsonl") {
                    continue;
                }
                let Ok(text) = fs::read_to_string(entry.path()) else {
                    continue;
                };
                for line in text.lines() {
                    if let Some(e) = Health::event_from(line) {
                        h.events.push(e);
                    }
                }
            }
        }
        h.events.sort_by_key(|e| e.at);
        // A restart keeps the cooldown and the clean slates.
        for e in &h.events {
            match e.kind {
                "rolled-back" => {
                    h.last_auto.retain(|(u, _)| u != &e.unit);
                    h.last_auto.push((e.unit.clone(), e.at));
                }
                "reset" => {
                    h.fresh_since
                        .retain(|(u, v, _)| !(u == &e.unit && *v == e.version));
                    h.fresh_since.push((e.unit.clone(), e.version, e.at));
                }
                _ => {}
            }
        }
        h.trim_events();
        (h, note)
    }

    fn event_from(line: &str) -> Option<Event> {
        let v = json::parse(line).ok()?;
        let kind = match v.str_of("kind")? {
            "served" => "served",
            "ready" => "ready",
            "failed" => "failed",
            "no-ready" => "no-ready",
            "error" => "error",
            "rolled-back" => "rolled-back",
            "reset" => "reset",
            _ => return None,
        };
        Some(Event {
            at: v.get("at")?.as_f64()? as u64,
            unit: v.str_of("unit")?.to_string(),
            version: v.get("version")?.as_f64()? as u64,
            kind,
            ms: v.get("ms").and_then(Value::as_f64).map(|n| n as u64),
            detail: v.str_of("detail").unwrap_or("").to_string(),
        })
    }

    fn trim_events(&mut self) {
        if self.events.len() > MAX_EVENTS {
            let cut = self.events.len() - MAX_EVENTS;
            self.events.drain(..cut);
        }
    }

    fn log(&mut self, e: Event) {
        let mut line = json::obj([
            ("at", Value::from(e.at)),
            ("unit", Value::from(e.unit.as_str())),
            ("version", Value::from(e.version)),
            ("kind", Value::from(e.kind)),
        ]);
        if let Some(ms) = e.ms {
            line.set("ms", Value::from(ms));
        }
        if !e.detail.is_empty() {
            line.set("detail", Value::from(e.detail.as_str()));
        }
        let path = self.dir.join(format!("{}.jsonl", e.unit));
        let _ = fs::create_dir_all(&self.dir);
        if fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > self.rules.log_max_bytes {
            // Keep the newest half: the rules only look back minutes.
            if let Ok(text) = fs::read_to_string(&path) {
                let lines: Vec<&str> = text.lines().collect();
                let keep = lines[lines.len() / 2..].join("\n");
                let _ = write_atomic(&path, format!("{keep}\n").as_bytes());
            }
        }
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(f, "{}", line.to_json());
        }
        self.events.push(e);
        self.trim_events();
    }

    fn save_good(&self) {
        let list = Value::Arr(
            self.good
                .iter()
                .map(|(u, n)| {
                    json::obj([
                        ("unit", Value::from(u.as_str())),
                        ("version", Value::from(*n)),
                    ])
                })
                .collect(),
        );
        let _ = fs::create_dir_all(&self.dir);
        let _ = write_atomic(
            &self.dir.join("good.json"),
            json::obj([("good", list)]).to_pretty().as_bytes(),
        );
    }

    /// zenithd is serving the page of `version`: a boot id for its script tag.
    pub fn issue(&mut self, unit: &str, version: u64, now: u64) -> String {
        self.boots
            .retain(|b| !(b.stage == Stage::Issued && now.saturating_sub(b.since) > ARM_WITHIN_MS));
        if self.boots.len() >= MAX_BOOTS {
            // Make room with what is already judged or never ran, oldest
            // first; a page still being watched goes last.
            let at = [Stage::Done, Stage::Ready, Stage::Issued]
                .iter()
                .find_map(|st| self.boots.iter().position(|b| b.stage == *st))
                .unwrap_or(0);
            self.boots.remove(at);
        }
        let id = crate::util::random_token();
        self.boots.push(Boot {
            id: id.clone(),
            unit: unit.to_string(),
            version,
            stage: Stage::Issued,
            since: now,
            first_error: None,
            reports: 0,
        });
        id
    }

    fn boot(&mut self, id: &str) -> Option<&mut Boot> {
        self.boots
            .iter_mut()
            .find(|b| crate::util::same_secret(&b.id, id))
    }

    /// What the health script of a boot is told: its unit and version, or
    /// `None` for an unknown id. Fetching the script arms nothing: only its
    /// first report from a running page does, so a plain fetcher (curl, a
    /// crawler) is never judged.
    pub fn told(&mut self, id: &str) -> Option<(String, u64)> {
        let b = self.boot(id)?;
        Some((b.unit.clone(), b.version))
    }

    /// Tests: arms a boot as its script's first report would.
    #[cfg(test)]
    pub fn arm(&mut self, id: &str, now: u64) -> Option<(String, u64)> {
        let told = self.told(id)?;
        self.report(id, "start", None, "", now).ok()?;
        Some(told)
    }

    /// A report from a page's health script, for the boot it was given.
    /// Returns the unit and version it counted for.
    pub fn report(
        &mut self,
        id: &str,
        kind: &str,
        ms: Option<u64>,
        detail: &str,
        now: u64,
    ) -> Result<(String, u64), String> {
        if !matches!(kind, "start" | "hidden" | "ready" | "error" | "left") {
            return Err("kind is one of start, hidden, ready, error and left".into());
        }
        let detail: String = detail
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        let slow_ms = self.rules.slow_start_ms;
        let b = self
            .boot(id)
            .ok_or("That boot is not known (zenithd may have restarted)")?;
        // A noisy page cannot use up the reports that judge it.
        if b.reports >= MAX_REPORTS && !matches!(kind, "ready" | "left") {
            return Ok((b.unit.clone(), b.version));
        }
        b.reports += 1;
        if kind == "left" && b.stage == Stage::Issued {
            // Closed before its first report arrived: a late "start" for
            // it must not arm a page that is gone.
            b.stage = Stage::Done;
            return Ok((b.unit.clone(), b.version));
        }
        let (unit, version) = (b.unit.clone(), b.version);
        let mut event: Option<Event> = None;
        let mut armed = false;
        if b.stage == Stage::Issued && kind != "left" {
            // The script runs: from here the page is judged.
            b.stage = if kind == "hidden" {
                Stage::Hidden
            } else {
                Stage::Armed
            };
            b.since = now;
            armed = true;
        }
        match (kind, b.stage) {
            (_, Stage::Issued | Stage::Done) => {}
            ("start" | "hidden", _) if armed => {}
            ("hidden", Stage::Armed) => {
                b.stage = Stage::Hidden;
            }
            ("start", Stage::Hidden) => {
                // The clock waited while it was hidden (tick moves `since`).
                b.stage = Stage::Armed;
            }
            ("ready", Stage::Armed | Stage::Hidden) => {
                let hidden = b.stage == Stage::Hidden;
                b.stage = Stage::Ready;
                // A background tab is slowed by the browser: its time says nothing.
                let ms = if hidden { None } else { ms };
                let slow = ms.is_some_and(|m| m > slow_ms);
                event = Some(Event {
                    at: now,
                    unit: unit.clone(),
                    version,
                    kind: "ready",
                    ms,
                    detail: if slow { "slow".into() } else { String::new() },
                });
            }
            ("error", Stage::Armed | Stage::Hidden) => {
                if b.first_error.is_none() {
                    b.first_error = Some((now, detail));
                }
            }
            ("error", Stage::Ready) => {
                event = Some(Event {
                    at: now,
                    unit: unit.clone(),
                    version,
                    kind: "error",
                    ms: None,
                    detail,
                });
            }
            // Closed before it was ready: unjudged, unless it had already gone wrong.
            ("left", Stage::Armed | Stage::Hidden) if b.first_error.is_none() => {
                b.stage = Stage::Done;
            }
            _ => {}
        }
        if armed {
            self.log(Event {
                at: now,
                unit: unit.clone(),
                version,
                kind: "served",
                ms: None,
                detail: String::new(),
            });
        }
        if let Some(e) = event {
            if e.kind == "ready" && !self.is_good(&unit, version) {
                self.good.push((unit.clone(), version));
                if self.good.len() > 200 {
                    self.good.remove(0);
                }
                self.save_good();
            }
            self.log(e);
            self.evaluate(&unit, version, now);
        }
        Ok((unit, version))
    }

    /// Judges the armed boots. Its clock waits while the page is hidden
    /// or Zenith is locked (the page waits on the lock screen), and while
    /// the computer slept (a long gap between ticks); an error still counts.
    pub fn tick(&mut self, now: u64, locked: bool) -> Vec<Alarm> {
        let mut failed: Vec<(String, u64, &'static str, String)> = Vec::new();
        let grace = self.rules.error_grace_ms;
        let within = self.rules.ready_within_ms;
        let step = if self.last_tick == 0 {
            0
        } else {
            now.saturating_sub(self.last_tick)
        };
        self.last_tick = now;
        let slept = if step > SLEPT_AFTER_MS { step } else { 0 };
        for b in &mut self.boots {
            if !matches!(b.stage, Stage::Armed | Stage::Hidden) {
                continue;
            }
            if let Some((at, why)) = &mut b.first_error {
                *at = at.saturating_add(slept).min(now);
                if now.saturating_sub(*at) >= grace {
                    failed.push((b.unit.clone(), b.version, "failed", why.clone()));
                    b.stage = Stage::Done;
                }
                continue;
            }
            let paused = if locked || b.stage == Stage::Hidden {
                step
            } else {
                slept
            };
            b.since = b.since.saturating_add(paused).min(now);
            if now.saturating_sub(b.since) >= within {
                let after = if within < 1000 {
                    format!("{within} ms")
                } else {
                    format!("{} s", within / 1000)
                };
                failed.push((
                    b.unit.clone(),
                    b.version,
                    "no-ready",
                    format!("not ready after {after}"),
                ));
                b.stage = Stage::Done;
            }
        }
        self.boots
            .retain(|b| !(b.stage == Stage::Issued && now.saturating_sub(b.since) > ARM_WITHIN_MS));
        for (unit, version, kind, why) in failed {
            self.log(Event {
                at: now,
                unit: unit.clone(),
                version,
                kind,
                ms: None,
                detail: why,
            });
            self.evaluate(&unit, version, now);
        }
        std::mem::take(&mut self.queued)
    }

    fn evaluate(&mut self, unit: &str, version: u64, now: u64) {
        for rule in self.rules.rules.clone() {
            if self
                .raised
                .iter()
                .any(|(r, u, v)| r == &rule.id && u == unit && *v == version)
            {
                continue;
            }
            let since = self
                .fresh_since
                .iter()
                .find(|(u, v, _)| u == unit && *v == version)
                .map(|(_, _, at)| *at)
                .unwrap_or(0);
            let hits: Vec<&Event> = self
                .events
                .iter()
                .filter(|e| {
                    e.unit == unit
                        && e.version == version
                        && e.at > since
                        && now.saturating_sub(e.at) <= rule.window_ms
                        && match rule.when {
                            When::FailedBoot => e.kind == "failed",
                            When::NoReady => e.kind == "no-ready",
                            When::RunningError => e.kind == "error",
                            When::SlowStart => e.kind == "ready" && e.detail == "slow",
                        }
                })
                .collect();
            if hits.len() >= rule.count {
                let why = hits
                    .last()
                    .map(|e| e.detail.clone())
                    .filter(|d| !d.is_empty() && d != "slow")
                    .unwrap_or_default();
                self.raised
                    .push((rule.id.clone(), unit.to_string(), version));
                self.queued.push(Alarm {
                    unit: unit.to_string(),
                    version,
                    rule: rule.id.clone(),
                    label: rule.label.clone(),
                    action: rule.action,
                    why,
                });
            }
        }
    }

    /// Whether `version` reached ready at least once.
    pub fn is_good(&self, unit: &str, version: u64) -> bool {
        self.good.iter().any(|(u, n)| u == unit && *n == version)
    }

    /// Whether an automatic rollback of `unit` may happen now: one per
    /// cooldown, so a problem elsewhere cannot walk a unit back for ever.
    pub fn may_roll_back(&self, unit: &str, now: u64) -> bool {
        self.last_auto
            .iter()
            .find(|(u, _)| u == unit)
            .is_none_or(|(_, at)| now.saturating_sub(*at) >= self.rules.cooldown_ms)
    }

    /// Notes an automatic rollback (the cooldown starts) and logs it.
    pub fn rolled_back(&mut self, unit: &str, from: u64, why: &str, now: u64) {
        self.last_auto.retain(|(u, _)| u != unit);
        self.last_auto.push((unit.to_string(), now));
        for b in &mut self.boots {
            if b.unit == unit && b.version == from && b.stage != Stage::Ready {
                b.stage = Stage::Done;
            }
        }
        // Put back for failing: an automatic rollback may never land on it.
        let before = self.good.len();
        self.good.retain(|(u, v)| !(u == unit && *v == from));
        if self.good.len() != before {
            self.save_good();
        }
        self.log(Event {
            at: now,
            unit: unit.to_string(),
            version: from,
            kind: "rolled-back",
            ms: None,
            detail: why.to_string(),
        });
    }

    /// Lets a version be judged afresh (after you put it back by hand): its
    /// earlier failures no longer count, also after a restart.
    pub fn forget_alarms(&mut self, unit: &str, version: u64, now: u64) {
        self.raised
            .retain(|(_, u, v)| !(u == unit && *v == version));
        self.fresh_since
            .retain(|(u, v, _)| !(u == unit && *v == version));
        self.fresh_since.push((unit.to_string(), version, now));
        self.log(Event {
            at: now,
            unit: unit.to_string(),
            version,
            kind: "reset",
            ms: None,
            detail: String::new(),
        });
    }

    /// Failed starts of a version since its clean slate (settling needs none).
    pub fn failures(&self, unit: &str, version: u64) -> usize {
        let since = self.fresh_since_of(unit, version);
        self.events
            .iter()
            .filter(|e| {
                e.unit == unit
                    && e.version == version
                    && e.at > since
                    && matches!(e.kind, "failed" | "no-ready")
            })
            .count()
    }

    fn fresh_since_of(&self, unit: &str, version: u64) -> u64 {
        self.fresh_since
            .iter()
            .find(|(u, v, _)| u == unit && *v == version)
            .map(|(_, _, at)| *at)
            .unwrap_or(0)
    }

    /// Counts for one version, as the Changes dialog shows them.
    pub fn summary(&self, unit: &str, version: u64) -> Value {
        let since = self.fresh_since_of(unit, version);
        let mine = || {
            self.events
                .iter()
                .filter(move |e| e.unit == unit && e.version == version && e.at > since)
        };
        let count = |k: &str| mine().filter(|e| e.kind == k).count();
        let failed = count("failed") + count("no-ready");
        let mut ready_ms: Vec<u64> = mine()
            .filter(|e| e.kind == "ready")
            .filter_map(|e| e.ms)
            .collect();
        ready_ms.sort_unstable();
        let median = ready_ms.get(ready_ms.len() / 2).copied();
        let last_problem = mine()
            .rfind(|e| matches!(e.kind, "failed" | "no-ready" | "error"))
            .map(|e| Value::from(e.detail.as_str()))
            .unwrap_or(Value::Null);
        json::obj([
            ("served", Value::from(count("served"))),
            ("ready", Value::from(count("ready"))),
            ("failed", Value::from(failed)),
            ("errors", Value::from(count("error"))),
            ("readyMs", median.map(Value::from).unwrap_or(Value::Null)),
            ("good", Value::Bool(self.is_good(unit, version))),
            ("lastProblem", last_problem),
            (
                "waiting",
                Value::from(
                    self.boots
                        .iter()
                        .filter(|b| {
                            b.unit == unit
                                && b.version == version
                                && matches!(b.stage, Stage::Armed | Stage::Hidden)
                        })
                        .count(),
                ),
            ),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::random_token;

    fn rules() -> Rules {
        Rules::from(
            &json::parse(
                r#"{"readyWithinMs":1000,"errorGraceMs":100,"slowStartMs":50,
                "autoRollbackCooldownMs":5000,
                "rules":[{"id":"boot-failed","when":"failed-boot","count":1,"windowMs":60000,"action":"rollback","label":"did not finish starting"},
                {"id":"no-ready","when":"no-ready","count":2,"windowMs":60000,"action":"rollback","label":"was never ready"},
                {"id":"errors","when":"running-error","count":2,"windowMs":60000,"action":"note","label":"threw errors"},
                {"id":"slow","when":"slow-start","count":2,"windowMs":60000,"action":"note","label":"started slowly"}]}"#,
            )
            .unwrap(),
        )
    }

    #[test]
    fn the_clock_waits_while_hidden_or_asleep_and_a_late_start_after_left_is_ignored() {
        let home = std::env::temp_dir().join(format!("zenithd-health-{}", random_token()));
        let (mut h, _) = Health::open(&home, rules());
        // Hidden for a while, then shown: the time in view before still counts
        // (switching tabs cannot keep a hung page from being judged).
        let a = h.issue("face.x", 1, 0);
        h.report(&a, "start", None, "", 0).unwrap();
        assert!(h.tick(500, false).is_empty());
        h.report(&a, "hidden", None, "", 600).unwrap();
        assert!(h.tick(1000, false).is_empty());
        assert!(h.tick(3000, false).is_empty());
        h.report(&a, "start", None, "", 3000).unwrap();
        assert!(h.tick(3400, false).is_empty());
        h.tick(3700, false);
        assert_eq!(
            h.failures("face.x", 1),
            1,
            "500 + 700 ms in view is past 1 s"
        );
        // A computer asleep for a minute is not time the page had.
        let b = h.issue("face.x", 2, 4000);
        h.report(&b, "start", None, "", 4000).unwrap();
        h.tick(4500, false);
        h.tick(64_500, false);
        h.tick(64_900, false);
        assert_eq!(h.failures("face.x", 2), 0, "asleep, then 900 ms in view");
        h.tick(65_200, false);
        assert_eq!(h.failures("face.x", 2), 1);
        // Closed before its first report arrived: a late start arms nothing.
        let c = h.issue("face.x", 3, 70_000);
        h.report(&c, "left", None, "", 70_001).unwrap();
        h.report(&c, "start", None, "", 70_002).unwrap();
        h.tick(70_500, false);
        h.tick(72_000, false);
        assert_eq!(h.failures("face.x", 3), 0);
        // A noisy page cannot use up the report that says it is ready.
        let d = h.issue("face.x", 4, 80_000);
        for i in 0..60 {
            h.report(&d, "error", None, &format!("e{i}"), 80_000)
                .unwrap();
        }
        h.report(&d, "ready", Some(20), "", 80_001).unwrap();
        assert!(h.is_good("face.x", 4));
        // A version put back for failing is no longer one to land on.
        h.rolled_back("face.x", 4, "x", 90_000);
        assert!(!h.is_good("face.x", 4));
    }

    #[test]
    fn boots_are_judged_by_errors_with_grace_by_time_and_not_while_locked() {
        let home = std::env::temp_dir().join(format!("zenithd-health-{}", random_token()));
        let (mut h, _) = Health::open(&home, rules());
        let boot = |h: &mut Health, v: u64, now: u64| {
            let id = h.issue("face.x", v, now);
            assert_eq!(h.arm(&id, now), Some(("face.x".to_string(), v)));
            id
        };
        // A page that is served but never runs its script (curl) is never judged.
        h.issue("face.x", 1, 0);
        assert!(h.tick(30_000, false).is_empty());
        // An error the page gets over within the grace is no failure.
        let a = boot(&mut h, 1, 0);
        h.report(&a, "error", None, "TypeError: a", 10).unwrap();
        h.report(&a, "ready", Some(30), "", 50).unwrap();
        assert!(h.tick(500, false).is_empty());
        assert!(h.is_good("face.x", 1));
        assert!(
            h.report("nope", "ready", None, "", 60).is_err(),
            "an unknown boot counts for nothing"
        );
        // An error with no ready after the grace fails the boot: one rollback alarm.
        let b = boot(&mut h, 2, 1000);
        h.report(&b, "error", None, "SyntaxError: b", 1010).unwrap();
        assert!(h.tick(1050, false).is_empty(), "still inside the grace");
        let alarms = h.tick(1200, false);
        assert_eq!(alarms.len(), 1);
        assert_eq!(alarms[0].action, Action::Rollback);
        assert_eq!(alarms[0].why, "SyntaxError: b");
        // Said once.
        let b2 = boot(&mut h, 2, 1300);
        h.report(&b2, "error", None, "SyntaxError: b", 1300)
            .unwrap();
        assert!(h.tick(1500, false).is_empty());
        // Never ready: counted only while unlocked and in view, and twice for an alarm.
        let c = boot(&mut h, 3, 2000);
        assert!(h.tick(9000, true).is_empty());
        assert!(
            h.tick(9500, false).is_empty(),
            "the clock started again at the unlock"
        );
        assert!(
            h.tick(10_100, false).is_empty(),
            "one page never ready is not enough"
        );
        let _ = c;
        let d = boot(&mut h, 3, 11_000);
        h.report(&d, "hidden", None, "", 11_000).unwrap();
        assert!(h.tick(30_000, false).is_empty(), "a hidden page waits");
        h.report(&d, "start", None, "", 30_000).unwrap();
        let late = h.tick(31_100, false);
        assert_eq!(late.len(), 1);
        assert!(late[0].why.contains("not ready"), "{:?}", late[0]);
        // A page closed before it was ready is not judged.
        let e = boot(&mut h, 4, 40_000);
        h.report(&e, "left", None, "", 40_010).unwrap();
        assert!(h.tick(60_000, false).is_empty());
        // Running errors and slow starts only note.
        h.report(&a, "error", None, "e1", 61_000).unwrap();
        h.report(&a, "error", None, "e2", 61_001).unwrap();
        let notes = h.tick(61_002, false);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].action, Action::Note);
        let s = h.summary("face.x", 1);
        assert_eq!(s.get("errors").and_then(Value::as_f64), Some(2.0));
        // The cooldown.
        assert!(h.may_roll_back("face.x", 0));
        h.rolled_back("face.x", 2, "x", 70_000);
        assert!(!h.may_roll_back("face.x", 72_000));
        assert!(h.may_roll_back("face.x", 75_000));
        // Reopened: the good versions and the log come back.
        let (h2, note) = Health::open(&home, rules());
        assert!(note.is_none());
        assert!(h2.is_good("face.x", 1) && !h2.is_good("face.x", 2));
        assert_eq!(
            h2.summary("face.x", 3)
                .get("failed")
                .and_then(Value::as_f64),
            Some(2.0)
        );
        let _ = fs::remove_dir_all(&home);
    }
}
