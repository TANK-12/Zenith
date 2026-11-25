//! The two models behaviour sign-in can use for one person's typing or
//! pointer, and how it picks between them (design:
//! ~/Forge/outputs/1462/neon-design-behaviour.md, section 2).
//!
//! Every window is first put on the person's own scale (median and spread
//! of each number, softly capped so one odd number cannot swamp the rest).
//! From 10 windows a shrinkage-covariance distance scores; from 30 a small
//! denoising autoencoder (a neural net that learns to rebuild the person's
//! windows from noisy copies, 24-8-24 for typing, 16-6-16 for the pointer)
//! is trained on the older 80% and checked on the newer 20%, never
//! shuffled across. Which one is used is decided on that newer 20% against
//! simulated other people made from it (no other real person's data is
//! shipped), and the decision says so. A distance becomes a score from 0
//! to 1 against the person's own held-out spread. Deterministic: the same
//! windows always make the same model, so models are rebuilt from saved
//! windows rather than saved.

// The matrix and net loops index several arrays by the same counters; index
// loops say that more plainly than zipped iterators.
#![allow(clippy::needless_range_loop)]

use super::features::{mad, median};

/// What one kind of window needs to be modelled: its width, the hidden
/// width of its autoencoder, which numbers are fractions, how the log times
/// and rates move with another tempo (each number and how much, to simulate
/// a faster or slower person) and how to simulate other mechanics.
pub struct Spec {
    pub d: usize,
    pub hidden: usize,
    pub bounded: &'static [usize],
    pub tempo: &'static [(usize, f64)],
    pub mechanics: fn(&mut [f64], bool),
}

fn shift01(x: &mut f64, by: f64) {
    *x = (*x + by).clamp(0.0, 1.0);
}

fn typing_mechanics(f: &mut [f64], even: bool) {
    f.swap(2, 3);
    f.swap(11, 12);
    f[6] = -f[6];
    let by = if even { 0.15 } else { -0.15 };
    shift01(&mut f[18], by);
    shift01(&mut f[20], by);
}

fn pointer_mechanics(f: &mut [f64], even: bool) {
    shift01(&mut f[6], -0.12);
    f[8] += 0.25;
    // The peak's place is a log fraction: it stays inside what a stroke can show.
    f[5] = (f[5] + if even { 0.35 } else { -0.35 }).clamp(0.05f64.ln(), 0.95f64.ln());
}

pub const TYPING: Spec = Spec {
    d: 24,
    hidden: 8,
    bounded: &[18, 20, 21, 22, 23],
    tempo: &[
        (0, 1.0),
        (2, 1.0),
        (3, 1.0),
        (4, 1.0),
        (5, 1.0),
        (7, 1.0),
        (11, 1.0),
        (12, 1.0),
        (13, 1.0),
        (14, 1.0),
        (15, 1.0),
    ],
    mechanics: typing_mechanics,
};

pub const POINTER: Spec = Spec {
    d: 16,
    hidden: 6,
    bounded: &[6, 7, 9],
    // Faster: speed up, acceleration twice as much (speed over a shorter
    // time), strokes and pauses shorter for the same distance.
    tempo: &[(0, 1.0), (3, 2.0), (4, 2.0), (11, -1.0), (12, -1.0)],
    mechanics: pointer_mechanics,
};

/// Fewest windows before anything is scored.
pub const MIN_WINDOWS: usize = 10;
/// Fewest windows before the autoencoder is tried.
pub const AE_WINDOWS: usize = 30;

/// A small, fast, seeded random source (SplitMix64): the same seed always
/// gives the same numbers.
pub struct SplitMix64(u64);

