//! The undo store: install, update, rollback, start, recover and history.
//!
//! Every change follows the same order: write the journal (the intent),
//! move files, flip the `current` pointer, record the history line, tidy up,
//! remove the journal. [`Store::recover`] reads a journal left by a crash
//! and either finishes the change or undoes it:
//!
//! - install: no pointer yet means it never happened, so the unit folder
//!   goes; a pointer means it finishes.
//! - update: the pointer flip is the commit point. Before it, the new
//!   version and its snapshot are removed; after it, the change finishes.
//! - rollback and roll forward: always finish, because everything they
//!   need (the other version, its snapshot or kept data) was already
//!   committed before they began.
//!
//! Every changing operation holds an exclusive lock on the store's `lock`
//! file from start to end, so two stores open on one folder (two processes,
//! or two threads) take turns instead of mixing their steps.

use crate::error::{Error, Result};
use crate::format::{self, Change, Entry, Event, Journal, Meta, Reason};
use crate::fsx::{self, io, Fs};
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const LOCK: &str = "lock";
const UNITS: &str = "units";
const CURRENT: &str = "current";
const JOURNAL: &str = "journal";
const HISTORY: &str = "history";
const VERSIONS: &str = "versions";
const SNAPSHOTS: &str = "snapshots";
const KEPT: &str = "kept";
const DATA: &str = "data";
const DATA_INCOMING: &str = "data.incoming";
const FILES: &str = "files";
const MANIFEST: &str = "manifest";
const META: &str = "meta";
const COMPLETE: &str = "complete";

/// A start probe: says whether a version of a unit starts, on top of the
/// store's own integrity check. It gets the unit name and version number and
/// returns `Err(why)` for a failed start. Tests use it to mark a version as
/// failing; Phase 1 will plug in the real "did it come up" check.
pub type StartProbe = Box<dyn Fn(&str, u64) -> std::result::Result<(), String> + Send>;

/// The result of a start check on one version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartCheck {
    /// The marker and every listed file are intact, and the probe passed.
    Starts,
    /// It would not start, and why.
    Fails(String),
}

/// One automatic fall-back after a failed start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedStart {
    /// The version that failed.
    pub version: u64,
    /// The version the store went back to.
    pub went_back_to: u64,
    /// Why it failed.
    pub why: String,
}

/// What [`Store::start`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Started {
    /// The version that passed its start check and is now current.
    pub version: u64,
    /// Versions that failed first, newest first; empty when the current
    /// version started straight away.
    pub fell_back: Vec<FailedStart>,
}

/// One thing [`Store::recover`] repaired.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Repair {
    /// An install that never reached its pointer was removed.
    RemovedPartialInstall {
        /// The unit's name.
        unit: String,
    },
    /// A change that had passed its commit point was finished.
    Finished {
        /// The unit's name.
        unit: String,
        /// The change.
        change: Change,
    },
    /// An update that never reached its pointer flip was undone.
    Undone {
        /// The unit's name.
        unit: String,
        /// The change that was undone.
        change: Change,
    },
    /// The pointer was missing, did not read back or named a version that
    /// is not there, so it now names the version the history last put in
    /// use, or the newest intact one when that cannot be used.
    Repointed {
        /// The unit's name.
        unit: String,
        /// The version it names now.
        to: u64,
        /// What was wrong with it.
        why: String,
    },
    /// The current version failed its start check, so the store fell back.
    FellBack {
        /// The unit's name.
        unit: String,
        /// What failed and where it went.
        failed: FailedStart,
    },
}

/// One version of a unit, as [`Store::history`] lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionInfo {
    /// The version number.
    pub version: u64,
    /// The version that was current when this one was made (none for the
    /// install, or when the version is too damaged to say).
    pub previous: Option<u64>,
    /// Whether the pointer names this version.
    pub current: bool,
    /// Whether its marker and files pass the integrity check.
    pub intact: bool,
    /// Whether the data snapshot taken before it was made is there.
    pub has_snapshot: bool,
    /// Whether the data a rollback left behind on this version is kept, so
    /// [`Store::roll_forward`] can bring it back.
    pub has_kept_data: bool,
    /// Every history line that made, left or returned to this version.
    pub changes: Vec<Event>,
}

/// The paths of one unit's folder.
struct UnitDir {
    name: String,
    dir: PathBuf,
}

