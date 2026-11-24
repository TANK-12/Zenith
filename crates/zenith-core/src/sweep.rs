//! Crash tests against a simple in-memory model of the store.
//!
//! - `randomised_crash_sweep`: thousands of seeded random sequences of
//!   install, update, app writes, failed starts, damage, rollback, roll
//!   forward and recover, with crashes injected after a random step (inside recover
//!   too). After every recover the store must match the model of either
//!   "the change never happened" or "the change finished", every current
//!   version must start, and a second recover must change nothing.
//! - `every_crash_point_of_each_scripted_operation`: the same checks, but
//!   each scripted operation is crashed after step 1, 2, 3 ... in turn, and
//!   for update, rollback and roll forward the recover that follows is crashed after
//!   every one of its steps as well.

use crate::testkit::{digest, read_files, Rng, TempDir};
use crate::{Change, Error, Reason, StartCheck, Store};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

type Files = BTreeMap<String, Vec<u8>>;
type Marks = Arc<Mutex<BTreeSet<(String, u64)>>>;

const KINDS: [&str; 6] = [
    "install",
    "update",
    "rollback",
    "start",
    "recover",
    "roll forward",
];
const RECOVER: usize = 4;
const UNIT_PARTS: [&str; 6] = [
    "current",
    "data",
    "history",
    "kept",
    "snapshots",
    "versions",
];
const VERSION_PARTS: [&str; 4] = ["complete", "files", "manifest", "meta"];
const VERSION_FILES: [&str; 5] = [
    "app.bin",
    "config.toml",
    "lib/core.so",
    "lib/extra/plugin.so",
    "read me.txt",
];
const DATA_FILES: [&str; 4] = [
    "settings.txt",
    "notes/a.txt",
    "notes/deep/b.txt",
    "cache.bin",
];

#[derive(Clone, Debug, PartialEq, Default)]
struct VersionModel {
    previous: Option<u64>,
    files: Files,
}

#[derive(Clone, Debug, PartialEq, Default)]
struct UnitModel {
    current: u64,
    versions: BTreeMap<u64, VersionModel>,
    data: Files,
    snapshots: BTreeMap<u64, Files>,
    /// The data each rollback left behind, by the version it left.
    kept: BTreeMap<u64, Files>,
    changes: Vec<Change>,
}

/// What the store should hold, kept by hand in memory.
#[derive(Clone, Debug, PartialEq, Default)]
struct Model {
    units: BTreeMap<String, UnitModel>,
}

/// The refusals the model predicts.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Refusal {
    AlreadyInstalled,
    NotInstalled,
    NothingToRollBack,
    NothingToRollForward,
}

fn refusal(e: &Error) -> Option<Refusal> {
    match e {
        Error::AlreadyInstalled { .. } => Some(Refusal::AlreadyInstalled),
        Error::NotInstalled { .. } => Some(Refusal::NotInstalled),
        Error::NothingToRollBack { .. } => Some(Refusal::NothingToRollBack),
        Error::NothingToRollForward { .. } => Some(Refusal::NothingToRollForward),
        _ => None,
    }
}

/// Versions that will not start: marked through the probe, or damaged on
/// disk (which only the store's integrity check can see).
#[derive(Default)]
struct WontStart {
    marked: Marks,
    damaged: BTreeSet<(String, u64)>,
}

impl WontStart {
    fn fails(&self, unit: &str, version: u64) -> bool {
        let key = (unit.to_string(), version);
        self.marked.lock().unwrap().contains(&key) || self.damaged.contains(&key)
    }
}

impl Model {
    fn install(&mut self, unit: &str, files: &Files) -> Result<(), Refusal> {
        if self.units.contains_key(unit) {
            return Err(Refusal::AlreadyInstalled);
        }
        let mut m = UnitModel {
            current: 1,
            ..UnitModel::default()
        };
        let files = files.clone();
        m.versions.insert(
            1,
            VersionModel {
                previous: None,
                files,
            },
        );
        m.changes.push(Change::Installed { version: 1 });
        self.units.insert(unit.to_string(), m);
        Ok(())
    }

