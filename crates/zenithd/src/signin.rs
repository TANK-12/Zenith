//! Zenith's sign-in, the first slice of behaviour sign-in: a passcode and a
//! lock that both survive a restart (design: ~/Forge/docs/library/zenith/
//! 2026-11-25-best-desktop-ranked-list.md, section 5).
//!
//! The passcode is kept only as a salted PBKDF2-HMAC-SHA256 hash (600,000
//! rounds) and checked in time that does not depend on where it differs.
//! Wrong tries earn a growing wait, saved with the rest, so restarting
//! zenithd does not start the count again, and timed on the steady clock
//! while it runs, so changing the clock does not shorten it. Only one
//! passcode is checked at a time (a second try meanwhile is told to wait a
//! moment, uncounted), never under the state's lock, so a try holds up no
//! other request and guessing in parallel gains nothing. While Zenith is
//! locked the server refuses every change and every private list (HTTP
//! 423).
//! Behaviour (the next slice) may lock Zenith but never unlock, pair or
//! delete.
//!
//! Honest limits: this locks Zenith, not the whole desktop, and a program
//! running as this account can still read Zenith's files. A forgotten
//! passcode is reset from a terminal on this machine (`zenithd
//! signin-reset`), which no web page can reach.
//!
//! File: `signin/signin.json` under zenithd's home (0600, its folder 0700).
//! One that cannot be read keeps Zenith locked until that reset, which sets
//! it aside rather than deleting it.

use crate::crypto::{hex, pbkdf2_sha256, unhex};
use crate::devices::{random_bytes, write_private};
use crate::json::{self, Value};
use crate::util::now_ms;
use std::fs;
use std::io;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

/// PBKDF2 rounds for a new passcode: OWASP's floor for PBKDF2-HMAC-SHA256.
pub const ROUNDS: u32 = if cfg!(test) { 1_000 } else { 600_000 };
/// Rounds a saved passcode may name: fewer is too weak to trust, more would
/// stall every try.
const ROUNDS_OK: RangeInclusive<u32> = if cfg!(test) {
    1_000..=5_000_000
} else {
    100_000..=5_000_000
};
/// The shortest passcode, in characters.
pub const SHORTEST: usize = 4;
/// The longest passcode, in characters.
pub const LONGEST: usize = 128;
/// Wrong tries before the first wait.
pub const FREE_TRIES: u32 = 4;
/// The waits in seconds after the 5th, 6th, 7th, 8th, 9th and every later
/// wrong try: about fifty tries a day at most, yet an honest slip with Caps
/// Lock on costs seconds, not an hour.
pub const WAITS: [u64; 6] = [15, 30, 120, 300, 900, 1800];
/// The file's format.
const VERSION: f64 = 1.0;
/// Passcodes people pick most (PIN studies and leaked-password lists), refused
/// as too easy to guess. Repeats and straight runs are refused by rule.
const COMMON: [&str; 24] = [
    "password",
    "passw0rd",
    "passcode",
    "qwerty",
    "qwertyuiop",
    "letmein",
    "iloveyou",
    "admin",
    "welcome",
    "monkey",
    "dragon",
    "zenith",
    "asdf",
    "asdfgh",
    "1q2w3e",
    "abc123",
    "112233",
    "654321",
    "696969",
    "1004",
    "2000",
    "2580",
    "0852",
    "1379",
];

/// The sign-in file under zenithd's home.
pub fn file(home: &Path) -> PathBuf {
    home.join("signin").join("signin.json")
}

/// Whether `text` may be a passcode; the message says why not.
pub fn rules(text: &str) -> Result<(), String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() < SHORTEST {
        return Err(format!("A passcode needs at least {SHORTEST} characters."));
    }
    if chars.len() > LONGEST {
        return Err(format!("A passcode can be at most {LONGEST} characters."));
    }
    if chars
        .iter()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err("A passcode cannot hold control characters such as tabs or new lines.".into());
    }
    if chars.iter().all(|c| c.is_whitespace()) {
        return Err("A passcode needs more than spaces.".into());
    }
    let low: Vec<char> = chars.iter().map(char::to_ascii_lowercase).collect();
    // One to three characters over and over: 1111, 1212, 123123.
    let repeats = (1..=3).any(|unit| {
        low.len() >= unit * 2 && low.iter().enumerate().all(|(i, c)| *c == low[i % unit])
    });
    if repeats {
        return Err(
            "A passcode that repeats a few characters, like 1111 or 1212, is too easy to guess."
                .into(),
        );
    }
    // Each character one up or one down from the last: 1234, 9876, abcd.
    let steps: Vec<i64> = low
        .windows(2)
        .map(|w| i64::from(u32::from(w[1])) - i64::from(u32::from(w[0])))
        .collect();
    if steps.iter().all(|&d| d == 1) || steps.iter().all(|&d| d == -1) {
        return Err("A straight run like 1234 or abcd is too easy to guess.".into());
    }
    let word: String = low.iter().collect();
    if COMMON.contains(&word.as_str()) {
        return Err(
            "That is one of the passcodes people pick most, so it is too easy to guess.".into(),
        );
    }
    Ok(())
}