impl UnitDir {
    fn at(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
    fn current(&self) -> PathBuf {
        self.at(CURRENT)
    }
    fn journal(&self) -> PathBuf {
        self.at(JOURNAL)
    }
    fn history(&self) -> PathBuf {
        self.at(HISTORY)
    }
    fn versions(&self) -> PathBuf {
        self.at(VERSIONS)
    }
    fn snapshots(&self) -> PathBuf {
        self.at(SNAPSHOTS)
    }
    fn kept_dir(&self) -> PathBuf {
        self.at(KEPT)
    }
    fn data(&self) -> PathBuf {
        self.at(DATA)
    }
    fn data_incoming(&self) -> PathBuf {
        self.at(DATA_INCOMING)
    }
    fn version(&self, n: u64) -> PathBuf {
        self.versions().join(n.to_string())
    }
    fn snapshot(&self, n: u64) -> PathBuf {
        self.snapshots().join(n.to_string())
    }
    fn snapshot_partial(&self, n: u64) -> PathBuf {
        self.snapshots().join(format!("{n}.partial"))
    }
    fn kept(&self, n: u64) -> PathBuf {
        self.kept_dir().join(n.to_string())
    }
}

/// An undo store rooted at one folder (API unstable, v0).
///
/// Several stores may be open on one folder: every changing operation
/// (install, update, rollback, roll forward, start, recover) takes the
/// store's lock first and waits for its turn. After a crash or a restart,
/// call [`Store::recover`] before anything else.
pub struct Store {
    root: PathBuf,
    fs: Fs,
    probe: Option<StartProbe>,
    lock_wait: Option<Duration>,
}

impl Store {
    /// Opens the store at `root`, creating the folder if it is new. Opening
    /// never repairs anything: call [`Store::recover`] for that.
    pub fn open(root: impl Into<PathBuf>) -> Result<Store> {
        let root = root.into();
        let units = root.join(UNITS);
        fs::create_dir_all(&units).map_err(io("create the store folder", &units))?;
        open_lock_file(&root.join(LOCK))?;
        Ok(Store {
            root,
            fs: Fs::default(),
            probe: None,
            lock_wait: None,
        })
    }

    /// The folder the store lives in.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Sets the start probe, an extra check a version must pass to count as
    /// started (see [`StartProbe`]).
    pub fn set_start_probe(
        &mut self,
        probe: impl Fn(&str, u64) -> std::result::Result<(), String> + Send + 'static,
    ) {
        self.probe = Some(Box::new(probe));
    }

    /// The installed units, sorted by name.
    pub fn units(&self) -> Result<Vec<String>> {
        Ok(self
            .unit_names()?
            .into_iter()
            .filter(|name| self.root.join(UNITS).join(name).join(CURRENT).is_file())
            .collect())
    }

    /// The version the unit's pointer names.
    pub fn current(&self, unit: &str) -> Result<u64> {
        let u = self.installed(unit)?;
        self.read_current(&u)
    }

    /// The unit's live data folder, where the running unit keeps its state.
    pub fn data_dir(&self, unit: &str) -> Result<PathBuf> {
        Ok(self.unit(unit)?.data())
    }

    /// The folder holding the files of one version. Treat it as read-only.
    pub fn version_files(&self, unit: &str, version: u64) -> Result<PathBuf> {
        Ok(self.unit(unit)?.version(version).join(FILES))
    }

    /// Installs a new unit as version 1 with these files (paths relative,
    /// "/" between folders) and an empty data folder.
    pub fn install(&self, unit: &str, files: &[(&str, &[u8])]) -> Result<u64> {
        let _lock = self.lock()?;
        let u = self.unit(unit)?;
        let files = check_files(files)?;
        if u.current().exists() {
            return Err(Error::AlreadyInstalled { unit: u.name });
        }
        if u.dir.exists() {
            return Err(Error::Interrupted { unit: u.name });
        }
        let journal = Journal {
            event: 1,
            change: Change::Installed { version: 1 },
        };
        self.fs.create_dir(&u.dir)?;
        let made = self
            .fs
            .atomic_write(&u.journal(), &journal.encode())
            .and_then(|()| self.fs.create_dir(&u.versions()))
            .and_then(|()| self.write_version(&u, 1, None, &files))
            .and_then(|()| self.fs.create_dir(&u.snapshots()))
            .and_then(|()| self.fs.create_dir(&u.kept_dir()))
            .and_then(|()| self.fs.create_dir(&u.data()))
            .and_then(|()| {
                self.fs
                    .atomic_write(&u.current(), &format::encode_pointer(1))
            });
        if let Err(e) = made {
            if !e.is_crash() && !u.current().exists() {
                // Best effort: whatever is left, recover removes it.
                let _ = self.fs.remove_tree(&u.dir);
            }
            return Err(e);
        }
        self.finish(&u, &journal)?;
        Ok(1)
    }

