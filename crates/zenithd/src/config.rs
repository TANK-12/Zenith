//! Where zenithd lives and listens, from the command line and environment.

use std::path::{Path, PathBuf};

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
    /// The Phone and browser reach port on every address, opened only while
    /// the `reach.lan` setting is on (`ZENITH_REACH_PORT`, default the port
    /// after `port`; 0 picks any free port).
    pub reach_port: u16,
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
    /// When true (`--safe-mode` or `ZENITH_SAFE_MODE=1`), all Zenith mods and
    /// visual tweaks are paused on start so Zenith always recovers cleanly.
    pub safe_mode: bool,
    /// Optional loopback SEED URL override (`ZENITH_SEED_URL`, default from `registry/mods.json`).
    pub seed_url: Option<String>,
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
        let reach_port = std::env::var("ZENITH_REACH_PORT")
            .ok()
            .and_then(|p| p.parse().ok())
            .unwrap_or_else(|| default_reach_port(port));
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
        let safe_mode = std::env::var("ZENITH_SAFE_MODE").ok().is_some_and(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes")
        });
        let seed_url = std::env::var("ZENITH_SEED_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Config {
            home,
            repo,
            port,
            reach_port,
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
            safe_mode,
            seed_url,
        }
    }
}

/// The reach port that goes with a port: the next one (0 stays 0). The
/// last port, 65535, has no next one, so it gets the usual 47861 rather
/// than the same port twice.
pub fn default_reach_port(port: u16) -> u16 {
    match port {
        0 => 0,
        u16::MAX => DEFAULT_PORT + 1,
        p => p + 1,
    }
}

fn default_home() -> PathBuf {
    if let Some(data) = std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()) {
        return PathBuf::from(data).join("zenith");
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|d| !d.is_empty()) {
        return PathBuf::from(local).join("Zenith");
    }
    let base = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(target_os = "macos")]
    {
        return base
            .join("Library")
            .join("Application Support")
            .join("Zenith");
    }
    #[cfg(not(target_os = "macos"))]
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

/// Whether `dir` looks like a Zenith tree or unpacked release bundle.
fn is_repo_root(dir: &Path) -> bool {
    dir.join("crates")
        .join("zenithd")
        .join("registry")
        .join("faces.json")
        .is_file()
        && dir.join("packages").join("zenith-shell").is_dir()
}

/// Finds the Zenith folder beside `exe` or up to three folders above it,
/// covering an unpacked release (`Zenith/zenithd.exe`, `Zenith/bin/zenithd`),
/// a macOS `.app` bundle (`Zenith.app/Contents/MacOS/zenithd` with files in
/// `Contents/Resources`), and a Cargo build (`target/release/zenithd`) without
/// baking a build path into the release binary.
pub fn repo_from_exe(exe: Option<PathBuf>) -> Option<PathBuf> {
    let start = exe?;
    let mut dir = start.parent()?;
    for _ in 0..4 {
        if is_repo_root(dir) {
            return Some(dir.to_path_buf());
        }
        let mac_resources = dir.join("Resources");
        if is_repo_root(&mac_resources) {
            return Some(mac_resources);
        }
        dir = dir.parent()?;
    }
    None
}

/// Fast deterministic identifier of an executable file (canonical path,
/// byte length and modified time hashed to 16 lower-case hex digits).
/// Used in loopback `/api/health` so `zenith-host` tells its own matching
/// `zenithd` apart from an older or different build on the same port.
pub fn exe_id(path: &Path) -> Option<String> {
    let canon = std::fs::canonicalize(path).ok()?;
    let meta = std::fs::metadata(&canon).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| (d.as_secs(), d.subsec_nanos()))
        .unwrap_or((0, 0));
    let seed = format!(
        "{}|{}|{}|{}",
        canon.to_string_lossy(),
        meta.len(),
        mtime.0,
        mtime.1
    );
    let mut out = crate::crypto::hex(&crate::crypto::sha256(seed.as_bytes()));
    out.truncate(16);
    Some(out)
}

/// The Zenith folder this binary serves faces and registries from.
pub fn default_repo() -> PathBuf {
    if let Some(found) = repo_from_exe(std::env::current_exe().ok()) {
        return found;
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if is_repo_root(&cwd) {
        return cwd;
    }
    #[cfg(debug_assertions)]
    {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
    }
    #[cfg(not(debug_assertions))]
    cwd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reach_port_follows_the_port_and_never_repeats_it() {
        assert_eq!(default_reach_port(0), 0);
        assert_eq!(default_reach_port(DEFAULT_PORT), 47861);
        assert_eq!(default_reach_port(u16::MAX), 47861);
    }

    #[test]
    fn repo_from_exe_finds_a_bundle_beside_or_above_the_binary() {
        let root = std::env::temp_dir().join(format!("zenithd-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("crates/zenithd/registry")).unwrap();
        std::fs::create_dir_all(root.join("packages/zenith-shell")).unwrap();
        std::fs::write(root.join("crates/zenithd/registry/faces.json"), "{}").unwrap();
        assert_eq!(
            repo_from_exe(Some(root.join("zenithd.exe"))),
            Some(root.clone())
        );
        assert_eq!(
            repo_from_exe(Some(root.join("bin/zenithd"))),
            Some(root.clone())
        );
        assert_eq!(
            repo_from_exe(Some(root.join("target/release/zenithd"))),
            Some(root.clone())
        );
        assert_eq!(repo_from_exe(Some(root.join("a/b/c/d/zenithd"))), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}