/// A wait as people say it: "30 seconds", "1 minute", "15 minutes", "1 hour".
pub fn how_long(secs: u64) -> String {
    let plural = |n: u64, one: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {one}s")
        }
    };
    if secs < 60 {
        return plural(secs, "second");
    }
    let minutes = secs.div_ceil(60);
    if minutes < 60 {
        return plural(minutes, "minute");
    }
    plural(secs.div_ceil(3600), "hour")
}

/// Why a sign-in step was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// No passcode is set.
    NoPasscode,
    /// Nothing was typed.
    Empty,
    /// Changing or removing the passcode needs the current one.
    NeedCurrent,
    /// The new passcode breaks a rule (the message says which).
    Rule(String),
    /// The new passcode is the current one.
    Same,
    /// Another passcode is being checked right now: try again in a moment
    /// (this try was not counted).
    Busy,
    /// A wait after wrong tries is running: the seconds left.
    Waiting(u64),
    /// The passcode was wrong.
    Wrong {
        /// Wrong tries since the last right one.
        fails: u32,
        /// The wait in seconds this try started (0: none yet).
        wait: u64,
    },
    /// Zenith is locked: unlock it first.
    Locked,
    /// The sign-in file could not be read, so Zenith stays locked.
    Damaged(String),
    /// The change could not be saved, so it was not made.
    Unsaved(String),
    /// The system's random source failed, so no safe salt could be made.
    NoRandom,
}

impl Refusal {
    /// The HTTP status for this refusal.
    pub fn status(&self) -> u16 {
        match self {
            Refusal::NoPasscode => 409,
            Refusal::Empty | Refusal::NeedCurrent | Refusal::Rule(_) | Refusal::Same => 400,
            Refusal::Waiting(_) | Refusal::Busy => 429,
            Refusal::Wrong { .. } => 401,
            Refusal::Locked | Refusal::Damaged(_) => 423,
            Refusal::Unsaved(_) | Refusal::NoRandom => 500,
        }
    }

    /// The seconds to wait before another try, when there is a wait.
    pub fn retry_after(&self) -> Option<u64> {
        match self {
            Refusal::Waiting(s) | Refusal::Wrong { wait: s, .. } if *s > 0 => Some(*s),
            Refusal::Busy => Some(1),
            _ => None,
        }
    }

    /// The plain message a face shows.
    pub fn message(&self) -> String {
        match self {
            Refusal::NoPasscode => "There is no passcode yet. Set one in Sign-in first.".into(),
            Refusal::Empty => "Type your passcode.".into(),
            Refusal::NeedCurrent => "Type your current passcode first.".into(),
            Refusal::Rule(m) | Refusal::Damaged(m) | Refusal::Unsaved(m) => m.clone(),
            Refusal::Same => "The new passcode is the same as the current one.".into(),
            Refusal::Busy => "Zenith is already checking a passcode. Try again in a moment.".into(),
            Refusal::Waiting(s) => {
                format!("Too many wrong tries. Try again in {}.", how_long(*s))
            }
            Refusal::Wrong { wait: 0, fails } => match FREE_TRIES.saturating_sub(*fails) {
                1 => "That passcode is not right. One more wrong try starts a wait.".into(),
                2 => "That passcode is not right. Two more wrong tries start a wait.".into(),
                _ => "That passcode is not right.".into(),
            },
            Refusal::Wrong { wait, .. } => format!(
                "That passcode is not right. Try again in {}.",
                how_long(*wait)
            ),
            Refusal::Locked => "Zenith is locked. Unlock it first.".into(),
            Refusal::NoRandom => {
                "Zenith could not make a safe passcode: the system's random source failed.".into()
            }
        }
    }
}

#[derive(Clone)]
struct Passcode {
    salt: Vec<u8>,
    rounds: u32,
    hash: [u8; 32],
    /// When it was set, in milliseconds since the epoch.
    set: u64,
}

impl Passcode {
    /// A new passcode's hash under a fresh salt (the slow part of setting one).
    fn new(text: &str, now: u64) -> Result<Passcode, Refusal> {
        let salt = random_bytes::<16>()
            .map_err(|_| Refusal::NoRandom)?
            .to_vec();
        let hash = pbkdf2_sha256(text.as_bytes(), &salt, ROUNDS);
        Ok(Passcode {
            salt,
            rounds: ROUNDS,
            hash,
            set: now,
        })
    }

