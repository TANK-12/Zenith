//! What behaviour sign-in measures: zone-and-time events in, numbers out.
//!
//! A key arrives as its zone (which part of the keyboard, never which key)
//! with the times it went down and up; a pointer move as its step over the
//! window's diagonal, never a position. Every time is the page's steady
//! clock in milliseconds, and only differences between times are used, so
//! the hour of the day can never reach a number. Typing is cut into windows
//! of 24 keys, the pointer into windows of 12 strokes; each window becomes
//! 24 or 16 numbers (design: ~/Forge/outputs/1462/neon-design-behaviour.md,
//! section 1) and the events are dropped.

/// Keys in a typing window.
pub const TYPING_KEYS: usize = 24;
/// Numbers made from a typing window.
pub const TYPING_D: usize = 24;
/// Strokes in a pointer window.
pub const POINTER_STROKES: usize = 12;
/// Numbers made from a pointer window.
pub const POINTER_D: usize = 16;

/// Keyboard zones: left hand, right hand, space, backspace, modifier, other.
pub const ZONE_LEFT: u8 = 0;
pub const ZONE_RIGHT: u8 = 1;
pub const ZONE_SPACE: u8 = 2;
pub const ZONE_BACK: u8 = 3;
pub const ZONE_MOD: u8 = 4;

/// The longest a key may stay down before it counts as stuck (ms).
pub const LONGEST_DWELL: f64 = 1500.0;
/// A gap between presses longer than this ends the typing window (ms).
const TYPING_IDLE: f64 = 30_000.0;
/// A gap between pointer events longer than this drops the open window (ms).
const POINTER_IDLE: f64 = 60_000.0;

/// One key: its zone and when it went down and up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub zone: u8,
    pub down: f64,
    pub up: f64,
}

/// One pointer event: a step (`dx`, `dy` over the window's diagonal), or
/// the main button going down or up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    Move { dx: f64, dy: f64, t: f64 },
    Down { t: f64 },
    Up { t: f64 },
}

impl Pointer {
    fn t(&self) -> f64 {
        match *self {
            Pointer::Move { t, .. } | Pointer::Down { t } | Pointer::Up { t } => t,
        }
    }
}

/// Where typing stopped counting: the window lost focus or was hidden,
/// text was pasted, a private field took the keys, or an input method
/// started composing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boundary {
    Blur,
    Hidden,
    Paste,
    Sensitive,
    Ime,
}

impl Boundary {
    pub fn named(word: &str) -> Option<Boundary> {
        Some(match word {
            "blur" => Boundary::Blur,
            "hidden" => Boundary::Hidden,
            "paste" => Boundary::Paste,
            "sensitive" => Boundary::Sensitive,
            "ime" => Boundary::Ime,
            _ => return None,
        })
    }
}

/// One event of a batch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Key(Key),
    Pointer(Pointer),
    Boundary(Boundary),
}

/// Sorts a copy, NaN-safe.
pub fn sorted(v: &[f64]) -> Vec<f64> {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    s
}

/// The `p` quantile of sorted numbers, interpolated (R-7); 0 for none.
pub fn quantile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let pos = p.clamp(0.0, 1.0) * (sorted.len() - 1) as f64;
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    let frac = pos - lo as f64;
    sorted[lo] * (1.0 - frac) + sorted[hi] * frac
}

pub fn median(v: &[f64]) -> f64 {
    quantile(&sorted(v), 0.5)
}

pub fn iqr(v: &[f64]) -> f64 {
    let s = sorted(v);
    quantile(&s, 0.75) - quantile(&s, 0.25)
}

/// The median distance from the median.
pub fn mad(v: &[f64]) -> f64 {
    let m = median(v);
    let d: Vec<f64> = v.iter().map(|x| (x - m).abs()).collect();
    median(&d)
}

/// Keys of one page as they come, cut into windows of 24. Keys arrive in
/// the order they are released, so a fast typist's overlapping keys come
/// out of order: each is put back in press order, and a window is cut only
/// once two more keys have come (so a late release still lands in it).
#[derive(Clone, Debug, Default)]
pub struct TypingBuffer {
    buf: Vec<Key>,
    last_cut: Option<f64>,
}