impl SplitMix64 {
    pub fn new(seed: u64) -> SplitMix64 {
        SplitMix64(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Standard normal (Box-Muller).
    pub fn gauss(&mut self) -> f64 {
        let u1 = self.unit().max(1e-300);
        let u2 = self.unit();
        (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
    }

    /// Uniform below `n` (n > 0).
    pub fn below(&mut self, n: usize) -> usize {
        (self.unit() * n as f64) as usize % n
    }
}

/// Each number on the person's own scale: median and a robust spread,
/// softly capped at six spreads.
#[derive(Clone, Debug)]
pub struct Norm {
    pub med: Vec<f64>,
    pub scale: Vec<f64>,
}

impl Norm {
    pub fn fit(rows: &[Vec<f64>], spec: &Spec) -> Norm {
        let mut med = Vec::with_capacity(spec.d);
        let mut scale = Vec::with_capacity(spec.d);
        for j in 0..spec.d {
            let col: Vec<f64> = rows.iter().map(|r| r[j]).collect();
            let eps = if spec.bounded.contains(&j) {
                0.02
            } else {
                0.05
            };
            med.push(median(&col));
            scale.push(
                (1.4826 * mad(&col))
                    .max(0.25 * super::features::iqr(&col))
                    .max(eps),
            );
        }
        Norm { med, scale }
    }

    pub fn apply(&self, x: &[f64]) -> Vec<f64> {
        x.iter()
            .zip(self.med.iter().zip(&self.scale))
            .map(|(x, (m, s))| 6.0 * (((x - m) / s) / 6.0).tanh())
            .collect()
    }
}

/// Lower-triangular Cholesky factor of a `d` by `d` matrix, or `None` when
/// it is not safely positive definite.
fn cholesky(a: &[f64], d: usize) -> Option<Vec<f64>> {
    let mut l = vec![0.0; d * d];
    for i in 0..d {
        for j in 0..=i {
            let mut sum = a[i * d + j];
            for k in 0..j {
                sum -= l[i * d + k] * l[j * d + k];
            }
            if i == j {
                if sum <= 1e-9 || !sum.is_finite() {
                    return None;
                }
                l[i * d + i] = sum.sqrt();
            } else {
                l[i * d + j] = sum / l[j * d + j];
            }
        }
    }
    Some(l)
}

/// The shrinkage-covariance distance: how far a window is from the
/// person's windows, allowing for how their numbers move together. The
/// covariance is shrunk toward a plain one by the Oracle Approximating
/// Shrinkage rule, so 10 windows of 24 numbers still give a sound one.
#[derive(Clone, Debug)]
pub struct Maha {
    mu: Vec<f64>,
    l: Vec<f64>,
    d: usize,
}

impl Maha {
    pub fn fit(z: &[Vec<f64>], d: usize) -> Maha {
        let n = z.len().max(1) as f64;
        let mut mu = vec![0.0; d];
        for r in z {
            for j in 0..d {
                mu[j] += r[j] / n;
            }
        }
        let mut s = vec![0.0; d * d];
        for r in z {
            for i in 0..d {
                let a = r[i] - mu[i];
                for j in 0..=i {
                    s[i * d + j] += a * (r[j] - mu[j]) / n;
                }
            }
        }
        for i in 0..d {
            for j in 0..i {
                s[j * d + i] = s[i * d + j];
            }
        }
        let df = d as f64;
        let tr: f64 = (0..d).map(|i| s[i * d + i]).sum();
        let tr2: f64 = s.iter().map(|x| x * x).sum();
        let num = (1.0 - 2.0 / df) * tr2 + tr * tr;
        let den = (n + 1.0 - 2.0 / df) * (tr2 - tr * tr / df);
        let shrink = if den <= 1e-12 {
            1.0
        } else {
            (num / den).clamp(0.05, 1.0)
        };
        let target = shrink * (tr / df).max(1e-3) + 1e-4;
        let mut sigma: Vec<f64> = s.iter().map(|x| (1.0 - shrink) * x).collect();
        for i in 0..d {
            sigma[i * d + i] += target;
        }
        let mut ridge = 1e-3;
        let mut l = cholesky(&sigma, d);
        for _ in 0..4 {
            if l.is_some() {
                break;
            }
            let mut a = sigma.clone();
            for i in 0..d {
                a[i * d + i] += ridge;
            }
            l = cholesky(&a, d);
            ridge *= 2.0;
        }
        let l = l.unwrap_or_else(|| {
            let mut l = vec![0.0; d * d];
            for i in 0..d {
                l[i * d + i] = s[i * d + i].max(0.25).sqrt();
            }
            l
        });
        Maha { mu, l, d }
    }

    pub fn distance(&self, z: &[f64]) -> f64 {
        let d = self.d;
        let mut y = vec![0.0; d];
        let mut sum = 0.0;
        for i in 0..d {
            let mut v = z[i] - self.mu[i];
            for k in 0..i {
                v -= self.l[i * d + k] * y[k];
            }
            y[i] = v / self.l[i * d + i];
            sum += y[i] * y[i];
        }
        (sum / d as f64).sqrt()
    }
}

/// A denoising autoencoder `d -> h -> d` (tanh, then straight out): it
/// learns to rebuild the person's windows from noisy copies, so a window
/// it rebuilds badly is unlike theirs.
#[derive(Clone, Debug)]
pub struct Ae {
    d: usize,
    h: usize,
    /// W1 (h by d), b1 (h), W2 (d by h), b2 (d), in that order.
    p: Vec<f64>,
}

impl Ae {
    fn sizes(d: usize, h: usize) -> (usize, usize, usize, usize) {
        let w1 = 0;
        let b1 = h * d;
        let w2 = b1 + h;
        let b2 = w2 + d * h;
        (w1, b1, w2, b2)
    }

    /// How many numbers the net holds.
    #[cfg(test)]
    pub fn weights(&self) -> usize {
        self.p.len()
    }

    fn forward(&self, x: &[f64], a1: &mut [f64], y: &mut [f64]) {
        let (d, h) = (self.d, self.h);
        let (w1, b1, w2, b2) = Ae::sizes(d, h);
        for k in 0..h {
            let mut s = self.p[b1 + k];
            for j in 0..d {
                s += self.p[w1 + k * d + j] * x[j];
            }
            a1[k] = s.tanh();
        }
        for j in 0..d {
            let mut s = self.p[b2 + j];
            for k in 0..h {
                s += self.p[w2 + j * h + k] * a1[k];
            }
            y[j] = s;
        }
    }

    pub fn distance(&self, z: &[f64]) -> f64 {
        let mut a1 = vec![0.0; self.h];
        let mut y = vec![0.0; self.d];
        self.forward(z, &mut a1, &mut y);
        let sum: f64 = y.iter().zip(z).map(|(a, b)| (a - b) * (a - b)).sum();
        (sum / self.d as f64).sqrt()
    }

    fn mse(&self, rows: &[Vec<f64>]) -> f64 {
        if rows.is_empty() {
            return 0.0;
        }
        rows.iter().map(|r| self.distance(r).powi(2)).sum::<f64>() / rows.len() as f64
    }

    /// Trains on `train`, stopping early on `stop` (windows it never trains
    /// on); `None` when training went wrong (a number stopped being finite).
    pub fn train(
        train: &[Vec<f64>],
        stop: &[Vec<f64>],
        d: usize,
        h: usize,
        seed: u64,
    ) -> Option<Ae> {
        const LR: f64 = 0.015;
        const B1: f64 = 0.9;
        const B2: f64 = 0.999;
        const WD: f64 = 1e-3;
        const NOISE: f64 = 0.15;
        let mut rng = SplitMix64::new(seed);
        let (w1, b1, w2, b2) = Ae::sizes(d, h);
        let total = b2 + d;
        let limit = (6.0 / (d + h) as f64).sqrt();
        let mut p = vec![0.0; total];
        for (i, w) in p.iter_mut().enumerate() {
            if i < b1 || (w2..b2).contains(&i) {
                *w = (rng.unit() * 2.0 - 1.0) * limit;
            }
        }
        let mut net = Ae { d, h, p };
        let n = train.len();
        if n == 0 {
            return None;
        }
        let batch = (n / 4).clamp(8, 32);
        let (mut m, mut v) = (vec![0.0; total], vec![0.0; total]);
        let mut step = 0i32;
        let mut best = (f64::INFINITY, net.p.clone());
        let mut stale = 0;
        let mut order: Vec<usize> = (0..n).collect();
        let (mut a1, mut y, mut x) = (vec![0.0; h], vec![0.0; d], vec![0.0; d]);
        let mut g = vec![0.0; total];
        for _epoch in 0..120 {
            for i in (1..n).rev() {
                order.swap(i, rng.below(i + 1));
            }
            for chunk in order.chunks(batch) {
                g.iter_mut().for_each(|x| *x = 0.0);
                let scale = 2.0 / (chunk.len() * d) as f64;
                for &r in chunk {
                    let z = &train[r];
                    for j in 0..d {
                        x[j] = z[j] + NOISE * rng.gauss();
                    }
                    net.forward(&x, &mut a1, &mut y);
                    let mut da1 = vec![0.0; h];
                    for j in 0..d {
                        let dy = scale * (y[j] - z[j]);
                        g[b2 + j] += dy;
                        for k in 0..h {
                            g[w2 + j * h + k] += dy * a1[k];
                            da1[k] += net.p[w2 + j * h + k] * dy;
                        }
                    }
                    for k in 0..h {
                        let dh = da1[k] * (1.0 - a1[k] * a1[k]);
                        g[b1 + k] += dh;
                        for j in 0..d {
                            g[w1 + k * d + j] += dh * x[j];
                        }
                    }
                }
                step += 1;
                let (c1, c2) = (1.0 - B1.powi(step), 1.0 - B2.powi(step));
                for i in 0..total {
                    let decay = if i < b1 || (w2..b2).contains(&i) {
                        WD * net.p[i]
                    } else {
                        0.0
                    };
                    let gi = (g[i] + decay).clamp(-5.0, 5.0);
                    m[i] = B1 * m[i] + (1.0 - B1) * gi;
                    v[i] = B2 * v[i] + (1.0 - B2) * gi * gi;
                    net.p[i] -= LR * (m[i] / c1) / ((v[i] / c2).sqrt() + 1e-8);
                }
            }
            let val_mse = net.mse(stop);
            if !val_mse.is_finite() || net.p.iter().any(|w| !w.is_finite()) {
                return None;
            }
            if val_mse < best.0 - 1e-4 {
                best = (val_mse, net.p.clone());
                stale = 0;
            } else {
                stale += 1;
                if stale >= 12 {
                    break;
                }
            }
        }
        net.p = best.1;
        Some(net)
    }

    /// The net's spread from windows it never saw: four folds of
    /// neighbouring windows, each net made (on its own scale) without its
    /// fold and stopped early on the newest sixth of the rest.
    pub fn calibrate(rows: &[Vec<f64>], spec: &Spec, seed: u64) -> Option<Calib> {
        const FOLDS: usize = 4;
        let n = rows.len();
        let mut out_of_fold = Vec::with_capacity(n);
        for f in 0..FOLDS {
            let held = |k: usize| k * FOLDS / n == f;
            let rest: Vec<Vec<f64>> = (0..n)
                .filter(|&k| !held(k))
                .map(|k| rows[k].clone())
                .collect();
            let norm = Norm::fit(&rest, spec);
            let z: Vec<Vec<f64>> = rest.iter().map(|r| norm.apply(r)).collect();
            let stop_n = (z.len() / 6).max(4).min(z.len() / 2);
            let (train, stop) = z.split_at(z.len() - stop_n);
            let net = Ae::train(train, stop, spec.d, spec.hidden, seed ^ (f as u64 + 1))?;
            out_of_fold.extend(
                (0..n)
                    .filter(|&k| held(k))
                    .map(|k| net.distance(&norm.apply(&rows[k]))),
            );
        }
        Some(Calib::from(&out_of_fold, n))
    }
}

/// How many of `n` windows (the newest) are held back to check the models.
pub fn held_out(n: usize) -> usize {
    if n < AE_WINDOWS {
        0
    } else {
        (n / 5).max(6)
    }
}

/// The older windows to train on and the newest to check with, in order.
pub fn split(rows: &[Vec<f64>]) -> (&[Vec<f64>], &[Vec<f64>]) {
    rows.split_at(rows.len() - held_out(rows.len()))
}

/// Which model scores.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Maha,
    Ae,
}

/// The fraction of (owner, other) pairs where the other is farther: 1 is a
/// perfect split, 0.5 a coin toss (ties count half).
pub fn auroc(owner: &[f64], other: &[f64]) -> f64 {
    if owner.is_empty() || other.is_empty() {
        return 0.5;
    }
    let mut wins = 0.0;
    for o in owner {
        for x in other {
            if x > o {
                wins += 1.0;
            } else if x == o {
                wins += 0.5;
            }
        }
    }
    wins / (owner.len() * other.len()) as f64
}

/// Simulated other people made from held-out windows (raw numbers): the
/// same windows at another tempo, with other mechanics, and with each
/// number taken from a different window (same spread, the links between
/// numbers broken). They stand in for other people only to choose a model.
pub fn simulated(val: &[Vec<f64>], spec: &Spec, scale: &[f64], seed: u64) -> Vec<Vec<f64>> {
    let n = val.len();
    let mut out = Vec::with_capacity(3 * n);
    for (i, r) in val.iter().enumerate() {
        let mut x = r.clone();
        let by = if i % 2 == 0 { 0.35 } else { -0.35 };
        for &(j, k) in spec.tempo {
            x[j] += k * by;
        }
        out.push(x);
    }
    for (i, r) in val.iter().enumerate() {
        let mut x = r.clone();
        (spec.mechanics)(&mut x, i % 2 == 0);
        out.push(x);
    }
    if n >= 2 {
        let mut rng = SplitMix64::new(seed ^ 0xC0FF_EE00);
        // A fresh order for each number, so no two numbers keep coming from
        // the same window together.
        let from: Vec<Vec<usize>> = (0..spec.d).map(|_| derangement(n, &mut rng)).collect();
        for i in 0..n {
            let x: Vec<f64> = (0..spec.d)
                .map(|j| {
                    let sign = if rng.unit() < 0.5 { -1.0 } else { 1.0 };
                    val[from[j][i]][j] + sign * 0.20 * scale[j]
                })
                .collect();
            out.push(x);
        }
    }
    out
}

/// A shuffled order of `0..n` (n >= 2) in which nothing stays in its place.
pub fn derangement(n: usize, rng: &mut SplitMix64) -> Vec<usize> {
    let mut p: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        p.swap(i, rng.below(i + 1));
    }
    // Swapping a fixed point with the next place leaves neither fixed.
    for i in 0..n {
        if p[i] == i {
            p.swap(i, (i + 1) % n);
        }
    }
    p
}

/// Turns distances into scores against the person's own held-out spread.
/// It works on squared distances: their long right tail is where someone
/// else shows, and a square root would squeeze it (measured on simulated
/// typists: a much faster typist scored 0.73 a window that way, 0.2 this way,
/// while the owner's median stayed above 0.9).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calib {
    /// The median squared distance of the person's held-out windows.
    pub med: f64,
    /// Their robust spread (1.4826 times the median absolute deviation).
    pub spread: f64,
}