    /// Whether `text` is this passcode, in time that does not depend on
    /// where it differs.
    fn matches(&self, text: &str) -> bool {
        let got = pbkdf2_sha256(text.as_bytes(), &self.salt, self.rounds);
        got.iter()
            .zip(self.hash)
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
    }

    fn to_json(&self) -> Value {
        json::obj([
            ("salt", Value::from(hex(&self.salt))),
            ("rounds", Value::Num(f64::from(self.rounds))),
            ("hash", Value::from(hex(&self.hash))),
            ("set", Value::Num(self.set as f64)),
        ])
    }

    fn from_json(v: &Value) -> Option<Passcode> {
        let salt = unhex(v.str_of("salt")?).filter(|s| s.len() == 16)?;
        let hash: [u8; 32] = unhex(v.str_of("hash")?)?.try_into().ok()?;
        let rounds = v.get("rounds")?.as_f64()?;
        if rounds.fract() != 0.0 || rounds < 0.0 || rounds > f64::from(u32::MAX) {
            return None;
        }
        let rounds = rounds as u32;
        if !ROUNDS_OK.contains(&rounds) {
            return None;
        }
        let set = v.get("set").and_then(Value::as_f64).unwrap_or(0.0);
        Some(Passcode {
            salt,
            rounds,
            hash,
            set: if set.is_finite() && set > 0.0 {
                set as u64
            } else {
                0
            },
        })
    }
}

/// The sign-in as loaded or last saved.
pub struct SignIn {
    path: PathBuf,
    passcode: Option<Passcode>,
    locked: bool,
    locked_at: u64,
    /// Why it is locked: "manual" (asked for), "damaged" (the file could not
    /// be read) or, from the next slice, "behaviour".
    reason: Option<String>,
    fails: u32,
    /// When the wait ends, in milliseconds since the epoch (what is saved).
    wait_until: u64,
    /// The same end on this process's steady clock, so changing the clock
    /// while zenithd runs neither shortens nor stretches the wait.
    wait_steady: Option<Instant>,
    /// Why the file could not be read: Zenith stays locked, and nothing but
    /// the terminal reset writes over the file.
    damaged: Option<String>,
}

impl SignIn {
    /// Loads `signin/signin.json` under `home`. A missing file is no
    /// passcode; one that cannot be read or makes no sense keeps Zenith
    /// locked, and the returned notice says how to reset it.
    pub fn load(home: &Path) -> (SignIn, Option<String>) {
        let mut s = SignIn {
            path: file(home),
            passcode: None,
            locked: false,
            locked_at: 0,
            reason: None,
            fails: 0,
            wait_until: 0,
            wait_steady: None,
            damaged: None,
        };
        let text = match fs::read_to_string(&s.path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (s, None),
            Err(e) => return s.fail_closed(&format!("could not be read ({e})")),
        };
        let read = json::parse(&text)
            .ok()
            .is_some_and(|doc| s.read(&doc, now_ms()));
        if read {
            (s, None)
        } else {
            s.passcode = None;
            s.fail_closed("is damaged")
        }
    }