    fn update(&mut self, unit: &str, files: &Files) -> Result<(), Refusal> {
        let m = self.units.get_mut(unit).ok_or(Refusal::NotInstalled)?;
        let from = m.current;
        let to = m.versions.keys().max().copied().unwrap_or(0) + 1;
        m.snapshots.insert(to, m.data.clone());
        let files = files.clone();
        let previous = Some(from);
        m.versions.insert(to, VersionModel { previous, files });
        m.current = to;
        m.changes.push(Change::Updated { from, to });
        Ok(())
    }

    fn rollback(&mut self, unit: &str, reason: Reason) -> Result<(), Refusal> {
        let m = self.units.get_mut(unit).ok_or(Refusal::NotInstalled)?;
        let from = m.current;
        let to = m.versions[&from]
            .previous
            .ok_or(Refusal::NothingToRollBack)?;
        let restored = m.snapshots[&from].clone();
        m.kept
            .insert(from, std::mem::replace(&mut m.data, restored));
        m.current = to;
        m.changes.push(Change::RolledBack { from, to, reason });
        Ok(())
    }

    fn roll_forward(&mut self, unit: &str) -> Result<(), Refusal> {
        let m = self.units.get_mut(unit).ok_or(Refusal::NotInstalled)?;
        let from = m.current;
        let to = m
            .changes
            .iter()
            .rev()
            .find_map(|c| match *c {
                Change::RolledBack { from: left, to, .. }
                    if to == from && m.kept.contains_key(&left) =>
                {
                    Some(left)
                }
                _ => None,
            })
            .ok_or(Refusal::NothingToRollForward)?;
        let back = m.kept.remove(&to).expect("kept data");
        m.snapshots.insert(to, std::mem::replace(&mut m.data, back));
        m.current = to;
        m.changes.push(Change::RolledForward { from, to });
        Ok(())
    }

    fn start(&mut self, unit: &str, wont: &WontStart) -> Result<(), Refusal> {
        loop {
            let m = self.units.get(unit).ok_or(Refusal::NotInstalled)?;
            if !wont.fails(unit, m.current) {
                return Ok(());
            }
            self.rollback(unit, Reason::FailedStart)
                .expect("the tests never stop version 1 from starting");
        }
    }

    fn recover(&mut self, wont: &WontStart) {
        let names: Vec<String> = self.units.keys().cloned().collect();
        for unit in names {
            self.start(&unit, wont).expect("the unit is installed");
        }
    }
}

#[derive(Clone, Debug)]
enum Op {
    Install(String, Files),
    Update(String, Files),
    Rollback(String),
    RollForward(String),
    Start(String),
    Recover,
    /// The running unit writes (Some) or deletes (None) a data file.
    Write(String, String, Option<Vec<u8>>),
    /// The probe will fail this version from now on.
    Mark(String, u64),
    /// Disk damage: a version's file grows by one byte.
    Damage(String, u64),
}

impl Op {
    /// The operation kind, for those the tests can crash.
    fn kind(&self) -> Option<usize> {
        match self {
            Op::Install(..) => Some(0),
            Op::Update(..) => Some(1),
            Op::Rollback(_) => Some(2),
            Op::Start(_) => Some(3),
            Op::Recover => Some(RECOVER),
            Op::RollForward(_) => Some(5),
            Op::Write(..) | Op::Mark(..) | Op::Damage(..) => None,
        }
    }

    fn label(&self) -> String {
        let names = |f: &Files| f.keys().cloned().collect::<Vec<_>>().join(", ");
        match self {
            Op::Install(u, f) => format!("install {u} [{}]", names(f)),
            Op::Update(u, f) => format!("update {u} [{}]", names(f)),
            Op::Rollback(u) => format!("rollback {u}"),
            Op::RollForward(u) => format!("roll forward {u}"),
            Op::Start(u) => format!("start {u}"),
            Op::Recover => "recover".to_string(),
            Op::Write(u, p, Some(b)) => format!("write {u} {p} ({} bytes)", b.len()),
            Op::Write(u, p, None) => format!("delete {u} {p}"),
            Op::Mark(u, v) => format!("mark {u} v{v} failing"),
            Op::Damage(u, v) => format!("damage {u} v{v}"),
        }
    }