impl Calib {
    /// From the person's held-out distances (not squared), for a model made
    /// from `windows` windows. The spread is at least what puts the person's
    /// own 95th percentile at 0.5: everyone's typing has odd windows, and a
    /// spread from the middle alone scored one in six of a simulated owner's
    /// windows near 0. A spread measured on a few windows is mostly luck, so
    /// a young model's floor starts wide (half the median at 10 windows) and
    /// narrows to 0.15 of it at 30. Floors are relative: the two models
    /// measure on different scales.
    pub fn from(d: &[f64], windows: usize) -> Calib {
        let sq = super::features::sorted(&d.iter().map(|x| x * x).collect::<Vec<_>>());
        let med = median(&sq);
        let tail = (super::features::quantile(&sq, 0.95) - med) / 2.5;
        let young = (AE_WINDOWS.saturating_sub(windows) as f64 / (AE_WINDOWS - MIN_WINDOWS) as f64)
            .clamp(0.0, 1.0);
        Calib {
            med,
            spread: (1.4826 * mad(&sq))
                .max(tail)
                .max((0.15 + 0.35 * young) * med)
                .max(1e-9),
        }
    }

    /// 0.95 at the person's typical distance, 0.5 two and a half spreads
    /// out, under 0.05 past five.
    pub fn score(&self, d: f64) -> f64 {
        let u = (d * d - self.med) / self.spread;
        1.0 / (1.0 + (1.2 * (u - 2.5)).exp())
    }
}