    /// Makes a new version from these files and makes it current. The data
    /// folder is snapshotted first, so a rollback can put it back. Returns
    /// the new version number.
    pub fn update(&self, unit: &str, files: &[(&str, &[u8])]) -> Result<u64> {
        let _lock = self.lock()?;
        let u = self.ready(unit)?;
        let files = check_files(files)?;
        let from = self.read_current(&u)?;
        let to = self.max_version(&u)? + 1;
        let journal = Journal {
            event: self.last_seq(&u)? + 1,
            change: Change::Updated { from, to },
        };
        self.fs.atomic_write(&u.journal(), &journal.encode())?;
        let made = self
            .snapshot_data(&u, to)
            .and_then(|()| self.write_version(&u, to, Some(from), &files))
            .and_then(|()| {
                self.fs
                    .atomic_write(&u.current(), &format::encode_pointer(to))
            });
        if let Err(e) = made {
            if !e.is_crash() && self.read_current(&u).ok() != Some(to) {
                // Best effort: if this fails too, the journal stays and
                // recover undoes the update.
                let _ = self.undo_update(&u, to);
            }
            return Err(e);
        }
        self.finish(&u, &journal)?;
        Ok(to)
    }

    /// Goes back one version in one move: the pointer returns to the version
    /// that was current before this one was made, and the data folder is
    /// restored from the snapshot taken then. The data it replaces is kept
    /// (in `kept/<version left>`), so [`Store::roll_forward`] undoes the
    /// rollback. Returns the version now current. If it stops part way, the
    /// unit waits for [`Store::recover`], which finishes the rollback.
    pub fn rollback(&self, unit: &str) -> Result<u64> {
        let _lock = self.lock()?;
        let u = self.ready(unit)?;
        let from = self.read_current(&u)?;
        let to = self
            .previous_of(&u, from)?
            .ok_or_else(|| Error::NothingToRollBack {
                unit: u.name.clone(),
                version: from,
            })?;
        self.roll_back(&u, from, to, Reason::Asked)
    }

    /// Undoes the latest rollback onto the current version in one move,
    /// whether it was asked for or came from a failed start: the pointer
    /// goes forward to the version that rollback left, and the data that
    /// was live under it comes back. The data live now becomes that
    /// version's snapshot, so rolling back again brings it back too.
    /// Returns the version now current. If it stops part way, the unit
    /// waits for [`Store::recover`], which finishes it.
    pub fn roll_forward(&self, unit: &str) -> Result<u64> {
        let _lock = self.lock()?;
        let u = self.ready(unit)?;
        let from = self.read_current(&u)?;
        let to = self
            .forward_of(&u, from)?
            .ok_or_else(|| Error::NothingToRollForward {
                unit: u.name.clone(),
                version: from,
            })?;
        let journal = Journal {
            event: self.last_seq(&u)? + 1,
            change: Change::RolledForward { from, to },
        };
        self.fs.atomic_write(&u.journal(), &journal.encode())?;
        self.redo_roll_forward(&u, to)?;
        self.finish(&u, &journal)?;
        Ok(to)
    }

    /// Runs the start check on one version without changing anything: the
    /// completeness marker and every listed file must be intact, nothing
    /// unlisted may be there, and the start probe (if set) must pass.
    pub fn check(&self, unit: &str, version: u64) -> Result<StartCheck> {
        let u = self.installed(unit)?;
        Ok(match self.starts(&u, version) {
            Ok(()) => StartCheck::Starts,
            Err(why) => StartCheck::Fails(why),
        })
    }

    /// Starts the unit: checks the current version, and if it fails, rolls
    /// back by itself and checks again, until a version starts. Fails only
    /// when even the first version will not start, and then changes nothing
    /// further.
    pub fn start(&self, unit: &str) -> Result<Started> {
        let _lock = self.lock()?;
        let u = self.ready(unit)?;
        self.start_unit(&u)
    }