    /// Takes in the saved state; false when it makes no sense.
    fn read(&mut self, doc: &Value, now: u64) -> bool {
        if doc.get("version").and_then(Value::as_f64) != Some(VERSION) {
            return false;
        }
        self.passcode = match doc.get("passcode") {
            None | Some(Value::Null) => None,
            Some(p) => match Passcode::from_json(p) {
                Some(p) => Some(p),
                None => return false,
            },
        };
        let Some(Value::Bool(locked)) = doc.get("locked") else {
            return false;
        };
        let num = |k: &str| {
            doc.get(k)
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite() && *n >= 0.0)
                .unwrap_or(0.0)
        };
        // Zenith never writes a lock with no passcode: one that could never be
        // opened is someone else's doing, and keeps Zenith locked like damage.
        if *locked && self.passcode.is_none() {
            return false;
        }
        self.locked = *locked;
        self.locked_at = if self.locked {
            num("lockedAt") as u64
        } else {
            0
        };
        self.reason = if self.locked {
            Some(
                doc.str_of("lockReason")
                    .filter(|r| matches!(*r, "manual" | "behaviour"))
                    .unwrap_or("manual")
                    .to_string(),
            )
        } else {
            None
        };
        self.fails = num("fails").min(1e6) as u32;
        // A clock set back cannot stretch a wait past the longest one.
        let longest = WAITS[WAITS.len() - 1] * 1000;
        self.wait_until = (num("waitUntil") as u64).min(now + longest);
        true
    }

    fn fail_closed(mut self, why: &str) -> (SignIn, Option<String>) {
        self.locked = true;
        self.reason = Some("damaged".into());
        self.damaged = Some(format!(
            "Zenith's sign-in file {why}, so Zenith stays locked. Reset it in a terminal on this machine: zenithd signin-reset (the old file is kept)."
        ));
        let note = format!(
            "The sign-in file {} {why}, so Zenith stays locked until zenithd signin-reset is run in a terminal on this machine; that keeps the old file.",
            self.path.display()
        );
        (self, Some(note))
    }

    /// Whether Zenith is locked.
    pub fn locked(&self) -> bool {
        self.locked
    }

    /// Whole seconds left of the wait (0: none), at `now` on the wall clock.
    fn wait_left(&self, now: u64) -> u64 {
        match self.wait_steady {
            Some(end) => {
                let ms = end.saturating_duration_since(Instant::now()).as_millis();
                u64::try_from(ms.div_ceil(1000)).unwrap_or(u64::MAX)
            }
            None => self.wait_until.saturating_sub(now).div_ceil(1000),
        }
    }

    fn start_wait(&mut self, secs: u64, now: u64) {
        self.wait_until = now + secs * 1000;
        self.wait_steady = Some(Instant::now() + Duration::from_secs(secs));
    }

    fn end_wait(&mut self) {
        self.fails = 0;
        self.wait_until = 0;
        self.wait_steady = None;
    }

    /// What a face may know: never the hash or the salt.
    pub fn status(&self, now: u64) -> Value {
        let ms = |n: u64| {
            if n > 0 {
                Value::Num(n as f64)
            } else {
                Value::Null
            }
        };
        json::obj([
            ("passcode", Value::Bool(self.passcode.is_some())),
            ("locked", Value::Bool(self.locked)),
            ("lockedAt", ms(self.locked_at)),
            (
                "lockReason",
                self.reason.as_deref().map_or(Value::Null, Value::from),
            ),
            ("since", ms(self.passcode.as_ref().map_or(0, |p| p.set))),
            ("fails", Value::Num(f64::from(self.fails))),
            (
                "freeTries",
                Value::Num(f64::from(FREE_TRIES.saturating_sub(self.fails))),
            ),
            ("waitSeconds", Value::Num(self.wait_left(now) as f64)),
            (
                "damaged",
                self.damaged.as_deref().map_or(Value::Null, Value::from),
            ),
            ("shortest", Value::Num(SHORTEST as f64)),
            ("longest", Value::Num(LONGEST as f64)),
        ])
    }

    fn save(&self) -> Result<(), Refusal> {
        if self.damaged.is_some() {
            return Err(Refusal::Unsaved(
                "The sign-in file is damaged and is never written over: run zenithd signin-reset in a terminal on this machine.".into(),
            ));
        }
        let doc = json::obj([
            (
                "about",
                Value::from(
                    "Zenith's sign-in: the passcode only as a salted PBKDF2-HMAC-SHA256 hash, whether Zenith is locked, and the wait after wrong tries. Forgot the passcode? Run zenithd signin-reset in a terminal on this machine.",
                ),
            ),
            ("version", Value::Num(VERSION)),
            (
                "passcode",
                self.passcode.as_ref().map_or(Value::Null, Passcode::to_json),
            ),
            ("locked", Value::Bool(self.locked)),
            ("lockedAt", Value::Num(self.locked_at as f64)),
            (
                "lockReason",
                self.reason.as_deref().map_or(Value::Null, Value::from),
            ),
            ("fails", Value::Num(f64::from(self.fails))),
            ("waitUntil", Value::Num(self.wait_until as f64)),
        ]);
        let unsaved =
            |e: io::Error| Refusal::Unsaved(format!("Could not save {}: {e}", self.path.display()));
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(unsaved)?;
            // Only this account reads the sign-in (the file itself is 0600).
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
            }
        }
        write_private(&self.path, doc.to_pretty().as_bytes()).map_err(unsaved)
    }

    /// The terminal reset: no passcode, unlocked, no wait. A damaged file is
    /// set aside first (never deleted). Says what it did.
    pub fn reset(&mut self) -> Result<String, String> {
        let mut said = Vec::new();
        if self.damaged.is_some() && self.path.exists() {
            let aside = self
                .path
                .with_file_name(format!("signin.json.damaged-{}", now_ms()));
            fs::rename(&self.path, &aside)
                .map_err(|e| format!("could not set the damaged sign-in file aside: {e}"))?;
            said.push(format!(
                "The damaged sign-in file is kept as {}.",
                aside.display()
            ));
        }
        let had = self.passcode.is_some() || self.damaged.is_some() || self.fails > 0;
        self.passcode = None;
        self.locked = false;
        self.locked_at = 0;
        self.reason = None;
        self.end_wait();
        self.damaged = None;
        if !had && !self.path.exists() {
            return Ok("There was no passcode, so there was nothing to reset.".into());
        }
        self.save().map_err(|e| e.message())?;
        said.push(
            "The passcode is removed and Zenith is unlocked. Set a new one in Sign-in.".into(),
        );
        Ok(said.join(" "))
    }
}

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The turn to check a passcode, or `Busy` while another check runs: tries
/// never queue up behind the slow hash.
fn try_turn(m: &Mutex<()>) -> Result<MutexGuard<'_, ()>, Refusal> {
    match m.try_lock() {
        Ok(g) => Ok(g),
        Err(TryLockError::Poisoned(e)) => Ok(e.into_inner()),
        Err(TryLockError::WouldBlock) => Err(Refusal::Busy),
    }
}