/// One person's model for one kind of window.
#[derive(Clone, Debug)]
pub struct Model {
    pub norm: Norm,
    pub maha: Maha,
    pub ae: Option<Ae>,
    pub kind: Kind,
    pub calib: Calib,
    /// The held-out split against simulated people (when there was one).
    pub auroc_maha: Option<f64>,
    pub auroc_ae: Option<f64>,
    /// Windows it was made from.
    pub windows: usize,
}

impl Model {
    /// The distance model alone: what scores from 10 windows, cheap enough
    /// to make at once. It is made from every window; its spread comes from
    /// windows each scored by a model made without them, in five folds of
    /// neighbouring windows, so a burst of typing never vouches for itself.
    pub fn distance(rows: &[Vec<f64>], spec: &Spec) -> Option<Model> {
        const FOLDS: usize = 5;
        let n = rows.len();
        if n < MIN_WINDOWS {
            return None;
        }
        let mut cal = Vec::with_capacity(n);
        for f in 0..FOLDS {
            let out = |k: usize| k * FOLDS / n == f;
            let rest: Vec<Vec<f64>> = (0..n)
                .filter(|&k| !out(k))
                .map(|k| rows[k].clone())
                .collect();
            let norm = Norm::fit(&rest, spec);
            let z: Vec<Vec<f64>> = rest.iter().map(|r| norm.apply(r)).collect();
            let maha = Maha::fit(&z, spec.d);
            cal.extend(
                (0..n)
                    .filter(|&k| out(k))
                    .map(|k| maha.distance(&norm.apply(&rows[k]))),
            );
        }
        let norm = Norm::fit(rows, spec);
        let z: Vec<Vec<f64>> = rows.iter().map(|r| norm.apply(r)).collect();
        Some(Model {
            maha: Maha::fit(&z, spec.d),
            norm,
            ae: None,
            kind: Kind::Maha,
            calib: Calib::from(&cal, n),
            auroc_maha: None,
            auroc_ae: None,
            windows: n,
        })
    }