    /// Repairs the store after a crash, for every unit: finishes or undoes a
    /// change that stopped part way, removes leftovers, then runs the start
    /// check and falls back from a version that does not start. Afterwards
    /// every unit's pointer names a complete version that starts, and its
    /// data is what that version expects. Running it again does nothing.
    ///
    /// A unit that cannot be repaired (say, not even its first version
    /// starts) does not stop the others: every unit is tried, then the first
    /// such error is returned.
    pub fn recover(&self) -> Result<Vec<Repair>> {
        let _lock = self.lock()?;
        let mut repairs = Vec::new();
        let mut first_error = None;
        for name in self.unit_names()? {
            if let Err(e) = self.recover_unit(&self.unit(&name)?, &mut repairs) {
                if e.is_crash() {
                    return Err(e);
                }
                first_error.get_or_insert(e);
            }
        }
        match first_error {
            Some(e) => Err(e),
            None => Ok(repairs),
        }
    }

    /// Lists the unit's versions, oldest first, with what happened to each.
    pub fn history(&self, unit: &str) -> Result<Vec<VersionInfo>> {
        let u = self.installed(unit)?;
        let current = self.read_current(&u)?;
        let events = self.read_events(&u)?;
        let mut list = Vec::new();
        for version in self.version_numbers(&u)? {
            list.push(VersionInfo {
                version,
                previous: self.previous_of(&u, version).ok().flatten(),
                current: version == current,
                intact: self.intact(&u, version).is_ok(),
                has_snapshot: u.snapshot(version).is_dir(),
                has_kept_data: u.kept(version).is_dir(),
                changes: events
                    .iter()
                    .filter(|e| e.change.touches(version))
                    .cloned()
                    .collect(),
            });
        }
        Ok(list)
    }

    /// The unit's history lines, oldest first.
    pub fn events(&self, unit: &str) -> Result<Vec<Event>> {
        let u = self.installed(unit)?;
        self.read_events(&u)
    }

    /// Tests: stop the next operation after step `k` (or never), counting
    /// steps from zero again.
    #[cfg(test)]
    pub(crate) fn crash_after(&self, k: Option<u64>) {
        self.fs.arm(k);
    }

    /// Tests: the file steps taken since the last [`Store::crash_after`].
    #[cfg(test)]
    pub(crate) fn steps(&self) -> u64 {
        self.fs.steps()
    }

    /// Sets how long a change waits for the store's lock before it gives up
    /// with [`Error::Busy`]. `None`, the default, waits as long as it takes.
    pub fn set_lock_wait(&mut self, wait: Option<Duration>) {
        self.lock_wait = wait;
    }

