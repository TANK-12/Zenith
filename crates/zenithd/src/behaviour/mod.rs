//! Behaviour sign-in, slice B: Zenith learns how its owner types and moves
//! the pointer, and locks when someone else seems to have taken over
//! (design: ~/Forge/docs/library/zenith/2026-11-25-best-desktop-ranked-list.md,
//! section 5, and ~/Forge/outputs/1462/neon-design-behaviour.md).
//!
//! Off unless turned on, and only with a passcode: behaviour can lock
//! Zenith, never unlock it, pair a device or delete anything. The shell
//! sends zone-and-time batches (features.rs says what that means); each
//! finished window is scored against the owner's own models (model.rs) and
//! moves one trust number. Low trust first asks for the passcode before a
//! careful action (HTTP 428), then shows a banner, then locks. Nothing but
//! numbers made from windows is kept (`signin/behaviour.json`, 0600): no
//! keys, text, positions or times of day. Models are rebuilt from those
//! numbers when zenithd starts, in the background, so a saved file can
//! never carry a model in.
//!
//! Honest limits: only typing and pointing inside Zenith's own window count
//! (not other apps, not framed apps); behaviour can be imitated, so it is a
//! convenience on top of the passcode, never the only lock; figures from
//! simulated typists in the tests say nothing about real people.

pub(crate) mod features;
pub(crate) mod model;
mod store;
#[cfg(test)]
pub(crate) mod tests;

use crate::json::{self, Value};
use crate::util::now_ms;
use features::{Boundary, Event, Key, Pointer, PointerBuffer, TypingBuffer, POINTER_D, TYPING_D};
use model::{Kind, Model, Spec, MIN_WINDOWS, POINTER, TYPING};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub use store::file;

/// The most events one batch may carry.
pub const MAX_EVENTS: usize = 64;
/// The largest batch body, in bytes.
pub const MAX_BODY: usize = 8192;
/// Keyboards or pointers one person may have (the first plus two more).
const MAX_CLUSTERS: usize = 3;
/// Windows kept per keyboard or pointer; the oldest go first.
const MAX_WINDOWS: usize = 500;
/// Pages (tabs or windows) followed at once; the longest idle goes first.
const MAX_TABS: usize = 4;
/// How long Test mode lasts unless ended sooner.
const TEST_FOR: Duration = Duration::from_secs(600);
/// How long the windows from just before a behaviour lock wait to be learnt.
const PENDING_FOR: Duration = Duration::from_secs(600);
/// How long a new keyboard has to collect its first windows, and how long
/// learning waits for the next one (the owner walked away: it stops).
const LEARN_FOR: Duration = Duration::from_secs(300);
const LEARN_IDLE: Duration = Duration::from_secs(120);
/// How old a low window may be and still be learnt after "That was me".
const PENDING_AGE: Duration = Duration::from_secs(180);
/// How long a passcode just given lets one weakening step through (the
/// shell tries the step again at once).
const VOUCH_FOR: Duration = Duration::from_secs(10);
/// How far from the windows a new keyboard has so far (root mean square,
/// in the main keyboard's spreads) a window may be and still be learnt as
/// it. Measured on the simulated typists: the same typist's windows came
/// within 2.0 to 2.6 at most of 2 to 9 of its own (95% within 2.1); a hunt
/// and peck typist against a fast one's seeds at 2.8 and more. Similar
/// typists overlap: this keeps out the clearly different, not everyone.
const LEARN_NEAR: f64 = 2.4;
/// Learnt windows are saved at least this often while they come in.
const SAVE_EVERY: Duration = Duration::from_secs(60);

/// Under this trust, careful actions need the passcode.
pub const CAREFUL_BELOW: f64 = 0.65;
/// Three windows under this: the dot turns amber and the banner shows (two
/// odd windows in a row happen to everyone; careful actions already ask
/// for the passcode under 0.65).
const WARN_BELOW: f64 = 0.55;
/// Three windows under this: Zenith locks.
const LOCK_BELOW: f64 = 0.35;
/// The banner goes by itself once trust is back here.
const BANNER_CLEARS_AT: f64 = 0.75;
/// Only windows scored while trust is at least this teach the model.
const LEARN_FROM: f64 = 0.70;

/// Typing or the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Modality {
    Typing,
    Pointer,
}

impl Modality {
    pub fn spec(self) -> &'static Spec {
        match self {
            Modality::Typing => &TYPING,
            Modality::Pointer => &POINTER,
        }
    }

    pub fn named(word: &str) -> Option<Modality> {
        match word {
            "typing" => Some(Modality::Typing),
            "pointer" => Some(Modality::Pointer),
            _ => None,
        }
    }

    /// The label of its `n`th keyboard or pointer (0 is the main one).
    fn label(self, n: usize) -> String {
        match (self, n) {
            (Modality::Typing, 0) => "Main keyboard".into(),
            (Modality::Pointer, 0) => "Main pointer".into(),
            (Modality::Typing, n) => format!("Keyboard {}", n + 1),
            (Modality::Pointer, n) => format!("Pointer {}", n + 1),
        }
    }

    fn seed(self, id: u32) -> u64 {
        let m = match self {
            Modality::Typing => 1u64,
            Modality::Pointer => 2u64,
        };
        0x5A45_4E49_5448_4245u64 ^ (m << 32) ^ u64::from(id)
    }
}

/// One keyboard or pointer of the owner: its windows and the model made
/// from them.
#[derive(Clone, Debug)]
pub(crate) struct Cluster {
    id: u32,
    label: String,
    windows: Vec<Vec<f64>>,
    /// Windows ever taken, counting those the cap has since dropped.
    accepted: u64,
    /// `accepted` when the model was made.
    trained_at: u64,
    model: Option<Model>,
    needs_train: bool,
}

impl Cluster {
    fn new(id: u32, label: String) -> Cluster {
        Cluster {
            id,
            label,
            windows: Vec::new(),
            accepted: 0,
            trained_at: 0,
            model: None,
            needs_train: false,
        }
    }

    /// Takes a window; asks for a new model at 10 windows, every 5 more up
    /// to 30, then every 10.
    fn take(&mut self, x: Vec<f64>) {
        self.windows.push(x);
        if self.windows.len() > MAX_WINDOWS {
            self.windows.remove(0);
        }
        self.accepted += 1;
        let since = self.accepted - self.trained_at;
        let n = self.windows.len();
        if n >= MIN_WINDOWS
            && (self.model.is_none() || (n < model::AE_WINDOWS && since >= 5) || since >= 10)
        {
            self.needs_train = true;
        }
    }