impl TypingBuffer {
    /// Takes one key; a finished window goes to `out`.
    pub fn push(&mut self, k: Key, out: &mut Vec<[f64; TYPING_D]>) {
        if let Some(last) = self.last_cut {
            if k.down < last - LONGEST_DWELL {
                // The page's clock started again (a reload): nothing before counts.
                self.buf.clear();
                self.last_cut = None;
            } else if k.down < last {
                // Released after its window was cut: only this key is lost.
                return;
            }
        }
        if let Some(newest) = self.buf.last().map(|x| x.down) {
            if k.down < newest - LONGEST_DWELL {
                // The clock started again before a window was cut: start afresh.
                self.buf.clear();
            } else if k.down - newest > TYPING_IDLE {
                self.boundary(out);
            }
        }
        let at = self.buf.partition_point(|x| x.down <= k.down);
        self.buf.insert(at, k);
        if self.buf.len() >= TYPING_KEYS + 2 {
            self.cut(out);
        }
    }

    /// Typing stopped counting: a full window still goes out, the rest is dropped.
    pub fn boundary(&mut self, out: &mut Vec<[f64; TYPING_D]>) {
        if self.buf.len() >= TYPING_KEYS {
            self.cut(out);
        }
        self.buf.clear();
    }

    /// Keys waiting for their window.
    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.buf.len()
    }

    fn cut(&mut self, out: &mut Vec<[f64; TYPING_D]>) {
        let w: Vec<Key> = self.buf.drain(..TYPING_KEYS).collect();
        self.last_cut = Some(w[TYPING_KEYS - 1].down);
        if let Some(f) = typing_features(&w) {
            out.push(f);
        }
    }
}

fn ln1(x: f64) -> f64 {
    x.max(1.0).ln()
}

/// The median of `v`, or `fallback` when it has fewer than two numbers.
fn med_or(v: &[f64], fallback: f64) -> f64 {
    if v.len() < 2 {
        fallback
    } else {
        median(v)
    }
}

/// The 24 numbers of a typing window (keys in press order), or `None` when
/// fewer than 12 of its 23 steps are part of steady typing.
pub fn typing_features(w: &[Key]) -> Option<[f64; TYPING_D]> {
    if w.len() != TYPING_KEYS {
        return None;
    }
    let dwell: Vec<f64> = w.iter().map(|k| ln1(k.up - k.down)).collect();
    let by_zone = |z: u8| -> Vec<f64> {
        w.iter()
            .zip(&dwell)
            .filter(|(k, _)| k.zone == z)
            .map(|(_, d)| *d)
            .collect()
    };
    let mut dd = Vec::new();
    let mut ud = Vec::new();
    let (mut ll, mut rr, mut alt, mut to_space, mut from_space) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut rollover_depth = Vec::new();
    let (mut rollovers, mut short_pauses, mut long_pauses) = (0usize, 0usize, 0usize);
    for pair in w.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let gap = b.down - a.down;
        if gap > 2000.0 {
            long_pauses += 1;
            continue;
        }
        let l = ln1(gap);
        let over = b.down - a.up;
        dd.push(l);
        ud.push((over / 50.0).asinh());
        if over < 0.0 {
            rollovers += 1;
            rollover_depth.push(ln1(-over));
        }
        if gap >= 400.0 {
            short_pauses += 1;
        }
        let hand = |z: u8| z == ZONE_LEFT || z == ZONE_RIGHT;
        match (a.zone, b.zone) {
            (ZONE_LEFT, ZONE_LEFT) => ll.push(l),
            (ZONE_RIGHT, ZONE_RIGHT) => rr.push(l),
            (ZONE_LEFT, ZONE_RIGHT) | (ZONE_RIGHT, ZONE_LEFT) => alt.push(l),
            (x, ZONE_SPACE) if hand(x) => to_space.push(l),
            (ZONE_SPACE, y) if hand(y) => from_space.push(l),
            _ => {}
        }
    }
    if dd.len() < 12 {
        return None;
    }
    let pairs = dd.len() as f64;
    let mut f = [0.0; TYPING_D];
    f[0] = median(&dwell);
    f[1] = iqr(&dwell);
    f[2] = med_or(&by_zone(ZONE_LEFT), f[0]);
    f[3] = med_or(&by_zone(ZONE_RIGHT), f[0]);
    f[4] = med_or(&by_zone(ZONE_SPACE), f[0]);
    f[5] = med_or(&by_zone(ZONE_BACK), f[0]);
    f[6] = f[2] - f[3];
    f[7] = median(&dd);
    f[8] = iqr(&dd);
    f[9] = median(&ud);
    f[10] = iqr(&ud);
    f[11] = med_or(&ll, f[7]);
    f[12] = med_or(&rr, f[7]);
    f[13] = med_or(&alt, f[7]);
    f[14] = med_or(&to_space, f[7]);
    f[15] = med_or(&from_space, f[7]);
    f[16] = 0.5 * (f[11] + f[12]) - f[13];
    let s = sorted(&dd);
    f[17] = quantile(&s, 0.9) - quantile(&s, 0.5);
    f[18] = rollovers as f64 / pairs;
    f[19] = if rollover_depth.is_empty() {
        0.0
    } else {
        median(&rollover_depth)
    };
    let count = |z: u8| w.iter().filter(|k| k.zone == z).count() as f64;
    f[20] = count(ZONE_BACK) / TYPING_KEYS as f64;
    f[21] = count(ZONE_MOD) / TYPING_KEYS as f64;
    f[22] = short_pauses as f64 / pairs;
    f[23] = long_pauses.min(6) as f64 / 6.0;
    Some(f)
}