    /// Waits for, then holds, the store's exclusive lock until the file
    /// returned is dropped. With a lock wait set, gives up after it.
    fn lock(&self) -> Result<File> {
        let path = self.root.join(LOCK);
        let file = open_lock_file(&path)?;
        let Some(wait) = self.lock_wait else {
            file.lock().map_err(io("lock", &path))?;
            return Ok(file);
        };
        let started = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::WouldBlock) if started.elapsed() < wait => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(TryLockError::WouldBlock) => {
                    return Err(Error::Busy {
                        waited_ms: started.elapsed().as_millis() as u64,
                    })
                }
                Err(TryLockError::Error(e)) => return Err(io("lock", &path)(e)),
            }
        }
    }

    fn unit(&self, name: &str) -> Result<UnitDir> {
        check_unit_name(name)?;
        Ok(UnitDir {
            name: name.to_string(),
            dir: self.root.join(UNITS).join(name),
        })
    }

    fn installed(&self, name: &str) -> Result<UnitDir> {
        let u = self.unit(name)?;
        if !u.current().is_file() {
            return Err(Error::NotInstalled { unit: u.name });
        }
        Ok(u)
    }

    /// Installed, with no change stopped part way.
    fn ready(&self, name: &str) -> Result<UnitDir> {
        let u = self.installed(name)?;
        if u.journal().exists() {
            return Err(Error::Interrupted { unit: u.name });
        }
        Ok(u)
    }

    fn unit_names(&self) -> Result<Vec<String>> {
        let units = self.root.join(UNITS);
        let mut names = Vec::new();
        for entry in fs::read_dir(&units).map_err(io("list the folder", &units))? {
            let entry = entry.map_err(io("list the folder", &units))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            if is_dir && check_unit_name(&name).is_ok() {
                names.push(name);
            }
        }
        names.sort();
        Ok(names)
    }

    fn read_current(&self, u: &UnitDir) -> Result<u64> {
        let path = u.current();
        let bytes = fs::read(&path).map_err(io("read", &path))?;
        format::decode_pointer(&bytes).ok_or_else(|| Error::Damaged {
            path,
            why: "it does not name a version".to_string(),
        })
    }

    fn read_events(&self, u: &UnitDir) -> Result<Vec<Event>> {
        let path = u.history();
        match fs::read(&path) {
            Ok(bytes) => format::decode_history(&bytes).ok_or_else(|| Error::Damaged {
                path,
                why: "its lines do not read back".to_string(),
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(io("read", &path)(e)),
        }
    }

    fn read_journal(&self, u: &UnitDir) -> Result<Journal> {
        let path = u.journal();
        let bytes = fs::read(&path).map_err(io("read", &path))?;
        Journal::decode(&bytes).ok_or_else(|| Error::Damaged {
            path,
            why: "its checksum or lines do not match".to_string(),
        })
    }

    fn last_seq(&self, u: &UnitDir) -> Result<u64> {
        Ok(self.read_events(u)?.last().map_or(0, |e| e.seq))
    }

    fn version_numbers(&self, u: &UnitDir) -> Result<Vec<u64>> {
        let dir = u.versions();
        let mut numbers = Vec::new();
        for entry in fs::read_dir(&dir).map_err(io("list the folder", &dir))? {
            let entry = entry.map_err(io("list the folder", &dir))?;
            if let Ok(n) = entry.file_name().to_string_lossy().parse::<u64>() {
                numbers.push(n);
            }
        }
        numbers.sort_unstable();
        Ok(numbers)
    }

    fn max_version(&self, u: &UnitDir) -> Result<u64> {
        Ok(self.version_numbers(u)?.last().copied().unwrap_or(0))
    }

    /// The version that was current when `version` was made. The meta file
    /// says, when the marker vouches for it; otherwise the history does.
    fn previous_of(&self, u: &UnitDir, version: u64) -> Result<Option<u64>> {
        let dir = u.version(version);
        let read = |name: &str| fs::read(dir.join(name)).ok();
        if let (Some(manifest), Some(meta), Some(mark)) =
            (read(MANIFEST), read(META), read(COMPLETE))
        {
            if mark == format::marker(&manifest, &meta) {
                if let Some(meta) = Meta::decode(&meta).filter(|m| m.version == version) {
                    return Ok(meta.previous);
                }
            }
        }
        for event in self.read_events(u)? {
            match event.change {
                Change::Installed { version: v } if v == version => return Ok(None),
                Change::Updated { from, to } if to == version => return Ok(Some(from)),
                _ => {}
            }
        }
        Err(Error::Damaged {
            path: dir,
            why: "neither its meta file nor the history says which version came before it"
                .to_string(),
        })
    }

    /// The version the latest rollback onto `current` left, if the data it
    /// left behind is still kept.
    fn forward_of(&self, u: &UnitDir, current: u64) -> Result<Option<u64>> {
        Ok(self
            .read_events(u)?
            .iter()
            .rev()
            .find_map(|e| match e.change {
                Change::RolledBack { from, to, .. } if to == current && u.kept(from).is_dir() => {
                    Some(from)
                }
                _ => None,
            }))
    }

    /// The integrity half of the start check.
    fn intact(&self, u: &UnitDir, version: u64) -> std::result::Result<(), String> {
        let dir = u.version(version);
        let read = |name: &str| {
            fs::read(dir.join(name)).map_err(|_| format!("its {name} file is missing"))
        };
        let mark = read(COMPLETE).map_err(|_| "its completeness marker is missing".to_string())?;
        let manifest = read(MANIFEST)?;
        let meta = read(META)?;
        if mark != format::marker(&manifest, &meta) {
            return Err("its completeness marker does not match its manifest".to_string());
        }
        let entries =
            format::decode_manifest(&manifest).ok_or("its manifest does not read back")?;
        Meta::decode(&meta)
            .filter(|m| m.version == version)
            .ok_or("its meta file does not read back")?;
        let files = dir.join(FILES);
        let mut listed = BTreeSet::new();
        for entry in &entries {
            let bytes = fs::read(files.join(&entry.path))
                .map_err(|_| format!("its file {} is missing", entry.path))?;
            if bytes.len() as u64 != entry.size || format::fnv64(&bytes) != entry.hash {
                return Err(format!("its file {} is damaged", entry.path));
            }
            listed.insert(entry.path.as_str());
        }
        let present = fsx::list_files(&files).map_err(|e| e.to_string())?;
        if let Some(extra) = present.iter().find(|p| !listed.contains(p.as_str())) {
            return Err(format!("its file {extra} is not in its manifest"));
        }
        Ok(())
    }

    /// The whole start check: integrity, then the probe.
    fn starts(&self, u: &UnitDir, version: u64) -> std::result::Result<(), String> {
        self.intact(u, version)?;
        match &self.probe {
            Some(probe) => {
                probe(&u.name, version).map_err(|why| format!("the start probe says: {why}"))
            }
            None => Ok(()),
        }
    }

    fn start_unit(&self, u: &UnitDir) -> Result<Started> {
        let mut fell_back = Vec::new();
        loop {
            let version = self.read_current(u)?;
            let why = match self.starts(u, version) {
                Ok(()) => return Ok(Started { version, fell_back }),
                Err(why) => why,
            };
            let to = match self.previous_of(u, version)? {
                Some(to) if u.snapshot(version).is_dir() => to,
                Some(_) => {
                    return Err(Error::NoVersionStarts {
                        unit: u.name.clone(),
                        version,
                        why: format!("{why}; and the snapshot to fall back with is missing"),
                    })
                }
                None => {
                    return Err(Error::NoVersionStarts {
                        unit: u.name.clone(),
                        version,
                        why,
                    })
                }
            };
            self.roll_back(u, version, to, Reason::FailedStart)?;
            fell_back.push(FailedStart {
                version,
                went_back_to: to,
                why,
            });
        }
    }

    fn recover_unit(&self, u: &UnitDir, repairs: &mut Vec<Repair>) -> Result<()> {
        // The history is first written after an install's pointer flip, so
        // no pointer and no history means the install never happened and its
        // folder holds nothing of anyone's.
        if !u.current().is_file() && !u.history().exists() && self.only_a_first_install(u)? {
            self.fs.remove_tree(&u.dir)?;
            repairs.push(Repair::RemovedPartialInstall {
                unit: u.name.clone(),
            });
            return Ok(());
        }
        if let Some(why) = self.pointer_damage(u) {
            self.repoint(u, why, repairs)?;
        }
        // A damaged history blocks every later change, so say so now.
        self.read_events(u)?;
        if u.journal().exists() {
            let journal = self.read_journal(u)?;
            let finished = match journal.change {
                Change::Installed { .. } => true,
                Change::Updated { to, .. } => self.read_current(u)? == to,
                Change::RolledBack { from, to, .. } => {
                    self.redo_rollback(u, from, to)?;
                    true
                }
                Change::RolledForward { to, .. } => {
                    self.redo_roll_forward(u, to)?;
                    true
                }
            };
            if finished {
                self.finish(u, &journal)?;
                repairs.push(Repair::Finished {
                    unit: u.name.clone(),
                    change: journal.change,
                });
            } else {
                self.undo_update(u, journal.change.now_current())?;
                repairs.push(Repair::Undone {
                    unit: u.name.clone(),
                    change: journal.change,
                });
            }
        }
        for name in [JOURNAL, CURRENT, HISTORY] {
            self.fs.remove_file(&fsx::tmp_path(&u.at(name)))?;
        }
        let started = self.start_unit(u)?;
        for failed in started.fell_back {
            repairs.push(Repair::FellBack {
                unit: u.name.clone(),
                failed,
            });
        }
        Ok(())
    }

    /// Whether the unit holds nothing but what a first install leaves before
    /// its pointer flip: no version above 1 and no data.
    fn only_a_first_install(&self, u: &UnitDir) -> Result<bool> {
        let versions = self.version_numbers(u).unwrap_or_default();
        if versions.iter().any(|&v| v > 1) {
            return Ok(false);
        }
        let data = u.data();
        Ok(match fs::read_dir(&data) {
            Ok(mut entries) => entries.next().is_none(),
            Err(_) => true,
        })
    }

    /// What is wrong with the unit's pointer, if anything: missing, not
    /// readable as a version, or naming a version folder that is not there.
    fn pointer_damage(&self, u: &UnitDir) -> Option<String> {
        if !u.current().is_file() {
            return Some("the pointer file was missing".to_string());
        }
        match self.read_current(u) {
            Err(_) => Some("the pointer file did not name a version".to_string()),
            Ok(v) if !u.version(v).is_dir() => {
                Some(format!("the pointer named version {v}, which is not there"))
            }
            Ok(_) => None,
        }
    }

    /// Points a damaged pointer at the version the history says was in use
    /// last (so a rollback is not quietly reversed), or, when that one is not
    /// intact or the history is empty, the newest intact version. Data and
    /// history are kept as they are. While a change is still in flight its
    /// journal needs the real pointer to finish or undo it, so then nothing
    /// is touched and the damage is reported instead.
    fn repoint(&self, u: &UnitDir, why: String, repairs: &mut Vec<Repair>) -> Result<()> {
        if u.journal().exists() {
            return Err(Error::Damaged {
                path: u.current(),
                why: format!("{why} while a change was in flight, so recover leaves it alone"),
            });
        }
        // The newest intact version at or below the one last in use, so a
        // rollback is never quietly reversed; with no history, the newest.
        let ceiling = self
            .read_events(u)?
            .last()
            .map_or(u64::MAX, |e| e.change.now_current());
        let to = self
            .version_numbers(u)?
            .into_iter()
            .rev()
            .filter(|&v| v <= ceiling)
            .find(|&v| self.intact(u, v).is_ok());
        let Some(to) = to else {
            return Err(Error::Damaged {
                path: u.current(),
                why: format!("{why} and no version is intact to point at"),
            });
        };
        self.fs
            .atomic_write(&u.current(), &format::encode_pointer(to))?;
        repairs.push(Repair::Repointed {
            unit: u.name.clone(),
            to,
            why,
        });
        Ok(())
    }

    /// Writes version `n`: its files, manifest and meta, then the
    /// completeness marker last.
    fn write_version(
        &self,
        u: &UnitDir,
        n: u64,
        previous: Option<u64>,
        files: &[(String, &[u8])],
    ) -> Result<()> {
        let dir = u.version(n);
        let files_dir = dir.join(FILES);
        self.fs.create_dir(&dir)?;
        self.fs.create_dir(&files_dir)?;
        let mut entries = Vec::new();
        for (path, bytes) in files {
            self.fs.create_parents(&files_dir, path)?;
            self.fs.write_new(&files_dir.join(path), bytes)?;
            entries.push(Entry {
                path: path.clone(),
                size: bytes.len() as u64,
                hash: format::fnv64(bytes),
            });
        }
        fsx::sync_tree(&files_dir)?;
        let manifest = format::encode_manifest(&entries);
        let meta = Meta {
            version: n,
            previous,
        }
        .encode();
        self.fs.write_new(&dir.join(MANIFEST), &manifest)?;
        self.fs.write_new(&dir.join(META), &meta)?;
        fsx::sync_dir(&dir)?;
        self.fs
            .write_new(&dir.join(COMPLETE), &format::marker(&manifest, &meta))?;
        fsx::sync_dir(&dir)?;
        fsx::sync_dir(&u.versions())
    }

    /// Copies the data folder to the snapshot for version `n`, through a
    /// partial folder that is renamed into place only when whole.
    fn snapshot_data(&self, u: &UnitDir, n: u64) -> Result<()> {
        let partial = u.snapshot_partial(n);
        self.fs.remove_tree(&partial)?;
        self.fs.remove_tree(&u.snapshot(n))?;
        self.fs.copy_tree(&u.data(), &partial)?;
        self.fs.rename(&partial, &u.snapshot(n))
    }

    fn roll_back(&self, u: &UnitDir, from: u64, to: u64, reason: Reason) -> Result<u64> {
        if !u.snapshot(from).is_dir() {
            return Err(Error::Damaged {
                path: u.snapshot(from),
                why: "the data snapshot taken before this version is missing".to_string(),
            });
        }
        if u.kept(from).exists() {
            return Err(Error::Damaged {
                path: u.kept(from),
                why: "data kept from an earlier rollback of this version is in the way, so it is left alone"
                    .to_string(),
            });
        }
        if !u.kept_dir().is_dir() {
            self.fs.create_dir(&u.kept_dir())?;
        }
        let journal = Journal {
            event: self.last_seq(u)? + 1,
            change: Change::RolledBack { from, to, reason },
        };
        self.fs.atomic_write(&u.journal(), &journal.encode())?;
        self.redo_rollback(u, from, to)?;
        self.finish(u, &journal)?;
        Ok(to)
    }

    /// The moving part of a rollback, safe to run again from any point:
    /// copy the snapshot to data.incoming, move data to kept/<from> (or make
    /// that empty when there is no data), move data.incoming to data, then
    /// point at `to`. kept/<from> is never there before a rollback begins,
    /// so once it is, data has moved aside and data.incoming is whole (it
    /// was flushed before that move).
    fn redo_rollback(&self, u: &UnitDir, from: u64, to: u64) -> Result<()> {
        let (data, kept, incoming) = (u.data(), u.kept(from), u.data_incoming());
        if !kept.exists() {
            self.fs.remove_tree(&incoming)?;
            self.fs.copy_tree(&u.snapshot(from), &incoming)?;
            if data.exists() {
                self.fs.rename(&data, &kept)?;
            } else {
                self.fs.create_dir(&kept)?;
            }
        }
        if !data.exists() {
            self.fs.rename(&incoming, &data)?;
        }
        self.fs
            .atomic_write(&u.current(), &format::encode_pointer(to))
    }

    /// The moving part of a roll forward to `to`, safe to run again from any
    /// point: replace snapshots/<to> with data, move kept/<to> to data, then
    /// point at `to`. While kept/<to> is there, a data folder means the live
    /// data has not moved yet; once kept/<to> has moved, only the pointer
    /// is left.
    fn redo_roll_forward(&self, u: &UnitDir, to: u64) -> Result<()> {
        let (data, kept, snapshot) = (u.data(), u.kept(to), u.snapshot(to));
        if kept.exists() {
            if data.exists() {
                self.fs.remove_tree(&snapshot)?;
                self.fs.rename(&data, &snapshot)?;
            }
            self.fs.rename(&kept, &data)?;
        }
        self.fs
            .atomic_write(&u.current(), &format::encode_pointer(to))
    }

    /// Removes everything an update wrote before its pointer flip. The
    /// marker goes first, so a half-removed version never looks complete.
    fn undo_update(&self, u: &UnitDir, to: u64) -> Result<()> {
        self.fs.remove_tree(&u.snapshot_partial(to))?;
        self.fs.remove_tree(&u.snapshot(to))?;
        self.fs.remove_file(&u.version(to).join(COMPLETE))?;
        self.fs.remove_tree(&u.version(to))?;
        self.fs.remove_file(&fsx::tmp_path(&u.current()))?;
        self.fs.remove_file(&u.journal())
    }

    /// The end of every change past its commit point: record the history
    /// line (once), clear a spare incoming folder, drop the journal.
    fn finish(&self, u: &UnitDir, journal: &Journal) -> Result<()> {
        let mut events = self.read_events(u)?;
        if events.last().map_or(0, |e| e.seq) < journal.event {
            events.push(Event {
                seq: journal.event,
                change: journal.change,
            });
            self.fs
                .atomic_write(&u.history(), &format::encode_history(&events))?;
        }
        self.fs.remove_tree(&u.data_incoming())?;
        self.fs.remove_file(&u.journal())
    }
}

/// Opens (making it if new) the empty file the store's lock is taken on.
fn open_lock_file(path: &Path) -> Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(io("open the lock file", path))
}