    fn on_store(&self, store: &Store) -> Result<(), Error> {
        match self {
            Op::Install(u, f) => store.install(u, &pairs(f)).map(|_| ()),
            Op::Update(u, f) => store.update(u, &pairs(f)).map(|_| ()),
            Op::Rollback(u) => store.rollback(u).map(|_| ()),
            Op::RollForward(u) => store.roll_forward(u).map(|_| ()),
            Op::Start(u) => store.start(u).map(|_| ()),
            Op::Recover => store.recover().map(|_| ()),
            Op::Write(..) | Op::Mark(..) | Op::Damage(..) => unreachable!("not a store operation"),
        }
    }

    fn on_model(&self, model: &mut Model, wont: &WontStart) -> Result<(), Refusal> {
        match self {
            Op::Install(u, f) => model.install(u, f),
            Op::Update(u, f) => model.update(u, f),
            Op::Rollback(u) => model.rollback(u, Reason::Asked),
            Op::RollForward(u) => model.roll_forward(u),
            Op::Start(u) => model.start(u, wont),
            Op::Recover => {
                model.recover(wont);
                Ok(())
            }
            Op::Write(..) | Op::Mark(..) | Op::Damage(..) => unreachable!("not a store operation"),
        }
    }
}

#[derive(Default)]
struct Stats {
    sequences: u64,
    operations: u64,
    crashes: u64,
    recover_crashes: u64,
    finished: u64,
    undone: u64,
    either: u64,
    refusals: u64,
    /// (operation kind, step) pairs where a crash was injected.
    points: BTreeSet<(usize, u64)>,
    most_steps: [u64; 6],
}

impl Stats {
    /// Crash steps are drawn from 1 to this (one past the longest run seen).
    fn limit(&self, kind: usize) -> u64 {
        self.most_steps[kind].max(12) + 1
    }

    fn note_steps(&mut self, kind: usize, used: u64) {
        self.most_steps[kind] = self.most_steps[kind].max(used);
    }

    fn merge(&mut self, other: Stats) {
        self.sequences += other.sequences;
        self.operations += other.operations;
        self.crashes += other.crashes;
        self.recover_crashes += other.recover_crashes;
        self.finished += other.finished;
        self.undone += other.undone;
        self.either += other.either;
        self.refusals += other.refusals;
        self.points.extend(other.points);
        for (mine, theirs) in self.most_steps.iter_mut().zip(other.most_steps) {
            *mine = (*mine).max(theirs);
        }
    }