/// One pointer stroke, measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub(crate) v_mean: f64,
    pub(crate) v_peak: f64,
    pub(crate) peak_frac: f64,
    pub(crate) accel: f64,
    pub(crate) decel: f64,
    pub(crate) straightness: f64,
    pub(crate) curvature: f64,
    pub(crate) jitter: f64,
    pub(crate) len: f64,
    pub(crate) dur: f64,
}

/// The smallest step that counts as movement (over the diagonal).
pub const MIN_STEP: f64 = 0.002;

/// Measures a stroke from its moves, or `None` when it is too short, too
/// small or too long to say anything.
pub fn stroke(moves: &[(f64, f64, f64)]) -> Option<Stroke> {
    let m = moves.len();
    if m < 4 {
        return None;
    }
    let ds: Vec<f64> = moves.iter().map(|&(dx, dy, _)| dx.hypot(dy)).collect();
    // The first move's step was made before the stroke's first time (from
    // where the pointer rested, over an unknown time), so only the steps
    // after it, which the stroke's duration spans, are measured.
    let len: f64 = ds[1..].iter().sum();
    let dur = moves[m - 1].2 - moves[0].2;
    if len < 0.025 || !(40.0..=4000.0).contains(&dur) {
        return None;
    }
    let mut dt = vec![0.0; m];
    let mut v = vec![0.0; m];
    let (mut v_peak, mut t_peak) = (0.0f64, 0.0);
    for i in 1..m {
        dt[i] = ((moves[i].2 - moves[i - 1].2) / 1000.0).max(0.008);
        v[i] = ds[i] / dt[i];
        if v[i] > v_peak {
            v_peak = v[i];
            t_peak = moves[i].2 - moves[0].2;
        }
    }
    let (mut accel, mut decel) = (0.0f64, 0.0f64);
    for i in 2..m {
        let a = (v[i] - v[i - 1]) / (0.5 * (dt[i] + dt[i - 1]));
        accel = accel.max(a);
        decel = decel.max(-a);
    }
    let mut angles = Vec::new();
    for i in 2..m {
        if ds[i - 1] >= MIN_STEP && ds[i] >= MIN_STEP {
            let (ax, ay, _) = moves[i - 1];
            let (bx, by, _) = moves[i];
            let c = ((ax * bx + ay * by) / (ds[i - 1] * ds[i])).clamp(-1.0, 1.0);
            angles.push(c.acos());
        }
    }
    let (sx, sy) = moves[1..]
        .iter()
        .fold((0.0, 0.0), |(x, y), &(dx, dy, _)| (x + dx, y + dy));
    let (curvature, jitter) = if angles.is_empty() {
        (0.0, 0.0)
    } else {
        let n = angles.len() as f64;
        (
            angles.iter().sum::<f64>() / n,
            angles.iter().filter(|&&a| a > 0.35).count() as f64 / n,
        )
    };
    Some(Stroke {
        v_mean: len / (dur / 1000.0),
        v_peak,
        peak_frac: t_peak / dur,
        accel,
        decel,
        straightness: (sx.hypot(sy) / len).clamp(0.0, 1.0),
        curvature,
        jitter,
        len,
        dur,
    })
}