fn bad(name: &str, why: &'static str) -> Error {
    Error::BadName {
        name: name.to_string(),
        why,
    }
}

/// Unit names: 1 to 64 of a-z, A-Z, 0-9, '-', '_' and '.', starting with a
/// letter or digit.
fn check_unit_name(name: &str) -> Result<()> {
    let ok_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    if name.is_empty() || name.len() > 64 {
        return Err(bad(name, "a unit name has 1 to 64 characters"));
    }
    if !name.starts_with(|c: char| c.is_ascii_alphanumeric()) || !name.chars().all(ok_char) {
        return Err(bad(
            name,
            "a unit name starts with a letter or digit and uses only letters, digits, '-', '_' and '.'",
        ));
    }
    Ok(())
}

/// File paths: relative, "/" between parts, no empty, "." or ".." parts and
/// no control characters.
fn check_path(path: &str) -> Result<()> {
    if path.is_empty() || path.len() > 4096 {
        return Err(bad(path, "a file path has 1 to 4096 characters"));
    }
    if path.chars().any(char::is_control) {
        return Err(bad(path, "a file path may not hold control characters"));
    }
    if path
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(bad(
            path,
            "a file path is relative, with no empty, '.' or '..' parts",
        ));
    }
    Ok(())
}

fn check_files<'a>(files: &[(&str, &'a [u8])]) -> Result<Vec<(String, &'a [u8])>> {
    let mut out: Vec<(String, &'a [u8])> = Vec::with_capacity(files.len());
    let mut seen = BTreeSet::new();
    for (path, bytes) in files {
        check_path(path)?;
        if !seen.insert(*path) {
            return Err(bad(path, "the same path is listed twice"));
        }
        out.push(((*path).to_string(), bytes));
    }
    for (path, _) in &out {
        let mut prefix = path.as_str();
        while let Some((parent, _)) = prefix.rsplit_once('/') {
            if seen.contains(parent) {
                return Err(bad(parent, "a path is used both as a file and as a folder"));
            }
            prefix = parent;
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}