    /// Makes the distance model now (well under a millisecond for a few
    /// hundred windows), so a keyboard that reaches 10 windows scores from
    /// its next one rather than once the trainer gets to it. The neural net,
    /// from 30 windows, stays the trainer's.
    fn fit_now(&mut self, m: Modality) {
        if let Some(md) = Model::distance(&self.windows, m.spec()) {
            self.model = Some(md);
            self.trained_at = self.accepted;
            self.needs_train = self.windows.len() >= model::AE_WINDOWS;
        }
    }
}

/// Typing's or the pointer's part of the state.
#[derive(Clone, Debug, Default)]
pub(crate) struct Side {
    next_id: u32,
    clusters: Vec<Cluster>,
    /// A keyboard being learnt after "That was me": its id, until when at
    /// the latest, and until when without a window that looks like it.
    learning: Option<(u32, Instant, Instant)>,
    /// Recent windows that scored low, with when, kept in memory only in
    /// case they were the owner on another keyboard; a familiar window
    /// clears them.
    pending: Vec<(Instant, Vec<f64>)>,
    /// The low windows that led to a behaviour lock, set aside at the lock:
    /// only these can be learnt from the prompt after the unlock.
    at_lock: Vec<Vec<f64>>,
}

impl Side {
    fn calibrated(&self) -> bool {
        self.clusters.iter().any(|c| c.model.is_some())
    }

    fn clear(&mut self) {
        self.clusters.clear();
        self.learning = None;
        self.forget_pending();
        self.next_id = self.next_id.max(1);
    }

    fn forget_pending(&mut self) {
        self.pending.clear();
        self.at_lock.clear();
    }

    /// Stops learning a new keyboard or pointer; one that never reached 10
    /// windows goes, as it could never score. True when one went.
    fn stop_learning(&mut self) -> bool {
        let Some((id, _, _)) = self.learning.take() else {
            return false;
        };
        let before = self.clusters.len();
        self.clusters
            .retain(|c| c.id != id || c.windows.len() >= MIN_WINDOWS);
        self.clusters.len() != before
    }

    /// The label for a new keyboard or pointer: the lowest number not in use.
    fn free_label(&self, m: Modality) -> String {
        (1..MAX_CLUSTERS)
            .map(|n| m.label(n))
            .find(|l| self.clusters.iter().all(|c| &c.label != l))
            .unwrap_or_else(|| m.label(self.clusters.len()))
    }
}

/// One page's half-made windows.
struct Tab {
    sid: String,
    seq: f64,
    typing: TypingBuffer,
    pointer: PointerBuffer,
    used: Instant,
}

/// Everything behaviour sign-in holds, behind one lock.
pub(crate) struct State {
    file: PathBuf,
    enabled: bool,
    paused: bool,
    /// Damaged files set aside, still on disk until deleted.
    damaged: Vec<PathBuf>,
    /// Goes up on every reset or delete, so a model trained from older
    /// windows is thrown away rather than brought back.
    generation: u64,
    typing: Side,
    pointer: Side,
    trust: f64,
    warn_streak: u32,
    lock_streak: u32,
    /// Windows after an unlock that may lower trust only a little.
    grace: u32,
    banner: bool,
    /// Since when the "locked because ..." prompt has been waiting.
    prompt_since: Option<Instant>,
    /// Typing or the pointer: whose window tipped the last behaviour lock.
    lock_side: Option<Modality>,
    /// Test mode's end: the steady clock, and the wall clock to show.
    test_until: Option<(Instant, u64)>,
    would_lock: bool,
    last_score: Option<f64>,
    /// Trust as it stood when Test mode began (trust, the two streaks,
    /// grace, the banner): it comes back when the test ends.
    before_test: Option<(f64, u32, u32, u32, bool)>,
    /// When the passcode was last given in the check: one weakening step
    /// within a minute of it goes through.
    vouched: Option<Instant>,
    tabs: Vec<Tab>,
    /// Pages pushed out of `tabs` and their last batch numbers, so their old
    /// batches never count again.
    gone_tabs: Vec<(String, f64)>,
    dirty: bool,
    saved: Option<Instant>,
    save_error: Option<String>,
}

impl State {
    fn blank(file: PathBuf) -> State {
        State {
            file,
            enabled: false,
            paused: false,
            damaged: Vec::new(),
            generation: 0,
            typing: Side {
                next_id: 1,
                ..Side::default()
            },
            pointer: Side {
                next_id: 1,
                ..Side::default()
            },
            trust: 1.0,
            warn_streak: 0,
            lock_streak: 0,
            grace: 1,
            banner: false,
            prompt_since: None,
            lock_side: None,
            test_until: None,
            would_lock: false,
            last_score: None,
            before_test: None,
            vouched: None,
            tabs: Vec::new(),
            gone_tabs: Vec::new(),
            dirty: false,
            saved: None,
            save_error: None,
        }
    }

    fn side(&self, m: Modality) -> &Side {
        match m {
            Modality::Typing => &self.typing,
            Modality::Pointer => &self.pointer,
        }
    }

    fn side_mut(&mut self, m: Modality) -> &mut Side {
        match m {
            Modality::Typing => &mut self.typing,
            Modality::Pointer => &mut self.pointer,
        }
    }

    fn calibrated(&self) -> bool {
        self.typing.calibrated() || self.pointer.calibrated()
    }

    fn testing(&self) -> bool {
        self.test_until.is_some()
    }

    /// Whether careful actions need the passcode now.
    fn careful(&self) -> bool {
        self.enabled
            && !self.paused
            && !self.testing()
            && self.calibrated()
            && self.trust < CAREFUL_BELOW
    }

    /// Trust back to full, as after the passcode; half-made windows go.
    fn fresh_trust(&mut self) {
        self.trust = 1.0;
        self.warn_streak = 0;
        self.lock_streak = 0;
        self.grace = 1;
        self.banner = false;
        self.last_score = None;
        self.clear_buffers();
    }

    /// Half-made windows go; each page's last batch number stays, so a batch
    /// still on its way from before is not taken as new.
    fn clear_buffers(&mut self) {
        for t in &mut self.tabs {
            t.typing = TypingBuffer::default();
            t.pointer = PointerBuffer::default();
        }
    }

