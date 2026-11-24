//! The one error type of the undo store.

use std::fmt;
use std::io;
use std::path::PathBuf;

/// Shorthand for results whose error is the store's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

/// What can go wrong in the undo store.
#[derive(Debug)]
pub enum Error {
    /// A file system call failed.
    Io {
        /// What the store was doing, in plain words.
        what: &'static str,
        /// The file or folder it was working on.
        path: PathBuf,
        /// The system's own error.
        source: io::Error,
    },
    /// A unit name or file path the store will not accept.
    BadName {
        /// The name as given.
        name: String,
        /// Why it is refused.
        why: &'static str,
    },
    /// The unit has not been installed.
    NotInstalled {
        /// The unit's name.
        unit: String,
    },
    /// The unit is already installed; use [`crate::Store::update`].
    AlreadyInstalled {
        /// The unit's name.
        unit: String,
    },
    /// The current version is the first one, so there is nothing to go back to.
    NothingToRollBack {
        /// The unit's name.
        unit: String,
        /// Its current version.
        version: u64,
    },
    /// No rollback onto the current version left data to bring back, so
    /// there is nothing to roll forward to.
    NothingToRollForward {
        /// The unit's name.
        unit: String,
        /// Its current version.
        version: u64,
    },
    /// An earlier change to this unit stopped part way; run
    /// [`crate::Store::recover`] before changing it again.
    Interrupted {
        /// The unit's name.
        unit: String,
    },
    /// A store file is missing or not in the expected form.
    Damaged {
        /// The file or folder.
        path: PathBuf,
        /// What is wrong with it.
        why: String,
    },
    /// The data folder holds something a snapshot cannot copy: files,
    /// folders and symbolic links are kept, sockets and FIFOs are skipped,
    /// and anything else (a device, say) is refused.
    Unsupported {
        /// The thing that could not be copied.
        path: PathBuf,
    },
    /// The current version fails its start check and there is no earlier
    /// version to fall back on.
    NoVersionStarts {
        /// The unit's name.
        unit: String,
        /// The version that failed.
        version: u64,
        /// Why it failed.
        why: String,
    },
    /// Another change held the store's lock for longer than the lock wait
    /// (see [`crate::Store::set_lock_wait`]).
    Busy {
        /// How long this change waited, in milliseconds.
        waited_ms: u64,
    },
    /// Tests only: the failure-injection hook stopped the operation here,
    /// as if the machine had lost power.
    #[cfg(test)]
    InjectedCrash {
        /// The step after which the operation stopped.
        step: u64,
    },
}

impl Error {
    /// Whether this is a crash injected by a test (never true outside tests).
    #[cfg(test)]
    pub(crate) fn is_crash(&self) -> bool {
        matches!(self, Error::InjectedCrash { .. })
    }

    /// Whether this is a crash injected by a test (never true outside tests).
    #[cfg(not(test))]
    pub(crate) fn is_crash(&self) -> bool {
        false
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io { what, path, source } => {
                write!(f, "could not {what} {}: {source}", path.display())
            }
            Error::BadName { name, why } => write!(f, "the name {name:?} is not allowed: {why}"),
            Error::NotInstalled { unit } => write!(f, "{unit} is not installed"),
            Error::AlreadyInstalled { unit } => {
                write!(f, "{unit} is already installed; use update instead")
            }
            Error::NothingToRollBack { unit, version } => write!(
                f,
                "{unit} is on version {version}, its first, so there is nothing to roll back to"
            ),
            Error::NothingToRollForward { unit, version } => write!(
                f,
                "no rollback onto {unit} version {version} left data to bring back, so there is nothing to roll forward to"
            ),
            Error::Interrupted { unit } => write!(
                f,
                "an earlier change to {unit} stopped part way; run recover first"
            ),
            Error::Damaged { path, why } => write!(f, "{} is damaged: {why}", path.display()),
            Error::Unsupported { path } => write!(
                f,
                "{} is not a file, folder, symbolic link, socket or FIFO, so a snapshot cannot copy it",
                path.display()
            ),
            Error::NoVersionStarts { unit, version, why } => write!(
                f,
                "{unit} version {version} does not start ({why}) and there is no earlier version to fall back on"
            ),
            Error::Busy { waited_ms } => write!(
                f,
                "the store is busy: another change held its lock for {waited_ms} ms"
            ),
            #[cfg(test)]
            Error::InjectedCrash { step } => write!(f, "test crash injected after step {step}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