    /// The model for these windows (oldest first), or `None` under 10:
    /// the distance model, and from 30 windows the neural net when it does
    /// clearly better.
    pub fn train(rows: &[Vec<f64>], spec: &Spec, seed: u64) -> Option<Model> {
        let distance_model = Model::distance(rows, spec)?;
        if rows.len() < AE_WINDOWS {
            return Some(distance_model);
        }
        // The newest fifth is where the choice is made, and neither model
        // sees it: the net trains on the older windows but their newest
        // sixth, where it stops early.
        let (older, val) = split(rows);
        let stop_n = (older.len() / 6).max(4);
        let (train, stop) = older.split_at(older.len() - stop_n);
        let norm = Norm::fit(older, spec);
        let on_scale =
            |rs: &[Vec<f64>]| -> Vec<Vec<f64>> { rs.iter().map(|r| norm.apply(r)).collect() };
        let (zo, zt, zs, zv) = (
            on_scale(older),
            on_scale(train),
            on_scale(stop),
            on_scale(val),
        );
        let fake = on_scale(&simulated(val, spec, &norm.scale, seed));
        let maha = Maha::fit(&zo, spec.d);
        let own_m: Vec<f64> = zv.iter().map(|z| maha.distance(z)).collect();
        let fake_m: Vec<f64> = fake.iter().map(|z| maha.distance(z)).collect();
        let auroc_maha = auroc(&own_m, &fake_m);
        let mut model = Model {
            auroc_maha: Some(auroc_maha),
            ..distance_model
        };
        if let Some(ae) = Ae::train(&zt, &zs, spec.d, spec.hidden, seed) {
            let own_a: Vec<f64> = zv.iter().map(|z| ae.distance(z)).collect();
            let fake_a: Vec<f64> = fake.iter().map(|z| ae.distance(z)).collect();
            let a = auroc(&own_a, &fake_a);
            model.auroc_ae = Some(a);
            // The net's spread, like the distance model's, comes from windows
            // it never saw (a few held-out windows put one simulated owner's
            // ordinary odd windows at 0), and it is picked only when, on the
            // newest windows, it is also no harsher on the person.
            if let Some(calib) = Ae::calibrate(older, spec, seed) {
                let low = |c: &Calib, d: &[f64]| d.iter().filter(|&&x| c.score(x) < 0.35).count();
                let harsher = low(&calib, &own_a) > low(&model.calib, &own_m);
                if a >= auroc_maha + 0.02 && a >= 0.75 && !harsher {
                    // The net scores on the scale it was trained on.
                    model.kind = Kind::Ae;
                    model.calib = calib;
                    model.norm = norm;
                }
            }
            model.ae = Some(ae);
        }
        Some(model)
    }

    /// How much this window looks like the person: 0 to 1.
    pub fn score(&self, x: &[f64]) -> f64 {
        let z = self.norm.apply(x);
        let d = match (self.kind, &self.ae) {
            (Kind::Ae, Some(ae)) => ae.distance(&z),
            _ => self.maha.distance(&z),
        };
        let s = self.calib.score(d);
        if s.is_finite() {
            s
        } else {
            0.0
        }
    }
}