/// The sign-in as the server holds it: the state behind one lock, and a
/// turn that lets only one passcode be checked (or hashed) at a time. The
/// turn is always taken before the state, never the other way round.
pub struct Gate {
    state: Mutex<SignIn>,
    turn: Mutex<()>,
}

impl Gate {
    /// The gate over a loaded sign-in.
    pub fn new(signin: SignIn) -> Gate {
        Gate {
            state: Mutex::new(signin),
            turn: Mutex::new(()),
        }
    }

    /// Whether Zenith is locked now (never waits on a passcode check).
    pub fn locked(&self) -> bool {
        hold(&self.state).locked
    }

    /// Whether a passcode is set.
    pub fn has_passcode(&self) -> bool {
        hold(&self.state).passcode.is_some()
    }

    /// What a face may know (`SignIn::status`).
    pub fn status(&self) -> Value {
        hold(&self.state).status(now_ms())
    }

    /// Checks `given` against the passcode: refused unchecked while a wait
    /// runs; a wrong one counts, and from the fifth on starts a wait. Call
    /// with the turn held.
    fn check(&self, given: &str) -> Result<(), Refusal> {
        let ticket = {
            let s = hold(&self.state);
            if let Some(d) = &s.damaged {
                return Err(Refusal::Damaged(d.clone()));
            }
            let Some(p) = s.passcode.clone() else {
                return Err(Refusal::NoPasscode);
            };
            let left = s.wait_left(now_ms());
            if left > 0 {
                return Err(Refusal::Waiting(left));
            }
            p
        };
        // Longer than any passcode can be: wrong without the slow hash.
        let ok = given.chars().count() <= LONGEST && ticket.matches(given);
        let mut s = hold(&self.state);
        let now = now_ms();
        if ok {
            if s.fails > 0 || s.wait_until > 0 {
                s.end_wait();
                // The right passcode was typed: a count that is not saved only errs on the safe side.
                let _ = s.save();
            }
            return Ok(());
        }
        s.fails = s.fails.saturating_add(1);
        if s.fails > FREE_TRIES {
            let i = ((s.fails - FREE_TRIES - 1) as usize).min(WAITS.len() - 1);
            s.start_wait(WAITS[i], now);
        }
        // The count holds in memory even when the disk refuses it.
        let _ = s.save();
        Err(Refusal::Wrong {
            fails: s.fails,
            wait: s.wait_left(now),
        })
    }

    /// Locks Zenith (a passcode must be set), saying why: "manual" or
    /// "behaviour". Locking a locked Zenith changes nothing, not even when
    /// or why. When the lock cannot be saved it still holds until zenithd
    /// stops, and the answer's `warning` says so. It waits for a check in
    /// progress rather than refusing: a lock always happens.
    pub fn lock(&self, reason: &str) -> Result<Value, Refusal> {
        let _turn = hold(&self.turn);
        let mut s = hold(&self.state);
        let now = now_ms();
        if s.damaged.is_some() || s.locked {
            return Ok(s.status(now));
        }
        if s.passcode.is_none() {
            return Err(Refusal::NoPasscode);
        }
        s.locked = true;
        s.locked_at = now;
        s.reason = Some(reason.to_string());
        let mut v = s.status(now);
        if let Err(e) = s.save() {
            v.set(
                "warning",
                Value::from(format!(
                    "The lock holds until zenithd stops, but was not saved: {}",
                    e.message()
                )),
            );
        }
        Ok(v)
    }

    /// Unlocks Zenith with the passcode. When Zenith is not locked nothing
    /// is checked, so this is never a way to test guesses.
    pub fn unlock(&self, given: &str) -> Result<Value, Refusal> {
        {
            let s = hold(&self.state);
            if let Some(d) = &s.damaged {
                return Err(Refusal::Damaged(d.clone()));
            }
            if !s.locked {
                return Ok(s.status(now_ms()));
            }
        }
        if given.is_empty() {
            return Err(Refusal::Empty);
        }
        let _turn = try_turn(&self.turn)?;
        self.check(given)?;
        let mut s = hold(&self.state);
        s.locked = false;
        s.locked_at = 0;
        s.reason = None;
        let mut v = s.status(now_ms());
        // The right passcode was typed: unlocked now, even if the disk refuses
        // (the file then still says locked, which errs on the safe side).
        if let Err(e) = s.save() {
            v.set("warning", Value::from(e.message()));
        }
        Ok(v)
    }

