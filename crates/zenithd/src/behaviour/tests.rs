//! Behaviour sign-in's tests. The typists and pointer users here are
//! simulated (seeded, so every run is the same): they show the maths and
//! the rules work, and say nothing about how well real people are told
//! apart. Real rates get measured once real people enrol.

use super::features::{self, Key, Pointer, PointerBuffer, TypingBuffer, POINTER_D, TYPING_D};
use super::model::{self, Calib, Kind, Maha, Model, SplitMix64, POINTER, TYPING};
use super::*;
use crate::json;
use crate::util::random_token;
use std::fs;
use std::time::Instant;

/// A throwaway home, removed afterwards.
struct Home(PathBuf);

impl Home {
    fn new() -> Home {
        Home(std::env::temp_dir().join(format!("zenithd-behaviour-{}", random_token())))
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn lognormal(rng: &mut SplitMix64, mean: f64, sigma: f64) -> f64 {
    mean * (sigma * rng.gauss()).exp()
}

/// A simulated typist.
#[derive(Clone, Copy)]
pub(crate) struct Typist {
    dwell_l: f64,
    dwell_r: f64,
    dwell: f64,
    dd_alt: f64,
    dd_same: f64,
    rollover: f64,
    backspace: f64,
}

pub(crate) const OWNER: Typist = Typist {
    dwell_l: 80.0,
    dwell_r: 92.0,
    dwell: 85.0,
    dd_alt: 130.0,
    dd_same: 185.0,
    rollover: 0.35,
    backspace: 0.04,
};
/// Hunt and peck.
pub(crate) const HUNTER: Typist = Typist {
    dwell_l: 145.0,
    dwell_r: 145.0,
    dwell: 145.0,
    dd_alt: 300.0,
    dd_same: 320.0,
    rollover: 0.02,
    backspace: 0.09,
};
/// A fast gamer.
const GAMER: Typist = Typist {
    dwell_l: 55.0,
    dwell_r: 55.0,
    dwell: 55.0,
    dd_alt: 90.0,
    dd_same: 105.0,
    rollover: 0.60,
    backspace: 0.04,
};
/// The same speed as the owner, the other hand lingering, less overlap.
const SUBTLE: Typist = Typist {
    dwell_l: 98.0,
    dwell_r: 78.0,
    dwell: 88.0,
    dd_alt: 165.0,
    dd_same: 140.0,
    rollover: 0.12,
    backspace: 0.04,
};

/// `n` keys from a typist, in press order, starting at `t0` ms; each
/// stretch of 24 keys gets its own small change of tempo, as people do.
fn keys(who: Typist, n: usize, seed: u64, t0: f64) -> Vec<Key> {
    let mut rng = SplitMix64::new(seed);
    let mut out = Vec::with_capacity(n);
    let mut t = t0;
    let mut tempo = 1.0;
    let mut zone = 0u8;
    for i in 0..n {
        if i % 24 == 0 {
            tempo = (0.08 * rng.gauss()).exp();
        }
        let r = rng.unit();
        let next = if r < who.backspace {
            3
        } else if r < who.backspace + 0.17 {
            2
        } else if r < who.backspace + 0.20 {
            4
        } else if r < who.backspace + 0.21 {
            5
        } else if rng.unit() < 0.53 {
            0
        } else {
            1
        };
        let base = match (zone, next) {
            (0, 1) | (1, 0) => who.dd_alt,
            (0, 0) | (1, 1) => who.dd_same,
            _ => 0.5 * (who.dd_alt + who.dd_same),
        };
        let mut gap = lognormal(&mut rng, base * tempo, 0.30);
        let p = rng.unit();
        if p < 0.05 {
            gap += 400.0 + 1100.0 * rng.unit();
        } else if p < 0.06 {
            gap += 2000.0 + 3000.0 * rng.unit();
        }
        if i > 0 {
            t += gap;
        }
        zone = next;
        let mean = match zone {
            0 => who.dwell_l,
            1 => who.dwell_r,
            _ => who.dwell,
        };
        out.push((zone, t, lognormal(&mut rng, mean * tempo, 0.25)));
    }
    // A key is still down when the next one goes down (rollover) as often as
    // the typist does it; otherwise it is up first.
    let mut keys = Vec::with_capacity(n);
    for i in 0..n {
        let (zone, down, mut dwell) = out[i];
        if let Some(&(_, next, _)) = out.get(i + 1) {
            let to_next = next - down;
            if rng.unit() < who.rollover {
                dwell = dwell.max(to_next + lognormal(&mut rng, 30.0, 0.4));
            } else if dwell >= to_next {
                dwell = (to_next * 0.8).max(10.0);
            }
        }
        keys.push(Key {
            zone,
            down,
            // Under the stuck-key limit, with room for rounding.
            up: down + dwell.min(features::LONGEST_DWELL - 100.0),
        });
    }
    keys
}

/// The windows a typist's keys make, fed in the order they are released.
fn typing_windows(who: Typist, windows: usize, seed: u64) -> Vec<Vec<f64>> {
    let mut ks = keys(who, windows * 24 + 30, seed, 1000.0);
    ks.sort_by(|a, b| a.up.total_cmp(&b.up));
    let mut buf = TypingBuffer::default();
    let mut out = Vec::new();
    for k in ks {
        buf.push(k, &mut out);
    }
    out.into_iter().map(|w| w.to_vec()).take(windows).collect()
}

/// A simulated pointer user.
#[derive(Clone, Copy)]
struct Mouser {
    speed: f64,
    straight: f64,
    click: f64,
}

const OWNER_P: Mouser = Mouser {
    speed: 0.9,
    straight: 0.91,
    click: 90.0,
};
const HUNTER_P: Mouser = Mouser {
    speed: 0.45,
    straight: 0.76,
    click: 150.0,
};
const GAMER_P: Mouser = Mouser {
    speed: 1.6,
    straight: 0.84,
    click: 60.0,
};

/// `n` strokes of pointer events as the shell sends them (steps of at
/// least 0.002 of the diagonal, about 60 a second), from `t0` ms.
fn pointer_events(who: Mouser, strokes: usize, seed: u64, t0: f64) -> Vec<Pointer> {
    let mut rng = SplitMix64::new(seed);
    let mut out = Vec::new();
    let mut t = t0;
    let bulge = (4.0 * (1.0 / who.straight - 1.0)).sqrt() / std::f64::consts::PI;
    for _ in 0..strokes {
        let dist = 0.08 + 0.27 * rng.unit();
        let dur = (dist / who.speed * 1000.0 * (0.15 * rng.gauss()).exp()).clamp(60.0, 3500.0);
        let angle = std::f64::consts::TAU * rng.unit();
        let (ux, uy) = (angle.cos(), angle.sin());
        let side = if rng.unit() < 0.5 { 1.0 } else { -1.0 };
        let at = |tau: f64| {
            let s = dist * (10.0 * tau.powi(3) - 15.0 * tau.powi(4) + 6.0 * tau.powi(5));
            let off = side * bulge * dist * (std::f64::consts::PI * tau).sin();
            (ux * s - uy * off, uy * s + ux * off)
        };
        let (mut lx, mut ly) = (0.0, 0.0);
        let mut k = 0.0;
        loop {
            k += 16.7 + 2.0 * rng.gauss();
            if k >= dur {
                break;
            }
            let (x, y) = at(k / dur);
            let (x, y) = (x + 0.0012 * rng.gauss(), y + 0.0012 * rng.gauss());
            let (dx, dy) = (x - lx, y - ly);
            if dx.hypot(dy) >= features::MIN_STEP {
                out.push(Pointer::Move { dx, dy, t: t + k });
                lx = x;
                ly = y;
            }
        }
        t += k;
        if rng.unit() < 0.5 {
            let down = t + lognormal(&mut rng, 120.0, 0.3);
            let up = down + lognormal(&mut rng, who.click, 0.25);
            out.push(Pointer::Down { t: down });
            out.push(Pointer::Up { t: up });
            t = up;
        }
        t += lognormal(&mut rng, 350.0, 0.4).max(160.0);
    }
    out
}

fn pointer_windows(who: Mouser, windows: usize, seed: u64) -> Vec<Vec<f64>> {
    let mut buf = PointerBuffer::default();
    let mut out = Vec::new();
    for e in pointer_events(who, windows * 14 + 20, seed, 500.0) {
        buf.push(e, &mut out);
    }
    out.into_iter().map(|w| w.to_vec()).take(windows).collect()
}

/// A state with one trained model, as zenithd would hold it.
fn state_with(m: Modality, train: &[Vec<f64>]) -> State {
    let mut s = State::blank(PathBuf::from("/nonexistent/behaviour.json"));
    s.enabled = true;
    let mut c = Cluster::new(1, m.label(0));
    for w in train {
        c.take(w.clone());
    }
    c.model = Model::train(&c.windows, m.spec(), m.seed(1));
    s.side_mut(m).clusters.push(c);
    s
}

/// Windows until a lock (from full trust), or `None` when none came.
fn windows_to(s: &mut State, m: Modality, ws: &[Vec<f64>], what: &str) -> Option<usize> {
    s.fresh_trust();
    s.grace = 0;
    for (i, w) in ws.iter().enumerate() {
        let lock = s.window(m, w.clone(), true);
        let hit = match what {
            "lock" => lock,
            _ => s.banner,
        };
        if hit {
            return Some(i + 1);
        }
    }
    None
}

fn median_score(md: &Model, ws: &[Vec<f64>]) -> f64 {
    features::median(&ws.iter().map(|w| md.score(w)).collect::<Vec<_>>())
}

#[test]
fn simulated_typists_are_told_apart() {
    let owner = typing_windows(OWNER, 100, 11);
    assert_eq!(owner.len(), 100);
    let (train, held) = owner.split_at(60);
    let mut s = state_with(Modality::Typing, train);
    let md = s.typing.clusters[0]
        .model
        .clone()
        .expect("a model from 60 windows");
    let own = median_score(&md, held);
    let mut st = state_with(Modality::Typing, train);
    let own_locks = windows_to(&mut st, Modality::Typing, held, "lock");
    let hunter = typing_windows(HUNTER, 40, 21);
    let gamer = typing_windows(GAMER, 40, 31);
    let subtle = typing_windows(SUBTLE, 40, 41);
    let a = windows_to(&mut s, Modality::Typing, &hunter, "lock");
    let b = windows_to(&mut s, Modality::Typing, &gamer, "lock");
    let c_banner = windows_to(&mut s, Modality::Typing, &subtle, "banner");
    let c_lock = windows_to(&mut s, Modality::Typing, &subtle, "lock");
    let c_med = median_score(&md, &subtle);
    println!(
        "typing (simulated): model {:?}, check distance {:?} neural {:?}; owner held-out median {own:.3}, \
         owner locks {own_locks:?}; hunt-and-peck locks at {a:?}, gamer at {b:?}; \
         subtle median {c_med:.3}, banner at {c_banner:?}, lock at {c_lock:?}",
        md.kind, md.auroc_maha, md.auroc_ae
    );
    assert!(own >= 0.75, "owner median {own}");
    assert_eq!(own_locks, None, "the owner was locked out");
    assert!(a.is_some_and(|n| n <= 10), "hunt-and-peck: {a:?}");
    assert!(b.is_some_and(|n| n <= 10), "gamer: {b:?}");
    // Someone who types much like the owner is not told apart in 24-key
    // windows (the honest limit, printed above); they only score lower.
    assert!(
        c_med < own,
        "subtle median {c_med} against the owner's {own}"
    );
}

#[test]
fn a_mouse_only_stranger_is_caught() {
    let owner = pointer_windows(OWNER_P, 80, 51);
    assert_eq!(owner.len(), 80);
    let (train, held) = owner.split_at(40);
    let mut s = state_with(Modality::Pointer, train);
    let md = s.pointer.clusters[0]
        .model
        .clone()
        .expect("a pointer model");
    let own = median_score(&md, held);
    let mut st = state_with(Modality::Pointer, train);
    let own_locks = windows_to(&mut st, Modality::Pointer, held, "lock");
    let a = windows_to(
        &mut s,
        Modality::Pointer,
        &pointer_windows(HUNTER_P, 40, 61),
        "lock",
    );
    let b = windows_to(
        &mut s,
        Modality::Pointer,
        &pointer_windows(GAMER_P, 40, 71),
        "lock",
    );
    println!(
        "pointer (simulated): model {:?}; owner held-out median {own:.3}, owner locks {own_locks:?}; \
         slow mouser locks at {a:?}, fast at {b:?}",
        md.kind
    );
    assert!(own >= 0.75, "owner median {own}");
    assert_eq!(own_locks, None);
    assert!(a.is_some_and(|n| n <= 10), "slow: {a:?}");
    assert!(b.is_some_and(|n| n <= 10), "fast: {b:?}");
}

#[test]
fn the_hour_of_the_day_changes_nothing() {
    // The same typing and pointing, its clock read at 03:00 and at 14:00.
    // Times are kept to an eighth of a millisecond (the shell sends tenths),
    // so moving them by whole hours is exact and only the hour changes.
    let eighth = |t: f64| (t * 8.0).round() / 8.0;
    let three = 3.0 * 3600.0 * 1000.0;
    let mut base_keys = keys(OWNER, 24 * 40 + 30, 5, three);
    for k in &mut base_keys {
        (k.down, k.up) = (eighth(k.down), eighth(k.up));
    }
    base_keys.sort_by(|a, b| a.up.total_cmp(&b.up));
    let base_moves: Vec<Pointer> = pointer_events(OWNER_P, 30 * 14, 6, three)
        .into_iter()
        .map(|p| match p {
            Pointer::Move { dx, dy, t } => Pointer::Move {
                dx,
                dy,
                t: eighth(t),
            },
            Pointer::Down { t } => Pointer::Down { t: eighth(t) },
            Pointer::Up { t } => Pointer::Up { t: eighth(t) },
        })
        .collect();
    let run = |shift: f64| {
        let mut tb = TypingBuffer::default();
        let mut tw = Vec::new();
        for k in &base_keys {
            tb.push(
                Key {
                    zone: k.zone,
                    down: k.down + shift,
                    up: k.up + shift,
                },
                &mut tw,
            );
        }
        let mut pb = PointerBuffer::default();
        let mut pw = Vec::new();
        for p in &base_moves {
            let moved = match *p {
                Pointer::Move { dx, dy, t } => Pointer::Move {
                    dx,
                    dy,
                    t: t + shift,
                },
                Pointer::Down { t } => Pointer::Down { t: t + shift },
                Pointer::Up { t } => Pointer::Up { t: t + shift },
            };
            pb.push(moved, &mut pw);
        }
        let tw: Vec<Vec<f64>> = tw.into_iter().map(|w| w.to_vec()).collect();
        let pw: Vec<Vec<f64>> = pw.into_iter().map(|w| w.to_vec()).collect();
        let tm = Model::train(&tw[..30], &TYPING, 1).unwrap();
        let pm = Model::train(&pw[..20], &POINTER, 2).unwrap();
        let scores: Vec<f64> = tw[30..]
            .iter()
            .map(|w| tm.score(w))
            .chain(pw[20..].iter().map(|w| pm.score(w)))
            .collect();
        (tw, pw, scores)
    };
    let (a, b) = (run(0.0), run(11.0 * 3600.0 * 1000.0));
    assert!(
        a.0.len() >= 40 && a.1.len() >= 25,
        "{} {}",
        a.0.len(),
        a.1.len()
    );
    // Bit for bit the same numbers, models and scores.
    let bits = |v: &[Vec<f64>]| -> Vec<u64> { v.iter().flatten().map(|x| x.to_bits()).collect() };
    assert_eq!(bits(&a.0), bits(&b.0));
    assert_eq!(bits(&a.1), bits(&b.1));
    assert_eq!(
        a.2.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
        b.2.iter().map(|x| x.to_bits()).collect::<Vec<_>>()
    );
}

#[test]
fn quantiles_and_spreads_follow_the_formulas() {
    let v = [3.0, 1.0, 4.0, 1.0, 5.0];
    assert_eq!(features::median(&v), 3.0);
    assert_eq!(features::quantile(&features::sorted(&v), 0.25), 1.0);
    assert_eq!(features::iqr(&v), 3.0);
    assert_eq!(features::mad(&v), 2.0);
    assert_eq!(features::quantile(&[], 0.5), 0.0);
    // The score map's reference points (on squared distances).
    let c = Calib {
        med: 1.0,
        spread: 1.0,
    };
    assert!((c.score(1.0) - 0.953).abs() < 0.01);
    assert!((c.score(3.5f64.sqrt()) - 0.5).abs() < 1e-9);
    assert!(c.score(6f64.sqrt()) < 0.05);
    assert_eq!(model::auroc(&[1.0, 2.0], &[3.0, 2.0]), 0.875);
}

#[test]
fn ten_windows_score_and_nine_only_learn() {
    let owner = typing_windows(OWNER, 30, 81);
    assert!(Model::train(&owner[..9], &TYPING, 1).is_none());
    // A column that never moves (no backspace at all) still gives a sound model.
    let mut flat: Vec<Vec<f64>> = owner[..10].to_vec();
    for w in &mut flat {
        w[20] = 0.0;
        w[5] = w[0];
    }
    let md = Model::train(&flat, &TYPING, 1).expect("ten windows make a model");
    assert_eq!(md.kind, Kind::Maha);
    for w in &owner[10..] {
        let s = md.score(w);
        assert!(s.is_finite() && (0.0..=1.0).contains(&s));
    }
    // Ten copies of one window: nothing to spread, still finite.
    let same = vec![owner[0].clone(); 10];
    let md = Model::train(&same, &TYPING, 1).unwrap();
    assert!(md.score(&owner[1]).is_finite());
    let z = vec![vec![0.0; 24]; 10];
    assert!(Maha::fit(&z, 24).distance(&[1.0; 24]).is_finite());
}

#[test]
fn the_split_is_by_age_never_shuffled() {
    let owner = typing_windows(OWNER, 40, 91);
    let md = Model::train(&owner, &TYPING, 1).unwrap();
    assert_eq!(model::held_out(40), 8);
    assert_eq!(model::held_out(29), 0);
    // The newest eight are held back, in order.
    let (train, val) = model::split(&owner);
    assert_eq!(train, &owner[..32]);
    assert_eq!(val, &owner[32..]);
    assert!(md.auroc_maha.is_some() && md.ae.is_some());
    // The autoencoder is the size the design says: 24-8-24 and 16-6-16.
    assert_eq!(md.ae.as_ref().unwrap().weights(), 416);
    let pw = pointer_windows(OWNER_P, 30, 92);
    let pm = Model::train(&pw, &POINTER, 2).unwrap();
    assert_eq!(pm.ae.as_ref().unwrap().weights(), 214);
}

#[test]
fn models_are_the_same_every_time() {
    let owner = typing_windows(OWNER, 40, 93);
    let a = Model::train(&owner, &TYPING, 7).unwrap();
    let b = Model::train(&owner, &TYPING, 7).unwrap();
    let probe = typing_windows(HUNTER, 3, 94);
    for w in &probe {
        assert_eq!(a.score(w).to_bits(), b.score(w).to_bits());
    }
}

fn key(zone: u8, down: f64, dwell: f64) -> Key {
    Key {
        zone,
        down,
        up: down + dwell,
    }
}

#[test]
fn overlapping_keys_across_a_window_edge_are_kept() {
    let mut buf = TypingBuffer::default();
    let mut out = Vec::new();
    // 25 keys 150 ms apart; key 23 stays down past key 24's release.
    let mut ks: Vec<Key> = (0..26)
        .map(|i| key((i % 2) as u8, 1000.0 + 150.0 * i as f64, 80.0))
        .collect();
    ks[23].up = ks[24].up + 40.0;
    let mut by_up = ks.clone();
    by_up.sort_by(|a, b| a.up.total_cmp(&b.up));
    for k in by_up {
        buf.push(k, &mut out);
    }
    assert_eq!(out.len(), 1, "one window once two more keys came");
    assert_eq!(buf.waiting(), 2);
    // A late key from that window is dropped alone; the next window goes on.
    buf.push(key(0, ks[20].down + 1.0, 90.0), &mut out);
    assert_eq!(buf.waiting(), 2);
}

#[test]
fn gaps_and_boundaries_drop_half_windows() {
    let mut buf = TypingBuffer::default();
    let mut out = Vec::new();
    for i in 0..20 {
        buf.push(key(0, 1000.0 + 150.0 * i as f64, 80.0), &mut out);
    }
    // Over 30 s with nothing pressed: the 20 keys go, nothing is sent.
    buf.push(key(1, 40_000.0, 80.0), &mut out);
    assert_eq!((out.len(), buf.waiting()), (0, 1));
    buf.boundary(&mut out);
    assert_eq!(buf.waiting(), 0);
    // Fewer than 12 steady steps in a window: no window.
    let slow: Vec<Key> = (0..26)
        .map(|i| key(0, 1000.0 + 2500.0 * i as f64, 80.0))
        .collect();
    for k in slow {
        buf.push(k, &mut out);
    }
    assert!(out.is_empty());
    // The pointer: a minute's gap or a blur drops the strokes so far.
    let mut pb = PointerBuffer::default();
    let mut pw = Vec::new();
    for e in pointer_events(OWNER_P, 5, 3, 0.0) {
        pb.push(e, &mut pw);
    }
    pb.push(
        Pointer::Move {
            dx: 0.01,
            dy: 0.0,
            t: 1e9,
        },
        &mut pw,
    );
    assert_eq!(pb.waiting(), 0);
    for e in pointer_events(OWNER_P, 5, 4, 2e9) {
        pb.push(e, &mut pw);
    }
    assert!(pb.waiting() > 0);
    pb.boundary();
    assert_eq!(pb.waiting(), 0);
    assert!(pw.is_empty());
}

fn batch(seq: u64, sid: &str, events: Vec<Value>) -> Value {
    json::obj([
        ("seq", Value::from(seq)),
        ("sid", Value::from(sid)),
        ("events", Value::Arr(events)),
    ])
}

fn key_event(k: &Key) -> Value {
    json::obj([
        ("k", Value::from("k")),
        ("z", Value::from(u64::from(k.zone))),
        ("d", Value::Num(k.down)),
        ("u", Value::Num(k.up)),
    ])
}

fn pointer_event(p: &Pointer) -> Value {
    match *p {
        Pointer::Move { dx, dy, t } => json::obj([
            ("k", Value::from("p")),
            ("a", Value::from("m")),
            ("dx", Value::Num(dx)),
            ("dy", Value::Num(dy)),
            ("t", Value::Num(t)),
        ]),
        Pointer::Down { t } | Pointer::Up { t } => json::obj([
            ("k", Value::from("p")),
            (
                "a",
                Value::from(if matches!(p, Pointer::Down { .. }) {
                    "d"
                } else {
                    "u"
                }),
            ),
            ("t", Value::Num(t)),
        ]),
    }
}

#[test]
fn batches_are_checked_strictly() {
    let ok = batch(1, "tab-1", vec![key_event(&key(0, 10.0, 80.0))]);
    assert!(parse_batch(&ok).is_ok());
    let bad = |v: Value| parse_batch(&v).is_err();
    let with = |k: &str, x: Value| {
        let mut e = key_event(&key(0, 10.0, 80.0));
        e.set(k, x);
        batch(1, "t", vec![e])
    };
    assert!(bad(with("key", Value::from("a"))), "a key name");
    assert!(bad(with("code", Value::from("KeyA"))), "a key code");
    assert!(bad(with("z", Value::from(6u64))), "zone 6");
    assert!(bad(with("u", Value::Num(5.0))), "up before down");
    assert!(bad(with("u", Value::Num(2000.0))), "a stuck key");
    let mut top = ok.clone();
    top.set("x", Value::Num(1.0));
    assert!(bad(top), "an unknown top field");
    assert!(bad(batch(1, "bad sid!", vec![])), "a bad sid");
    assert!(bad(batch(1, &"x".repeat(25), vec![])), "a long sid");
    let many: Vec<Value> = (0..65)
        .map(|i| key_event(&key(0, i as f64 * 200.0, 80.0)))
        .collect();
    assert!(bad(batch(1, "t", many)), "65 events");
    let mv = |dx: f64| {
        batch(
            1,
            "t",
            vec![pointer_event(&Pointer::Move {
                dx,
                dy: 0.0,
                t: 5.0,
            })],
        )
    };
    assert!(!bad(mv(0.5)));
    assert!(bad(mv(2.5)), "a step past the window");
    let mut pos = pointer_event(&Pointer::Move {
        dx: 0.1,
        dy: 0.0,
        t: 5.0,
    });
    pos.set("x", Value::Num(640.0));
    assert!(bad(batch(1, "t", vec![pos])), "a position");
    let b = |r: &str| {
        batch(
            1,
            "t",
            vec![json::obj([("k", Value::from("b")), ("r", Value::from(r))])],
        )
    };
    assert!(!bad(b("paste")));
    assert!(bad(b("reload")));
    assert!(bad(batch(
        1,
        "t",
        vec![json::obj([("k", Value::from("q"))])]
    )));
}

/// Sends events in batches of at most 64, as the shell does.
fn send(b: &Behaviour, sid: &str, seq: &mut u64, events: Vec<Value>) -> Vec<Outcome> {
    let mut outs = Vec::new();
    for chunk in events.chunks(MAX_EVENTS) {
        *seq += 1;
        outs.push(
            b.batch(&batch(*seq, sid, chunk.to_vec()), true)
                .expect("a batch"),
        );
    }
    outs
}

pub(crate) fn typed(who: Typist, windows: usize, seed: u64, t0: f64) -> Vec<Value> {
    let mut ks = keys(who, windows * 24 + 2, seed, t0);
    ks.sort_by(|a, b| a.up.total_cmp(&b.up));
    ks.iter().map(key_event).collect()
}

fn on(b: &Behaviour) {
    b.settings(&json::obj([("enabled", Value::Bool(true))]), true)
        .expect("turned on");
}

#[test]
fn the_owner_stays_and_a_stranger_is_locked_out_end_to_end() {
    let home = Home::new();
    let (b, note) = Behaviour::load(&home.0, true);
    assert!(note.is_none());
    on(&b);
    let mut seq = 0;
    // In batches that let each model finish, so how many windows are kept never hangs
    // on how fast the background training runs (it failed under load at 60 in one go).
    let mut outs = Vec::new();
    for k in 0..6 {
        let t0 = 1000.0 + k as f64 * 1e6;
        outs.extend(send(&b, "tab", &mut seq, typed(OWNER, 10, 101 + k, t0)));
        b.settle();
    }
    assert!(
        outs.iter().all(|o| !o.lock),
        "the owner was locked out while learning"
    );
    let st = b.status(true);
    assert_eq!(st.str_of("stage"), Some("active"));
    let typing = st.get("typing").unwrap();
    assert!(typing.get("windows").and_then(Value::as_f64).unwrap() >= 55.0);
    assert!(!typing.get("traits").unwrap().as_array().unwrap().is_empty());
    // The owner keeps typing: no lock, trust stays up.
    let outs = send(&b, "tab", &mut seq, typed(OWNER, 20, 102, 1e7));
    assert!(outs.iter().all(|o| !o.lock));
    assert!(b.status(true).get("trust").and_then(Value::as_f64).unwrap() >= 0.65);
    // Someone else takes over: careful actions want the passcode, then a lock.
    let mut locked_after = None;
    let mut careful_seen = false;
    for (i, chunk) in typed(HUNTER, 12, 103, 2e7).chunks(24).enumerate() {
        let outs = send(&b, "tab", &mut seq, chunk.to_vec());
        let careful_now = b.careful();
        careful_seen |= careful_now;
        if careful_now {
            let pause = b.settings(&json::obj([("paused", Value::Bool(true))]), true);
            assert_eq!(pause.unwrap_err().0, 428, "pausing past the careful gate");
            assert_eq!(b.reset(true).unwrap_err().0, 428);
            assert_eq!(b.delete(true).unwrap_err().0, 428);
        }
        if outs.iter().any(|o| o.lock) {
            locked_after = Some(i + 1);
            break;
        }
    }
    assert!(careful_seen);
    assert!(
        locked_after.is_some_and(|n| n <= 9),
        "locked after {locked_after:?}"
    );
    // The passcode unlocks; the prompt offers to learn the windows from before.
    b.on_unlock(true);
    let st = b.status(true);
    assert_eq!(st.get("postLockPrompt"), Some(&Value::Bool(true)));
    assert_eq!(st.get("trust").and_then(Value::as_f64), Some(1.0));
    b.dismiss(true);
    assert_eq!(
        b.status(true).get("postLockPrompt"),
        Some(&Value::Bool(false))
    );
    // Nothing but numbers is on disk: no key, code, character or time.
    b.confirmed(false, true);
    b.settings(&json::obj([("paused", Value::Bool(true))]), true)
        .unwrap();
    let text = fs::read_to_string(file(&home.0)).unwrap();
    let keys_on_disk: Vec<&str> = text.split('"').skip(1).step_by(2).collect();
    for k in keys_on_disk {
        assert!(
            [
                "version",
                "enabled",
                "paused",
                "typing",
                "pointer",
                "nextId",
                "clusters",
                "id",
                "label",
                "accepted",
                "windows",
                "Main keyboard",
                "Main pointer"
            ]
            .contains(&k),
            "{k:?} on disk"
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(file(&home.0)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // Paused: batches are refused.
    assert_eq!(
        b.batch(&batch(999, "tab", vec![]), true).err().unwrap().0,
        409
    );
}

#[test]
fn test_mode_never_locks_or_learns() {
    let home = Home::new();
    let (b, _) = Behaviour::load(&home.0, true);
    on(&b);
    let mut seq = 0;
    send(&b, "t", &mut seq, typed(OWNER, 40, 111, 1000.0));
    b.settle();
    let before = b
        .status(true)
        .get("typing")
        .unwrap()
        .get("windows")
        .cloned();
    // Test mode is a careful step: after an odd window the owner may be asked
    // for the passcode first (what the check does on the right one).
    let start = json::obj([("testMode", Value::Bool(true))]);
    if b.settings(&start, true).is_err() {
        b.confirmed(false, true);
        b.settings(&start, true).unwrap();
    }
    // Up to 30 windows: when it says it would lock depends on which model the background
    // training had in place; that it never locks or learns does not.
    for chunk in typed(HUNTER, 30, 112, 1e7).chunks(24) {
        let outs = send(&b, "t", &mut seq, chunk.to_vec());
        assert!(outs.iter().all(|o| !o.lock), "Test mode locked");
        if b.status(true).get("testWouldLock") == Some(&Value::Bool(true)) {
            break;
        }
    }
    let st = b.status(true);
    assert_eq!(st.str_of("stage"), Some("test"));
    assert_eq!(st.get("testWouldLock"), Some(&Value::Bool(true)));
    assert_eq!(st.get("typing").unwrap().get("windows").cloned(), before);
    // Ending it: trust is full again.
    b.settings(&json::obj([("testMode", Value::Bool(false))]), true)
        .unwrap();
    let st = b.status(true);
    assert_eq!(st.get("trust").and_then(Value::as_f64), Some(1.0));
    assert_eq!(st.get("testWouldLock"), Some(&Value::Bool(false)));
}

#[test]
fn that_was_me_teaches_a_second_keyboard() {
    let home = Home::new();
    let (b, _) = Behaviour::load(&home.0, true);
    on(&b);
    let mut seq = 0;
    // Settled batch by batch, so which windows are learnt never hangs on the trainer's timing.
    for chunk in typed(OWNER, 40, 121, 1000.0).chunks(MAX_EVENTS) {
        send(&b, "t", &mut seq, chunk.to_vec());
        b.settle();
    }
    // On another keyboard the owner types like someone else.
    // Three windows: low enough for the banner's "That was me", short of a lock.
    let outs = send(&b, "t", &mut seq, typed(HUNTER, 3, 122, 1e7));
    assert!(outs.iter().all(|o| !o.lock));
    let st = b.confirmed(true, true);
    let clusters = st
        .get("typing")
        .unwrap()
        .get("clusters")
        .unwrap()
        .as_array()
        .unwrap()
        .to_vec();
    assert_eq!(clusters.len(), 2);
    assert_eq!(clusters[1].str_of("label"), Some("Keyboard 2"));
    assert_eq!(clusters[1].get("learning"), Some(&Value::Bool(true)));
    // The new keyboard fills without a lock, then scores as the owner.
    let outs = send(&b, "t", &mut seq, typed(HUNTER, 12, 123, 2e7));
    assert!(outs.iter().all(|o| !o.lock));
    // Ready at once (its tenth window made its model), not once the trainer gets to it.
    let st = b.status(true);
    let c2 = &st
        .get("typing")
        .unwrap()
        .get("clusters")
        .unwrap()
        .as_array()
        .unwrap()[1];
    assert_eq!(c2.get("ready"), Some(&Value::Bool(true)));
    let outs = send(&b, "t", &mut seq, typed(HUNTER, 10, 124, 3e7));
    assert!(outs.iter().all(|o| !o.lock), "the second keyboard locked");
    let score = b
        .status(true)
        .get("lastScore")
        .and_then(Value::as_f64)
        .unwrap();
    println!("second keyboard (simulated): last window score {score}");
    assert!(score >= 0.5, "second keyboard scored {score}");
    // Removing it is refused for the main one, allowed for the second.
    let rm = |id: u64| {
        b.remove(
            &json::obj([("modality", Value::from("typing")), ("id", Value::from(id))]),
            true,
        )
    };
    assert_eq!(rm(1).unwrap_err().0, 409);
    let id2 = c2.get("id").and_then(Value::as_f64).unwrap() as u64;
    assert!(rm(id2).is_ok());
}

#[test]
fn a_reset_or_delete_during_training_brings_nothing_back() {
    let home = Home::new();
    let (b, _) = Behaviour::load(&home.0, true);
    on(&b);
    {
        let mut s = b.hold();
        let ws = typing_windows(OWNER, 500, 131);
        let mut c = Cluster::new(1, "Main keyboard".into());
        for w in ws {
            c.take(w);
        }
        c.needs_train = true;
        s.typing.next_id = 2;
        s.typing.clusters.push(c);
    }
    b.kick();
    b.confirmed(false, true);
    let st = b.delete(true).unwrap();
    b.settle();
    assert_eq!(st.str_of("stage"), Some("off"));
    let s = b.hold();
    assert!(s.typing.clusters.is_empty());
    assert!(!file(&home.0).exists(), "the file came back");
    drop(s);
    // The same with a reset: on, nothing learnt, no model.
    on(&b);
    {
        let mut s = b.hold();
        let mut c = Cluster::new(5, "Main keyboard".into());
        for w in typing_windows(OWNER, 200, 132) {
            c.take(w);
        }
        s.typing.next_id = 6;
        s.typing.clusters.push(c);
    }
    b.kick();
    b.confirmed(false, true);
    b.reset(true).unwrap();
    b.settle();
    assert!(b.hold().typing.clusters.is_empty());
    let text = fs::read_to_string(file(&home.0)).unwrap();
    assert!(!text.contains("Main keyboard"), "{text}");
}

#[test]
fn a_damaged_file_turns_behaviour_off_and_is_set_aside() {
    let home = Home::new();
    let f = file(&home.0);
    fs::create_dir_all(f.parent().unwrap()).unwrap();
    fs::write(&f, "{not json").unwrap();
    let (b, note) = Behaviour::load(&home.0, true);
    assert!(note.unwrap().contains("set aside"));
    let st = b.status(true);
    assert_eq!(st.str_of("stage"), Some("damaged"));
    assert_eq!(st.get("enabled"), Some(&Value::Bool(false)));
    assert_eq!(st.get("damaged").unwrap().as_array().unwrap().len(), 1);
    assert!(!f.exists());
    // Turning it on starts fresh; Delete removes the damaged copy too.
    on(&b);
    assert_eq!(b.status(true).str_of("stage"), Some("learning"));
    b.confirmed(false, true);
    b.delete(true).unwrap();
    assert!(b
        .status(true)
        .get("damaged")
        .unwrap()
        .as_array()
        .unwrap()
        .is_empty());
    // A symbolic link is never followed.
    #[cfg(unix)]
    {
        let elsewhere = home.0.join("elsewhere.json");
        fs::write(&elsewhere, "{}").unwrap();
        std::os::unix::fs::symlink(&elsewhere, &f).unwrap();
        let (b, note) = Behaviour::load(&home.0, true);
        assert!(note.unwrap().contains("symbolic link"));
        assert_eq!(b.status(true).str_of("stage"), Some("damaged"));
        assert!(elsewhere.exists());
    }
}

#[test]
fn no_passcode_means_off() {
    let home = Home::new();
    let (b, _) = Behaviour::load(&home.0, true);
    on(&b);
    drop(b);
    let (b, _) = Behaviour::load(&home.0, false);
    assert!(!b.enabled(), "on without a passcode");
    let refused = b.settings(&json::obj([("enabled", Value::Bool(true))]), false);
    assert_eq!(refused.unwrap_err().0, 409);
    // Removing the passcode turns it off.
    let (b, _) = Behaviour::load(&home.0, true);
    on(&b);
    b.passcode_removed();
    assert!(!b.enabled());
    assert_eq!(b.batch(&batch(1, "t", vec![]), true).err().unwrap().0, 403);
}

#[test]
fn saved_windows_rebuild_the_same_model() {
    let home = Home::new();
    let (b, _) = Behaviour::load(&home.0, true);
    on(&b);
    let mut seq = 0;
    send(&b, "t", &mut seq, typed(OWNER, 35, 141, 1000.0));
    b.settle();
    // Force the save the minute would bring.
    b.settings(&json::obj([("paused", Value::Bool(false))]), true)
        .unwrap();
    let before = b.status(true).get("typing").cloned();
    drop(b);
    let (b, _) = Behaviour::load(&home.0, true);
    b.settle();
    let after = b.status(true).get("typing").cloned();
    assert_eq!(
        before.as_ref().and_then(|t| t.get("windows")).cloned(),
        after.as_ref().and_then(|t| t.get("windows")).cloned()
    );
    assert_eq!(after.unwrap().str_of("stage"), Some("active"));
}

#[test]
fn two_pages_keep_their_own_windows() {
    let home = Home::new();
    let (b, _) = Behaviour::load(&home.0, true);
    on(&b);
    let a = typed(OWNER, 3, 151, 1000.0);
    let c = typed(OWNER, 3, 152, 1000.0);
    let (mut sa, mut sc) = (0, 0);
    for (x, y) in a.chunks(16).zip(c.chunks(16)) {
        send(&b, "page-a", &mut sa, x.to_vec());
        send(&b, "page-c", &mut sc, y.to_vec());
    }
    // A page whose clock went back (a reload) does not spoil the other.
    send(&b, "page-a", &mut sa, typed(OWNER, 1, 153, 10.0));
    let windows = b
        .status(true)
        .get("typing")
        .unwrap()
        .get("windows")
        .and_then(Value::as_f64);
    assert!(windows.unwrap() >= 5.0, "{windows:?}");
    // A batch sent twice counts once.
    let before = b.hold().typing.clusters[0].windows.len();
    let again = batch(sa, "page-a", typed(OWNER, 2, 154, 5e6)[..48].to_vec());
    b.batch(&again, true).unwrap();
    b.batch(&again, true).unwrap();
    assert_eq!(b.hold().typing.clusters[0].windows.len(), before);
}

#[test]
fn within_budget() {
    let home = Home::new();
    let (b, _) = Behaviour::load(&home.0, true);
    on(&b);
    let mut seq = 0;
    send(&b, "t", &mut seq, typed(OWNER, 40, 161, 1000.0));
    b.settle();
    let events = typed(OWNER, 3, 162, 1e7);
    let t = Instant::now();
    seq += 1;
    b.batch(&batch(seq, "t", events[..64].to_vec()), true)
        .unwrap();
    let batch_ms = t.elapsed().as_secs_f64() * 1000.0;
    let tw = typing_windows(OWNER, 500, 163);
    let pw = pointer_windows(OWNER_P, 500, 164);
    let t = Instant::now();
    let tm = Model::train(&tw, &TYPING, 1).unwrap();
    let pm = Model::train(&pw, &POINTER, 2).unwrap();
    let train_ms = t.elapsed().as_secs_f64() * 1000.0;
    let release = !cfg!(debug_assertions);
    println!(
        "budget ({}): a 64-event batch {batch_ms:.2} ms; training 500 + 500 windows {train_ms:.0} ms \
         (typing {:?}, pointer {:?})",
        if release { "release" } else { "debug" },
        tm.kind,
        pm.kind
    );
    if release {
        assert!(batch_ms < 2.0 && train_ms < 300.0);
    } else {
        assert!(batch_ms < 20.0 && train_ms < 20_000.0);
    }
    assert_eq!(POINTER_D, 16);
    assert_eq!(TYPING_D, 24);
}

/// What the trainer does, at once (for a bare State).
fn train_now(s: &mut State) {
    for j in s.take_jobs() {
        let made = Model::train(&j.windows, j.m.spec(), j.m.seed(j.id));
        if let (Some(md), Some(c)) = (
            made,
            s.side_mut(j.m).clusters.iter_mut().find(|c| c.id == j.id),
        ) {
            c.model = Some(md);
            c.trained_at = j.accepted;
        }
    }
}

#[test]
fn young_models_do_not_turn_on_the_owner() {
    // A model from its first 10 windows scores from the 11th; its spread,
    // measured on so few, is widened until 30 (simulated typists).
    for seed in [101u64, 111, 121, 141] {
        let ws = typing_windows(OWNER, 40, seed);
        let md = Model::distance(&ws[..10], &TYPING).unwrap();
        let owner = median_score(&md, &ws[10..40]);
        let hunter = median_score(&md, &typing_windows(HUNTER, 20, seed + 1));
        println!("young model (simulated), seed {seed}: owner median {owner:.2}, hunt and peck {hunter:.2}");
        assert!(
            owner >= 0.80 && hunter <= 0.40,
            "seed {seed}: owner {owner:.2}, hunt and peck {hunter:.2}"
        );
    }
}

#[test]
fn a_long_day_of_the_owner_never_locks() {
    // 150 windows of the owner from the first, through the rules a batch
    // meets, with the trainer keeping up: no banner, no lock.
    for seed in 171u64..=180 {
        let ws = typing_windows(OWNER, 150, seed);
        let mut s = State::blank(PathBuf::from("/nonexistent/behaviour.json"));
        s.enabled = true;
        let (mut locks, mut banners, mut scores) = (0, 0, Vec::new());
        for w in &ws {
            let before = s.calibrated();
            if s.window(Modality::Typing, w.clone(), true) {
                locks += 1;
            }
            banners += usize::from(s.banner);
            if before {
                scores.extend(s.last_score);
            }
            train_now(&mut s);
        }
        let sorted = features::sorted(&scores);
        let p5 = features::quantile(&sorted, 0.05);
        let windows = s.typing.clusters[0].windows.len();
        println!(
            "a long day (simulated), seed {seed}: {} windows scored, 5th percentile {p5:.2}, \
             lowest trust kept above the lines; {windows} windows learnt",
            scores.len()
        );
        assert_eq!((locks, banners), (0, 0), "seed {seed}");
        assert!(windows >= 100, "seed {seed}: only {windows} windows learnt");
    }
}

#[test]
fn a_restart_scores_from_the_first_window() {
    let home = Home::new();
    let (b, _) = Behaviour::load(&home.0, true);
    on(&b);
    let mut seq = 0;
    send(&b, "t", &mut seq, typed(OWNER, 35, 181, 1000.0));
    b.settle();
    // Force the save the minute would bring.
    b.settings(&json::obj([("paused", Value::Bool(false))]), true)
        .unwrap();
    let saved = b.hold().typing.clusters[0].windows.len();
    drop(b);
    let (b, _) = Behaviour::load(&home.0, true);
    // No waiting for the trainer: the distance model is there at once.
    assert_eq!(b.status(true).str_of("stage"), Some("active"));
    let mut seq = 0;
    send(&b, "t2", &mut seq, typed(HUNTER, 3, 182, 1000.0));
    let s = b.hold();
    assert_eq!(
        s.typing.clusters[0].windows.len(),
        saved,
        "a stranger's windows went in unscored"
    );
    assert!(s.trust < 1.0);
}

#[test]
fn a_batch_from_before_the_passcode_counts_once() {
    let home = Home::new();
    let (b, _) = Behaviour::load(&home.0, true);
    on(&b);
    let mut seq = 0;
    send(&b, "t", &mut seq, typed(OWNER, 30, 191, 1000.0));
    b.settle();
    let late = batch(seq + 1, "t", typed(HUNTER, 3, 192, 1e7)[..64].to_vec());
    b.batch(&late, true).unwrap();
    let st = b.confirmed(false, true);
    assert_eq!(st.get("trust").and_then(Value::as_f64), Some(1.0));
    // The same batch again (a retry from before the passcode) is not taken.
    b.batch(&late, true).unwrap();
    assert_eq!(
        b.status(true).get("trust").and_then(Value::as_f64),
        Some(1.0)
    );
}

#[test]
fn learning_a_keyboard_ends_cleanly() {
    let home = Home::new();
    let (b, _) = Behaviour::load(&home.0, true);
    on(&b);
    let mut seq = 0;
    send(&b, "t", &mut seq, typed(OWNER, 30, 201, 1000.0));
    b.settle();
    let ws = typing_windows(GAMER, 4, 202);
    let start = |b: &Behaviour, n: usize| {
        let mut s = b.hold();
        for w in &ws[..n] {
            s.typing.pending.push((Instant::now(), w.clone()));
        }
        learn_pending(&mut s);
        s.typing.clusters.len()
    };
    // Unfinished and left: it goes when its time runs out, never a slot kept forever.
    assert_eq!(start(&b, 4), 2);
    {
        let mut s = b.hold();
        assert_eq!(s.typing.clusters[1].label, "Keyboard 2");
        s.expire(Instant::now() + LEARN_FOR + Duration::from_secs(1));
        assert_eq!(s.typing.clusters.len(), 1, "an unfinished keyboard stayed");
        assert!(s.typing.learning.is_none());
    }
    // A lock ends it, and so does a pause.
    assert_eq!(start(&b, 4), 2);
    b.on_lock();
    assert_eq!(b.hold().typing.clusters.len(), 1);
    assert_eq!(start(&b, 4), 2);
    b.confirmed(false, true);
    b.settings(&json::obj([("paused", Value::Bool(true))]), true)
        .unwrap();
    assert_eq!(b.hold().typing.clusters.len(), 1);
    // One odd window on the side not asked about never starts one: here an
    // older pointer window, then the typing the person means.
    {
        let mut s = b.hold();
        let pw = pointer_windows(GAMER_P, 1, 203);
        s.pointer.pending.push((Instant::now(), pw[0].clone()));
        for w in &ws[..2] {
            s.typing.pending.push((Instant::now(), w.clone()));
        }
        learn_pending(&mut s);
        assert_eq!(s.typing.clusters.len(), 2);
        assert!(
            s.pointer.clusters.is_empty(),
            "one odd pointer window started one"
        );
    }
}

#[test]
fn new_keyboards_get_free_names() {
    let mut s = State::blank(PathBuf::from("/nonexistent/behaviour.json"));
    s.enabled = true;
    let side = s.side_mut(Modality::Typing);
    for (id, label) in [(1, "Main keyboard"), (2, "Keyboard 2"), (3, "Keyboard 3")] {
        side.clusters.push(Cluster::new(id, label.into()));
    }
    side.next_id = 4;
    side.clusters.remove(1);
    for w in typing_windows(GAMER, 3, 211) {
        side.pending.push((Instant::now(), w));
    }
    learn_pending(&mut s);
    let labels: Vec<&str> = s.typing.clusters.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["Main keyboard", "Keyboard 3", "Keyboard 2"]);
}

#[test]
fn a_refused_change_leaves_things_as_they_were() {
    let home = Home::new();
    let (b, _) = Behaviour::load(&home.0, true);
    on(&b);
    let both = json::obj([
        ("paused", Value::Bool(true)),
        ("testMode", Value::Bool(true)),
    ]);
    assert_eq!(b.settings(&both, true).unwrap_err().0, 409);
    assert_eq!(b.status(true).get("paused"), Some(&Value::Bool(false)));
    let off_and_test = json::obj([
        ("enabled", Value::Bool(false)),
        ("testMode", Value::Bool(true)),
    ]);
    assert_eq!(b.settings(&off_and_test, true).unwrap_err().0, 409);
    assert_eq!(b.status(true).get("enabled"), Some(&Value::Bool(true)));
}

#[test]
fn after_a_lock_only_what_led_to_it_is_learnt() {
    let home = Home::new();
    let (b, _) = Behaviour::load(&home.0, true);
    on(&b);
    let mut seq = 0;
    send(&b, "t", &mut seq, typed(OWNER, 40, 221, 1000.0));
    b.settle();
    let mut locked = false;
    for chunk in typed(HUNTER, 14, 222, 1e7).chunks(24) {
        if send(&b, "t", &mut seq, chunk.to_vec())
            .iter()
            .any(|o| o.lock)
        {
            locked = true;
            break;
        }
    }
    assert!(locked);
    b.on_lock();
    let at_lock = b.hold().typing.at_lock.len();
    assert!(at_lock >= 2, "{at_lock} windows set aside");
    b.on_unlock(true);
    // Someone types before the prompt is answered: that is not what gets learnt.
    send(&b, "t", &mut seq, typed(GAMER, 3, 223, 2e7));
    assert_eq!(b.hold().typing.at_lock.len(), at_lock);
    let st = b.confirmed(true, true);
    let clusters = st
        .get("typing")
        .and_then(|t| t.get("clusters"))
        .and_then(Value::as_array)
        .unwrap()
        .to_vec();
    assert_eq!(clusters.len(), 2);
    assert_eq!(
        clusters[1].get("windows").and_then(Value::as_f64),
        Some(at_lock as f64)
    );
    assert_eq!(st.get("postLockPrompt"), Some(&Value::Bool(false)));
}

#[test]
fn a_stroke_measures_only_its_own_steps() {
    // The same stroke, once with a long jump into its first move (the
    // pointer came back from outside the window): the same numbers.
    let mut moves: Vec<(f64, f64, f64)> = (0..8)
        .map(|i| (0.01, 0.002, 1000.0 + 16.0 * f64::from(i)))
        .collect();
    let a = features::stroke(&moves).unwrap();
    moves[0].0 = 0.4;
    let b = features::stroke(&moves).unwrap();
    assert!((a.v_mean - b.v_mean).abs() < 1e-9);
    assert!((a.straightness - b.straightness).abs() < 1e-9);
    assert!((a.len - 7.0 * 0.01f64.hypot(0.002)).abs() < 1e-9);
    // Two presses without a move between them: one settle, not two.
    let mut buf = PointerBuffer::default();
    let mut out = Vec::new();
    buf.push(
        Pointer::Move {
            dx: 0.01,
            dy: 0.0,
            t: 100.0,
        },
        &mut out,
    );
    buf.push(Pointer::Down { t: 200.0 }, &mut out);
    buf.push(Pointer::Up { t: 260.0 }, &mut out);
    buf.push(Pointer::Down { t: 400.0 }, &mut out);
    assert_eq!(buf.settled(), 1);
    // A clock that starts again before the first window: the old keys go.
    let mut tb = TypingBuffer::default();
    let mut tw = Vec::new();
    for i in 0..10u8 {
        tb.push(key(i % 6, 50_000.0 + 120.0 * f64::from(i), 80.0), &mut tw);
    }
    tb.push(key(0, 100.0, 80.0), &mut tw);
    assert_eq!(tb.waiting(), 1);
}

#[test]
fn simulated_people_break_every_link() {
    // Each number of a simulated person comes from another window, and two
    // numbers seldom from the same one.
    let mut rng = SplitMix64::new(7);
    for n in [2usize, 3, 6, 10, 31] {
        let p = model::derangement(n, &mut rng);
        let mut seen = p.clone();
        seen.sort_unstable();
        assert_eq!(seen, (0..n).collect::<Vec<_>>());
        assert!(p.iter().enumerate().all(|(i, &j)| i != j), "{p:?}");
    }
}

#[test]
fn learning_after_a_lock_starts_from_what_tipped_it() {
    // Asked after a lock, the side that tipped it is learnt even from one
    // low window (a young model may have liked a few of the others); one odd
    // window on the other side starts nothing.
    let mut s = State::blank(PathBuf::from("/nonexistent/behaviour.json"));
    s.enabled = true;
    s.typing
        .clusters
        .push(Cluster::new(1, Modality::Typing.label(0)));
    s.typing.next_id = 2;
    s.typing.at_lock = typing_windows(GAMER, 1, 231);
    s.pointer.at_lock = pointer_windows(GAMER_P, 1, 232);
    s.lock_side = Some(Modality::Typing);
    s.prompt_since = Some(Instant::now());
    learn_pending(&mut s);
    assert_eq!(s.typing.clusters.len(), 2);
    assert!(s.typing.learning.is_some());
    assert!(s.pointer.clusters.is_empty());
}

/// The owner trained on 30 windows (40 settled batch by batch when `settled`).
fn trained(seed: u64) -> (Home, Behaviour, u64) {
    let home = Home::new();
    let (b, _) = Behaviour::load(&home.0, true);
    on(&b);
    let mut seq = 0;
    for chunk in typed(OWNER, 40, seed, 1000.0).chunks(MAX_EVENTS) {
        send(&b, "t", &mut seq, chunk.to_vec());
        b.settle();
    }
    (home, b, seq)
}

fn set(b: &Behaviour, k: &str, v: bool) -> Result<Value, Refused> {
    b.settings(&json::obj([(k, Value::Bool(v))]), true)
}

#[test]
fn weakening_steps_always_take_the_passcode() {
    let (_home, b, _) = trained(301);
    assert!(!b.careful(), "the owner is trusted");
    // Trust is full, and still off, pause, Test mode, reset and delete each want it.
    for (k, v) in [("enabled", false), ("paused", true), ("testMode", true)] {
        assert_eq!(set(&b, k, v).unwrap_err().0, 428, "{k}");
    }
    assert_eq!(b.reset(true).unwrap_err().0, 428);
    assert_eq!(b.delete(true).unwrap_err().0, 428);
    // The passcode lets one step through, once; resuming needs none.
    b.confirmed(false, true);
    set(&b, "paused", true).unwrap();
    set(&b, "paused", false).unwrap();
    assert_eq!(
        set(&b, "paused", true).unwrap_err().0,
        428,
        "one passcode, two steps"
    );
    // A passcode given a while ago lets nothing through.
    b.confirmed(false, true);
    b.hold().vouched = Instant::now().checked_sub(VOUCH_FOR + Duration::from_secs(1));
    assert_eq!(set(&b, "paused", true).unwrap_err().0, 428);
    // A refused change leaves the passcode for the step it was given for.
    b.confirmed(false, true);
    let both = json::obj([
        ("paused", Value::Bool(true)),
        ("testMode", Value::Bool(true)),
    ]);
    assert_eq!(b.settings(&both, true).unwrap_err().0, 409);
    set(&b, "paused", true).unwrap();
    // With no passcode at all there is nothing to confirm: Delete works.
    assert!(b.delete(false).is_ok());
}

#[test]
fn a_stranger_cannot_win_trust_back_by_toggling() {
    // Code critic r2: a Test mode or Pause toggle after each window used to set
    // trust back to full, so a stranger was never locked out.
    let (_home, b, mut seq) = trained(311);
    let mut locked = None;
    for i in 0..12u64 {
        let outs = send(
            &b,
            "t",
            &mut seq,
            typed(HUNTER, 1, 312 + i, 1e7 + i as f64 * 1e5),
        );
        if outs.iter().any(|o| o.lock) {
            locked = Some(i + 1);
            break;
        }
        for (k, v) in [
            ("testMode", true),
            ("testMode", false),
            ("paused", true),
            ("paused", false),
        ] {
            let _ = set(&b, k, v);
        }
        assert!(b.hold().trust < 1.0, "trust went back to full");
    }
    println!("toggling stranger locked out after {locked:?} windows");
    assert!(
        locked.is_some(),
        "a stranger toggling Test mode and Pause was never locked out"
    );
}

#[test]
fn test_mode_ends_with_trust_where_it_was() {
    let (_home, b, mut seq) = trained(321);
    b.confirmed(false, true);
    set(&b, "testMode", true).unwrap();
    let before = b.hold().trust;
    let outs = send(&b, "t", &mut seq, typed(HUNTER, 8, 322, 1e7));
    assert!(outs.iter().all(|o| !o.lock), "Test mode locked");
    let during = b.hold().trust;
    assert!(
        during < 0.35,
        "the tester's typing should show in trust: {during}"
    );
    set(&b, "testMode", false).unwrap();
    let s = b.hold();
    assert_eq!(s.trust, before);
    assert!(!s.banner && s.lock_streak == 0 && s.warn_streak == 0);
}

#[test]
fn learning_takes_only_windows_like_its_own() {
    // Code critic r2: while a keyboard was being learnt, anyone's windows went
    // into it unscored, and a stranger became a trusted keyboard.
    let (_home, b, mut seq) = trained(331);
    // The owner on a fast keyboard: two low windows, then Learn with the passcode.
    let outs = send(&b, "t", &mut seq, typed(GAMER, 2, 332, 1e7));
    assert!(outs.iter().all(|o| !o.lock));
    b.confirmed(true, true);
    assert!(b.hold().typing.learning.is_some());
    let n = b.hold().typing.clusters[1].windows.len();
    // More of the owner's fast typing is taken, and leaves trust alone.
    let outs = send(&b, "t", &mut seq, typed(GAMER, 3, 333, 2e7));
    assert!(outs.iter().all(|o| !o.lock));
    assert_eq!(
        b.hold().typing.clusters[1].windows.len(),
        n + 3,
        "the owner's windows"
    );
    assert!(b.hold().trust >= 0.99);
    // Someone else sits down: scored, not learnt, and locked out.
    let outs = send(&b, "t", &mut seq, typed(HUNTER, 10, 334, 3e7));
    assert!(
        outs.iter().any(|o| o.lock),
        "a stranger was learnt instead of locked out"
    );
    let mut s = b.hold();
    assert_eq!(
        s.typing.clusters[1].windows.len(),
        n + 3,
        "a stranger's window was learnt"
    );
    // Left alone for two minutes, learning stops and the half keyboard goes.
    s.expire(Instant::now() + LEARN_IDLE + Duration::from_secs(1));
    assert!(s.typing.learning.is_none());
    assert_eq!(s.typing.clusters.len(), 1);
}

#[test]
fn the_learning_gate_keeps_the_same_typist_and_not_a_different_one() {
    // The measured basis of LEARN_NEAR, over many seeds.
    let m = Modality::Typing;
    let main = typing_windows(OWNER, 60, 7);
    let scale = model::Norm::fit(&main, m.spec()).scale;
    let (mut same, mut same_n, mut other, mut other_n) = (0, 0, 0, 0);
    for trial in 0..20u64 {
        for n in [2usize, 5, 9] {
            let ws = typing_windows(GAMER, n + 10, 1000 + trial);
            let (seeds, rest) = ws.split_at(n);
            same += rest.iter().filter(|x| near_seeds(seeds, &scale, x)).count();
            same_n += rest.len();
            let hs = typing_windows(HUNTER, 10, 5000 + trial);
            other += hs.iter().filter(|x| near_seeds(seeds, &scale, x)).count();
            other_n += hs.len();
        }
    }
    println!("learning gate: same typist {same}/{same_n} taken, other {other}/{other_n}");
    assert!(
        same * 100 >= same_n * 98,
        "same typist taken {same}/{same_n}"
    );
    assert_eq!(other, 0, "a different typist was taken {other}/{other_n}");
}

#[test]
fn a_keyboard_half_learnt_is_dropped_at_a_restart() {
    // The same owner and fast keyboard as learning_takes_only_windows_like_its_own.
    let (home, b, mut seq) = trained(331);
    send(&b, "t", &mut seq, typed(GAMER, 2, 332, 1e7));
    b.confirmed(true, true);
    assert_eq!(b.hold().typing.clusters.len(), 2);
    drop(b);
    let (b, _) = Behaviour::load(&home.0, true);
    assert_eq!(
        b.hold().typing.clusters.len(),
        1,
        "a half-learnt keyboard kept its slot"
    );
}

#[test]
fn a_page_pushed_out_keeps_its_batch_numbers() {
    let home = Home::new();
    let (b, _) = Behaviour::load(&home.0, true);
    on(&b);
    let first = batch(5, "page-a", typed(OWNER, 1, 351, 1000.0)[..10].to_vec());
    b.batch(&first, true).unwrap();
    for sid in ["b", "c", "d", "e"] {
        b.batch(&batch(1, sid, Vec::new()), true).unwrap();
    }
    assert!(
        b.hold().tabs.iter().all(|t| t.sid != "page-a"),
        "page-a stayed"
    );
    // Its old batch once more: already seen, so not taken again.
    b.batch(&first, true).unwrap();
    let s = b.hold();
    let a = s
        .tabs
        .iter()
        .find(|t| t.sid == "page-a")
        .expect("page-a is back");
    assert_eq!(a.seq, 5.0);
}