    /// Every keyboard and pointer with 10 windows gets its distance model
    /// now; those with 30 or more ask the trainer for the neural net too.
    fn ready_models(&mut self) {
        for m in [Modality::Typing, Modality::Pointer] {
            for c in &mut self.side_mut(m).clusters {
                if c.model.is_none() && c.windows.len() >= MIN_WINDOWS {
                    c.fit_now(m);
                }
            }
        }
    }

    /// The low windows go, and those set aside at a lock.
    fn forget_pending(&mut self) {
        self.typing.forget_pending();
        self.pointer.forget_pending();
        self.lock_side = None;
    }

    /// Typing or the pointer, whichever had the latest low window.
    fn newest_low(&self) -> Option<Modality> {
        let at = |m: Modality| self.side(m).pending.last().map(|(t, _)| *t);
        match (at(Modality::Typing), at(Modality::Pointer)) {
            (Some(a), Some(b)) => Some(if a >= b {
                Modality::Typing
            } else {
                Modality::Pointer
            }),
            (Some(_), None) => Some(Modality::Typing),
            (None, Some(_)) => Some(Modality::Pointer),
            (None, None) => None,
        }
    }

    /// Learning a new keyboard or pointer stops (a lock, a pause, off).
    fn stop_learning(&mut self) {
        let a = self.typing.stop_learning();
        let b = self.pointer.stop_learning();
        if a || b {
            self.dirty = true;
        }
    }

    /// Test mode ends: what the person trying it typed counts for nothing,
    /// and trust is back where it stood when the test began (never higher:
    /// only the passcode raises trust).
    fn end_test(&mut self) {
        if self.test_until.take().is_some() {
            self.would_lock = false;
            if let Some((trust, warn, lock, grace, banner)) = self.before_test.take() {
                self.trust = trust;
                self.warn_streak = warn;
                self.lock_streak = lock;
                self.grace = grace;
                self.banner = banner;
            }
            self.last_score = None;
            self.clear_buffers();
        }
    }

    /// Whether the passcode was just given for this step (used up by it).
    fn vouch(&mut self) -> bool {
        self.vouched.take().is_some_and(|t| t.elapsed() < VOUCH_FOR)
    }

    /// Ends what has run out: Test mode, the post-lock prompt, a keyboard
    /// that never finished being learnt.
    fn expire(&mut self, now: Instant) {
        if self.test_until.is_some_and(|(until, _)| now >= until) {
            self.end_test();
        }
        if self
            .prompt_since
            .is_some_and(|t| now.duration_since(t) >= PENDING_FOR)
        {
            self.prompt_since = None;
            self.typing.at_lock.clear();
            self.pointer.at_lock.clear();
            self.lock_side = None;
        }
        let mut gone = false;
        for side in [&mut self.typing, &mut self.pointer] {
            side.pending
                .retain(|(t, _)| now.duration_since(*t) < PENDING_AGE);
            if side
                .learning
                .is_some_and(|(_, until, idle)| now >= until || now >= idle)
            {
                gone |= side.stop_learning();
            }
        }
        if gone {
            self.dirty = true;
        }
    }

    /// Feeds a batch's events to its page's buffers: the finished windows.
    fn feed(&mut self, b: &Batch) -> (Vec<[f64; TYPING_D]>, Vec<[f64; POINTER_D]>) {
        let now = Instant::now();
        let at = match self.tabs.iter().position(|t| t.sid == b.sid) {
            Some(i) => i,
            None => {
                if self.tabs.len() >= MAX_TABS {
                    let oldest = (0..self.tabs.len())
                        .min_by_key(|&i| self.tabs[i].used)
                        .unwrap_or(0);
                    let gone = self.tabs.remove(oldest);
                    self.gone_tabs.push((gone.sid, gone.seq));
                    if self.gone_tabs.len() > 32 {
                        self.gone_tabs.remove(0);
                    }
                }
                let seq = match self.gone_tabs.iter().position(|(sid, _)| *sid == b.sid) {
                    Some(i) => self.gone_tabs.remove(i).1,
                    None => -1.0,
                };
                self.tabs.push(Tab {
                    sid: b.sid.clone(),
                    seq,
                    typing: TypingBuffer::default(),
                    pointer: PointerBuffer::default(),
                    used: now,
                });
                self.tabs.len() - 1
            }
        };
        let tab = &mut self.tabs[at];
        let (mut tw, mut pw) = (Vec::new(), Vec::new());
        // A batch sent twice, or overtaken by a newer one, counts once.
        if b.seq <= tab.seq {
            return (tw, pw);
        }
        tab.seq = b.seq;
        tab.used = now;
        for e in &b.events {
            match *e {
                Event::Key(k) => tab.typing.push(k, &mut tw),
                Event::Pointer(p) => tab.pointer.push(p, &mut pw),
                Event::Boundary(r) => {
                    tab.typing.boundary(&mut tw);
                    if matches!(r, Boundary::Blur | Boundary::Hidden) {
                        tab.pointer.boundary();
                    }
                }
            }
        }
        (tw, pw)
    }