    /// Sets the passcode, or changes it: then `current` must be right, and
    /// a wrong one counts as a try. Only while unlocked.
    pub fn set(&self, new: &str, current: Option<&str>) -> Result<Value, Refusal> {
        rules(new).map_err(Refusal::Rule)?;
        let _turn = try_turn(&self.turn)?;
        let had = {
            let s = hold(&self.state);
            if let Some(d) = &s.damaged {
                return Err(Refusal::Damaged(d.clone()));
            }
            if s.locked {
                return Err(Refusal::Locked);
            }
            s.passcode.is_some()
        };
        if had {
            let current = current
                .filter(|c| !c.is_empty())
                .ok_or(Refusal::NeedCurrent)?;
            self.check(current)?;
            // Only once the current one is proven, so this is never a way to test guesses.
            if new == current {
                return Err(Refusal::Same);
            }
        }
        let fresh = Passcode::new(new, now_ms())?;
        let mut s = hold(&self.state);
        let old = s.passcode.replace(fresh);
        if let Err(e) = s.save() {
            s.passcode = old;
            return Err(e);
        }
        Ok(s.status(now_ms()))
    }

    /// Removes the passcode; `current` must be right (a wrong one counts).
    /// Only while unlocked.
    pub fn clear(&self, current: &str) -> Result<Value, Refusal> {
        if current.is_empty() {
            return Err(Refusal::NeedCurrent);
        }
        let _turn = try_turn(&self.turn)?;
        {
            let s = hold(&self.state);
            if let Some(d) = &s.damaged {
                return Err(Refusal::Damaged(d.clone()));
            }
            if s.locked {
                return Err(Refusal::Locked);
            }
            if s.passcode.is_none() {
                return Err(Refusal::NoPasscode);
            }
        }
        self.check(current)?;
        let mut s = hold(&self.state);
        let old = s.passcode.take();
        if let Err(e) = s.save() {
            s.passcode = old;
            return Err(e);
        }
        Ok(s.status(now_ms()))
    }