    fn points_by_kind(&self) -> String {
        KINDS
            .iter()
            .enumerate()
            .map(|(kind, name)| {
                let steps: Vec<u64> = self
                    .points
                    .iter()
                    .filter(|(k, _)| *k == kind)
                    .map(|(_, s)| *s)
                    .collect();
                let top = steps.iter().max().copied().unwrap_or(0);
                format!("{name} {} up to step {top}", steps.len())
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn pairs(files: &Files) -> Vec<(&str, &[u8])> {
    files
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_slice()))
        .collect()
}

fn open(root: &Path, marks: &Marks) -> Store {
    let mut store = Store::open(root).expect("open the store");
    let marks = Arc::clone(marks);
    store.set_start_probe(move |unit, version| {
        if marks.lock().unwrap().contains(&(unit.to_string(), version)) {
            Err("marked as failing by the test".to_string())
        } else {
            Ok(())
        }
    });
    store
}

fn names_in(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|e| {
            e.expect("list a test folder")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// One store under test, its model and the log of what was done to it.
struct Run<'a> {
    root: PathBuf,
    store: Store,
    model: Model,
    wont: WontStart,
    rng: Rng,
    /// Draw random crashes inside the recover that follows a crash.
    random: bool,
    /// Whether the first recover after the last crash was itself crashed.
    recover_crashed: bool,
    name: String,
    log: Vec<String>,
    stats: &'a mut Stats,
}

impl<'a> Run<'a> {
    fn new(root: &Path, rng: Rng, random: bool, name: String, stats: &'a mut Stats) -> Run<'a> {
        let wont = WontStart::default();
        Run {
            root: root.to_path_buf(),
            store: open(root, &wont.marked),
            model: Model::default(),
            wont,
            rng,
            random,
            recover_crashed: false,
            name,
            log: Vec::new(),
            stats,
        }
    }

    fn context(&self) -> String {
        format!("{}; steps: {}", self.name, self.log.join(" > "))
    }

    /// A restart after a crash: a fresh store on the same folder.
    fn restart(&mut self) {
        self.store = open(&self.root, &self.wont.marked);
    }

    /// Applies one op to the store and the model. Store operations crash
    /// after step `crash_at` if given; the recover after a crash is crashed
    /// after step `recover_at` if given. Returns whether the op crashed.
    fn apply(&mut self, op: Op, crash_at: Option<u64>, recover_at: Option<u64>) -> bool {
        let Some(kind) = op.kind() else {
            self.log.push(op.label());
            self.side_step(op);
            return false;
        };
        self.log.push(match crash_at {
            Some(k) => format!("{} (crash after step {k})", op.label()),
            None => op.label(),
        });
        let before = self.model.clone();
        let mut after = before.clone();
        let expected = op.on_model(&mut after, &self.wont);
        self.store.crash_after(crash_at);
        let got = op.on_store(&self.store);
        let used = self.store.steps();
        self.store.crash_after(None);
        self.stats.operations += 1;
        match got {
            Ok(()) => {
                assert!(
                    expected.is_ok(),
                    "{}: the store did it but the model expected {expected:?}",
                    self.context()
                );
                self.stats.note_steps(kind, used);
                self.model = after;
                let full = kind == RECOVER || self.rng.chance(20);
                self.compare(full);
                if kind == RECOVER {
                    self.check_settled();
                }
                false
            }
            Err(Error::InjectedCrash { step }) => {
                self.stats.crashes += 1;
                self.stats.points.insert((kind, step));
                self.restart();
                self.recover_through_crashes(recover_at);
                let mut undone = before;
                undone.recover(&self.wont);
                let done = if expected.is_ok() {
                    let mut done = after;
                    done.recover(&self.wont);
                    done
                } else {
                    undone.clone()
                };
                let seen = self.observe(true);
                if seen == done && seen == undone {
                    self.stats.either += 1;
                } else if seen == done {
                    self.stats.finished += 1;
                } else if seen == undone {
                    self.stats.undone += 1;
                } else {
                    panic!(
                        "{}: after recover the store matches neither outcome\nseen: {seen:?}\nfinished: {done:?}\nundone: {undone:?}",
                        self.context()
                    );
                }
                self.model = seen;
                self.check_settled();
                true
            }
            Err(e) => {
                assert_eq!(refusal(&e), expected.err(), "{}: {e}", self.context());
                self.stats.refusals += 1;
                self.compare(false);
                false
            }
        }
    }

    fn recover_through_crashes(&mut self, recover_at: Option<u64>) {
        self.recover_crashed = false;
        for attempt in 0..6 {
            let crash_at = match recover_at {
                Some(k) if attempt == 0 => Some(k),
                _ if self.random && attempt < 5 && self.rng.chance(40) => {
                    Some(1 + self.rng.below(self.stats.limit(RECOVER)))
                }
                _ => None,
            };
            self.store.crash_after(crash_at);
            let got = self.store.recover();
            let used = self.store.steps();
            self.store.crash_after(None);
            match got {
                Ok(_) => {
                    self.stats.note_steps(RECOVER, used);
                    return;
                }
                Err(Error::InjectedCrash { step }) => {
                    self.log.push(format!("recover (crash after step {step})"));
                    self.recover_crashed |= attempt == 0;
                    self.stats.recover_crashes += 1;
                    self.stats.points.insert((RECOVER, step));
                    self.restart();
                }
                Err(e) => panic!("{}: recover failed: {e}", self.context()),
            }
        }
        unreachable!("the last recover attempt is never crashed");
    }

    /// Things that happen to a unit outside the store's operations.
    fn side_step(&mut self, op: Op) {
        match op {
            Op::Write(unit, path, bytes) => {
                let file = self.store.data_dir(&unit).expect("a unit name").join(&path);
                let data = &mut self.model.units.get_mut(&unit).expect("installed").data;
                match bytes {
                    Some(bytes) => {
                        fs::create_dir_all(file.parent().expect("a parent")).expect("make folders");
                        fs::write(&file, &bytes).expect("write data");
                        data.insert(path, bytes);
                    }
                    None => {
                        let _ = fs::remove_file(&file);
                        data.remove(&path);
                    }
                }
            }
            Op::Mark(unit, version) => {
                self.wont.marked.lock().unwrap().insert((unit, version));
            }
            Op::Damage(unit, version) => {
                let dir = self
                    .store
                    .version_files(&unit, version)
                    .expect("a unit name");
                let files = &mut self
                    .model
                    .units
                    .get_mut(&unit)
                    .expect("installed")
                    .versions
                    .get_mut(&version)
                    .expect("a version")
                    .files;
                let path = files
                    .keys()
                    .next()
                    .cloned()
                    .unwrap_or_else(|| "zz-extra".to_string());
                let bytes = files.entry(path.clone()).or_default();
                bytes.push(0x5a);
                fs::write(dir.join(&path), &bytes).expect("damage a file");
                self.wont.damaged.insert((unit, version));
            }
            other => unreachable!("{} is a store operation", other.label()),
        }
    }

    /// Reads the store back into a model, failing on any leftover. Without
    /// `full` it skips the versions and snapshots, which cost the most.
    fn observe(&self, full: bool) -> Model {
        let mut seen = Model::default();
        let units = self.root.join("units");
        for name in names_in(&units) {
            let dir = units.join(&name);
            let parts = names_in(&dir);
            assert!(
                parts.iter().all(|p| UNIT_PARTS.contains(&p.as_str())) && dir.join("data").is_dir(),
                "{}: unexpected files in unit {name}: {parts:?}",
                self.context()
            );
            let mut unit = UnitModel {
                current: self.store.current(&name).expect("a current version"),
                data: read_files(&dir.join("data")),
                ..UnitModel::default()
            };
            if full {
                self.observe_versions(&name, &dir, &mut unit);
            }
            let events = self.store.events(&name).expect("events");
            for (i, event) in events.iter().enumerate() {
                assert_eq!(
                    event.seq,
                    i as u64 + 1,
                    "{}: history numbering",
                    self.context()
                );
            }
            unit.changes = events.into_iter().map(|e| e.change).collect();
            seen.units.insert(name, unit);
        }
        seen
    }

    fn observe_versions(&self, name: &str, dir: &Path, unit: &mut UnitModel) {
        let numbers: Vec<u64> = names_in(&dir.join("versions"))
            .iter()
            .map(|n| {
                n.parse()
                    .unwrap_or_else(|_| panic!("{}: leftover version folder {n}", self.context()))
            })
            .collect();
        let history = self.store.history(name).expect("history");
        assert_eq!(
            numbers,
            history.iter().map(|v| v.version).collect::<Vec<_>>()
        );
        for info in history {
            let vdir = dir.join("versions").join(info.version.to_string());
            assert_eq!(
                names_in(&vdir),
                VERSION_PARTS,
                "{}: version folder {}",
                self.context(),
                info.version
            );
            assert_eq!(info.current, info.version == unit.current);
            let files = read_files(&vdir.join("files"));
            unit.versions.insert(
                info.version,
                VersionModel {
                    previous: info.previous,
                    files,
                },
            );
        }
        for snap in names_in(&dir.join("snapshots")) {
            let n: u64 = snap
                .parse()
                .unwrap_or_else(|_| panic!("{}: leftover snapshot {snap}", self.context()));
            unit.snapshots
                .insert(n, read_files(&dir.join("snapshots").join(&snap)));
        }
        for kept in names_in(&dir.join("kept")) {
            let n: u64 = kept
                .parse()
                .unwrap_or_else(|_| panic!("{}: leftover kept folder {kept}", self.context()));
            unit.kept
                .insert(n, read_files(&dir.join("kept").join(&kept)));
        }
    }

    /// Checks the store against the model: all of it, or (without `full`)
    /// the pointer, live data and history of every unit.
    fn compare(&self, full: bool) {
        let seen = self.observe(full);
        let mut want = self.model.clone();
        if !full {
            for unit in want.units.values_mut() {
                unit.versions.clear();
                unit.snapshots.clear();
                unit.kept.clear();
            }
        }
        assert_eq!(
            seen,
            want,
            "{}: the store and the model differ",
            self.context()
        );
    }

    /// The invariants after recover: every current version starts, and a
    /// second recover finds nothing to do and changes nothing.
    fn check_settled(&mut self) {
        for unit in self.store.units().expect("units") {
            let version = self.store.current(&unit).expect("current");
            assert_eq!(
                self.store.check(&unit, version).expect("check"),
                StartCheck::Starts,
                "{}: {unit} version {version} does not start after recover",
                self.context()
            );
        }
        let before = digest(&self.root);
        let repairs = self.store.recover().expect("a second recover");
        assert!(
            repairs.is_empty(),
            "{}: a second recover repaired {repairs:?}",
            self.context()
        );
        assert!(
            digest(&self.root) == before,
            "{}: a second recover changed the store",
            self.context()
        );
    }
}

fn random_files(rng: &mut Rng) -> Files {
    let mut files = Files::new();
    for path in VERSION_FILES {
        if rng.chance(45) {
            files.insert(path.to_string(), rng.bytes(64));
        }
    }
    files
}

fn random_write(rng: &mut Rng, unit: String) -> Op {
    let path = DATA_FILES[rng.below(DATA_FILES.len() as u64) as usize].to_string();
    let bytes = (!rng.chance(25)).then(|| rng.bytes(48));
    Op::Write(unit, path, bytes)
}

/// The next random step (a failed start is two ops: mark, then start).
fn pick(rng: &mut Rng, model: &Model) -> Vec<Op> {
    let unit = if rng.chance(70) { "app" } else { "notes" }.to_string();
    let Some(m) = model.units.get(&unit) else {
        return vec![match rng.below(10) {
            0 => Op::Update(unit, random_files(rng)),
            1 => Op::Rollback(unit),
            _ => Op::Install(unit, random_files(rng)),
        }];
    };
    let later: Vec<u64> = m.versions.keys().copied().filter(|v| *v > 1).collect();
    let some_later = |rng: &mut Rng| later[rng.below(later.len() as u64) as usize];
    match rng.below(100) {
        0..=24 => vec![Op::Update(unit, random_files(rng))],
        25..=42 => vec![random_write(rng, unit)],
        43..=54 => vec![Op::Rollback(unit)],
        55..=62 => vec![Op::RollForward(unit)],
        63..=70 if m.current > 1 => vec![Op::Mark(unit.clone(), m.current), Op::Start(unit)],
        71..=75 => vec![Op::Start(unit)],
        76..=83 => vec![Op::Recover],
        84..=88 if !later.is_empty() => vec![Op::Damage(unit, some_later(rng))],
        89..=92 if !later.is_empty() => vec![Op::Mark(unit, some_later(rng))],
        93..=95 => vec![Op::Install(unit, random_files(rng))],
        _ => vec![random_write(rng, unit)],
    }
}

fn sweep_one(seed: u64, index: u64, stats: &mut Stats) {
    let dir = TempDir::new("sweep");
    let rng = Rng::new(seed ^ index.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let name = format!("seed {seed:#x} sequence {index}");
    let mut run = Run::new(dir.path(), rng, true, name, stats);
    let length = 5 + run.rng.below(16);
    for _ in 0..length {
        for op in pick(&mut run.rng, &run.model) {
            let crash_at = match op.kind() {
                Some(kind) if run.rng.chance(60) => Some(1 + run.rng.below(run.stats.limit(kind))),
                _ => None,
            };
            run.apply(op, crash_at, None);
        }
    }
    let crash_at = run
        .rng
        .chance(60)
        .then(|| 1 + run.rng.below(run.stats.limit(RECOVER)));
    run.apply(Op::Recover, crash_at, None);
    run.check_settled();
    run.stats.sequences += 1;
}

fn env_number(name: &str, default: u64) -> u64 {
    match std::env::var(name) {
        Ok(text) => match text.strip_prefix("0x") {
            Some(hex) => u64::from_str_radix(hex, 16),
            None => text.parse(),
        }
        .unwrap_or_else(|_| panic!("{name} must be a number")),
        Err(_) => default,
    }
}

#[test]
fn randomised_crash_sweep() {
    let sequences = env_number("ZENITH_SWEEP_SEQUENCES", 4000);
    let seed = env_number("ZENITH_SWEEP_SEED", 0x2026_1124);
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get() as u64)
        .clamp(2, 8);
    let clock = Instant::now();
    let stats = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|t| {
                scope.spawn(move || {
                    let mut stats = Stats::default();
                    for index in (t..sequences).step_by(threads as usize) {
                        sweep_one(seed, index, &mut stats);
                    }
                    stats
                })
            })
            .collect();
        let mut total = Stats::default();
        for worker in workers {
            total.merge(worker.join().expect("a sweep thread failed"));
        }
        total
    });
    eprintln!(
        "randomised sweep: {} sequences, {} store operations, {} crashes injected mid-operation \
         and {} inside recover, {} distinct crash points ({}); after recover {} finished, {} undone, \
         {} with both outcomes alike; {} refused as expected; seed {seed:#x}, {:.1} s",
        stats.sequences,
        stats.operations,
        stats.crashes,
        stats.recover_crashes,
        stats.points.len(),
        stats.points_by_kind(),
        stats.finished,
        stats.undone,
        stats.either,
        stats.refusals,
        clock.elapsed().as_secs_f64()
    );
    assert_eq!(stats.sequences, sequences);
    assert!(
        stats.finished > 0 && stats.undone > 0,
        "both outcomes should occur"
    );
    for (kind, name) in KINDS.iter().enumerate() {
        assert!(
            stats.points.iter().any(|(k, _)| *k == kind),
            "no crash was injected into {name}"
        );
    }
}

fn files(list: &[(&str, &[u8])]) -> Files {
    list.iter()
        .map(|(p, b)| (p.to_string(), b.to_vec()))
        .collect()
}

/// Scripted set-ups whose last op is crashed after every step in turn.
fn scripts() -> Vec<(&'static str, Vec<Op>)> {
    let app = || "app".to_string();
    let install = || {
        Op::Install(
            app(),
            files(&[("app.bin", b"one"), ("lib/core.so", b"core one")]),
        )
    };
    let update = |tag: &[u8]| Op::Update(app(), files(&[("app.bin", tag), ("lib/x/y.so", b"y")]));
    let write = |path: &str, bytes: &[u8]| Op::Write(app(), path.to_string(), Some(bytes.to_vec()));
    vec![
        ("install", vec![install()]),
        (
            "update",
            vec![
                install(),
                write("settings.txt", b"one's settings"),
                write("notes/a.txt", b"a"),
                update(b"two"),
            ],
        ),
        (
            "rollback",
            vec![
                install(),
                write("settings.txt", b"one's settings"),
                update(b"two"),
                write("settings.txt", b"two's settings"),
                write("notes/deep/b.txt", b"b"),
                Op::Rollback(app()),
            ],
        ),
        (
            "failed start",
            vec![
                install(),
                write("settings.txt", b"one"),
                update(b"two"),
                write("settings.txt", b"two"),
                update(b"three"),
                write("settings.txt", b"three"),
                Op::Mark(app(), 3),
                Op::Mark(app(), 2),
                Op::Start(app()),
            ],
        ),
        (
            "roll forward",
            vec![
                install(),
                write("settings.txt", b"one's settings"),
                update(b"two"),
                write("settings.txt", b"two's settings"),
                write("notes/deep/b.txt", b"b"),
                Op::Rollback(app()),
                write("settings.txt", b"one's settings, later"),
                Op::RollForward(app()),
            ],
        ),
        (
            "recover",
            vec![
                install(),
                write("cache.bin", b"c"),
                update(b"two"),
                Op::Damage(app(), 2),
                Op::Recover,
            ],
        ),
    ]
}

#[test]
fn every_crash_point_of_each_scripted_operation() {
    let mut stats = Stats::default();
    let mut runs = 0;
    for (name, script) in scripts() {
        let (last, setup) = script.split_last().expect("a script");
        let nested = matches!(last, Op::Update(..) | Op::Rollback(_) | Op::RollForward(_));
        let mut k = 1;
        loop {
            let mut recover_at = nested.then_some(1);
            let crashed = loop {
                let dir = TempDir::new("every-step");
                let label =
                    format!("script {name}, crash after step {k}, recover crash {recover_at:?}");
                let mut run = Run::new(dir.path(), Rng::new(k), false, label, &mut stats);
                for op in setup {
                    run.apply(op.clone(), None, None);
                }
                let crashed = run.apply(last.clone(), Some(k), recover_at);
                run.check_settled();
                runs += 1;
                match recover_at {
                    Some(j) if crashed && run.recover_crashed => recover_at = Some(j + 1),
                    _ => break crashed,
                }
            };
            if !crashed {
                break;
            }
            k += 1;
        }
        assert!(
            k > 5,
            "the {name} script should take several steps, took {}",
            k - 1
        );
    }
    eprintln!(
        "every-step test: {runs} runs, {} distinct crash points ({}), {} crashes inside recover",
        stats.points.len(),
        stats.points_by_kind(),
        stats.recover_crashes
    );
}