    /// Scores one window and moves trust; true when Zenith should lock.
    fn window(&mut self, m: Modality, x: Vec<f64>, passcode_set: bool) -> bool {
        let testing = self.testing();
        let side = self.side_mut(m);
        let best = side
            .clusters
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.model.as_ref().map(|md| (i, md.score(&x))))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        // A keyboard being learnt after "That was me" takes the windows that
        // do not look like one already known but do look like its own so far;
        // any other window is scored as usual, so someone else sitting down
        // meanwhile still moves trust (Test mode learns nothing: it scores,
        // as it would without the new keyboard).
        if let (Some((id, until, _)), false) = (side.learning, testing) {
            if best.is_none_or(|(_, score)| score < LEARN_FROM) {
                let scale = main_scale(side, m);
                match side.clusters.iter().position(|c| c.id == id) {
                    Some(i) if near_seeds(&side.clusters[i].windows, &scale, &x) => {
                        let c = &mut side.clusters[i];
                        c.take(x);
                        if c.windows.len() >= MIN_WINDOWS {
                            c.fit_now(m);
                            side.learning = None;
                        } else {
                            side.learning = Some((id, until, Instant::now() + LEARN_IDLE));
                        }
                        self.dirty = true;
                        return false;
                    }
                    Some(_) => {}
                    None => side.learning = None,
                }
            }
        }
        let Some((best, score)) = best else {
            // Still learning this person: nothing is scored yet. The tenth
            // window makes the first model, so the eleventh is scored.
            if !testing {
                if side.clusters.is_empty() {
                    let id = side.next_id.max(1);
                    side.next_id = id + 1;
                    side.clusters.push(Cluster::new(id, m.label(0)));
                }
                let c = &mut side.clusters[0];
                c.take(x);
                if c.model.is_none() && c.windows.len() >= MIN_WINDOWS {
                    c.fit_now(m);
                }
                self.dirty = true;
            }
            return false;
        };
        self.last_score = Some(score);
        let old = self.trust;
        let grace = self.grace > 0;
        if grace {
            self.trust = (old + (0.35 * (score - old)).max(-0.12)).clamp(0.0, 1.0);
            self.grace -= 1;
        } else {
            self.trust = (0.65 * old + 0.35 * score).max(old - 0.25).clamp(0.0, 1.0);
        }
        // A grace window never adds to a streak, but may end one.
        match (self.trust < WARN_BELOW, grace) {
            (true, false) => self.warn_streak += 1,
            (true, true) => {}
            (false, _) => self.warn_streak = 0,
        }
        match (self.trust < LOCK_BELOW, grace) {
            (true, false) => self.lock_streak += 1,
            (true, true) => {}
            (false, _) => self.lock_streak = 0,
        }
        if self.warn_streak >= 3 {
            self.banner = true;
        } else if self.banner && self.trust >= BANNER_CLEARS_AT {
            self.banner = false;
        }
        if testing {
            if self.lock_streak >= 3 {
                self.would_lock = true;
            }
            return false;
        }
        // Only a clearly familiar window teaches, so the model cannot drift
        // a little at a time toward someone else.
        let trusted = self.trust >= LEARN_FROM && !self.banner && score >= LEARN_FROM;
        let now = Instant::now();
        let side = self.side_mut(m);
        if score < 0.60 {
            side.pending.push((now, x.clone()));
            if side.pending.len() > 8 {
                side.pending.remove(0);
            }
        } else if score >= LEARN_FROM {
            // A familiar window: the low ones before it were not another keyboard.
            side.pending.clear();
        }
        if trusted {
            side.clusters[best].take(x);
            self.dirty = true;
        }
        let lock = self.lock_streak >= 3 && passcode_set;
        if lock {
            // What may be learnt after this lock is what led to it, and only that.
            for side in [&mut self.typing, &mut self.pointer] {
                side.at_lock = side.pending.drain(..).map(|(_, w)| w).collect();
            }
            self.lock_side = Some(m);
        }
        lock
    }

    /// Saves when something changed: at once when `now`, else at most once a minute.
    fn maybe_save(&mut self, now: bool) {
        let due = self.saved.is_none_or(|t| t.elapsed() >= SAVE_EVERY);
        if self.dirty && (now || due) {
            match store::save(self) {
                Ok(()) => {
                    self.dirty = false;
                    self.saved = Some(Instant::now());
                    self.save_error = None;
                }
                Err(e) => self.save_error = Some(e),
            }
        }
    }

    fn wants_training(&self) -> bool {
        self.enabled
            && [&self.typing, &self.pointer].iter().any(|s| {
                s.clusters
                    .iter()
                    .any(|c| c.needs_train && c.windows.len() >= MIN_WINDOWS)
            })
    }

    /// The clusters waiting for a model, copied out for the trainer.
    fn take_jobs(&mut self) -> Vec<Job> {
        let mut jobs = Vec::new();
        if !self.enabled {
            return jobs;
        }
        for m in [Modality::Typing, Modality::Pointer] {
            for c in &mut self.side_mut(m).clusters {
                if c.needs_train && c.windows.len() >= MIN_WINDOWS {
                    c.needs_train = false;
                    jobs.push(Job {
                        m,
                        id: c.id,
                        accepted: c.accepted,
                        windows: c.windows.clone(),
                    });
                }
            }
        }
        jobs
    }

    fn brief(&self, locked: bool) -> Value {
        json::obj([
            ("trust", round2(self.trust)),
            ("careful", Value::Bool(self.careful())),
            ("banner", Value::Bool(self.banner)),
            ("locked", Value::Bool(locked)),
            ("testWouldLock", Value::Bool(self.would_lock)),
            ("lastScore", self.last_score.map_or(Value::Null, round2)),
            ("stage", Value::from(self.stage())),
        ])
    }

    fn stage(&self) -> &'static str {
        if !self.enabled {
            if self.damaged.is_empty() {
                "off"
            } else {
                "damaged"
            }
        } else if self.paused {
            "paused"
        } else if self.testing() {
            "test"
        } else if self.calibrated() {
            "active"
        } else {
            "learning"
        }
    }

    fn status(&self, passcode_set: bool) -> Value {
        let bytes = std::fs::metadata(&self.file).map(|m| m.len()).ok();
        let mut v = self.brief(false);
        for (k, x) in [
            ("enabled", Value::Bool(self.enabled)),
            ("paused", Value::Bool(self.paused)),
            ("passcodeSet", Value::Bool(passcode_set)),
            ("postLockPrompt", Value::Bool(self.prompt_since.is_some())),
            ("testMode", Value::Bool(self.testing())),
            (
                "testModeEndsAt",
                self.test_until
                    .map_or(Value::Null, |(_, wall)| Value::from(wall)),
            ),
            ("rawKeystrokesStored", Value::from(0u64)),
            (
                "file",
                json::obj([
                    ("path", Value::from(self.file.display().to_string())),
                    ("bytes", bytes.map_or(Value::Null, Value::from)),
                ]),
            ),
            (
                "damaged",
                Value::Arr(
                    self.damaged
                        .iter()
                        .map(|p| Value::from(p.display().to_string()))
                        .collect(),
                ),
            ),
            (
                "saveError",
                self.save_error.clone().map_or(Value::Null, Value::from),
            ),
            ("typing", side_json(self, Modality::Typing)),
            ("pointer", side_json(self, Modality::Pointer)),
        ] {
            v.set(k, x);
        }
        v
    }
}

fn round2(x: f64) -> Value {
    Value::Num((x * 100.0).round() / 100.0)
}

