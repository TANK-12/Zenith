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
    /// The user's home folder, for `~` in folder settings (`HOME`).
    pub user_home: PathBuf,
    /// Forge's folder, read-only (`FORGE_ROOT`, default `~/Forge`).
    pub forge_root: PathBuf,
    /// Where the Store keeps the manifests of apps it installed
    /// (`FORGE_STORE_APPS`).
    pub forge_store: PathBuf,
    /// Forge's own socket for "show this app" (`FORGE_SOCKET`).
    pub forge_socket: PathBuf,
    /// Forge's settings file, read-only (`FORGE_CONFIG`).
    pub forge_config: PathBuf,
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
        let env_path = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let user_home = env_path("HOME")
            .or_else(|| env_path("USERPROFILE"))
            .unwrap_or_else(|| PathBuf::from("."));
        let data =
            env_path("XDG_DATA_HOME").unwrap_or_else(|| user_home.join(".local").join("share"));
        let runtime = env_path("XDG_RUNTIME_DIR").unwrap_or_else(own_runtime_dir);
        Config {
            home,
            repo,
            port,
            forge_root: env_path("FORGE_ROOT").unwrap_or_else(|| user_home.join("Forge")),
            forge_store: env_path("FORGE_STORE_APPS")
                .unwrap_or_else(|| data.join("forge").join("store").join("apps")),
            forge_socket: env_path("FORGE_SOCKET")
                .unwrap_or_else(|| runtime.join("forge").join("forge.sock")),
            forge_config: env_path("FORGE_CONFIG").unwrap_or_else(|| {
                user_home
                    .join(".config")
                    .join("forge")
                    .join("settings.json")
            }),
            user_home,
        }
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

/// Forge's fallback when XDG_RUNTIME_DIR is unset: /run/user/UID (the
/// user's own folder), never a folder every user can write to.
fn own_runtime_dir() -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(meta) = std::fs::metadata("/proc/self") {
            return PathBuf::from(format!("/run/user/{}", meta.uid()));
        }
    }
    std::env::temp_dir().join("zenith-no-runtime-dir")
}

/// The repo this binary was built from (two folders above this crate).
pub fn default_repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}
