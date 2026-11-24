//! Where zenithd lives and listens, from the command line and environment.

use std::path::PathBuf;

/// The port zenithd listens on unless told otherwise.
pub const DEFAULT_PORT: u16 = 47860;

/// zenithd's settings for one run.
#[derive(Clone, Debug)]
pub struct Config {
    /// Its home: the store, settings and records (`ZENITH_HOME`).
    pub home: PathBuf,
    /// The Zenith repo: faces and registries are read from here (`ZENITH_REPO`).
    pub repo: PathBuf,
    /// The port on 127.0.0.1; 0 picks any free port (tests).
    pub port: u16,
}

impl Config {
    /// The configuration from the environment, with defaults.
    pub fn from_env() -> Config {
        let home = std::env::var_os("ZENITH_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(default_home);
        let repo = std::env::var_os("ZENITH_REPO")
            .map(PathBuf::from)
            .unwrap_or_else(default_repo);
        let port = std::env::var("ZENITH_PORT")
            .ok()
            .and_then(|p| p.parse().ok())
            .unwrap_or(DEFAULT_PORT);
        Config { home, repo, port }
    }
}

fn default_home() -> PathBuf {
    if let Some(data) = std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()) {
        return PathBuf::from(data).join("zenith");
    }
    let base = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(".local").join("share").join("zenith")
}

/// The repo this binary was built from (two folders above this crate).
pub fn default_repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}