/// What a face may know about typing or the pointer: never a window or a weight.
fn side_json(s: &State, m: Modality) -> Value {
    let side = s.side(m);
    let learning = side.learning.map(|(id, _, _)| id);
    let main = side.clusters.first();
    let model = main.and_then(|c| c.model.as_ref());
    let (word, note) = match model.map(|md| md.kind) {
        None => ("none", Value::Null),
        Some(k) => (
            if k == Kind::Ae { "neural" } else { "distance" },
            Value::from(model_note(model)),
        ),
    };
    let windows: usize = side.clusters.iter().map(|c| c.windows.len()).sum();
    // How each model did on the newest windows against simulated other people.
    let check =
        model
            .and_then(|md| md.auroc_maha.map(|a| (md, a)))
            .map_or(Value::Null, |(md, a)| {
                json::obj([
                    ("distance", round2(a)),
                    ("neural", md.auroc_ae.map_or(Value::Null, round2)),
                    ("heldOut", Value::from(model::held_out(md.windows))),
                ])
            });
    json::obj([
        (
            "stage",
            Value::from(if side.calibrated() {
                "active"
            } else {
                "learning"
            }),
        ),
        ("windows", Value::from(windows)),
        ("minWindows", Value::from(MIN_WINDOWS)),
        ("model", Value::from(word)),
        ("modelNote", note),
        ("check", check),
        (
            "traits",
            Value::Arr(
                main.map(|c| traits(m, &c.windows))
                    .unwrap_or_default()
                    .into_iter()
                    .map(Value::from)
                    .collect(),
            ),
        ),
        ("canAdd", Value::Bool(side.clusters.len() < MAX_CLUSTERS)),
        (
            "clusters",
            Value::Arr(
                side.clusters
                    .iter()
                    .map(|c| {
                        json::obj([
                            ("id", Value::from(u64::from(c.id))),
                            ("label", Value::from(c.label.as_str())),
                            ("windows", Value::from(c.windows.len())),
                            ("ready", Value::Bool(c.model.is_some())),
                            ("learning", Value::Bool(learning == Some(c.id))),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

/// How the model was chosen, in plain words.
fn model_note(model: Option<&Model>) -> String {
    let Some(md) = model else {
        return String::new();
    };
    match (md.kind, md.auroc_ae) {
        (Kind::Ae, _) => "Picked over the simple model on your newest samples, tested against simulated other people.".into(),
        (Kind::Maha, Some(_)) => "Kept over a small neural net, which did no better on your newest samples against simulated other people.".into(),
        (Kind::Maha, None) => "After 30 samples Zenith also tries a small neural net and keeps whichever does better.".into(),
    }
}

/// A few plain words about how someone types or points, from the medians
/// of their main keyboard's or pointer's windows.
pub(crate) fn traits(m: Modality, windows: &[Vec<f64>]) -> Vec<String> {
    if windows.len() < MIN_WINDOWS {
        return Vec::new();
    }
    let d = m.spec().d;
    let med: Vec<f64> = (0..d)
        .map(|j| features::median(&windows.iter().map(|w| w[j]).collect::<Vec<_>>()))
        .collect();
    let mut out = Vec::new();
    match m {
        Modality::Typing => {
            let dd = med[7].exp();
            out.push(
                if dd < 130.0 {
                    "Fast pace"
                } else if dd <= 220.0 {
                    "Steady pace"
                } else {
                    "Measured pace"
                }
                .to_string(),
            );
            out.push(format!(
                "{}% of keys overlap",
                (med[18].clamp(0.0, 1.0) * 100.0).round() as u32
            ));
            out.push(
                if med[22] < 0.08 {
                    "Few pauses"
                } else if med[22] <= 0.20 {
                    "Short pauses"
                } else {
                    "Thoughtful pauses"
                }
                .to_string(),
            );
            if med[6] >= 0.12 {
                out.push("Left hand lingers".into());
            } else if med[6] <= -0.12 {
                out.push("Right hand lingers".into());
            }
        }
        Modality::Pointer => {
            let v = med[0].exp();
            out.push(
                if v < 0.55 {
                    "Calm speed"
                } else if v <= 1.15 {
                    "Steady speed"
                } else {
                    "Brisk speed"
                }
                .to_string(),
            );
            out.push(
                if med[6] >= 0.88 {
                    "Direct paths"
                } else if med[6] >= 0.78 {
                    "Gentle arcs"
                } else {
                    "Curved paths"
                }
                .to_string(),
            );
            let c = med[14].exp();
            out.push(
                if c < 85.0 {
                    "Quick clicks"
                } else if c <= 140.0 {
                    "Even clicks"
                } else {
                    "Firm clicks"
                }
                .to_string(),
            );
        }
    }
    out
}

/// A cluster copied out to be trained away from the state's lock.
struct Job {
    m: Modality,
    id: u32,
    accepted: u64,
    windows: Vec<Vec<f64>>,
}

/// A batch as the shell sends it, checked.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Batch {
    pub seq: f64,
    pub sid: String,
    pub events: Vec<Event>,
}

/// A whole number in `0..=max`.
fn whole(v: &Value, max: f64) -> Option<f64> {
    v.as_f64()
        .filter(|x| x.is_finite() && x.fract() == 0.0 && (0.0..=max).contains(x))
}

/// A time on the page's steady clock, in milliseconds.
fn time(v: Option<&Value>) -> Result<f64, String> {
    v.and_then(Value::as_f64)
        .filter(|t| t.is_finite() && (0.0..=1e12).contains(t))
        .ok_or_else(|| "A time is missing or out of range".to_string())
}

/// Exactly these keys, each once.
fn exact_keys(pairs: &[(String, Value)], want: &[&str]) -> Result<(), String> {
    if pairs.len() != want.len() {
        return Err(format!("An event must have exactly {}", want.join(", ")));
    }
    for (i, (k, _)) in pairs.iter().enumerate() {
        if !want.contains(&k.as_str()) || pairs[..i].iter().any(|(e, _)| e == k) {
            return Err(format!("Unknown or repeated field {k:?}"));
        }
    }
    Ok(())
}

/// Checks a batch strictly: any field it does not know (a key name, a
/// character, a position) refuses the whole batch.
pub(crate) fn parse_batch(v: &Value) -> Result<Batch, String> {
    let top = v.as_object().ok_or("Send a batch object")?;
    exact_keys(top, &["seq", "sid", "events"])?;
    let seq = v
        .get("seq")
        .and_then(|s| whole(s, 9.0e15))
        .ok_or("seq must be a whole number")?;
    let sid = v.str_of("sid").unwrap_or("");
    if sid.is_empty()
        || sid.len() > 24
        || !sid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("sid must be 1 to 24 letters, digits, - or _".into());
    }
    let list = v
        .get("events")
        .and_then(Value::as_array)
        .ok_or("events must be a list")?;
    if list.len() > MAX_EVENTS {
        return Err(format!("A batch carries at most {MAX_EVENTS} events"));
    }
    let mut events = Vec::with_capacity(list.len());
    for e in list {
        let pairs = e.as_object().ok_or("An event must be an object")?;
        let event = match (e.str_of("k"), e.str_of("a")) {
            (Some("k"), _) => {
                exact_keys(pairs, &["k", "z", "d", "u"])?;
                let zone = e
                    .get("z")
                    .and_then(|z| whole(z, 5.0))
                    .ok_or("z must be a zone from 0 to 5")? as u8;
                let (down, up) = (time(e.get("d"))?, time(e.get("u"))?);
                if up < down || up - down > features::LONGEST_DWELL {
                    return Err("A key must be released after it is pressed, within 1.5 s".into());
                }
                Event::Key(Key { zone, down, up })
            }
            (Some("p"), Some("m")) => {
                exact_keys(pairs, &["k", "a", "dx", "dy", "t"])?;
                let step = |k: &str| {
                    e.get(k)
                        .and_then(Value::as_f64)
                        .filter(|x| x.is_finite() && (-2.0..=2.0).contains(x))
                        .ok_or_else(|| format!("{k} must be a step from -2 to 2"))
                };
                Event::Pointer(Pointer::Move {
                    dx: step("dx")?,
                    dy: step("dy")?,
                    t: time(e.get("t"))?,
                })
            }
            (Some("p"), Some(a @ ("d" | "u"))) => {
                exact_keys(pairs, &["k", "a", "t"])?;
                let t = time(e.get("t"))?;
                Event::Pointer(if a == "d" {
                    Pointer::Down { t }
                } else {
                    Pointer::Up { t }
                })
            }
            (Some("b"), _) => {
                exact_keys(pairs, &["k", "r"])?;
                Event::Boundary(
                    e.str_of("r")
                        .and_then(Boundary::named)
                        .ok_or("r must be blur, hidden, paste, sensitive or ime")?,
                )
            }
            _ => return Err("Unknown event kind".into()),
        };
        events.push(event);
    }
    Ok(Batch {
        seq,
        sid: sid.to_string(),
        events,
    })
}

/// A refusal: the HTTP status and a plain message.
pub type Refused = (u16, String);

/// What a batch did.
pub struct Outcome {
    /// What the shell is told (trust, banner, whether Zenith locked).
    pub value: Value,
    /// Zenith should lock now ("behaviour").
    pub lock: bool,
}

struct Inner {
    state: Mutex<State>,
    training: AtomicBool,
    again: AtomicBool,
}

fn hold(m: &Mutex<State>) -> MutexGuard<'_, State> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Behaviour sign-in as the server holds it.
pub struct Behaviour {
    inner: Arc<Inner>,
}

impl Behaviour {
    /// Loads `signin/behaviour.json` under `home`; without a passcode it is
    /// turned off. The note says what went wrong, if anything did.
    pub fn load(home: &Path, passcode_set: bool) -> (Behaviour, Option<String>) {
        let (mut state, note) = store::load(&file(home));
        if !passcode_set && state.enabled {
            state.enabled = false;
            state.dirty = true;
            state.maybe_save(true);
        }
        for side in [&mut state.typing, &mut state.pointer] {
            // A keyboard still being learnt when zenithd stopped is dropped:
            // learning is never saved, and half a keyboard would hold a slot
            // and never finish.
            let before = side.clusters.len();
            let mut i = 0;
            side.clusters.retain(|c| {
                i += 1;
                i == 1 || c.windows.len() >= MIN_WINDOWS
            });
            state.dirty |= side.clusters.len() != before;
            for c in &mut side.clusters {
                c.trained_at = c.accepted;
            }
        }
        // Distance models at once, so the first window after a start is
        // scored; the neural nets follow in the background while it is on.
        state.ready_models();
        let b = Behaviour {
            inner: Arc::new(Inner {
                state: Mutex::new(state),
                training: AtomicBool::new(false),
                again: AtomicBool::new(false),
            }),
        };
        b.kick();
        (b, note)
    }

    fn hold(&self) -> MutexGuard<'_, State> {
        let mut s = hold(&self.inner.state);
        s.expire(Instant::now());
        s
    }

    /// Whether careful actions need the passcode now.
    pub fn careful(&self) -> bool {
        self.hold().careful()
    }

    /// Whether behaviour sign-in is on.
    pub fn enabled(&self) -> bool {
        self.hold().enabled
    }

    /// What a face may know: stages, trust, counts and plain words, never a window.
    pub fn status(&self, passcode_set: bool) -> Value {
        self.hold().status(passcode_set)
    }

    /// Takes a batch from the shell.
    pub fn batch(&self, body: &Value, passcode_set: bool) -> Result<Outcome, Refused> {
        let b = parse_batch(body).map_err(|e| (400, e))?;
        let out = {
            let mut s = self.hold();
            if !s.enabled {
                return Err((403, "Behaviour sign-in is off".into()));
            }
            if s.paused {
                return Err((409, "Behaviour sign-in is paused".into()));
            }
            let (tw, pw) = s.feed(&b);
            let windows = tw
                .into_iter()
                .map(|w| (Modality::Typing, w.to_vec()))
                .chain(pw.into_iter().map(|w| (Modality::Pointer, w.to_vec())));
            let mut lock = false;
            for (m, w) in windows {
                if s.window(m, w, passcode_set) {
                    lock = true;
                    break;
                }
            }
            if lock {
                s.clear_buffers();
            }
            s.maybe_save(false);
            Outcome {
                value: s.brief(lock),
                lock,
            }
        };
        self.kick();
        Ok(out)
    }

    /// Turns behaviour sign-in on or off, pauses it or starts Test mode.
    /// Weakening it while trust is low needs the passcode first (428).
    pub fn settings(&self, body: &Value, passcode_set: bool) -> Result<Value, Refused> {
        let pairs = body
            .as_object()
            .ok_or((400, "Send an object".to_string()))?;
        let mut want: [Option<bool>; 3] = [None; 3];
        for (k, v) in pairs {
            let slot = match k.as_str() {
                "enabled" => 0,
                "paused" => 1,
                "testMode" => 2,
                _ => return Err((400, format!("Unknown field {k:?}"))),
            };
            let Value::Bool(b) = v else {
                return Err((400, format!("{k} must be true or false")));
            };
            want[slot] = Some(*b);
        }
        let [enabled, paused, test] = want;
        let mut s = self.hold();
        let weakening = (enabled == Some(false) && s.enabled)
            || (paused == Some(true) && !s.paused)
            || (test == Some(true) && !s.testing());
        if enabled == Some(true) && !passcode_set {
            return Err((
                409,
                "Set a passcode first: behaviour sign-in only adds to it.".into(),
            ));
        }
        // Everything is checked before anything changes: a refusal leaves it as it was.
        let enabling = enabled == Some(true) && !s.enabled;
        let next_enabled = enabled.unwrap_or(s.enabled);
        let next_paused = paused.unwrap_or(s.paused && !enabling);
        if test == Some(true) && !s.testing() && (!next_enabled || next_paused) {
            return Err((409, "Turn behaviour sign-in on first".into()));
        }
        // Off, Pause and Test mode take the passcode every time, whatever trust
        // says: someone sitting down at an unlocked desk starts with the
        // owner's trust, and must not be able to switch the watch off. (With
        // no passcode it is off already and there is nothing to confirm.)
        if weakening && passcode_set && !s.vouch() {
            return Err(passcode_first());
        }
        let before = (s.enabled, s.paused);
        match enabled {
            Some(true) if !s.enabled => {
                s.enabled = true;
                s.paused = false;
                s.fresh_trust();
                s.ready_models();
            }
            Some(false) if s.enabled => {
                s.enabled = false;
                s.end_test();
                s.stop_learning();
                s.fresh_trust();
            }
            _ => {}
        }
        match paused {
            Some(true) if !s.paused => {
                s.paused = true;
                s.end_test();
                s.stop_learning();
                s.clear_buffers();
            }
            Some(false) if s.paused => {
                // Resuming adds a watch, so it needs no passcode, and it keeps
                // trust as it was: only the passcode raises trust.
                s.paused = false;
                s.clear_buffers();
            }
            _ => {}
        }
        match test {
            Some(true) if !s.testing() => {
                s.before_test = Some((s.trust, s.warn_streak, s.lock_streak, s.grace, s.banner));
                s.last_score = None;
                s.clear_buffers();
                s.would_lock = false;
                s.test_until = Some((Instant::now() + TEST_FOR, now_ms() + 600_000));
            }
            Some(false) => s.end_test(),
            _ => {}
        }
        if before != (s.enabled, s.paused) {
            s.dirty = true;
        }
        s.maybe_save(true);
        let v = s.status(passcode_set);
        drop(s);
        self.kick();
        Ok(v)
    }

    /// The passcode was confirmed ("That was me", or "Learn it" on the
    /// prompt after a behaviour lock): trust is full again and, when
    /// `learn`, the windows that scored low (after a lock: only those that
    /// led to it) start a new keyboard or pointer, up to three each.
    pub fn confirmed(&self, learn: bool, passcode_set: bool) -> Value {
        let mut s = self.hold();
        s.fresh_trust();
        s.vouched = Some(Instant::now());
        s.would_lock = false;
        if learn {
            learn_pending(&mut s);
        }
        s.prompt_since = None;
        s.forget_pending();
        s.maybe_save(true);
        s.status(passcode_set)
    }

    /// "Not now" on that prompt: the windows from before the lock go.
    pub fn dismiss(&self, passcode_set: bool) -> Value {
        let mut s = self.hold();
        s.prompt_since = None;
        s.forget_pending();
        s.status(passcode_set)
    }

    /// Removes a second or third keyboard or pointer.
    pub fn remove(&self, body: &Value, passcode_set: bool) -> Result<Value, Refused> {
        let m = body
            .str_of("modality")
            .and_then(Modality::named)
            .ok_or((400, "modality must be typing or pointer".to_string()))?;
        let id = body
            .get("id")
            .and_then(|v| whole(v, f64::from(u32::MAX)))
            .ok_or((400, "id must be a whole number".to_string()))? as u32;
        let mut s = self.hold();
        let at = s.side(m).clusters.iter().position(|c| c.id == id);
        match at {
            None => return Err((404, "There is no such keyboard or pointer".into())),
            Some(0) => {
                return Err((
                    409,
                    "The main one stays; Reset learning starts it again".into(),
                ))
            }
            Some(_) if passcode_set && !s.vouch() => return Err(passcode_first()),
            Some(_) => {}
        }
        let side = s.side_mut(m);
        match at {
            None | Some(0) => {}
            Some(i) => {
                side.clusters.remove(i);
                if side.learning.is_some_and(|(l, _, _)| l == id) {
                    side.learning = None;
                }
            }
        }
        s.dirty = true;
        s.maybe_save(true);
        Ok(s.status(passcode_set))
    }

    /// Forgets everything learnt; stays on (or off) as it was.
    pub fn reset(&self, passcode_set: bool) -> Result<Value, Refused> {
        let mut s = self.hold();
        if passcode_set && !s.vouch() {
            return Err(passcode_first());
        }
        s.generation += 1;
        s.typing.clear();
        s.pointer.clear();
        s.end_test();
        s.fresh_trust();
        s.prompt_since = None;
        s.dirty = true;
        s.maybe_save(true);
        Ok(s.status(passcode_set))
    }

    /// Turns behaviour sign-in off and deletes its file, and any damaged
    /// copies set aside.
    pub fn delete(&self, passcode_set: bool) -> Result<Value, Refused> {
        let mut s = self.hold();
        // Without a passcode there is nothing to confirm (and it is off).
        if passcode_set && !s.vouch() {
            return Err(passcode_first());
        }
        s.generation += 1;
        s.enabled = false;
        s.paused = false;
        s.typing.clear();
        s.pointer.clear();
        s.end_test();
        s.fresh_trust();
        s.prompt_since = None;
        s.dirty = false;
        let left = store::delete(&mut s);
        let mut v = s.status(passcode_set);
        if let Err(e) = left {
            v.set("warning", Value::from(e));
        }
        Ok(v)
    }

    /// Zenith was unlocked with the passcode; `was_behaviour`: it was
    /// locked because of behaviour, so the prompt offers to learn.
    pub fn on_unlock(&self, was_behaviour: bool) {
        let mut s = self.hold();
        s.fresh_trust();
        if was_behaviour && s.enabled {
            s.prompt_since = Some(Instant::now());
        } else {
            s.prompt_since = None;
            s.forget_pending();
        }
    }

    /// Zenith was locked (for any reason): half-made windows go, and so
    /// does a keyboard still being learnt.
    pub fn on_lock(&self) {
        let mut s = self.hold();
        s.vouched = None;
        s.clear_buffers();
        s.end_test();
        s.stop_learning();
        s.maybe_save(true);
    }

    /// The passcode was removed: behaviour sign-in turns off (what it
    /// learnt stays until deleted).
    pub fn passcode_removed(&self) {
        let mut s = self.hold();
        if s.enabled {
            s.enabled = false;
            s.end_test();
            s.stop_learning();
            s.fresh_trust();
            s.dirty = true;
            s.maybe_save(true);
        }
        s.prompt_since = None;
        s.forget_pending();
    }

    /// Trains, away from the state's lock, every cluster that wants a new
    /// model; one trainer at a time, and a model made from windows a reset
    /// or delete has since thrown away is dropped.
    fn kick(&self) {
        if !hold(&self.inner.state).wants_training() {
            return;
        }
        if self.inner.training.swap(true, Ordering::SeqCst) {
            self.inner.again.store(true, Ordering::SeqCst);
            return;
        }
        let inner = Arc::clone(&self.inner);
        let spawned = std::thread::Builder::new()
            .name("zenithd-behaviour".into())
            .spawn(move || train_loop(&inner));
        if spawned.is_err() {
            self.inner.training.store(false, Ordering::SeqCst);
        }
    }

    /// Waits until no training runs (tests).
    #[cfg(test)]
    fn settle(&self) {
        let until = Instant::now() + Duration::from_secs(120);
        // Between two passes the flag is down for a moment: also wait for no work waiting.
        while (self.inner.training.load(Ordering::SeqCst)
            || hold(&self.inner.state).wants_training())
            && Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

fn train_loop(inner: &Inner) {
    loop {
        inner.again.store(false, Ordering::SeqCst);
        let (generation, jobs) = {
            let mut s = hold(&inner.state);
            (s.generation, s.take_jobs())
        };
        let made: Vec<(Job, Option<Model>)> = jobs
            .into_iter()
            .map(|j| {
                let m = Model::train(&j.windows, j.m.spec(), j.m.seed(j.id));
                (j, m)
            })
            .collect();
        if !made.is_empty() {
            let mut s = hold(&inner.state);
            let current = s.generation == generation;
            for (j, m) in made {
                let Some(c) = s.side_mut(j.m).clusters.iter_mut().find(|c| c.id == j.id) else {
                    continue;
                };
                if current {
                    if let Some(m) = m {
                        c.model = Some(m);
                        c.trained_at = j.accepted;
                    }
                } else {
                    c.needs_train = c.windows.len() >= MIN_WINDOWS;
                }
            }
            if current {
                // Models are not saved: only windows that came meanwhile, when due.
                s.maybe_save(false);
            }
        }
        inner.training.store(false, Ordering::SeqCst);
        let more = inner.again.load(Ordering::SeqCst) || hold(&inner.state).wants_training();
        if !more || inner.training.swap(true, Ordering::SeqCst) {
            return;
        }
    }
}

/// The windows that scored low become a new keyboard or pointer, up to
/// three each: after a behaviour lock only those that led to it, else the
/// recent ones. The side the person means (what tipped the lock, else the
/// latest low window) is learnt even from few windows, as they asked; the
/// other needs at least two, so one odd window never starts a keyboard.
fn learn_pending(s: &mut State) {
    let after_lock = s.prompt_since.is_some();
    let meant = if after_lock {
        s.lock_side
    } else {
        s.newest_low()
    };
    let until = Instant::now() + LEARN_FOR;
    for m in [Modality::Typing, Modality::Pointer] {
        let side = s.side_mut(m);
        let windows: Vec<Vec<f64>> = if after_lock {
            std::mem::take(&mut side.at_lock)
        } else {
            side.pending.drain(..).map(|(_, w)| w).collect()
        };
        let too_few = meant != Some(m) && windows.len() < 2;
        if too_few || side.clusters.len() >= MAX_CLUSTERS || side.learning.is_some() {
            continue;
        }
        let id = side.next_id.max(1);
        side.next_id = id + 1;
        let mut c = Cluster::new(id, side.free_label(m));
        for w in windows {
            c.take(w);
        }
        if c.windows.len() >= MIN_WINDOWS {
            c.fit_now(m);
        } else {
            side.learning = Some((id, until, Instant::now() + LEARN_IDLE));
        }
        side.clusters.push(c);
        s.dirty = true;
    }
}

/// A weakening step without the passcode just given: the shell asks for it
/// and tries once more.
fn passcode_first() -> Refused {
    (
        428,
        "Changes that weaken behaviour sign-in need your passcode each time.".into(),
    )
}

/// The main keyboard's (or pointer's) spread for each number: its model's,
/// or measured from its windows while it has none.
fn main_scale(side: &Side, m: Modality) -> Vec<f64> {
    match side.clusters.first() {
        Some(c) => match &c.model {
            Some(md) => md.norm.scale.clone(),
            None => model::Norm::fit(&c.windows, m.spec()).scale,
        },
        None => vec![1.0; m.spec().d],
    }
}

/// Whether `x` looks like the windows a keyboard being learnt has so far:
/// its distance from their median, in `scale`'s spreads, softened past 6
/// as the models do, at most `LEARN_NEAR` (the first window always does).
fn near_seeds(seeds: &[Vec<f64>], scale: &[f64], x: &[f64]) -> bool {
    if seeds.is_empty() {
        return true;
    }
    let d = x.len().min(scale.len());
    let mut sum = 0.0;
    for j in 0..d {
        let col: Vec<f64> = seeds.iter().map(|r| r[j]).collect();
        let z = (x[j] - features::median(&col)) / scale[j].max(1e-9);
        let z = 6.0 * (z / 6.0).tanh();
        sum += z * z;
    }
    (sum / d.max(1) as f64).sqrt() <= LEARN_NEAR
}