    /// The terminal reset (`SignIn::reset`), for a running zenithd.
    pub fn reset(&self) -> Result<String, String> {
        let _turn = hold(&self.turn);
        hold(&self.state).reset()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::random_token;

    struct Home(PathBuf);

    impl Home {
        fn new() -> Home {
            Home(std::env::temp_dir().join(format!("zenithd-signin-{}", random_token())))
        }
        fn gate(&self) -> Gate {
            let (s, note) = SignIn::load(&self.0);
            assert!(note.is_none(), "{note:?}");
            Gate::new(s)
        }
        fn write(&self, text: &str) {
            let p = file(&self.0);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
    }

    /// Ends a running wait, as if its time had passed.
    fn skip_wait(g: &Gate) {
        let mut s = hold(&g.state);
        s.wait_until = 0;
        s.wait_steady = None;
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn rules_refuse_short_long_repeated_running_and_common_passcodes() {
        for good in ["tulip 42", "2468", "9137", "Correct Horse", "abca", "0000x"] {
            assert_eq!(rules(good), Ok(()), "{good}");
        }
        let long = "x1".repeat(65);
        for bad in [
            "",
            "123",
            "1111",
            "aaaa",
            "1212",
            "abab",
            "123123",
            "1234",
            "4321",
            "abcd",
            "DCBA",
            "123456789",
            "password",
            "Zenith",
            "2580",
            "tab\there",
            "line\u{2028}x",
            "     ",
            &long,
        ] {
            assert!(rules(bad).is_err(), "{bad} should be refused");
        }
        assert!(rules("tab\there").unwrap_err().contains("control"));
    }

    #[test]
    fn waits_read_as_people_say_them() {
        let said: Vec<String> = [1, 30, 59, 60, 61, 300, 900, 3599, 3600, 7200]
            .into_iter()
            .map(how_long)
            .collect();
        assert_eq!(
            said,
            [
                "1 second",
                "30 seconds",
                "59 seconds",
                "1 minute",
                "2 minutes",
                "5 minutes",
                "15 minutes",
                "1 hour",
                "1 hour",
                "2 hours"
            ]
        );
    }

    #[test]
    fn a_passcode_is_kept_only_as_a_salted_hash() {
        let home = Home::new();
        let g = home.gate();
        assert!(!g.has_passcode());
        assert_eq!(g.lock("manual"), Err(Refusal::NoPasscode));
        g.set("tulip 42", None).unwrap();
        let text = fs::read_to_string(file(&home.0)).unwrap();
        assert!(!text.contains("tulip"));
        let doc = json::parse(&text).unwrap();
        let pc = doc.get("passcode").unwrap();
        assert_eq!(pc.str_of("salt").unwrap().len(), 32);
        assert_eq!(pc.str_of("hash").unwrap().len(), 64);
        assert_eq!(
            pc.get("rounds").and_then(Value::as_f64),
            Some(f64::from(ROUNDS))
        );
        // The same passcode set again gets a different salt, so a different hash.
        let first = pc.str_of("hash").unwrap().to_string();
        g.clear("tulip 42").unwrap();
        g.set("tulip 42", None).unwrap();
        let again = json::parse(&fs::read_to_string(file(&home.0)).unwrap()).unwrap();
        assert_ne!(
            again.get("passcode").unwrap().str_of("hash"),
            Some(first.as_str())
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&file(&home.0)), 0o600);
            assert_eq!(mode(file(&home.0).parent().unwrap()), 0o700);
        }
    }

    #[test]
    fn changing_or_removing_needs_the_current_passcode() {
        let home = Home::new();
        let g = home.gate();
        g.set("tulip 42", None).unwrap();
        assert_eq!(g.set("daisy 77", None), Err(Refusal::NeedCurrent));
        assert_eq!(g.set("daisy 77", Some("")), Err(Refusal::NeedCurrent));
        assert!(matches!(
            g.set("daisy 77", Some("wrong")),
            Err(Refusal::Wrong { fails: 1, wait: 0 })
        ));
        // A bad new passcode costs no try.
        assert!(matches!(
            g.set("1111", Some("wrong")),
            Err(Refusal::Rule(_))
        ));
        // The same passcode again is refused, but only once the current one is proven.
        assert!(matches!(
            g.set("tulip 42", Some("tulip 4")),
            Err(Refusal::Wrong { .. })
        ));
        assert_eq!(g.set("tulip 42", Some("tulip 42")), Err(Refusal::Same));
        g.set("daisy 77", Some("tulip 42")).unwrap();
        assert_eq!(g.status().get("fails").and_then(Value::as_f64), Some(0.0));
        assert_eq!(g.clear(""), Err(Refusal::NeedCurrent));
        assert!(matches!(g.clear("tulip 42"), Err(Refusal::Wrong { .. })));
        g.clear("daisy 77").unwrap();
        assert!(!g.has_passcode());
        assert_eq!(g.clear("daisy 77"), Err(Refusal::NoPasscode));
    }

    #[test]
    fn wrong_tries_earn_a_growing_wait_that_a_restart_keeps() {
        let home = Home::new();
        let g = home.gate();
        g.set("tulip 42", None).unwrap();
        g.lock("manual").unwrap();
        // Nothing typed is not a try.
        assert_eq!(g.unlock(""), Err(Refusal::Empty));
        for n in 1..=FREE_TRIES {
            assert_eq!(g.unlock("wrong"), Err(Refusal::Wrong { fails: n, wait: 0 }));
        }
        let mut waits = Vec::new();
        for _ in 0..7 {
            match g.unlock("wrong") {
                Err(Refusal::Wrong { wait, .. }) => waits.push(wait),
                other => panic!("{other:?}"),
            }
            // While a wait runs even the right passcode is refused, unchecked.
            assert!(matches!(g.unlock("tulip 42"), Err(Refusal::Waiting(_))));
            skip_wait(&g);
        }
        assert_eq!(waits, [15, 30, 120, 300, 900, 1800, 1800]);
        // A restart keeps the count, the wait and the lock.
        g.unlock("wrong").unwrap_err();
        let g = home.gate();
        assert!(g.locked());
        assert!(matches!(g.unlock("tulip 42"), Err(Refusal::Waiting(s)) if s > 1700));
        let s = g.status();
        assert_eq!(s.get("lockReason").and_then(Value::as_str), Some("manual"));
        skip_wait(&g);
        g.unlock("tulip 42").unwrap();
        let s = g.status();
        assert_eq!(s.get("locked"), Some(&Value::Bool(false)));
        assert_eq!(s.get("lockReason"), Some(&Value::Null));
        assert_eq!(s.get("fails").and_then(Value::as_f64), Some(0.0));
        // Unlocking an unlocked Zenith checks nothing: no way to test guesses.
        assert!(g.unlock("wrong").is_ok());
        assert_eq!(g.status().get("fails").and_then(Value::as_f64), Some(0.0));
    }

    #[test]
    fn a_clock_set_back_cannot_stretch_the_wait() {
        let home = Home::new();
        let g = home.gate();
        g.set("tulip 42", None).unwrap();
        drop(g);
        let text = fs::read_to_string(file(&home.0)).unwrap();
        let mut doc = json::parse(&text).unwrap();
        doc.set(
            "waitUntil",
            Value::Num((now_ms() + 50 * 3600 * 1000) as f64),
        );
        doc.set("lockReason", Value::from("behaviour"));
        doc.set("locked", Value::Bool(true));
        home.write(&doc.to_pretty());
        let g = home.gate();
        assert!(g.locked());
        let s = g.status();
        let left = s.get("waitSeconds").and_then(Value::as_f64).unwrap();
        assert!(left <= 1800.0 && left > 1700.0, "{left}");
        assert_eq!(
            s.get("lockReason").and_then(Value::as_str),
            Some("behaviour")
        );
    }

    #[test]
    fn changing_the_clock_while_running_does_not_shorten_a_wait() {
        let home = Home::new();
        let g = home.gate();
        g.set("tulip 42", None).unwrap();
        g.lock("manual").unwrap();
        for _ in 0..=FREE_TRIES {
            let _ = g.unlock("wrong");
        }
        // The wall-clock end moves into the past (the clock jumped ahead) ...
        hold(&g.state).wait_until = 1;
        // ... yet the steady clock still holds the wait.
        assert!(matches!(g.unlock("tulip 42"), Err(Refusal::Waiting(15))));
    }

    #[test]
    fn a_damaged_file_keeps_zenith_locked_until_the_terminal_reset() {
        let home = Home::new();
        home.write("{\"version\":1,\"passcode\":{\"salt\":\"zz\"}");
        let (s, note) = SignIn::load(&home.0);
        assert!(note.unwrap().contains("zenithd signin-reset"));
        let g = Gate::new(s);
        assert!(g.locked());
        assert!(matches!(g.unlock("anything"), Err(Refusal::Damaged(_))));
        assert!(matches!(g.set("tulip 42", None), Err(Refusal::Damaged(_))));
        assert!(g.lock("manual").is_ok(), "already locked");
        // Nothing but the reset writes over it; the reset keeps it aside.
        assert!(fs::read_to_string(file(&home.0)).unwrap().contains("zz"));
        let said = g.reset().unwrap();
        assert!(said.contains("kept as"), "{said}");
        assert!(!g.locked());
        let kept: Vec<_> = fs::read_dir(file(&home.0).parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("signin.json.damaged-")
            })
            .collect();
        assert_eq!(kept.len(), 1);
        assert!(home.gate().status().get("passcode") == Some(&Value::Bool(false)));
        // Other nonsense fails closed too: a lock flag that is not true or false, a weak hash.
        for bad in [
            r#"{"version":1,"passcode":null,"locked":"yes"}"#,
            r#"{"version":2,"passcode":null,"locked":false}"#,
            r#"{"version":1,"passcode":{"salt":"00112233445566778899aabbccddeeff","rounds":10,"hash":"00"},"locked":false}"#,
        ] {
            home.write(bad);
            assert!(SignIn::load(&home.0).0.locked(), "{bad}");
        }
        // Zenith never writes a lock with no passcode: such a file stays locked too.
        home.write(r#"{"version":1,"passcode":null,"locked":true}"#);
        let (s, note) = SignIn::load(&home.0);
        assert!(s.locked() && note.is_some());
        assert_eq!(
            s.status(now_ms()).get("lockReason").and_then(Value::as_str),
            Some("damaged")
        );
    }

    #[test]
    fn reset_without_a_passcode_says_there_was_nothing() {
        let home = Home::new();
        let (mut s, _) = SignIn::load(&home.0);
        assert_eq!(
            s.reset().unwrap(),
            "There was no passcode, so there was nothing to reset."
        );
        assert!(!file(&home.0).exists());
    }

    #[test]
    fn only_one_passcode_is_checked_at_a_time() {
        let home = Home::new();
        let g = std::sync::Arc::new(home.gate());
        g.set("tulip 42", None).unwrap();
        g.lock("manual").unwrap();
        let tries: Vec<_> = (0..4)
            .map(|_| {
                let g = std::sync::Arc::clone(&g);
                std::thread::spawn(move || g.unlock("wrong"))
            })
            .collect();
        let mut wrong = 0.0;
        for t in tries {
            match t.join().unwrap() {
                Err(Refusal::Wrong { .. }) => wrong += 1.0,
                // A try while another is checked is told to wait a moment, uncounted.
                Err(Refusal::Busy) => {}
                other => panic!("{other:?}"),
            }
        }
        assert!(wrong >= 1.0);
        assert_eq!(g.status().get("fails").and_then(Value::as_f64), Some(wrong));
    }
}