/// The 16 numbers of a pointer window: its strokes, the pauses between
/// them, how long the button stayed down and how long the pointer settled
/// before a press. Missing pauses or clicks take fixed values, never the
/// owner's, so a window says the same whoever's model reads it.
pub fn pointer_features(
    strokes: &[Stroke],
    pauses: &[f64],
    clicks: &[f64],
    settles: &[f64],
) -> [f64; POINTER_D] {
    let each = |f: &dyn Fn(&Stroke) -> f64| -> Vec<f64> { strokes.iter().map(f).collect() };
    let speed = each(&|s| (s.v_mean + 1e-4).ln());
    let straight = each(&|s| s.straightness);
    let pause: Vec<f64> = pauses
        .iter()
        .filter(|p| (150.0..=5000.0).contains(*p))
        .map(|p| p.ln())
        .collect();
    let mut f = [0.0; POINTER_D];
    f[0] = median(&speed);
    f[1] = iqr(&speed);
    f[2] = median(&each(&|s| (s.v_peak / s.v_mean.max(1e-4)).max(1.0).ln()));
    f[3] = median(&each(&|s| (s.accel + 1e-3).ln()));
    f[4] = median(&each(&|s| (s.decel + 1e-3).ln()));
    f[5] = median(&each(&|s| s.peak_frac.clamp(0.05, 0.95).ln()));
    f[6] = median(&straight);
    f[7] = iqr(&straight);
    f[8] = median(&each(&|s| s.curvature));
    f[9] = median(&each(&|s| s.jitter));
    f[10] = median(&each(&|s| (s.len + 1e-4).ln()));
    f[11] = median(&each(&|s| s.dur.ln()));
    f[12] = if pause.is_empty() {
        350f64.ln()
    } else {
        median(&pause)
    };
    f[13] = if pause.len() >= 2 { iqr(&pause) } else { 0.5 };
    f[14] = if clicks.is_empty() {
        95f64.ln()
    } else {
        median(&clicks.iter().map(|c| c.ln()).collect::<Vec<_>>())
    };
    f[15] = if settles.is_empty() {
        120f64.ln()
    } else {
        median(&settles.iter().map(|s| s.max(1.0).ln()).collect::<Vec<_>>())
    };
    f
}

/// Pauses, clicks or settles one pointer window keeps at most.
const MAX_PER_WINDOW: usize = 64;

/// Pointer events of one page as they come, cut into strokes and then into
/// windows of 12 strokes.
#[derive(Clone, Debug, Default)]
pub struct PointerBuffer {
    moves: Vec<(f64, f64, f64)>,
    last_t: Option<f64>,
    prev_move: Option<f64>,
    down: Option<f64>,
    strokes: Vec<Stroke>,
    pauses: Vec<f64>,
    clicks: Vec<f64>,
    settles: Vec<f64>,
}

impl PointerBuffer {
    /// Takes one event; a finished window goes to `out`.
    pub fn push(&mut self, e: Pointer, out: &mut Vec<[f64; POINTER_D]>) {
        let t = e.t();
        if let Some(last) = self.last_t {
            if t < last - LONGEST_DWELL {
                *self = PointerBuffer::default();
            } else if t < last {
                return;
            } else if t - last > POINTER_IDLE {
                self.drop_open();
            }
        }
        self.last_t = Some(t);
        match e {
            Pointer::Move { dx, dy, t } => {
                if let Some(prev) = self.prev_move {
                    let gap = t - prev;
                    if gap > 150.0 {
                        self.close(out);
                        if gap <= 5000.0 && self.pauses.len() < MAX_PER_WINDOW {
                            self.pauses.push(gap);
                        }
                    }
                }
                if let Some(&(_, _, first)) = self.moves.first() {
                    if t - first > 4000.0 {
                        self.close(out);
                    }
                }
                self.moves.push((dx, dy, t));
                self.prev_move = Some(t);
            }
            Pointer::Down { t } => {
                // A settle is from the last move to the press: a second click
                // without moving has none.
                if let Some(prev) = self.prev_move.take() {
                    let settle = t - prev;
                    if (0.0..=800.0).contains(&settle) && self.settles.len() < MAX_PER_WINDOW {
                        self.settles.push(settle);
                    }
                }
                self.close(out);
                self.down = Some(t);
            }
            Pointer::Up { t } => {
                if let Some(d) = self.down.take() {
                    let dwell = t - d;
                    if (10.0..=1000.0).contains(&dwell) && self.clicks.len() < MAX_PER_WINDOW {
                        self.clicks.push(dwell);
                    }
                }
            }
        }
    }

    /// The window lost focus or was hidden: the open window is dropped.
    pub fn boundary(&mut self) {
        self.drop_open();
    }

    /// Strokes waiting for their window.
    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.strokes.len()
    }

    /// Settles kept for the open window.
    #[cfg(test)]
    pub fn settled(&self) -> usize {
        self.settles.len()
    }

    fn drop_open(&mut self) {
        let last_t = self.last_t;
        *self = PointerBuffer::default();
        self.last_t = last_t;
    }

    fn close(&mut self, out: &mut Vec<[f64; POINTER_D]>) {
        if let Some(s) = stroke(&self.moves) {
            self.strokes.push(s);
        }
        self.moves.clear();
        if self.strokes.len() >= POINTER_STROKES {
            out.push(pointer_features(
                &self.strokes,
                &self.pauses,
                &self.clicks,
                &self.settles,
            ));
            self.strokes.clear();
            self.pauses.clear();
            self.clicks.clear();
            self.settles.clear();
        }
    }
}
