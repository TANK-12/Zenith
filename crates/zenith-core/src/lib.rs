//! Zenith's core, Phase 0: the undo store (v0), the mechanism behind creed
//! line 1, "Never breaks your stuff: every change undoes in one move".
//!
//! The API is unstable: this is v0 and it will change in Phase 1.
//!
//! A [`Store`] lives in one folder and holds units (an app, a tool, a set of
//! settings). On disk each unit keeps:
//!
//! - `versions/<n>/`: the files of version n, never changed once committed.
//!   A completeness marker, written last, says the version is whole.
//! - `current`: a small file naming the current version. It is replaced in
//!   one atomic move: write a temp file, flush it, rename it over the old
//!   one, flush the folder.
//! - `data/`: the unit's live data, which the running unit may change.
//! - `snapshots/<n>/`: a copy of `data/` taken just before the update that
//!   made version n, so rolling back from n puts that data back.
//! - `kept/<n>/`: the data a rollback from version n replaced, so
//!   [`Store::roll_forward`] can undo that rollback.
//! - `history`: what happened to the unit, one line per change.
//! - `journal`: there only while a change is under way. It records the
//!   intent before anything else moves, so [`Store::recover`] can finish or
//!   undo a change that a crash stopped part way.
//!
//! Beside `units/`, the store keeps an empty `lock` file: every changing
//! operation holds an exclusive lock on it, so stores open on one folder
//! take turns.
//!
//! Every file is plain text or the unit's own bytes (creed 7: plain files).
//!
//! Not built yet (Phase 1 and later): a daemon, IPC, a window, pruning of
//! old versions and kept data, and keeping file permissions or timestamps
//! in versions and snapshots.

mod error;
mod format;
mod fsx;
mod store;

pub use error::{Error, Result};
pub use format::{Change, Event, Reason};
pub use store::{FailedStart, Repair, StartCheck, StartProbe, Started, Store, VersionInfo};

/// This crate's name, as the dev map and logs show it.
pub const NAME: &str = "zenith-core";

#[cfg(test)]
mod sweep;
#[cfg(test)]
mod testkit;
#[cfg(test)]
mod tests;
