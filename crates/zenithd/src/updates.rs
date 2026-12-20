//! Host in-app updates: build provenance and eligibility, strict release
//! manifest validation, streaming HTTPS/loopback downloads with live progress
//! and cancellation, pure-Rust safe archive checks, supervised side-by-side
//! activation with pre-flight verification and automatic rollback, and
//! authenticated local service shutdown metadata.
//!
//! Runs on its own lock outside `Core` so downloads, hashing and pre-flight
//! checks never block Zenith's settings, apps or health endpoints. Standard
//! library only, `#![forbid(unsafe_code)]`.

use crate::config::{self, Config};
use crate::crypto::{self, Sha256};
use crate::devices::{random_bytes, write_private};
use crate::json::{self, Value};
use crate::pkg_verify;
use crate::signin;
use crate::util::{now_ms, write_atomic};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{self, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Installed crate version compiled into `zenithd`.
pub const INSTALLED_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Default limits when `registry/updates.json` omits a limit field.
const DEFAULT_MAX_MANIFEST_BYTES: u64 = 262_144;
const DEFAULT_MAX_PACKAGE_BYTES: u64 = 134_217_728;
const DEFAULT_MIN_FREE_BYTES: u64 = 67_108_864;
const DEFAULT_MAX_UNPACKED_BYTES: u64 = 268_435_456;
const DEFAULT_MAX_ARCHIVE_ENTRIES: usize = 5000;
const DEFAULT_CONNECT_TIMEOUT_SECS: u64 = 10;
const DEFAULT_DOWNLOAD_TIMEOUT_SECS: u64 = 300;
const DEFAULT_MAX_REDIRECTS: usize = 5;

/// Parsed SemVer 2.0.0 version (`MAJOR.MINOR.PATCH[-PRERELEASE]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemVer {
    /// Major version number.
    pub major: u64,
    /// Minor version number.
    pub minor: u64,
    /// Patch version number.
    pub patch: u64,
    /// Optional dot-separated prerelease identifiers (empty means final release).
    pub pre: Vec<String>,
}

impl SemVer {
    /// Parses a strict SemVer string (`1.2.3` or `1.2.3-rc.1`).
    pub fn parse(raw: &str) -> Option<SemVer> {
        let s = raw.trim();
        if s.is_empty() || s.contains('+') {
            return None;
        }
        let (core, pre_part) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let mut nums = core.split('.');
        let major = parse_num_part(nums.next()?)?;
        let minor = parse_num_part(nums.next()?)?;
        let patch = parse_num_part(nums.next()?)?;
        if nums.next().is_some() {
            return None;
        }
        let mut pre = Vec::new();
        if let Some(p) = pre_part {
            if p.is_empty() {
                return None;
            }
            for id in p.split('.') {
                if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                    return None;
                }
                if id.bytes().all(|b| b.is_ascii_digit()) && id.len() > 1 && id.starts_with('0') {
                    return None;
                }
                pre.push(id.to_string());
            }
        }
        Some(SemVer {
            major,
            minor,
            patch,
            pre,
        })
    }
}

fn parse_num_part(part: &str) -> Option<u64> {
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if part.len() > 1 && part.starts_with('0') {
        return None;
    }
    part.parse().ok()
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => std::cmp::Ordering::Equal,
                (true, false) => std::cmp::Ordering::Greater,
                (false, true) => std::cmp::Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(other.pre.iter()) {
                        let an = a.parse::<u64>().ok();
                        let bn = b.parse::<u64>().ok();
                        let ord = match (an, bn) {
                            (Some(x), Some(y)) => x.cmp(&y),
                            (Some(_), None) => std::cmp::Ordering::Less,
                            (None, Some(_)) => std::cmp::Ordering::Greater,
                            (None, None) => a.cmp(b),
                        };
                        if ord != std::cmp::Ordering::Equal {
                            return ord;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// One delivery channel entry from `crates/zenithd/registry/updates.json`.
#[derive(Clone, Debug)]
pub struct ChannelRule {
    /// Channel id (`linux-x86_64`, `windows-x86_64-setup`, `windows-x86_64`,
    /// `macos-universal`, `macos-homebrew`).
    pub id: String,
    /// Operating system (`linux`, `windows`, `macos`).
    pub os: String,
    /// Architecture (`x86_64`, `aarch64`, `universal`).
    pub arch: String,
    /// Package format (`tar.gz`, `zip`, `exe`, `dmg`).
    pub format: String,
    /// Exact expected release asset filename pattern (`{version}` placeholder).
    pub filename_pattern: Option<String>,
    /// Optional upstream manifest target id (e.g. `macos-universal` for Homebrew).
    pub upstream_target: Option<String>,
    /// Human-readable delivery channel label.
    pub label: String,
    /// Install mode (`side-by-side`, `os-handoff`, `package-manager`).
    pub install_mode: String,
    /// Expected binary/package container format (`elf-x86_64`, `pe-x86_64`, `dmg`).
    pub binary_format: Option<String>,
    /// Relative path to the window host inside a bundle.
    pub host_rel: Option<String>,
    /// Relative path to `zenithd` inside a bundle.
    pub daemon_rel: Option<String>,
    /// Expected installer payload file entries (e.g. Inno Setup `{app}\zenith.exe`).
    pub expected_installer_files: Vec<String>,
    /// Package manager name when managed externally (`Homebrew`).
    pub manager: Option<String>,
    /// Copyable upgrade command for a package-manager channel.
    pub command: Option<String>,
    /// Plain-English description of what applying does.
    pub next_step: String,
}

/// Size, timeout and safety limits from `registry/updates.json`.
#[derive(Clone, Debug)]
pub struct Limits {
    /// Maximum release-manifest size in bytes.
    pub max_manifest_bytes: u64,
    /// Maximum downloadable package size in bytes.
    pub max_package_bytes: u64,
    /// Minimum free disk bytes required beside package staging overhead.
    pub min_free_bytes: u64,
    /// Maximum total extracted archive size in bytes.
    pub max_unpacked_bytes: u64,
    /// Maximum archive entries allowed.
    pub max_archive_entries: usize,
    /// Network connect timeout in seconds.
    pub connect_timeout_secs: u64,
    /// Transfer timeout in seconds.
    pub download_timeout_secs: u64,
    /// Maximum verified HTTPS redirect hops.
    pub max_redirects: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_manifest_bytes: DEFAULT_MAX_MANIFEST_BYTES,
            max_package_bytes: DEFAULT_MAX_PACKAGE_BYTES,
            min_free_bytes: DEFAULT_MIN_FREE_BYTES,
            max_unpacked_bytes: DEFAULT_MAX_UNPACKED_BYTES,
            max_archive_entries: DEFAULT_MAX_ARCHIVE_ENTRIES,
            connect_timeout_secs: DEFAULT_CONNECT_TIMEOUT_SECS,
            download_timeout_secs: DEFAULT_DOWNLOAD_TIMEOUT_SECS,
            max_redirects: DEFAULT_MAX_REDIRECTS,
        }
    }
}

/// Parsed `crates/zenithd/registry/updates.json`.
#[derive(Clone, Debug)]
pub struct Rules {
    /// Product name (`Zenith`).
    pub product: String,
    /// Repository slug (`TANK-12/Zenith`).
    pub repo: String,
    /// Default public release manifest URL.
    pub manifest_url: String,
    /// Allowed HTTPS hostnames for public release assets.
    pub allowed_hosts: Vec<String>,
    /// Allowed HTTPS URL prefixes for public release assets.
    pub allowed_url_prefixes: Vec<String>,
    /// Safety limits.
    pub limits: Limits,
    /// All declared delivery channels.
    pub channels: Vec<ChannelRule>,
}

impl Rules {
    /// Parses `updates.json` with safe defaults for any missing fields.
    pub fn from(v: &Value) -> Rules {
        let product = v.str_of("product").unwrap_or("Zenith").to_string();
        let repo = v.str_of("repo").unwrap_or("TANK-12/Zenith").to_string();
        let manifest_url = v
            .str_of("manifest_url")
            .unwrap_or(
                "https://github.com/TANK-12/Zenith/releases/latest/download/release-manifest.json",
            )
            .to_string();
        let str_list = |key: &str, fallback: &[&str]| -> Vec<String> {
            let items: Vec<String> = v
                .get(key)
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            if items.is_empty() {
                fallback.iter().map(|s| (*s).to_string()).collect()
            } else {
                items
            }
        };
        let allowed_hosts = str_list(
            "allowed_hosts",
            &[
                "github.com",
                "objects.githubusercontent.com",
                "release-assets.githubusercontent.com",
            ],
        );
        let allowed_url_prefixes = str_list(
            "allowed_url_prefixes",
            &[
                "https://github.com/TANK-12/Zenith/releases/download/",
                "https://objects.githubusercontent.com/",
                "https://release-assets.githubusercontent.com/",
            ],
        );
        let lim = v.get("limits");
        let u64_lim = |k: &str, d: u64| -> u64 {
            lim.and_then(|o| o.get(k))
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite() && *n > 0.0)
                .map(|n| n as u64)
                .unwrap_or(d)
        };
        let limits = Limits {
            max_manifest_bytes: u64_lim("max_manifest_bytes", DEFAULT_MAX_MANIFEST_BYTES),
            max_package_bytes: u64_lim("max_package_bytes", DEFAULT_MAX_PACKAGE_BYTES),
            min_free_bytes: u64_lim("min_free_bytes", DEFAULT_MIN_FREE_BYTES),
            max_unpacked_bytes: u64_lim("max_unpacked_bytes", DEFAULT_MAX_UNPACKED_BYTES),
            max_archive_entries: u64_lim("max_archive_entries", DEFAULT_MAX_ARCHIVE_ENTRIES as u64)
                as usize,
            connect_timeout_secs: u64_lim("connect_timeout_secs", DEFAULT_CONNECT_TIMEOUT_SECS),
            download_timeout_secs: u64_lim("download_timeout_secs", DEFAULT_DOWNLOAD_TIMEOUT_SECS),
            max_redirects: u64_lim("max_redirects", DEFAULT_MAX_REDIRECTS as u64) as usize,
        };
        let mut channels = Vec::new();
        for c in v.get("channels").and_then(Value::as_array).unwrap_or(&[]) {
            let Some(id) = c.str_of("id") else { continue };
            channels.push(ChannelRule {
                id: id.to_string(),
                os: c.str_of("os").unwrap_or("").to_string(),
                arch: c.str_of("arch").unwrap_or("").to_string(),
                format: c.str_of("format").unwrap_or("").to_string(),
                filename_pattern: c.str_of("filename_pattern").map(str::to_string),
                upstream_target: c.str_of("upstream_target").map(str::to_string),
                label: c.str_of("label").unwrap_or(id).to_string(),
                install_mode: c
                    .str_of("install_mode")
                    .unwrap_or("side-by-side")
                    .to_string(),
                binary_format: c.str_of("binary_format").map(str::to_string),
                host_rel: c.str_of("host_rel").map(str::to_string),
                daemon_rel: c.str_of("daemon_rel").map(str::to_string),
                expected_installer_files: c
                    .get("expected_installer_files")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default(),
                manager: c.str_of("manager").map(str::to_string),
                command: c.str_of("command").map(str::to_string),
                next_step: c.str_of("next_step").unwrap_or("").to_string(),
            });
        }
        Rules {
            product,
            repo,
            manifest_url,
            allowed_hosts,
            allowed_url_prefixes,
            limits,
            channels,
        }
    }

    /// Finds a channel definition by id.
    pub fn channel(&self, id: &str) -> Option<&ChannelRule> {
        self.channels.iter().find(|c| c.id == id)
    }
}

/// Verified build identity and eligibility computed from the running binaries
/// and packaged `zenith-release.json`.
#[derive(Clone, Debug)]
pub struct Provenance {
    /// Compiled version string (`0.1.0`).
    pub version: String,
    /// Build classification: `public`, `private`, `source`, `conflicting`.
    pub kind: String,
    /// True only when a bound provenance record matches the actual binaries
    /// and names an allowed update feed.
    pub eligible: bool,
    /// Plain reason when `eligible` is false (or concise summary when true).
    pub reason: String,
    /// Visibility (`public`, `private`, `source`).
    pub visibility: String,
    /// Effective channel id (`linux-x86_64`, `macos-homebrew`, `source`, etc.).
    pub channel_id: String,
    /// Human-readable channel label.
    pub channel_label: String,
    /// Target expected in `release-manifest.json` (`macos-universal` for Homebrew).
    pub manifest_target: String,
    /// Install mode (`side-by-side`, `os-handoff`, `package-manager`, `none`).
    pub install_mode: String,
    /// Operating system (`linux`, `windows`, `macos`).
    pub os: String,
    /// Architecture (`x86_64`, `aarch64`, `universal`).
    pub arch: String,
    /// Managed package manager (`Homebrew`), if any.
    pub managed_by: Option<String>,
    /// Copyable command for package-manager installs.
    pub manager_command: Option<String>,
    /// Plain next-step description for this channel.
    pub next_step: String,
    /// Build id from `zenith-release.json` (or empty when unpackaged).
    pub build_id: String,
    /// Pinned manifest URL (None when ineligible).
    pub manifest_url: Option<String>,
    /// True when `manifest_url` is a local loopback test feed.
    pub is_loopback_feed: bool,
    /// Bundle root directory containing `zenith-release.json`.
    pub bundle_root: Option<PathBuf>,
    /// Path to running `zenithd`.
    pub daemon_path: Option<PathBuf>,
    /// Path to companion `zenith-host`.
    pub host_path: Option<PathBuf>,
}

impl Provenance {
    fn to_json(&self) -> Value {
        json::obj([
            ("product", Value::from("Zenith")),
            ("version", Value::from(self.version.as_str())),
            ("kind", Value::from(self.kind.as_str())),
            ("eligible", Value::Bool(self.eligible)),
            ("reason", Value::from(self.reason.as_str())),
            ("visibility", Value::from(self.visibility.as_str())),
            ("channel", Value::from(self.channel_id.as_str())),
            ("channelLabel", Value::from(self.channel_label.as_str())),
            ("target", Value::from(self.manifest_target.as_str())),
            ("installMode", Value::from(self.install_mode.as_str())),
            ("os", Value::from(self.os.as_str())),
            ("arch", Value::from(self.arch.as_str())),
            (
                "managedBy",
                self.managed_by
                    .as_deref()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
            ),
            (
                "managerCommand",
                self.manager_command
                    .as_deref()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
            ),
            ("nextStep", Value::from(self.next_step.as_str())),
            ("buildId", Value::from(self.build_id.as_str())),
        ])
    }
}

/// Current host OS string matching `updates.json`.
pub fn runtime_os() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// Current host architecture string matching `updates.json`.
pub fn runtime_arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else {
        std::env::consts::ARCH
    }
}

fn arch_matches(declared: &str, os: &str, arch: &str) -> bool {
    if declared == arch {
        return true;
    }
    os == "macos" && declared == "universal" && matches!(arch, "x86_64" | "aarch64")
}

fn is_loopback_http(url: &str) -> bool {
    url.starts_with("http://127.0.0.1:") || url.starts_with("http://localhost:")
}

fn is_valid_https(url: &str) -> bool {
    if let Some(rest) = url.strip_prefix("https://") {
        let host = rest.split('/').next().unwrap_or("");
        !host.is_empty()
            && !host.contains('@')
            && !url.chars().any(|c| c.is_control() || c.is_whitespace())
    } else {
        false
    }
}

fn url_origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let host_port = rest.split('/').next()?;
    if host_port.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{host_port}"))
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[allow(clippy::too_many_arguments)]
fn ineligible_provenance(
    version: &str,
    kind: &str,
    visibility: &str,
    channel_id: &str,
    channel_label: &str,
    os: &str,
    arch: &str,
    reason: String,
    bundle_root: Option<PathBuf>,
    daemon_path: Option<PathBuf>,
) -> Provenance {
    Provenance {
        version: version.to_string(),
        kind: kind.to_string(),
        eligible: false,
        reason,
        visibility: visibility.to_string(),
        channel_id: channel_id.to_string(),
        channel_label: channel_label.to_string(),
        manifest_target: String::new(),
        install_mode: "none".to_string(),
        os: os.to_string(),
        arch: arch.to_string(),
        managed_by: None,
        manager_command: None,
        next_step: String::new(),
        build_id: String::new(),
        manifest_url: None,
        is_loopback_feed: false,
        bundle_root,
        daemon_path,
        host_path: None,
    }
}

/// Detects build provenance and update eligibility by binding the running
/// `zenithd` and companion `zenith-host` binaries to `zenith-release.json`.
pub fn detect_provenance(
    rules: &Rules,
    exe_path: Option<PathBuf>,
    installed_version: &str,
    os: &str,
    arch: &str,
    env_manifest_url: Option<&str>,
    env_install_method: Option<&str>,
) -> Provenance {
    let Some(exe) = exe_path else {
        return ineligible_provenance(
            installed_version,
            "source",
            "source",
            "source",
            "Source or unpackaged build",
            os,
            arch,
            "Could not locate the running binary, so public update checks are disabled."
                .to_string(),
            None,
            None,
        );
    };
    let canon_exe = fs::canonicalize(&exe).unwrap_or_else(|_| exe.clone());
    let bundle = config::repo_from_exe(Some(canon_exe.clone()));
    let Some(bundle_root) = bundle else {
        return ineligible_provenance(
            installed_version,
            "source",
            "source",
            "source",
            "Source or unpackaged build",
            os,
            arch,
            "Running outside a packaged Zenith bundle. Public update checks are disabled so local builds are never overwritten."
                .to_string(),
            None,
            Some(canon_exe),
        );
    };

    // Never trust a symlinked provenance file or source git checkout.
    let prov_path = bundle_root.join("zenith-release.json");
    let has_git = bundle_root.join(".git").exists();
    let in_cargo_target = canon_exe.components().any(|c| c.as_os_str() == "target")
        && (canon_exe.components().any(|c| c.as_os_str() == "debug")
            || canon_exe.components().any(|c| c.as_os_str() == "release"));

    if has_git || in_cargo_target || !prov_path.exists() {
        return ineligible_provenance(
            installed_version,
            "source",
            "source",
            "source",
            "Source checkout",
            os,
            arch,
            "Running from a local source checkout or unpackaged build. Public update checks are off so this copy is never replaced by a public download."
                .to_string(),
            Some(bundle_root),
            Some(canon_exe),
        );
    }

    match fs::symlink_metadata(&prov_path) {
        Ok(m) if m.file_type().is_symlink() || !m.is_file() => {
            return ineligible_provenance(
                installed_version,
                "conflicting",
                "conflicting",
                "conflicting",
                "Build record conflict",
                os,
                arch,
                "Build record zenith-release.json is not a regular file. Public update checks are disabled."
                    .to_string(),
                Some(bundle_root),
                Some(canon_exe),
            );
        }
        Err(e) => {
            return ineligible_provenance(
                installed_version,
                "conflicting",
                "conflicting",
                "conflicting",
                "Build record unreadable",
                os,
                arch,
                format!("Could not read build record zenith-release.json ({e})."),
                Some(bundle_root),
                Some(canon_exe),
            );
        }
        Ok(_) => {}
    }

    let raw = match fs::read_to_string(&prov_path) {
        Ok(t) => t,
        Err(e) => {
            return ineligible_provenance(
                installed_version,
                "conflicting",
                "conflicting",
                "conflicting",
                "Build record unreadable",
                os,
                arch,
                format!("Could not read build record zenith-release.json ({e})."),
                Some(bundle_root),
                Some(canon_exe),
            );
        }
    };
    let doc = match json::parse(&raw) {
        Ok(v) if v.as_object().is_some() => v,
        _ => {
            return ineligible_provenance(
                installed_version,
                "conflicting",
                "conflicting",
                "conflicting",
                "Build record conflict",
                os,
                arch,
                "Build record zenith-release.json is malformed. Public update checks are disabled."
                    .to_string(),
                Some(bundle_root),
                Some(canon_exe),
            );
        }
    };

    let schema_ok = doc.get("schema").and_then(Value::as_f64) == Some(1.0);
    let product_ok = doc.str_of("product") == Some(rules.product.as_str());
    let rec_version = doc.str_of("version").unwrap_or("");
    let rec_channel = doc.str_of("channel").unwrap_or("");
    let rec_target = doc.str_of("target").unwrap_or("");
    let rec_os = doc.str_of("os").unwrap_or("");
    let rec_arch = doc.str_of("arch").unwrap_or("");
    let rec_vis = doc.str_of("visibility").unwrap_or("");
    let build_id = doc.str_of("build_id").unwrap_or("").to_string();

    if !schema_ok || !product_ok {
        return ineligible_provenance(
            installed_version,
            "conflicting",
            "conflicting",
            "conflicting",
            "Build record conflict",
            os,
            arch,
            "Build record does not match Zenith schema v1. Public update checks are disabled."
                .to_string(),
            Some(bundle_root),
            Some(canon_exe),
        );
    }

    if rec_version != installed_version {
        return ineligible_provenance(
            installed_version,
            "conflicting",
            "conflicting",
            "conflicting",
            "Build record conflict",
            os,
            arch,
            format!(
                "Build record claims version {rec_version}, but the running service is {installed_version}. Public update checks are disabled."
            ),
            Some(bundle_root),
            Some(canon_exe),
        );
    }

    if rec_os != os || !arch_matches(rec_arch, os, arch) {
        return ineligible_provenance(
            installed_version,
            "conflicting",
            "conflicting",
            "conflicting",
            "Build record conflict",
            os,
            arch,
            format!(
                "Build record platform ({rec_os}/{rec_arch}) conflicts with this machine ({os}/{arch})."
            ),
            Some(bundle_root),
            Some(canon_exe),
        );
    }

    let Some(base_channel) = rules.channel(rec_target) else {
        return ineligible_provenance(
            installed_version,
            "conflicting",
            "conflicting",
            "conflicting",
            "Unknown delivery channel",
            os,
            arch,
            format!("Build record names unknown delivery channel {rec_target:?}."),
            Some(bundle_root),
            Some(canon_exe),
        );
    };

    if base_channel.os != rec_os || base_channel.arch != rec_arch {
        return ineligible_provenance(
            installed_version,
            "conflicting",
            "conflicting",
            "conflicting",
            "Build record conflict",
            os,
            arch,
            format!(
                "Build record target {rec_target:?} expects {}/{}, not {rec_os}/{rec_arch}.",
                base_channel.os, base_channel.arch
            ),
            Some(bundle_root),
            Some(canon_exe),
        );
    }

    // Bind actual running daemon + companion host binaries to the recorded digests.
    let digest_mode = doc.str_of("binary_digest_mode").unwrap_or("sha256");
    let digest_mode_ok = digest_mode == "sha256"
        || (digest_mode == "macho-code-sha256"
            && rec_os == "macos"
            && rec_target == "macos-universal");
    if !digest_mode_ok {
        return ineligible_provenance(
            installed_version,
            "conflicting",
            "conflicting",
            "conflicting",
            "Build record conflict",
            os,
            arch,
            format!(
                "Build record binary_digest_mode {digest_mode:?} is not valid for {rec_target}."
            ),
            Some(bundle_root),
            Some(canon_exe),
        );
    }

    let bins = doc.get("binaries").and_then(Value::as_object);
    let expected_daemon = doc
        .get("binaries")
        .and_then(|b| b.str_of("zenithd"))
        .unwrap_or("");
    let expected_host = doc
        .get("binaries")
        .and_then(|b| b.str_of("zenith-host"))
        .unwrap_or("");
    if bins.is_none() || !is_hex64(expected_daemon) || !is_hex64(expected_host) {
        return ineligible_provenance(
            installed_version,
            "conflicting",
            "conflicting",
            "conflicting",
            "Build record conflict",
            os,
            arch,
            "Build record is missing valid SHA-256 binary bindings for zenithd and zenith-host."
                .to_string(),
            Some(bundle_root),
            Some(canon_exe),
        );
    }

    let compute_digest = |label: &str, path: &Path| -> Result<String, String> {
        if digest_mode == "macho-code-sha256" {
            let bytes = fs::read(path).map_err(|e| e.to_string())?;
            pkg_verify::macho_code_sha256(label, &bytes)
        } else {
            crypto::sha256_file(path).map_err(|e| e.to_string())
        }
    };

    let got_daemon = match compute_digest("zenithd", &canon_exe) {
        Ok(h) => h,
        Err(e) => {
            return ineligible_provenance(
                installed_version,
                "conflicting",
                "conflicting",
                "conflicting",
                "Build record conflict",
                os,
                arch,
                format!("Could not verify running zenithd binary ({e})."),
                Some(bundle_root),
                Some(canon_exe),
            );
        }
    };
    if got_daemon != expected_daemon {
        return ineligible_provenance(
            installed_version,
            "conflicting",
            "conflicting",
            "conflicting",
            "Build record conflict",
            os,
            arch,
            "Running zenithd binary does not match the digest in zenith-release.json. Public update checks are disabled."
                .to_string(),
            Some(bundle_root),
            Some(canon_exe),
        );
    }

    let host_path = resolve_companion_host(&bundle_root, &canon_exe, base_channel);
    let Some(host_file) = host_path else {
        return ineligible_provenance(
            installed_version,
            "conflicting",
            "conflicting",
            "conflicting",
            "Build record conflict",
            os,
            arch,
            "Companion zenith-host executable is missing from this bundle. Public update checks are disabled."
                .to_string(),
            Some(bundle_root),
            Some(canon_exe),
        );
    };
    let got_host = match compute_digest("zenith-host", &host_file) {
        Ok(h) => h,
        Err(e) => {
            return ineligible_provenance(
                installed_version,
                "conflicting",
                "conflicting",
                "conflicting",
                "Build record conflict",
                os,
                arch,
                format!("Could not verify companion zenith-host binary ({e})."),
                Some(bundle_root),
                Some(canon_exe),
            );
        }
    };
    if got_host != expected_host {
        return ineligible_provenance(
            installed_version,
            "conflicting",
            "conflicting",
            "conflicting",
            "Build record conflict",
            os,
            arch,
            "Companion zenith-host binary does not match the digest in zenith-release.json. Public update checks are disabled."
                .to_string(),
            Some(bundle_root),
            Some(canon_exe),
        );
    }

    // Detect Homebrew-managed macOS install without falling through to raw DMG handoff.
    let env_brew_prefix = std::env::var("HOMEBREW_PREFIX").ok();
    let mut cask_roots = Vec::new();
    if let Some(p) = env_brew_prefix.as_deref().filter(|s| !s.is_empty()) {
        cask_roots.push(PathBuf::from(p).join("Caskroom/zenith"));
    }
    cask_roots.push(PathBuf::from("/opt/homebrew/Caskroom/zenith"));
    cask_roots.push(PathBuf::from("/usr/local/Caskroom/zenith"));
    let is_homebrew = rec_target == "macos-universal"
        && (has_homebrew_caskroom(&canon_exe, &cask_roots)
            || env_install_method.is_some_and(|m| m.eq_ignore_ascii_case("homebrew"))
            || doc.str_of("install_method") == Some("homebrew"));
    let effective_channel = if is_homebrew {
        rules.channel("macos-homebrew").unwrap_or(base_channel)
    } else {
        base_channel
    };
    let manifest_target = effective_channel
        .upstream_target
        .clone()
        .unwrap_or_else(|| effective_channel.id.clone());

    // Private builds NEVER fall through to public GitHub downloads.
    if rec_vis == "private" || rec_channel == "private" {
        let explicit_feed = doc
            .str_of("manifest_url")
            .filter(|u| is_valid_https(u) || is_loopback_http(u))
            .map(str::to_string);
        if let Some(feed) = explicit_feed {
            let loopback = is_loopback_http(&feed);
            return Provenance {
                version: installed_version.to_string(),
                kind: "private".to_string(),
                eligible: true,
                reason: "Verified private build with its own pinned update source.".to_string(),
                visibility: "private".to_string(),
                channel_id: effective_channel.id.clone(),
                channel_label: format!("{} (private)", effective_channel.label),
                manifest_target,
                install_mode: effective_channel.install_mode.clone(),
                os: os.to_string(),
                arch: arch.to_string(),
                managed_by: effective_channel.manager.clone(),
                manager_command: effective_channel.command.clone(),
                next_step: effective_channel.next_step.clone(),
                build_id,
                manifest_url: Some(feed),
                is_loopback_feed: loopback,
                bundle_root: Some(bundle_root),
                daemon_path: Some(canon_exe),
                host_path: Some(host_file),
            };
        }
        return ineligible_provenance(
            installed_version,
            "private",
            "private",
            &effective_channel.id,
            &format!("{} (private)", effective_channel.label),
            os,
            arch,
            "Private build: public update checks are disabled so a private copy never falls through to a public installer."
                .to_string(),
            Some(bundle_root),
            Some(canon_exe),
        );
    }

    if rec_vis != "public" || rec_channel != "stable" {
        return ineligible_provenance(
            installed_version,
            "conflicting",
            rec_vis,
            "conflicting",
            "Unsupported channel",
            os,
            arch,
            format!("Build channel ({rec_channel}/{rec_vis}) is not an eligible update source."),
            Some(bundle_root),
            Some(canon_exe),
        );
    }

    // Eligible public release bundle! Allow loopback override only via explicit env var.
    let feed = match env_manifest_url.map(str::trim).filter(|s| !s.is_empty()) {
        Some(u) if is_loopback_http(u) => u.to_string(),
        _ => rules.manifest_url.clone(),
    };
    let loopback = is_loopback_http(&feed);

    Provenance {
        version: installed_version.to_string(),
        kind: "public".to_string(),
        eligible: true,
        reason: if is_homebrew {
            "Verified Homebrew-managed release. Updates stay on Homebrew.".to_string()
        } else {
            "Verified release package. Ready to check when you ask.".to_string()
        },
        visibility: "public".to_string(),
        channel_id: effective_channel.id.clone(),
        channel_label: effective_channel.label.clone(),
        manifest_target,
        install_mode: effective_channel.install_mode.clone(),
        os: os.to_string(),
        arch: arch.to_string(),
        managed_by: effective_channel.manager.clone(),
        manager_command: effective_channel.command.clone(),
        next_step: effective_channel.next_step.clone(),
        build_id,
        manifest_url: Some(feed),
        is_loopback_feed: loopback,
        bundle_root: Some(bundle_root),
        daemon_path: Some(canon_exe),
        host_path: Some(host_file),
    }
}

fn has_homebrew_caskroom(canon_exe: &Path, cask_roots: &[PathBuf]) -> bool {
    let exe_s = canon_exe.to_string_lossy();
    if exe_s.contains("/Caskroom/zenith/") {
        return true;
    }
    // Homebrew's `app "Zenith.app"` cask artifact moves Zenith.app into /Applications/Zenith.app
    // (or ~/Applications/Zenith.app) while keeping cask receipts under Caskroom/zenith/.
    let in_applications = exe_s.starts_with("/Applications/Zenith.app/")
        || exe_s.contains("/Applications/Zenith.app/");
    if !in_applications {
        return false;
    }
    cask_roots.iter().any(|root| {
        fs::symlink_metadata(root)
            .ok()
            .is_some_and(|m| !m.file_type().is_symlink() && m.is_dir())
            && fs::read_dir(root)
                .ok()
                .and_then(|mut it| it.next())
                .is_some()
    })
}

fn is_regular_non_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_symlink() && m.is_file())
}

fn resolve_companion_host(
    bundle_root: &Path,
    daemon_exe: &Path,
    channel: &ChannelRule,
) -> Option<PathBuf> {
    if let Some(rel) = &channel.host_rel {
        let direct = bundle_root.join(rel);
        if is_regular_non_symlink(&direct) {
            return Some(direct);
        }
        // macOS .app bundle: Resources is bundle_root while Contents/MacOS/... starts at Zenith.app.
        if channel.os == "macos"
            && bundle_root.file_name().is_some_and(|n| n == "Resources")
            && bundle_root
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|n| n == "Contents")
        {
            if let Some(app_root) = bundle_root.parent().and_then(Path::parent) {
                let mac = app_root.join(rel);
                if is_regular_non_symlink(&mac) {
                    return Some(mac);
                }
            }
        }
    }
    let beside_name = if channel.os == "windows" {
        "zenith.exe"
    } else if channel.os == "macos" {
        "zenith"
    } else {
        "zenith-host"
    };
    let beside = daemon_exe.parent()?.join(beside_name);
    is_regular_non_symlink(&beside).then_some(beside)
}

/// Verified candidate parsed from `release-manifest.json`.
#[derive(Clone, Debug)]
pub struct Candidate {
    /// Candidate version (`0.2.0`).
    pub version: String,
    /// Release date string from the manifest.
    pub date: String,
    /// Target id (`linux-x86_64`, `windows-x86_64-setup`, etc.).
    pub target: String,
    /// File name (`zenith-0.2.0-linux-x86_64.tar.gz`).
    pub name: String,
    /// Display label from the manifest or channel rule.
    pub label: String,
    /// Exact expected byte length.
    pub size_bytes: u64,
    /// Exact expected 64-hex SHA-256 digest.
    pub sha256: String,
    /// Validated download URL (internal only — never taken from the page).
    pub asset_url: String,
    /// Release page URL, if any.
    pub release_url: String,
}

impl Candidate {
    fn to_json(&self) -> Value {
        json::obj([
            ("version", Value::from(self.version.as_str())),
            ("date", Value::from(self.date.as_str())),
            ("target", Value::from(self.target.as_str())),
            ("name", Value::from(self.name.as_str())),
            ("label", Value::from(self.label.as_str())),
            ("sizeBytes", Value::from(self.size_bytes)),
            ("sha256", Value::from(self.sha256.as_str())),
            ("releaseUrl", Value::from(self.release_url.as_str())),
        ])
    }
}

/// Result of checking a release manifest against the installed provenance.
#[derive(Clone, Debug)]
pub enum ManifestOutcome {
    /// A strictly newer verified candidate is eligible.
    Available(Candidate),
    /// The manifest is valid, and no strictly newer version exists.
    UpToDate {
        /// Version advertised by the manifest.
        latest_version: String,
    },
}

/// Error kind kept distinct so the UI separates Offline, Cannot verify, and Cancelled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateErrorKind {
    /// Network or host could not be reached.
    Offline,
    /// Package, manifest, provenance or signature/digest failed verification.
    CannotVerify,
    /// User cancelled mid-transfer.
    Cancelled,
}

/// Structured updater error.
#[derive(Clone, Debug)]
pub struct UpdateError {
    /// Error category.
    pub kind: UpdateErrorKind,
    /// Plain-English explanation.
    pub message: String,
}

impl UpdateError {
    fn offline(msg: impl Into<String>) -> Self {
        UpdateError {
            kind: UpdateErrorKind::Offline,
            message: msg.into(),
        }
    }

    fn verify(msg: impl Into<String>) -> Self {
        UpdateError {
            kind: UpdateErrorKind::CannotVerify,
            message: msg.into(),
        }
    }

    fn cancelled() -> Self {
        UpdateError {
            kind: UpdateErrorKind::Cancelled,
            message: "Cancelled. Partial files were cleared and your installed copy is unchanged."
                .to_string(),
        }
    }
}

/// Validates a fetched `release-manifest.json` against `rules` and `prov`.
pub fn validate_manifest(
    rules: &Rules,
    prov: &Provenance,
    manifest_url: &str,
    raw: &[u8],
) -> Result<ManifestOutcome, UpdateError> {
    let text = std::str::from_utf8(raw)
        .map_err(|_| UpdateError::verify("Release manifest is not valid UTF-8."))?;
    let doc = json::parse(text)
        .map_err(|e| UpdateError::verify(format!("Release manifest is malformed JSON ({e}).")))?;
    if doc.as_object().is_none() {
        return Err(UpdateError::verify(
            "Release manifest must be a JSON object.",
        ));
    }
    if doc.str_of("project") != Some(rules.product.as_str()) {
        return Err(UpdateError::verify(format!(
            "Release manifest is for a different product ({:?}).",
            doc.str_of("project")
        )));
    }
    let version = doc
        .str_of("version")
        .ok_or_else(|| UpdateError::verify("Release manifest is missing its version."))?;
    let cand_ver = SemVer::parse(version).ok_or_else(|| {
        UpdateError::verify(format!("Release manifest version {version:?} is invalid."))
    })?;
    let inst_ver = SemVer::parse(&prov.version).ok_or_else(|| {
        UpdateError::verify(format!("Installed version {:?} is invalid.", prov.version))
    })?;

    if let Some(tag) = doc.str_of("tag") {
        let want_tag = format!("v{version}");
        if tag != want_tag {
            return Err(UpdateError::verify(format!(
                "Release manifest tag {tag:?} does not match version {version:?}."
            )));
        }
    }
    if let Some(vis) = doc.str_of("visibility") {
        if vis != prov.visibility {
            return Err(UpdateError::verify(format!(
                "Release manifest visibility ({vis}) does not match this {}-visibility installation.",
                prov.visibility
            )));
        }
    }

    let files = doc
        .get("files")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or_else(|| UpdateError::verify("Release manifest lists no downloadable packages."))?;

    let mut seen_targets = HashSet::new();
    let mut seen_names = HashSet::new();
    let mut matched: Option<&Value> = None;

    for entry in files {
        let Some(t) = entry.str_of("target") else {
            return Err(UpdateError::verify(
                "Release manifest contains an entry without a target.",
            ));
        };
        if !seen_targets.insert(t.to_string()) {
            return Err(UpdateError::verify(format!(
                "Release manifest lists duplicate target {t:?}."
            )));
        }
        let Some(name) = entry.str_of("name") else {
            return Err(UpdateError::verify(
                "Release manifest contains an entry without a file name.",
            ));
        };
        if name.is_empty()
            || name.contains('/')
            || name.contains('\\')
            || name.contains("..")
            || name.contains('\0')
        {
            return Err(UpdateError::verify(format!(
                "Release manifest contains unsafe file name {name:?}."
            )));
        }
        if !seen_names.insert(name.to_string()) {
            return Err(UpdateError::verify(format!(
                "Release manifest lists duplicate file name {name:?}."
            )));
        }
        if t == prov.manifest_target {
            matched = Some(entry);
        }
    }

    let entry = matched.ok_or_else(|| {
        UpdateError::verify(format!(
            "Release {version} has no package for this delivery channel ({}).",
            prov.channel_label
        ))
    })?;

    let channel_rule = rules.channel(&prov.manifest_target).ok_or_else(|| {
        UpdateError::verify(format!("Unknown channel rule {}.", prov.manifest_target))
    })?;

    let entry_os = entry.str_of("os").unwrap_or("");
    let entry_arch = entry.str_of("arch").unwrap_or("");
    if entry_os != channel_rule.os || entry_arch != channel_rule.arch {
        return Err(UpdateError::verify(format!(
            "Package platform ({entry_os}/{entry_arch}) does not match {}.",
            prov.channel_label
        )));
    }

    let name = entry.str_of("name").unwrap_or("");
    let want_name = channel_rule
        .filename_pattern
        .as_deref()
        .map(|pat| pat.replace("{version}", version))
        .unwrap_or_else(|| {
            format!(
                "zenith-{version}-{}.{}",
                channel_rule.id, channel_rule.format
            )
        });
    if name != want_name {
        return Err(UpdateError::verify(format!(
            "Package name {name:?} does not match expected {want_name:?}."
        )));
    }

    let size_bytes = entry
        .get("size_bytes")
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 1.0 && n.fract() == 0.0)
        .map(|n| n as u64)
        .ok_or_else(|| UpdateError::verify("Package size_bytes is missing or invalid."))?;
    if size_bytes > rules.limits.max_package_bytes {
        return Err(UpdateError::verify(format!(
            "Package size ({size_bytes} bytes) exceeds Zenith's safety limit."
        )));
    }

    let sha256 = entry.str_of("sha256").unwrap_or("");
    if !is_hex64(sha256) {
        return Err(UpdateError::verify(
            "Package SHA-256 digest is missing or malformed.",
        ));
    }

    let raw_asset_url = entry.str_of("asset_url");
    let raw_url = entry.str_of("url");
    if let (Some(a), Some(u)) = (raw_asset_url, raw_url) {
        if a != u {
            return Err(UpdateError::verify(
                "Package entry asset_url and url do not match.",
            ));
        }
    }
    let asset_url = raw_asset_url
        .or(raw_url)
        .ok_or_else(|| UpdateError::verify("Package entry is missing its download URL."))?;
    validate_asset_url(rules, prov, manifest_url, version, name, asset_url)?;

    if cand_ver <= inst_ver {
        return Ok(ManifestOutcome::UpToDate {
            latest_version: version.to_string(),
        });
    }

    Ok(ManifestOutcome::Available(Candidate {
        version: version.to_string(),
        date: doc.str_of("date").unwrap_or("").to_string(),
        target: prov.manifest_target.clone(),
        name: name.to_string(),
        label: entry
            .str_of("label")
            .unwrap_or(&prov.channel_label)
            .to_string(),
        size_bytes,
        sha256: sha256.to_string(),
        asset_url: asset_url.to_string(),
        release_url: doc.str_of("release_url").unwrap_or("").to_string(),
    }))
}

fn validate_asset_url(
    rules: &Rules,
    prov: &Provenance,
    manifest_url: &str,
    version: &str,
    name: &str,
    asset_url: &str,
) -> Result<(), UpdateError> {
    if asset_url
        .chars()
        .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(UpdateError::verify(
            "Package URL contains unsafe characters.",
        ));
    }
    if prov.is_loopback_feed {
        let want_origin = url_origin(manifest_url)
            .ok_or_else(|| UpdateError::verify("Invalid loopback manifest URL."))?;
        let got_origin =
            url_origin(asset_url).ok_or_else(|| UpdateError::verify("Invalid package URL."))?;
        if got_origin != want_origin || !asset_url.ends_with(&format!("/{name}")) {
            return Err(UpdateError::verify(
                "Package URL does not match the pinned local update source.",
            ));
        }
        return Ok(());
    }
    if !is_valid_https(asset_url) {
        return Err(UpdateError::verify(
            "Package URL must use HTTPS with a valid host.",
        ));
    }
    if prov.visibility == "private" {
        let want_origin = url_origin(manifest_url)
            .ok_or_else(|| UpdateError::verify("Invalid private manifest URL."))?;
        let got_origin = url_origin(asset_url)
            .ok_or_else(|| UpdateError::verify("Invalid private package URL."))?;
        if got_origin != want_origin || !asset_url.ends_with(&format!("/{name}")) {
            return Err(UpdateError::verify(
                "Private package URL does not match the pinned private origin.",
            ));
        }
        return Ok(());
    }
    let expected_prefix = format!(
        "https://github.com/{}/releases/download/v{version}/{name}",
        rules.repo
    );
    if asset_url != expected_prefix {
        return Err(UpdateError::verify(format!(
            "Package URL does not match the pinned release asset ({expected_prefix})."
        )));
    }
    Ok(())
}

/// Validates executable/installer container headers, architecture and non-truncation.
pub fn validate_binary_bytes(label: &str, data: &[u8], binary_format: &str) -> Result<(), String> {
    pkg_verify::validate_binary_bytes(label, data, binary_format)
}

/// Validates a relative archive member path against traversal, absolute paths,
/// Windows drives and unexpected top-level directories.
fn validate_archive_member_path(raw_name: &str, expected_top: &str) -> Result<PathBuf, String> {
    if raw_name.is_empty() || raw_name.contains('\0') {
        return Err(format!("unsafe empty or NUL archive path {raw_name:?}"));
    }
    if raw_name.starts_with('/') || raw_name.starts_with('\\') || raw_name.contains('\\') {
        return Err(format!(
            "unsafe absolute or backslash archive path {raw_name:?}"
        ));
    }
    let clean = raw_name.trim_end_matches('/');
    if clean.is_empty() {
        return Err("empty archive entry".to_string());
    }
    let mut rel = PathBuf::new();
    let mut first = None;
    for comp in Path::new(clean).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.contains(':') {
                    return Err(format!("unsafe drive path in archive {raw_name:?}"));
                }
                if first.is_none() {
                    first = Some(s.into_owned());
                } else {
                    rel.push(seg);
                }
            }
            Component::CurDir => {}
            _ => {
                return Err(format!("unsafe archive traversal path {raw_name:?}"));
            }
        }
    }
    if first.as_deref() != Some(expected_top) {
        return Err(format!(
            "archive member {raw_name:?} lies outside expected top folder {expected_top:?}"
        ));
    }
    Ok(rel)
}

fn parse_tar_octal(field: &[u8]) -> Result<u64, String> {
    let s = std::str::from_utf8(field)
        .map_err(|_| "non-UTF-8 tar header number".to_string())?
        .trim_matches(|c| c == '\0' || c == ' ');
    if s.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(s, 8).map_err(|_| format!("invalid tar octal value {s:?}"))
}

fn tar_cstr(field: &[u8]) -> Result<String, String> {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    std::str::from_utf8(&field[..end])
        .map(str::to_string)
        .map_err(|_| "non-UTF-8 path in tar archive".to_string())
}

fn read_exact_or_eof(r: &mut impl Read, buf: &mut [u8]) -> io::Result<bool> {
    let mut off = 0;
    while off < buf.len() {
        let n = r.read(&mut buf[off..])?;
        if n == 0 {
            if off == 0 {
                return Ok(false);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated tar archive stream",
            ));
        }
        off += n;
    }
    Ok(true)
}

/// Safely unpacks (or inspects when `dest_root` is `None`) a `.tar.gz` archive
/// by streaming `gzip -dc` through a pure-Rust tar parser that rejects symlinks,
/// hardlinks, devices, FIFOs, path traversal, size bombs and missing provenance.
pub fn process_safe_tar_gz(
    archive: &Path,
    expected_top: &str,
    dest_root: Option<&Path>,
    limits: &Limits,
    cancel: Option<&AtomicBool>,
) -> Result<HashMap<String, Vec<u8>>, String> {
    let mut child = Command::new("gzip")
        .args(["-dc", "--"])
        .arg(archive)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not run gzip to unpack archive ({e})"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "gzip stdout unavailable".to_string())?;
    let mut reader = BufReader::new(stdout);
    let result = parse_tar_stream(&mut reader, expected_top, dest_root, limits, cancel);
    if result.is_err() {
        let _ = child.kill();
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("gzip did not finish ({e})"))?;
    let key_files = result?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "archive decompression failed: {}",
            err.trim().chars().take(160).collect::<String>()
        ));
    }
    Ok(key_files)
}

fn parse_tar_stream(
    reader: &mut impl Read,
    expected_top: &str,
    dest_root: Option<&Path>,
    limits: &Limits,
    cancel: Option<&AtomicBool>,
) -> Result<HashMap<String, Vec<u8>>, String> {
    let mut header = [0u8; 512];
    let mut entries = 0usize;
    let mut total_bytes = 0u64;
    let mut pax_path: Option<String> = None;
    let mut captured = HashMap::new();
    let mut seen_zero_blocks = 0u8;

    loop {
        if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
            return Err("cancelled".to_string());
        }
        let got = read_exact_or_eof(reader, &mut header).map_err(|e| e.to_string())?;
        if !got {
            break;
        }
        if header.iter().all(|&b| b == 0) {
            seen_zero_blocks = seen_zero_blocks.saturating_add(1);
            if seen_zero_blocks >= 2 {
                break;
            }
            continue;
        }
        seen_zero_blocks = 0;

        // Verify tar header checksum.
        let want_sum = parse_tar_octal(&header[148..156])?;
        let mut calc_sum = 0u64;
        for (i, &b) in header.iter().enumerate() {
            calc_sum += if (148..156).contains(&i) {
                32
            } else {
                u64::from(b)
            };
        }
        if calc_sum != want_sum {
            return Err("corrupt tar header checksum".to_string());
        }

        let size = parse_tar_octal(&header[124..136])?;
        let mode = parse_tar_octal(&header[100..108])?;
        let typeflag = header[156];
        let pad = (512 - (size % 512)) % 512;

        // Handle PAX extended path header (`x`) cleanly with strict size cap.
        if typeflag == b'x' {
            if size > 16_384 {
                return Err("oversized PAX header in archive".to_string());
            }
            let mut pax_buf = vec![0u8; size as usize];
            reader
                .read_exact(&mut pax_buf)
                .map_err(|_| "truncated PAX header in archive".to_string())?;
            skip_bytes(reader, pad)?;
            pax_path = parse_pax_path(&pax_buf)?;
            continue;
        }
        if typeflag == b'g' {
            if size > 16_384 {
                return Err("oversized global PAX header in archive".to_string());
            }
            skip_bytes(reader, size + pad)?;
            continue;
        }

        entries += 1;
        if entries > limits.max_archive_entries {
            return Err("archive contains too many files".to_string());
        }
        total_bytes = total_bytes
            .checked_add(size)
            .ok_or_else(|| "archive unpacked size overflow".to_string())?;
        if total_bytes > limits.max_unpacked_bytes {
            return Err("archive exceeds maximum unpacked size budget".to_string());
        }

        let raw_name = if let Some(p) = pax_path.take() {
            p
        } else {
            let name = tar_cstr(&header[0..100])?;
            let prefix = tar_cstr(&header[345..500])?;
            if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            }
        };

        let rel = validate_archive_member_path(&raw_name, expected_top)?;
        let rel_key = rel.to_string_lossy().replace('\\', "/");

        match typeflag {
            b'5' => {
                if size != 0 {
                    return Err(format!("directory entry {raw_name:?} has non-zero size"));
                }
                if let Some(root) = dest_root {
                    let target = root.join(&rel);
                    fs::create_dir_all(&target)
                        .map_err(|e| format!("could not create directory ({e})"))?;
                }
            }
            b'0' | b'\0' => {
                let keep_in_memory = matches!(
                    rel_key.as_str(),
                    "zenith-release.json" | "crates/zenithd/registry/updates.json"
                ) || (dest_root.is_none()
                    && matches!(rel_key.as_str(), "bin/zenithd" | "bin/zenith-host"));
                let mut mem = if keep_in_memory {
                    Vec::with_capacity(size.min(16 * 1024 * 1024) as usize)
                } else {
                    Vec::new()
                };
                let mut out_file = if let Some(root) = dest_root {
                    let target = root.join(&rel);
                    if let Some(parent) = target.parent() {
                        fs::create_dir_all(parent)
                            .map_err(|e| format!("could not create folder ({e})"))?;
                    }
                    let f = OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&target)
                        .map_err(|e| format!("could not write {} ({e})", rel.display()))?;
                    Some((f, target))
                } else {
                    None
                };

                let mut remaining = size;
                let mut chunk = [0u8; 32_768];
                while remaining > 0 {
                    if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
                        return Err("cancelled".to_string());
                    }
                    let want = (remaining as usize).min(chunk.len());
                    reader
                        .read_exact(&mut chunk[..want])
                        .map_err(|_| format!("truncated file data for {raw_name:?}"))?;
                    if let Some((ref mut f, _)) = out_file {
                        f.write_all(&chunk[..want])
                            .map_err(|e| format!("disk write failed while unpacking ({e})"))?;
                    }
                    if keep_in_memory {
                        mem.extend_from_slice(&chunk[..want]);
                    }
                    remaining -= want as u64;
                }
                skip_bytes(reader, pad)?;

                if let Some((mut f, target)) = out_file {
                    f.flush().map_err(|e| format!("disk flush failed ({e})"))?;
                    #[cfg(unix)]
                    {
                        let exec = (mode & 0o111) != 0 || rel_key.starts_with("bin/");
                        let clean_mode = if exec { 0o755 } else { 0o644 };
                        fs::set_permissions(&target, fs::Permissions::from_mode(clean_mode))
                            .map_err(|e| format!("could not set file mode ({e})"))?;
                    }
                    #[cfg(not(unix))]
                    let _ = (mode, target);
                }
                if keep_in_memory {
                    captured.insert(rel_key, mem);
                }
            }
            other => {
                return Err(format!(
                    "unsafe archive member {raw_name:?} (unsupported type {:?})",
                    other as char
                ));
            }
        }
    }

    if entries == 0 {
        return Err("archive is empty".to_string());
    }
    Ok(captured)
}

fn skip_bytes(reader: &mut impl Read, mut count: u64) -> Result<(), String> {
    let mut sink = [0u8; 4096];
    while count > 0 {
        let want = (count as usize).min(sink.len());
        reader
            .read_exact(&mut sink[..want])
            .map_err(|_| "truncated archive padding".to_string())?;
        count -= want as u64;
    }
    Ok(())
}

fn parse_pax_path(buf: &[u8]) -> Result<Option<String>, String> {
    let mut rest = buf;
    let mut path = None;
    while !rest.is_empty() {
        let Some(space) = rest.iter().position(|&b| b == b' ') else {
            return Err("malformed PAX record".to_string());
        };
        let len_s = std::str::from_utf8(&rest[..space])
            .map_err(|_| "non-UTF-8 PAX record length".to_string())?;
        let rec_len: usize = len_s
            .parse()
            .map_err(|_| "malformed PAX record length".to_string())?;
        if rec_len < space + 2 || rec_len > rest.len() {
            return Err("invalid PAX record length".to_string());
        }
        let body_bytes = &rest[space + 1..rec_len];
        let body =
            std::str::from_utf8(body_bytes).map_err(|_| "non-UTF-8 PAX metadata".to_string())?;
        let body = body.strip_suffix('\n').unwrap_or(body);
        if let Some(val) = body.strip_prefix("path=") {
            path = Some(val.to_string());
        }
        rest = &rest[rec_len..];
    }
    Ok(path)
}

/// Pure-Rust ZIP structural validation for Windows portable `.zip` packages.
/// Verifies End-of-Central-Directory and every Central Directory / Local File
/// Header pair without external crates: rejects truncation, zip-slip, duplicate
/// members, LFH/CD name mismatches, symlinks/special modes and missing binaries.
pub fn inspect_safe_zip(
    archive: &Path,
    expected_top: &str,
    limits: &Limits,
) -> Result<Vec<String>, String> {
    let data = fs::read(archive).map_err(|e| format!("could not read zip archive ({e})"))?;
    if data.len() < 22 {
        return Err("truncated zip archive".to_string());
    }
    // Locate End of Central Directory (PK\x05\x06) within the last 65557 bytes.
    let min_off = data.len().saturating_sub(65_557);
    let eocd_off = (min_off..=data.len() - 22)
        .rev()
        .find(|&i| &data[i..i + 4] == b"PK\x05\x06")
        .ok_or_else(|| "corrupt or incomplete zip archive (missing EOCD)".to_string())?;
    let total_entries = u16::from_le_bytes([data[eocd_off + 10], data[eocd_off + 11]]) as usize;
    let cd_size =
        u32::from_le_bytes(data[eocd_off + 12..eocd_off + 16].try_into().unwrap()) as usize;
    let cd_off =
        u32::from_le_bytes(data[eocd_off + 16..eocd_off + 20].try_into().unwrap()) as usize;
    if total_entries == 0 || total_entries > limits.max_archive_entries {
        return Err("zip archive entry count is invalid or too large".to_string());
    }
    if cd_off.checked_add(cd_size).is_none_or(|e| e > eocd_off) {
        return Err("truncated zip central directory".to_string());
    }

    let mut pos = cd_off;
    let mut total_unpacked = 0u64;
    let mut names = Vec::with_capacity(total_entries);
    let mut seen = HashSet::with_capacity(total_entries);
    for _ in 0..total_entries {
        if pos + 46 > cd_off + cd_size || &data[pos..pos + 4] != b"PK\x01\x02" {
            return Err("corrupt zip central directory header".to_string());
        }
        let comp_size = u32::from_le_bytes(data[pos + 20..pos + 24].try_into().unwrap()) as u64;
        let uncomp_size = u32::from_le_bytes(data[pos + 24..pos + 28].try_into().unwrap()) as u64;
        let name_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([data[pos + 30], data[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([data[pos + 32], data[pos + 33]]) as usize;
        let ext_attr = u32::from_le_bytes(data[pos + 38..pos + 42].try_into().unwrap());
        let local_off = u32::from_le_bytes(data[pos + 42..pos + 46].try_into().unwrap()) as usize;
        let unix_mode = (ext_attr >> 16) & 0o170_000;
        if unix_mode != 0 && unix_mode != 0o100_000 && unix_mode != 0o040_000 {
            return Err(format!(
                "zip archive contains an unsafe non-regular entry mode 0o{unix_mode:o}"
            ));
        }
        let next = pos + 46 + name_len + extra_len + comment_len;
        if next > cd_off + cd_size {
            return Err("truncated zip entry metadata".to_string());
        }
        let cd_name_bytes = &data[pos + 46..pos + 46 + name_len];
        let name = std::str::from_utf8(cd_name_bytes)
            .map_err(|_| "zip archive contains non-UTF-8 file name".to_string())?;
        let rel = validate_archive_member_path(name, expected_top)?;
        if local_off + 30 > data.len() || &data[local_off..local_off + 4] != b"PK\x03\x04" {
            return Err(format!("corrupt local zip header for {name:?}"));
        }
        let local_name_len =
            u16::from_le_bytes([data[local_off + 26], data[local_off + 27]]) as usize;
        let local_extra_len =
            u16::from_le_bytes([data[local_off + 28], data[local_off + 29]]) as usize;
        if (local_off as u64)
            .checked_add(30 + local_name_len as u64 + local_extra_len as u64 + comp_size)
            .is_none_or(|e| e > data.len() as u64)
        {
            return Err(format!("truncated zip payload for {name:?}"));
        }
        let local_name_bytes = &data[local_off + 30..local_off + 30 + local_name_len];
        if local_name_bytes != cd_name_bytes {
            return Err(format!(
                "zip local file header name does not match central directory for {name:?}"
            ));
        }
        total_unpacked = total_unpacked
            .checked_add(uncomp_size)
            .ok_or_else(|| "zip unpacked size overflow".to_string())?;
        if total_unpacked > limits.max_unpacked_bytes {
            return Err("zip archive exceeds maximum unpacked size budget".to_string());
        }
        let rel_key = rel.to_string_lossy().replace('\\', "/");
        if !seen.insert(rel_key.clone()) {
            return Err(format!("zip archive contains duplicate entry {name:?}"));
        }
        names.push(rel_key);
        pos = next;
    }

    for required in ["zenith-release.json", "zenith.exe", "zenithd.exe"] {
        if !names.iter().any(|n| n == required) {
            return Err(format!("portable zip archive is missing {required}"));
        }
    }
    Ok(names)
}

/// Verifies `zenith-release.json` and binary headers/digests inside a bundle
/// directory or extracted memory map.
pub fn verify_extracted_bundle(
    bundle_dir: Option<&Path>,
    mem: &HashMap<String, Vec<u8>>,
    expected_version: &str,
    expected_target: &str,
    expected_visibility: &str,
    channel: &ChannelRule,
) -> Result<(), String> {
    let prov_bytes = if let Some(dir) = bundle_dir {
        fs::read(dir.join("zenith-release.json"))
            .map_err(|_| "package is missing zenith-release.json".to_string())?
    } else {
        mem.get("zenith-release.json")
            .cloned()
            .ok_or_else(|| "package is missing zenith-release.json".to_string())?
    };
    let text = std::str::from_utf8(&prov_bytes)
        .map_err(|_| "packaged zenith-release.json is not UTF-8".to_string())?;
    let doc = json::parse(text)
        .map_err(|e| format!("packaged zenith-release.json is malformed ({e})"))?;
    if doc.get("schema").and_then(Value::as_f64) != Some(1.0)
        || doc.str_of("product") != Some("Zenith")
        || doc.str_of("version") != Some(expected_version)
        || doc.str_of("target") != Some(expected_target)
        || doc.str_of("os") != Some(channel.os.as_str())
        || doc.str_of("arch") != Some(channel.arch.as_str())
        || doc.str_of("visibility") != Some(expected_visibility)
    {
        return Err(
            "packaged zenith-release.json does not match the advertised release version, platform or channel"
                .to_string(),
        );
    }
    let digest_mode = doc.str_of("binary_digest_mode").unwrap_or("sha256");
    if digest_mode != "sha256" {
        return Err(format!(
            "packaged zenith-release.json uses unsupported binary_digest_mode {digest_mode:?} for archive bundle"
        ));
    }
    let bin_fmt = channel.binary_format.as_deref().unwrap_or("elf-x86_64");
    for (role, rel_opt) in [
        ("zenithd", channel.daemon_rel.as_deref()),
        ("zenith-host", channel.host_rel.as_deref()),
    ] {
        let Some(rel) = rel_opt else { continue };
        let want_hash = doc
            .get("binaries")
            .and_then(|b| b.str_of(role))
            .filter(|h| is_hex64(h))
            .ok_or_else(|| format!("packaged zenith-release.json missing digest for {role}"))?;
        let bytes = if let Some(dir) = bundle_dir {
            fs::read(dir.join(rel)).map_err(|_| format!("package is missing {rel}"))?
        } else {
            mem.get(rel)
                .cloned()
                .ok_or_else(|| format!("package is missing {rel}"))?
        };
        let got_hash = crypto::hex(&crypto::sha256(&bytes));
        if got_hash != want_hash {
            return Err(format!(
                "packaged {role} binary digest does not match zenith-release.json"
            ));
        }
        validate_binary_bytes(rel, &bytes, bin_fmt)?;
    }
    Ok(())
}

/// Checks available bytes on the filesystem containing `path`.
pub fn available_space_bytes(path: &Path) -> Option<u64> {
    if let Ok(raw) = std::env::var("ZENITH_UPDATE_SIMULATE_FREE_BYTES") {
        if let Ok(v) = raw.trim().parse::<u64>() {
            return Some(v);
        }
    }
    #[cfg(unix)]
    {
        let probe = if path.exists() {
            path
        } else {
            path.parent().unwrap_or_else(|| Path::new("/"))
        };
        let out = Command::new("df")
            .args(["-Pk", "--"])
            .arg(probe)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().nth(1)?;
        let cols: Vec<&str> = line.split_whitespace().collect();
        let avail_kib: u64 = cols.get(3)?.parse().ok()?;
        Some(avail_kib.saturating_mul(1024))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// Persisted bundle entry in `ZENITH_HOME/updates/state.json`.
#[derive(Clone, Debug)]
pub struct BundleSlot {
    /// Version (`0.1.0`).
    pub version: String,
    /// Target (`linux-x86_64`).
    pub target: String,
    /// Bundle root directory on disk.
    pub bundle_path: PathBuf,
    /// Path to `zenithd` inside the bundle.
    pub daemon_path: PathBuf,
    /// Path to `zenith-host` inside the bundle.
    pub host_path: PathBuf,
    /// Build id recorded in `zenith-release.json`.
    pub build_id: String,
    /// Timestamp when this slot was recorded (ms since epoch).
    pub recorded_at: u64,
}

impl BundleSlot {
    fn to_json(&self) -> Value {
        json::obj([
            ("version", Value::from(self.version.as_str())),
            ("target", Value::from(self.target.as_str())),
            (
                "bundlePath",
                Value::from(self.bundle_path.to_string_lossy().as_ref()),
            ),
            (
                "daemonPath",
                Value::from(self.daemon_path.to_string_lossy().as_ref()),
            ),
            (
                "hostPath",
                Value::from(self.host_path.to_string_lossy().as_ref()),
            ),
            ("buildId", Value::from(self.build_id.as_str())),
            ("recordedAt", Value::from(self.recorded_at)),
        ])
    }

    fn from_json(v: &Value) -> Option<BundleSlot> {
        Some(BundleSlot {
            version: v.str_of("version")?.to_string(),
            target: v.str_of("target")?.to_string(),
            bundle_path: PathBuf::from(v.str_of("bundlePath")?),
            daemon_path: PathBuf::from(v.str_of("daemonPath")?),
            host_path: PathBuf::from(v.str_of("hostPath")?),
            build_id: v.str_of("buildId").unwrap_or("").to_string(),
            recorded_at: v
                .get("recordedAt")
                .and_then(Value::as_f64)
                .map(|n| n as u64)
                .unwrap_or(0),
        })
    }
}

/// Pending supervised handoff written to `ZENITH_HOME/updates/state.json`.
#[derive(Clone, Debug)]
pub struct PendingHandoff {
    /// Action kind (`upgrade` or `rollback`).
    pub action: String,
    /// Bundle being activated.
    pub target: BundleSlot,
    /// Previous bundle restored automatically if `target` fails first boot.
    pub fallback: BundleSlot,
    /// Timestamp started.
    pub started_at: u64,
}

impl PendingHandoff {
    fn to_json(&self) -> Value {
        json::obj([
            ("action", Value::from(self.action.as_str())),
            ("target", self.target.to_json()),
            ("fallback", self.fallback.to_json()),
            ("startedAt", Value::from(self.started_at)),
        ])
    }

    fn from_json(v: &Value) -> Option<PendingHandoff> {
        Some(PendingHandoff {
            action: v.str_of("action")?.to_string(),
            target: BundleSlot::from_json(v.get("target")?)?,
            fallback: BundleSlot::from_json(v.get("fallback")?)?,
            started_at: v
                .get("startedAt")
                .and_then(Value::as_f64)
                .map(|n| n as u64)
                .unwrap_or(0),
        })
    }
}

/// OS installer handoff pause marker written to `ZENITH_HOME/updates/state.json`
/// so `zenith-host`'s watcher does not respawn `zenithd` while Windows Setup
/// overwrites files in the installation directory.
#[derive(Clone, Debug)]
pub struct OsHandoff {
    /// Handoff kind (e.g. `windows-setup`).
    pub kind: String,
    /// Target version being installed.
    pub target_version: String,
    /// Verified staged installer path.
    pub installer_path: String,
    /// Timestamp started (ms since UNIX_EPOCH).
    pub started_at: u64,
}

impl OsHandoff {
    fn to_json(&self) -> Value {
        json::obj([
            ("kind", Value::from(self.kind.as_str())),
            ("targetVersion", Value::from(self.target_version.as_str())),
            ("installerPath", Value::from(self.installer_path.as_str())),
            ("startedAt", Value::from(self.started_at)),
        ])
    }

    fn from_json(v: &Value) -> Option<OsHandoff> {
        Some(OsHandoff {
            kind: v.str_of("kind")?.to_string(),
            target_version: v.str_of("targetVersion")?.to_string(),
            installer_path: v.str_of("installerPath")?.to_string(),
            started_at: v
                .get("startedAt")
                .and_then(Value::as_f64)
                .map(|n| n as u64)
                .unwrap_or(0),
        })
    }
}

/// Durable update history stored in `ZENITH_HOME/updates/state.json`.
#[derive(Clone, Debug, Default)]
pub struct PersistedState {
    /// Currently active verified bundle (if managed by updates).
    pub active: Option<BundleSlot>,
    /// Previous verified bundle kept on disk for one-move rollback.
    pub previous: Option<BundleSlot>,
    /// Pending supervised handoff while `finish-handoff` is running.
    pub pending: Option<PendingHandoff>,
    /// Active OS installer handoff marker pausing `zenith-host`'s daemon respawn.
    pub os_handoff: Option<OsHandoff>,
    /// Last completed handoff result (`upgraded`, `rolled-back`, `auto-rolled-back`).
    pub last_result: Option<String>,
    /// Plain-English message describing `last_result`.
    pub last_message: Option<String>,
    /// Timestamp of `last_result`.
    pub last_at: u64,
}

impl PersistedState {
    /// Path to `ZENITH_HOME/updates/state.json`.
    pub fn path(home: &Path) -> PathBuf {
        home.join("updates").join("state.json")
    }

    /// Loads state from disk (refuses symlinks; defaults safely if missing or unreadable).
    pub fn load(home: &Path) -> PersistedState {
        let dir = home.join("updates");
        if fs::symlink_metadata(&dir)
            .ok()
            .is_some_and(|m| m.file_type().is_symlink())
        {
            return PersistedState::default();
        }
        let path = Self::path(home);
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return PersistedState::default();
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            return PersistedState::default();
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            return PersistedState::default();
        };
        let Ok(v) = json::parse(&raw) else {
            return PersistedState::default();
        };
        PersistedState {
            active: v.get("active").and_then(BundleSlot::from_json),
            previous: v.get("previous").and_then(BundleSlot::from_json),
            pending: v.get("pending").and_then(PendingHandoff::from_json),
            os_handoff: v.get("osHandoff").and_then(OsHandoff::from_json),
            last_result: v.str_of("lastResult").map(str::to_string),
            last_message: v.str_of("lastMessage").map(str::to_string),
            last_at: v
                .get("lastAt")
                .and_then(Value::as_f64)
                .map(|n| n as u64)
                .unwrap_or(0),
        }
    }

    /// Saves state atomically inside `ZENITH_HOME/updates/`.
    pub fn save(&self, home: &Path) -> io::Result<()> {
        let dir = home.join("updates");
        signin::private_dir(&dir)?;
        let doc = json::obj([
            (
                "active",
                self.active
                    .as_ref()
                    .map(BundleSlot::to_json)
                    .unwrap_or(Value::Null),
            ),
            (
                "previous",
                self.previous
                    .as_ref()
                    .map(BundleSlot::to_json)
                    .unwrap_or(Value::Null),
            ),
            (
                "pending",
                self.pending
                    .as_ref()
                    .map(PendingHandoff::to_json)
                    .unwrap_or(Value::Null),
            ),
            (
                "osHandoff",
                self.os_handoff
                    .as_ref()
                    .map(OsHandoff::to_json)
                    .unwrap_or(Value::Null),
            ),
            (
                "lastResult",
                self.last_result
                    .as_deref()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
            ),
            (
                "lastMessage",
                self.last_message
                    .as_deref()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
            ),
            ("lastAt", Value::from(self.last_at)),
        ]);
        write_atomic(&Self::path(home), format!("{}\n", doc.to_json()).as_bytes())
    }
}

/// Verified staged download waiting for separate user confirmation.
#[derive(Clone, Debug)]
struct StagedPackage {
    candidate: Candidate,
    file_path: PathBuf,
    verified_at: u64,
    checks: Vec<(String, String)>,
}

/// Live in-memory updater state shared across requests and worker threads.
struct LiveState {
    phase: String,
    status_code: String,
    message: String,
    checked_at: Option<u64>,
    latest_version: Option<String>,
    candidate: Option<Candidate>,
    downloaded_bytes: u64,
    total_bytes: u64,
    staged: Option<StagedPackage>,
    handoff_note: Option<String>,
    handoff_path: Option<String>,
    busy: bool,
    cancel: Arc<AtomicBool>,
    persisted: PersistedState,
}

impl LiveState {
    fn new(home: &Path) -> Self {
        LiveState {
            phase: "not_checked".to_string(),
            status_code: "not_checked".to_string(),
            message: "Not checked yet. Zenith checks only when you ask.".to_string(),
            checked_at: None,
            latest_version: None,
            candidate: None,
            downloaded_bytes: 0,
            total_bytes: 0,
            staged: None,
            handoff_note: None,
            handoff_path: None,
            busy: false,
            cancel: Arc::new(AtomicBool::new(false)),
            persisted: PersistedState::load(home),
        }
    }
}

/// Host updater service owned by `Server`, kept outside `Core`'s mutex.
pub struct Updater {
    home: PathBuf,
    port: u16,
    rules: Rules,
    provenance: Provenance,
    state: Arc<Mutex<LiveState>>,
}

impl Updater {
    /// Creates an updater from the running process's config, rules and binary.
    pub fn open(config: &Config, rules_json: &Value) -> Arc<Updater> {
        let mut persisted = PersistedState::load(&config.home);
        if persisted.os_handoff.take().is_some() {
            let _ = persisted.save(&config.home);
        }
        let rules = Rules::from(rules_json);
        let env_manifest = std::env::var("ZENITH_UPDATE_MANIFEST_URL").ok();
        let env_method = std::env::var("ZENITH_INSTALL_METHOD").ok();
        let provenance = detect_provenance(
            &rules,
            std::env::current_exe().ok(),
            INSTALLED_VERSION,
            runtime_os(),
            runtime_arch(),
            env_manifest.as_deref(),
            env_method.as_deref(),
        );
        Self::new_with(config.home.clone(), config.port, rules, provenance)
    }

    /// Creates an updater with explicit rules and provenance (for tests).
    pub fn new_with(
        home: PathBuf,
        port: u16,
        rules: Rules,
        provenance: Provenance,
    ) -> Arc<Updater> {
        let mut live = LiveState::new(&home);
        if !provenance.eligible {
            live.phase = "ineligible".to_string();
            live.status_code = provenance.kind.clone();
            live.message = provenance.reason.clone();
        }
        Arc::new(Updater {
            home,
            port,
            rules,
            provenance,
            state: Arc::new(Mutex::new(live)),
        })
    }

    /// Returns the detected build provenance.
    pub fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    /// Returns the current JSON snapshot served by `GET /api/updates`.
    pub fn snapshot(&self) -> Value {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.persisted = PersistedState::load(&self.home);
        let prev_val = st
            .persisted
            .previous
            .as_ref()
            .filter(|p| p.bundle_path.is_dir() && p.daemon_path.is_file())
            .map(|p| {
                json::obj([
                    ("version", Value::from(p.version.as_str())),
                    ("target", Value::from(p.target.as_str())),
                    ("buildId", Value::from(p.build_id.as_str())),
                    ("recordedAt", Value::from(p.recorded_at)),
                    (
                        "bundlePath",
                        Value::from(p.bundle_path.to_string_lossy().as_ref()),
                    ),
                ])
            })
            .unwrap_or(Value::Null);
        let percent = st
            .downloaded_bytes
            .saturating_mul(100)
            .checked_div(st.total_bytes)
            .map_or(0, |p| p.min(100));
        let staged_val = st
            .staged
            .as_ref()
            .map(|s| {
                let checks: Vec<Value> = s
                    .checks
                    .iter()
                    .map(|(label, state)| {
                        json::obj([
                            ("label", Value::from(label.as_str())),
                            ("state", Value::from(state.as_str())),
                        ])
                    })
                    .collect();
                json::obj([
                    ("version", Value::from(s.candidate.version.as_str())),
                    ("name", Value::from(s.candidate.name.as_str())),
                    ("sizeBytes", Value::from(s.candidate.size_bytes)),
                    ("sha256", Value::from(s.candidate.sha256.as_str())),
                    ("verifiedAt", Value::from(s.verified_at)),
                    (
                        "stagedPath",
                        Value::from(s.file_path.to_string_lossy().as_ref()),
                    ),
                    ("checks", Value::Arr(checks)),
                ])
            })
            .unwrap_or(Value::Null);

        json::obj([
            ("installed", self.provenance.to_json()),
            ("phase", Value::from(st.phase.as_str())),
            ("statusCode", Value::from(st.status_code.as_str())),
            ("message", Value::from(st.message.as_str())),
            ("busy", Value::Bool(st.busy)),
            (
                "checkedAt",
                st.checked_at.map(Value::from).unwrap_or(Value::Null),
            ),
            (
                "latestVersion",
                st.latest_version
                    .as_deref()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
            ),
            (
                "candidate",
                st.candidate
                    .as_ref()
                    .map(Candidate::to_json)
                    .unwrap_or(Value::Null),
            ),
            (
                "progress",
                json::obj([
                    ("downloadedBytes", Value::from(st.downloaded_bytes)),
                    ("totalBytes", Value::from(st.total_bytes)),
                    ("percent", Value::from(percent)),
                ]),
            ),
            ("staged", staged_val),
            (
                "handoffNote",
                st.handoff_note
                    .as_deref()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
            ),
            (
                "handoffPath",
                st.handoff_path
                    .as_deref()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
            ),
            ("previous", prev_val),
            (
                "lastEvent",
                match (&st.persisted.last_result, &st.persisted.last_message) {
                    (Some(r), Some(m)) => json::obj([
                        ("result", Value::from(r.as_str())),
                        ("message", Value::from(m.as_str())),
                        ("at", Value::from(st.persisted.last_at)),
                    ]),
                    _ => Value::Null,
                },
            ),
        ])
    }

    /// Starts an asynchronous check against the pinned release manifest.
    pub fn start_check(self: &Arc<Self>) -> Result<Value, (u16, String)> {
        if !self.provenance.eligible {
            return Err((403, self.provenance.reason.clone()));
        }
        let Some(manifest_url) = self.provenance.manifest_url.clone() else {
            return Err((403, self.provenance.reason.clone()));
        };
        let cancel = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.busy {
                return Err((409, "An update operation is already running.".to_string()));
            }
            st.busy = true;
            st.phase = "checking".to_string();
            st.status_code = "checking".to_string();
            st.message = "Checking release manifest…".to_string();
            st.downloaded_bytes = 0;
            st.total_bytes = 0;
            st.handoff_note = None;
            st.handoff_path = None;
            let c = Arc::new(AtomicBool::new(false));
            st.cancel = Arc::clone(&c);
            c
        };
        let me = Arc::clone(self);
        std::thread::Builder::new()
            .name("zenith-upd-check".into())
            .spawn(move || {
                me.run_check(&manifest_url, &cancel);
            })
            .map_err(|e| {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                st.busy = false;
                (500, format!("Could not start update check ({e})."))
            })?;
        Ok(self.snapshot())
    }

    fn run_check(&self, manifest_url: &str, cancel: &Arc<AtomicBool>) {
        let fetched = fetch_bytes(
            manifest_url,
            &self.rules,
            &self.provenance,
            self.rules.limits.max_manifest_bytes,
            cancel,
        );
        let outcome = fetched.and_then(|bytes| {
            validate_manifest(&self.rules, &self.provenance, manifest_url, &bytes)
        });
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.busy = false;
        match outcome {
            Ok(ManifestOutcome::UpToDate { latest_version }) => {
                st.checked_at = Some(now_ms());
                st.latest_version = Some(latest_version);
                st.candidate = None;
                st.staged = None;
                st.phase = "up_to_date".to_string();
                st.status_code = "up_to_date".to_string();
                st.message = format!(
                    "Zenith {} is the latest eligible release for {}.",
                    self.provenance.version, self.provenance.channel_label
                );
            }
            Ok(ManifestOutcome::Available(cand)) => {
                st.checked_at = Some(now_ms());
                st.latest_version = Some(cand.version.clone());
                let keep_staged = st.staged.as_ref().is_some_and(|s| {
                    s.candidate.version == cand.version
                        && s.candidate.sha256 == cand.sha256
                        && s.file_path.is_file()
                });
                if !keep_staged {
                    st.staged = None;
                }
                let ver = cand.version.clone();
                st.candidate = Some(cand);
                if keep_staged {
                    st.phase = "staged".to_string();
                    st.status_code = "staged".to_string();
                    st.message = format!("Zenith {ver} is already downloaded and verified.");
                } else {
                    st.phase = "available".to_string();
                    st.status_code = "available".to_string();
                    st.message = format!(
                        "Zenith {ver} is available for {}.",
                        self.provenance.channel_label
                    );
                }
            }
            Err(err) => match err.kind {
                UpdateErrorKind::Offline => {
                    st.phase = "offline".to_string();
                    st.status_code = "offline".to_string();
                    st.message = err.message;
                }
                UpdateErrorKind::CannotVerify => {
                    st.phase = "cannot_verify".to_string();
                    st.status_code = "cannot_verify".to_string();
                    st.message = err.message;
                }
                UpdateErrorKind::Cancelled => {
                    st.phase = "cancelled".to_string();
                    st.status_code = "cancelled".to_string();
                    st.message = err.message;
                }
            },
        }
    }

    /// Starts downloading and verifying the offered candidate (never accepts a
    /// URL or path from the caller — only confirms version and SHA-256).
    pub fn start_download(
        self: &Arc<Self>,
        want_version: &str,
        want_sha256: &str,
    ) -> Result<Value, (u16, String)> {
        if !self.provenance.eligible {
            return Err((403, self.provenance.reason.clone()));
        }
        if self.provenance.install_mode == "package-manager" {
            let cmd = self
                .provenance
                .manager_command
                .as_deref()
                .unwrap_or("brew upgrade --cask zenith");
            return Err((
                409,
                format!(
                    "This copy is managed by {}. Run `{cmd}` instead of downloading an installer.",
                    self.provenance
                        .managed_by
                        .as_deref()
                        .unwrap_or("its package manager")
                ),
            ));
        }
        let (candidate, cancel) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.busy {
                return Err((409, "An update operation is already running.".to_string()));
            }
            let Some(cand) = st.candidate.clone() else {
                return Err((
                    409,
                    "Check for updates first before downloading a package.".to_string(),
                ));
            };
            if cand.version != want_version || cand.sha256 != want_sha256 {
                return Err((
                    409,
                    "The offered update changed; review the latest offer and try again."
                        .to_string(),
                ));
            }
            let need = self
                .rules
                .limits
                .min_free_bytes
                .max(cand.size_bytes.saturating_mul(3));
            if let Some(free) = available_space_bytes(&self.home) {
                if free < need {
                    st.phase = "cannot_verify".to_string();
                    st.status_code = "cannot_verify".to_string();
                    st.message = format!(
                        "Not enough free disk space to stage this update ({} MiB available, {} MiB needed). Nothing was changed.",
                        free / (1024 * 1024),
                        need / (1024 * 1024)
                    );
                    return Err((507, st.message.clone()));
                }
            }
            st.busy = true;
            st.phase = "downloading".to_string();
            st.status_code = "downloading".to_string();
            st.message = format!("Downloading {}…", cand.name);
            st.downloaded_bytes = 0;
            st.total_bytes = cand.size_bytes;
            st.staged = None;
            st.handoff_note = None;
            st.handoff_path = None;
            let c = Arc::new(AtomicBool::new(false));
            st.cancel = Arc::clone(&c);
            (cand, c)
        };

        let me = Arc::clone(self);
        std::thread::Builder::new()
            .name("zenith-upd-dl".into())
            .spawn(move || {
                me.run_download(candidate, &cancel);
            })
            .map_err(|e| {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                st.busy = false;
                (500, format!("Could not start download ({e})."))
            })?;
        Ok(self.snapshot())
    }

    fn run_download(&self, cand: Candidate, cancel: &Arc<AtomicBool>) {
        let dl_dir = self.home.join("updates").join("downloads");
        let staged_dir = self.home.join("updates").join("staged").join(&cand.version);
        if let Err(e) = signin::private_dir(&self.home.join("updates"))
            .and_then(|()| signin::private_dir(&dl_dir))
            .and_then(|()| signin::private_dir(&self.home.join("updates").join("staged")))
            .and_then(|()| signin::private_dir(&staged_dir))
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.busy = false;
            st.phase = "cannot_verify".to_string();
            st.status_code = "cannot_verify".to_string();
            st.message = format!("Could not prepare staging folder ({e}).");
            return;
        }

        let part_path = dl_dir.join(format!("{}.{}.part", cand.name, now_ms()));
        let state_ref = Arc::clone(&self.state);
        let progress = move |done: u64, total: u64| {
            let mut st = state_ref.lock().unwrap_or_else(|e| e.into_inner());
            st.downloaded_bytes = done;
            if total > 0 {
                st.total_bytes = total;
            }
        };

        let res = fetch_to_file(
            &cand.asset_url,
            &part_path,
            &self.rules,
            &self.provenance,
            cand.size_bytes,
            cancel,
            &progress,
        );

        let verify_res: Result<(PathBuf, Vec<(String, String)>), UpdateError> =
            res.and_then(|(got_bytes, got_sha)| {
                {
                    let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    st.phase = "verifying".to_string();
                    st.status_code = "verifying".to_string();
                    st.message = "Verifying package digest and structure…".to_string();
                }
                if cancel.load(Ordering::SeqCst) {
                    return Err(UpdateError::cancelled());
                }
                if got_bytes != cand.size_bytes {
                    return Err(UpdateError::verify(format!(
                        "Downloaded size ({got_bytes} bytes) did not match manifest ({} bytes). Nothing was installed.",
                        cand.size_bytes
                    )));
                }
                if got_sha != cand.sha256 {
                    return Err(UpdateError::verify(
                        "Package SHA-256 digest did not match the release manifest. Nothing was installed.",
                    ));
                }
                let checks = self.verify_staged_container(&part_path, &cand, cancel)?;
                let final_path = staged_dir.join(&cand.name);
                let _ = fs::remove_file(&final_path);
                fs::rename(&part_path, &final_path).map_err(|e| {
                    UpdateError::verify(format!("Could not finalise staged package ({e})."))
                })?;
                Ok((final_path, checks))
            });

        if verify_res.is_err() {
            let _ = fs::remove_file(&part_path);
        }

        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.busy = false;
        match verify_res {
            Ok((final_path, checks)) => {
                st.downloaded_bytes = cand.size_bytes;
                st.total_bytes = cand.size_bytes;
                let ver = cand.version.clone();
                st.staged = Some(StagedPackage {
                    candidate: cand,
                    file_path: final_path,
                    verified_at: now_ms(),
                    checks,
                });
                st.phase = "staged".to_string();
                st.status_code = "staged".to_string();
                st.message =
                    format!("Zenith {ver} is downloaded and verified. Confirm below to continue.");
            }
            Err(err) => match err.kind {
                UpdateErrorKind::Offline => {
                    st.phase = "offline".to_string();
                    st.status_code = "offline".to_string();
                    st.message = err.message;
                }
                UpdateErrorKind::CannotVerify => {
                    st.phase = "cannot_verify".to_string();
                    st.status_code = "cannot_verify".to_string();
                    st.message = err.message;
                }
                UpdateErrorKind::Cancelled => {
                    st.phase = "cancelled".to_string();
                    st.status_code = "cancelled".to_string();
                    st.message = err.message;
                }
            },
        }
    }

    fn verify_staged_container(
        &self,
        path: &Path,
        cand: &Candidate,
        cancel: &AtomicBool,
    ) -> Result<Vec<(String, String)>, UpdateError> {
        let channel = self
            .rules
            .channel(&cand.target)
            .ok_or_else(|| UpdateError::verify("Unknown target channel."))?;
        let mut checks = vec![
            (
                format!(
                    "Product and channel match ({})",
                    self.provenance.channel_label
                ),
                "passed".to_string(),
            ),
            (
                format!(
                    "Newer version ({} → {})",
                    self.provenance.version, cand.version
                ),
                "passed".to_string(),
            ),
            ("SHA-256 digest verified".to_string(), "passed".to_string()),
        ];

        match channel.format.as_str() {
            "tar.gz" => {
                let top = format!("zenith-{}-{}", cand.version, cand.target);
                let mem = process_safe_tar_gz(path, &top, None, &self.rules.limits, Some(cancel))
                    .map_err(|e| {
                    if e == "cancelled" {
                        UpdateError::cancelled()
                    } else {
                        UpdateError::verify(format!(
                            "Archive safety check failed: {e}. Nothing was installed."
                        ))
                    }
                })?;
                verify_extracted_bundle(
                    None,
                    &mem,
                    &cand.version,
                    &cand.target,
                    &self.provenance.visibility,
                    channel,
                )
                .map_err(|e| {
                    UpdateError::verify(format!(
                        "Package contents failed verification: {e}. Nothing was installed."
                    ))
                })?;
                checks.push((
                    "Archive members and binaries verified".to_string(),
                    "passed".to_string(),
                ));
            }
            "zip" => {
                inspect_safe_zip(path, "Zenith", &self.rules.limits).map_err(|e| {
                    UpdateError::verify(format!(
                        "Portable ZIP safety check failed: {e}. Nothing was installed."
                    ))
                })?;
                checks.push((
                    "Portable ZIP structure verified".to_string(),
                    "passed".to_string(),
                ));
            }
            "exe" | "dmg" => {
                let bytes = fs::read(path).map_err(|e| {
                    UpdateError::verify(format!("Could not read staged installer ({e})."))
                })?;
                let fmt = channel.binary_format.as_deref().unwrap_or("inno-setup-x64");
                if fmt == "inno-setup-x64" {
                    let meta =
                        pkg_verify::inspect_inno_setup_x64(&cand.name, &bytes).map_err(|e| {
                            UpdateError::verify(format!(
                                "Installer format check failed: {e}. Nothing was installed."
                            ))
                        })?;
                    if meta.app_name != self.rules.product {
                        return Err(UpdateError::verify(format!(
                            "Installer AppName {:?} does not match {}. Nothing was installed.",
                            meta.app_name, self.rules.product
                        )));
                    }
                    if meta.app_version != cand.version {
                        return Err(UpdateError::verify(format!(
                            "Installer AppVersion {:?} does not match {}. Nothing was installed.",
                            meta.app_version, cand.version
                        )));
                    }
                    for req_entry in &channel.expected_installer_files {
                        if !pkg_verify::inno_block0_has_utf16_str(&meta.block0, req_entry) {
                            return Err(UpdateError::verify(format!(
                                "Installer payload is missing expected entry {req_entry:?}. Nothing was installed."
                            )));
                        }
                    }
                    checks.push((
                        format!("Inno Setup {} x64 wrapper verified", meta.inno_version),
                        "passed".to_string(),
                    ));
                } else {
                    validate_binary_bytes(&cand.name, &bytes, fmt).map_err(|e| {
                        UpdateError::verify(format!(
                            "Installer format check failed: {e}. Nothing was installed."
                        ))
                    })?;
                    checks.push((
                        "Installer container header verified".to_string(),
                        "passed".to_string(),
                    ));
                }
            }
            other => {
                return Err(UpdateError::verify(format!(
                    "Unsupported package format {other:?}."
                )));
            }
        }
        Ok(checks)
    }

    /// Cancels an active check or download, clearing partial files cleanly.
    pub fn cancel(&self) -> Value {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.cancel.store(true, Ordering::SeqCst);
        if st.busy {
            st.message = "Cancelling…".to_string();
        }
        drop(st);
        self.snapshot()
    }

    /// Discards a staged package without touching the installed or previous bundle.
    pub fn discard_staged(&self) -> Result<Value, (u16, String)> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.busy {
            return Err((
                409,
                "Wait for the active update step to stop first.".to_string(),
            ));
        }
        if let Some(staged) = st.staged.take() {
            let _ = fs::remove_file(&staged.file_path);
            if let Some(parent) = staged.file_path.parent() {
                let _ = fs::remove_dir(parent);
            }
        }
        if st.candidate.is_some() {
            st.phase = "available".to_string();
            st.status_code = "available".to_string();
            st.message = "Staged download cleared. Your installed copy is unchanged.".to_string();
        } else if self.provenance.eligible {
            st.phase = "not_checked".to_string();
            st.status_code = "not_checked".to_string();
            st.message = "Not checked yet. Zenith checks only when you ask.".to_string();
        }
        drop(st);
        Ok(self.snapshot())
    }

    /// Applies the verified staged package after separate explicit user confirmation.
    /// Returns `(response_json, should_shutdown_daemon)`.
    pub fn apply(
        &self,
        want_version: &str,
        want_sha256: &str,
        confirmed: bool,
    ) -> Result<(Value, bool), (u16, String)> {
        if !self.provenance.eligible {
            return Err((403, self.provenance.reason.clone()));
        }
        if !confirmed {
            return Err((
                400,
                "Separate confirmation is required before installing an update.".to_string(),
            ));
        }
        if self.provenance.install_mode == "package-manager" {
            let cmd = self
                .provenance
                .manager_command
                .as_deref()
                .unwrap_or("brew upgrade --cask zenith");
            return Err((
                409,
                format!("Managed by Homebrew. Run `{cmd}` in Terminal instead."),
            ));
        }

        let staged = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.busy {
                return Err((409, "An update operation is already running.".to_string()));
            }
            let Some(s) = st.staged.clone() else {
                return Err((
                    409,
                    "Download and verify the update before installing it.".to_string(),
                ));
            };
            if s.candidate.version != want_version || s.candidate.sha256 != want_sha256 {
                return Err((
                    409,
                    "The confirmed version or digest does not match the verified staged package."
                        .to_string(),
                ));
            }
            st.busy = true;
            st.phase = "applying".to_string();
            st.status_code = "applying".to_string();
            st.message = format!("Rechecking staged {} before handoff…", s.candidate.name);
            s
        };

        // Recheck staged file digest right before handoff (prevents TOCTOU tampering).
        let recheck = crypto::sha256_file(&staged.file_path)
            .map_err(|e| format!("Staged package is no longer readable ({e})."));
        let recheck = recheck.and_then(|got| {
            if got != staged.candidate.sha256 {
                Err(
                    "Staged package changed on disk before install. Aborted with no changes."
                        .to_string(),
                )
            } else {
                Ok(())
            }
        });
        if let Err(why) = recheck {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.busy = false;
            st.staged = None;
            st.phase = "cannot_verify".to_string();
            st.status_code = "cannot_verify".to_string();
            st.message = why.clone();
            return Err((409, why));
        }

        let channel = self
            .rules
            .channel(&staged.candidate.target)
            .ok_or_else(|| (500, "Missing channel rule.".to_string()))?;

        match (channel.install_mode.as_str(), channel.format.as_str()) {
            ("side-by-side", "tar.gz") => self.apply_linux_side_by_side(&staged, channel),
            ("os-handoff", "exe") => self.apply_os_handoff(&staged, "exe"),
            ("os-handoff", "dmg") => self.apply_os_handoff(&staged, "dmg"),
            ("side-by-side", "zip") => self.apply_windows_portable_handoff(&staged),
            _ => {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                st.busy = false;
                st.phase = "staged".to_string();
                st.status_code = "staged".to_string();
                Err((
                    409,
                    "Unsupported install mode for this platform.".to_string(),
                ))
            }
        }
    }

    fn apply_linux_side_by_side(
        &self,
        staged: &StagedPackage,
        channel: &ChannelRule,
    ) -> Result<(Value, bool), (u16, String)> {
        let versions_dir = self.home.join("updates").join("versions");
        if let Err(e) = signin::private_dir(&versions_dir) {
            return self.fail_apply(500, format!("Could not prepare versions folder ({e})."));
        }

        let need = self
            .rules
            .limits
            .min_free_bytes
            .max(staged.candidate.size_bytes.saturating_mul(2));
        if let Some(free) = available_space_bytes(&versions_dir) {
            if free < need {
                return self.fail_apply(
                    507,
                    format!(
                        "Not enough free disk space to unpack {} ({} MiB free, {} MiB needed).",
                        staged.candidate.version,
                        free / (1024 * 1024),
                        need / (1024 * 1024)
                    ),
                );
            }
        }

        let tmp_dir = versions_dir.join(format!(
            ".staging-{}-{}",
            staged.candidate.version,
            now_ms()
        ));
        if let Err(e) = fs::create_dir_all(&tmp_dir) {
            return self.fail_apply(500, format!("Could not create staging directory ({e})."));
        }
        let top = format!(
            "zenith-{}-{}",
            staged.candidate.version, staged.candidate.target
        );
        let extracted = process_safe_tar_gz(
            &staged.file_path,
            &top,
            Some(&tmp_dir),
            &self.rules.limits,
            None,
        )
        .and_then(|mem| {
            verify_extracted_bundle(
                Some(&tmp_dir),
                &mem,
                &staged.candidate.version,
                &staged.candidate.target,
                &self.provenance.visibility,
                channel,
            )
        });
        if let Err(why) = extracted {
            let _ = fs::remove_dir_all(&tmp_dir);
            return self.fail_apply(409, format!("Unpacked package failed verification: {why}."));
        }

        let new_daemon = tmp_dir.join(channel.daemon_rel.as_deref().unwrap_or("bin/zenithd"));
        let new_host = tmp_dir.join(channel.host_rel.as_deref().unwrap_or("bin/zenith-host"));
        if let Err(why) = preflight_linux_bundle(
            &self.home,
            &tmp_dir,
            &new_daemon,
            &new_host,
            &staged.candidate.version,
        ) {
            let _ = fs::remove_dir_all(&tmp_dir);
            return self.fail_apply(
                422,
                format!(
                    "Pre-flight check on {} failed ({why}). Your current copy is untouched.",
                    staged.candidate.version
                ),
            );
        }

        // Move verified bundle into its permanent side-by-side version slot.
        let final_dir = versions_dir.join(&staged.candidate.version);
        if final_dir.exists() {
            let old_tmp = versions_dir.join(format!(
                ".replaced-{}-{}",
                staged.candidate.version,
                now_ms()
            ));
            let _ = fs::rename(&final_dir, &old_tmp);
            let _ = fs::remove_dir_all(&old_tmp);
        }
        if let Err(e) = fs::rename(&tmp_dir, &final_dir) {
            let _ = fs::remove_dir_all(&tmp_dir);
            return self.fail_apply(500, format!("Could not place verified bundle ({e})."));
        }

        let cur_bundle = self
            .provenance
            .bundle_root
            .clone()
            .unwrap_or_else(|| PathBuf::from("."));
        let cur_daemon = self
            .provenance
            .daemon_path
            .clone()
            .or_else(|| std::env::current_exe().ok())
            .unwrap_or_else(|| cur_bundle.join("bin/zenithd"));
        let cur_host = self
            .provenance
            .host_path
            .clone()
            .unwrap_or_else(|| cur_bundle.join("bin/zenith-host"));

        let new_prov_build = fs::read_to_string(final_dir.join("zenith-release.json"))
            .ok()
            .and_then(|t| json::parse(&t).ok())
            .and_then(|v| v.str_of("build_id").map(str::to_string))
            .unwrap_or_default();

        let target_slot = BundleSlot {
            version: staged.candidate.version.clone(),
            target: staged.candidate.target.clone(),
            bundle_path: final_dir.clone(),
            daemon_path: final_dir.join(channel.daemon_rel.as_deref().unwrap_or("bin/zenithd")),
            host_path: final_dir.join(channel.host_rel.as_deref().unwrap_or("bin/zenith-host")),
            build_id: new_prov_build,
            recorded_at: now_ms(),
        };
        let fallback_slot = BundleSlot {
            version: self.provenance.version.clone(),
            target: self.provenance.manifest_target.clone(),
            bundle_path: cur_bundle,
            daemon_path: cur_daemon.clone(),
            host_path: cur_host,
            build_id: self.provenance.build_id.clone(),
            recorded_at: now_ms(),
        };

        let mut persisted = PersistedState::load(&self.home);
        persisted.pending = Some(PendingHandoff {
            action: "upgrade".to_string(),
            target: target_slot.clone(),
            fallback: fallback_slot.clone(),
            started_at: now_ms(),
        });
        if let Err(e) = persisted.save(&self.home) {
            return self.fail_apply(500, format!("Could not save update handoff state ({e})."));
        }

        if let Err(e) = spawn_finish_handoff(&cur_daemon, &self.home, self.port, std::process::id())
        {
            persisted.pending = None;
            let _ = persisted.save(&self.home);
            return self.fail_apply(500, format!("Could not start update handoff ({e})."));
        }

        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.busy = true;
            st.phase = "restarting".to_string();
            st.status_code = "restarting".to_string();
            st.message = format!(
                "Verified {}. Restarting Zenith service now; {} stays ready for rollback.",
                staged.candidate.version, self.provenance.version
            );
            st.persisted = persisted;
        }
        let mut resp = self.snapshot();
        resp.set("restarting", Value::Bool(true));
        resp.set(
            "targetVersion",
            Value::from(staged.candidate.version.as_str()),
        );
        resp.set(
            "previousVersion",
            Value::from(self.provenance.version.as_str()),
        );
        Ok((resp, true))
    }

    fn apply_os_handoff(
        &self,
        staged: &StagedPackage,
        kind: &str,
    ) -> Result<(Value, bool), (u16, String)> {
        let note = if kind == "exe" {
            format!(
                "Verified Windows Setup installer ({}) is ready. Zenith's background service is pausing so Setup can update cleanly; complete the normal Windows confirmation prompt (if you cancel Setup, reopen Zenith). Your settings and saves stay in %LOCALAPPDATA%\\Zenith.",
                staged.candidate.name
            )
        } else {
            format!(
                "Verified macOS disk image ({}) is ready. Drag Zenith into Applications in Finder; your settings and saves stay in ~/Library/Application Support/Zenith.",
                staged.candidate.name
            )
        };
        let dry = std::env::var("ZENITH_UPDATE_NO_OS_OPEN")
            .ok()
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));

        // On Windows Setup handoff, record a bounded osHandoff pause marker in
        // ZENITH_HOME/updates/state.json BEFORE launching Setup or stopping zenithd
        // so zenith-host's watcher never respawns zenithd.exe while Setup overwrites files.
        if kind == "exe" {
            let mut persisted = PersistedState::load(&self.home);
            persisted.os_handoff = Some(OsHandoff {
                kind: "windows-setup".to_string(),
                target_version: staged.candidate.version.clone(),
                installer_path: staged.file_path.to_string_lossy().into_owned(),
                started_at: now_ms(),
            });
            if let Err(e) = persisted.save(&self.home) {
                return self.fail_apply(
                    500,
                    format!("Could not save Windows Setup handoff state ({e})."),
                );
            }
        }

        if !dry {
            #[cfg(target_os = "macos")]
            if kind == "dmg" {
                match Command::new("open")
                    .arg(&staged.file_path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    Ok(mut child) => {
                        std::thread::spawn(move || {
                            let _ = child.wait();
                        });
                    }
                    Err(e) => {
                        return self.fail_apply(
                            500,
                            format!(
                                "Could not open the verified disk image ({e}). It remains staged at {}.",
                                staged.file_path.display()
                            ),
                        );
                    }
                }
            }
            #[cfg(windows)]
            if kind == "exe" {
                // Launch through ShellExecute (Start-Process / explorer.exe) so Windows shows
                // its normal UAC prompt instead of CreateProcess ERROR_ELEVATION_REQUIRED (740).
                let launched = spawn_windows_installer(&staged.file_path);
                match launched {
                    Ok(mut child) => {
                        std::thread::spawn(move || {
                            let _ = child.wait();
                        });
                    }
                    Err(e) => {
                        let mut persisted = PersistedState::load(&self.home);
                        persisted.os_handoff = None;
                        let _ = persisted.save(&self.home);
                        return self.fail_apply(
                            500,
                            format!(
                                "Could not open the verified Windows installer ({e}). You can launch it directly from {}.",
                                staged.file_path.display()
                            ),
                        );
                    }
                }
            }
        }

        let stop_daemon = windows_setup_should_shutdown(kind, dry);
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.busy = false;
        st.phase = "handoff_ready".to_string();
        st.status_code = "handoff_ready".to_string();
        st.message = note.clone();
        st.handoff_note = Some(note);
        st.handoff_path = Some(staged.file_path.to_string_lossy().into_owned());
        drop(st);
        let mut resp = self.snapshot();
        if stop_daemon {
            resp.set("daemonStopping", Value::Bool(true));
        }
        Ok((resp, stop_daemon))
    }

    fn apply_windows_portable_handoff(
        &self,
        staged: &StagedPackage,
    ) -> Result<(Value, bool), (u16, String)> {
        #[cfg(windows)]
        {
            let channel = self
                .rules
                .channel(&staged.candidate.target)
                .ok_or_else(|| (500, "Missing portable channel rule.".to_string()))?;
            let versions_dir = self.home.join("updates").join("versions");
            if let Err(e) = signin::private_dir(&versions_dir) {
                return self.fail_apply(500, format!("Could not prepare versions folder ({e})."));
            }
            let tmp_dir = versions_dir.join(format!(
                ".staging-{}-{}",
                staged.candidate.version,
                now_ms()
            ));
            if let Err(e) = fs::create_dir(&tmp_dir) {
                return self.fail_apply(500, format!("Could not create staging directory ({e})."));
            }
            let tar_out = Command::new(windows_system32_exe("tar.exe"))
                .args(["-xf"])
                .arg(&staged.file_path)
                .arg("-C")
                .arg(&tmp_dir)
                .creation_flags(0x0800_0000)
                .stdin(Stdio::null())
                .output();
            match tar_out {
                Ok(out) if out.status.success() => {}
                Ok(out) => {
                    let _ = fs::remove_dir_all(&tmp_dir);
                    let detail = String::from_utf8_lossy(&out.stderr);
                    return self.fail_apply(
                        409,
                        format!(
                            "Could not unpack verified portable ZIP ({}).",
                            detail.trim().chars().take(120).collect::<String>()
                        ),
                    );
                }
                Err(e) => {
                    let _ = fs::remove_dir_all(&tmp_dir);
                    return self.fail_apply(500, format!("Could not run System32 tar.exe ({e})."));
                }
            }
            let unpacked_root = tmp_dir.join("Zenith");
            let verify_res = verify_extracted_bundle(
                Some(&unpacked_root),
                &HashMap::new(),
                &staged.candidate.version,
                &staged.candidate.target,
                &self.provenance.visibility,
                channel,
            )
            .and_then(|()| {
                check_bin_version(
                    &unpacked_root.join("zenithd.exe"),
                    "zenithd",
                    &staged.candidate.version,
                )?;
                check_bin_version(
                    &unpacked_root.join("zenith.exe"),
                    "zenith-host",
                    &staged.candidate.version,
                )
            });
            if let Err(why) = verify_res {
                let _ = fs::remove_dir_all(&tmp_dir);
                return self.fail_apply(
                    422,
                    format!(
                        "Unpacked portable bundle failed verification ({why}). Your current copy is untouched."
                    ),
                );
            }
            let final_dir = versions_dir.join(&staged.candidate.version);
            if final_dir.exists() {
                let old_tmp = versions_dir.join(format!(
                    ".replaced-{}-{}",
                    staged.candidate.version,
                    now_ms()
                ));
                let _ = fs::rename(&final_dir, &old_tmp);
                let _ = fs::remove_dir_all(&old_tmp);
            }
            if let Err(e) = fs::rename(&tmp_dir, &final_dir) {
                let _ = fs::remove_dir_all(&tmp_dir);
                return self.fail_apply(500, format!("Could not place portable bundle ({e})."));
            }
            let ready_dir = final_dir.join("Zenith");
            let note = format!(
                "Verified portable Zenith {} is unpacked side-by-side at {}. Close this copy and launch zenith.exe there; your previous folder and %LOCALAPPDATA%\\Zenith data stay intact for rollback.",
                staged.candidate.version,
                ready_dir.display()
            );
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.busy = false;
            st.phase = "handoff_ready".to_string();
            st.status_code = "handoff_ready".to_string();
            st.message = note.clone();
            st.handoff_note = Some(note);
            st.handoff_path = Some(ready_dir.to_string_lossy().into_owned());
            drop(st);
            return Ok((self.snapshot(), false));
        }
        #[cfg(not(windows))]
        {
            let note = format!(
                "Verified portable ZIP ({}) is staged at {}. Unpack it into a fresh Zenith-{} folder beside your current folder and launch zenith.exe; your previous folder and Zenith data remain intact for rollback.",
                staged.candidate.name,
                staged.file_path.display(),
                staged.candidate.version
            );
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.busy = false;
            st.phase = "handoff_ready".to_string();
            st.status_code = "handoff_ready".to_string();
            st.message = note.clone();
            st.handoff_note = Some(note);
            st.handoff_path = Some(staged.file_path.to_string_lossy().into_owned());
            drop(st);
            Ok((self.snapshot(), false))
        }
    }

    fn fail_apply(&self, code: u16, msg: String) -> Result<(Value, bool), (u16, String)> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.busy = false;
        st.phase = "cannot_verify".to_string();
        st.status_code = "cannot_verify".to_string();
        st.message = msg.clone();
        Err((code, msg))
    }

    /// Switches back to the previously kept verified bundle, retaining settings
    /// and saves in `ZENITH_HOME`.
    pub fn rollback(
        &self,
        want_version: &str,
        confirmed: bool,
    ) -> Result<(Value, bool), (u16, String)> {
        if !confirmed {
            return Err((
                400,
                "Confirm before switching back to the previous version.".to_string(),
            ));
        }
        let persisted = PersistedState::load(&self.home);
        let Some(prev) = persisted.previous.clone() else {
            return Err((409, "No previous version is kept for rollback.".to_string()));
        };
        if prev.version != want_version {
            return Err((
                409,
                format!(
                    "Previous kept version is {}, not {want_version}.",
                    prev.version
                ),
            ));
        }
        let channel = self
            .rules
            .channel(&prev.target)
            .ok_or_else(|| (500, "Unknown previous channel.".to_string()))?;
        if !prev.bundle_path.is_dir() || !prev.daemon_path.is_file() || !prev.host_path.is_file() {
            return Err((
                409,
                "The previous installation folder is no longer complete on disk.".to_string(),
            ));
        }
        if let Err(why) = verify_extracted_bundle(
            Some(&prev.bundle_path),
            &HashMap::new(),
            &prev.version,
            &prev.target,
            &self.provenance.visibility,
            channel,
        ) {
            return Err((
                409,
                format!("Previous bundle failed integrity verification: {why}."),
            ));
        }

        let cur_bundle = self
            .provenance
            .bundle_root
            .clone()
            .unwrap_or_else(|| PathBuf::from("."));
        let cur_daemon = self
            .provenance
            .daemon_path
            .clone()
            .or_else(|| std::env::current_exe().ok())
            .unwrap_or_else(|| cur_bundle.join("bin/zenithd"));
        let cur_host = self
            .provenance
            .host_path
            .clone()
            .unwrap_or_else(|| cur_bundle.join("bin/zenith-host"));

        let cur_slot = BundleSlot {
            version: self.provenance.version.clone(),
            target: self.provenance.manifest_target.clone(),
            bundle_path: cur_bundle,
            daemon_path: cur_daemon.clone(),
            host_path: cur_host,
            build_id: self.provenance.build_id.clone(),
            recorded_at: now_ms(),
        };

        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.busy {
                return Err((409, "An update operation is already running.".to_string()));
            }
            st.busy = true;
            st.phase = "restarting".to_string();
            st.status_code = "restarting".to_string();
            st.message = format!("Switching back to Zenith {}…", prev.version);
        }

        let mut next_persisted = persisted;
        next_persisted.pending = Some(PendingHandoff {
            action: "rollback".to_string(),
            target: prev.clone(),
            fallback: cur_slot,
            started_at: now_ms(),
        });
        if let Err(e) = next_persisted.save(&self.home) {
            return self.fail_apply(500, format!("Could not save rollback state ({e})."));
        }
        if let Err(e) = spawn_finish_handoff(&cur_daemon, &self.home, self.port, std::process::id())
        {
            next_persisted.pending = None;
            let _ = next_persisted.save(&self.home);
            return self.fail_apply(500, format!("Could not start rollback handoff ({e})."));
        }

        let mut resp = self.snapshot();
        resp.set("restarting", Value::Bool(true));
        resp.set("targetVersion", Value::from(prev.version.as_str()));
        Ok((resp, true))
    }
}

/// Runs pre-flight `--version` checks and an isolated disposable smoke boot on
/// a newly unpacked Linux bundle before stopping the running service.
fn preflight_linux_bundle(
    home: &Path,
    bundle_dir: &Path,
    daemon: &Path,
    host: &Path,
    expected_version: &str,
) -> Result<(), String> {
    check_bin_version(daemon, "zenithd", expected_version)?;
    check_bin_version(host, "zenith-host", expected_version)?;

    let smoke_port = TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr().map(|a| a.port()))
        .map_err(|e| format!("could not pick free smoke-test port ({e})"))?;
    let updates_dir = home.join("updates");
    signin::private_dir(&updates_dir)
        .map_err(|e| format!("could not prepare private updates folder ({e})"))?;
    let nonce = random_bytes::<16>()
        .map(|b| crypto::hex(&b))
        .map_err(|e| format!("could not generate smoke-folder entropy ({e})"))?;
    let smoke_home = updates_dir.join(format!(".preflight-{nonce}"));
    fs::create_dir(&smoke_home).map_err(|e| format!("could not create smoke folder ({e})"))?;

    let mut cmd = Command::new(daemon);
    cmd.arg("serve")
        .env("ZENITH_HOME", &smoke_home)
        .env("ZENITH_REPO", bundle_dir)
        .env("ZENITH_PORT", smoke_port.to_string())
        .env("ZENITH_REACH_PORT", "0")
        .env("FORGE_ROOT", smoke_home.join("no-forge"))
        .env("FORGE_STORE_APPS", smoke_home.join("no-store"))
        .env("FORGE_SOCKET", smoke_home.join("no-forge.sock"))
        .env("FORGE_CONFIG", smoke_home.join("no-forge.json"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    cmd.process_group(0);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("could not start new zenithd for pre-flight ({e})"))?;

    let expected_home_id = signin::home_id(&smoke_home);
    let check_res = wait_for_healthy_boot(
        smoke_port,
        expected_version,
        &expected_home_id,
        Duration::from_secs(6),
        Some(&mut child),
    );
    stop_child_group(&mut child);
    let _ = fs::remove_dir_all(&smoke_home);
    check_res
}

fn check_bin_version(bin: &Path, name: &str, expected_version: &str) -> Result<(), String> {
    let out = Command::new(bin)
        .arg("--version")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("could not run {} --version ({e})", bin.display()))?;
    if !out.status.success() {
        return Err(format!("{name} --version exited {}", out.status));
    }
    let got = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let want = format!("{name} {expected_version}");
    if got != want {
        return Err(format!("{name} reported {got:?}, expected {want:?}"));
    }
    Ok(())
}

fn spawn_finish_handoff(daemon: &Path, home: &Path, port: u16, old_pid: u32) -> io::Result<()> {
    let mut cmd = Command::new(daemon);
    cmd.args(["finish-handoff", &port.to_string(), &old_pid.to_string()])
        .env("ZENITH_HOME", home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    cmd.creation_flags(0x0000_0200 | 0x0800_0000);
    cmd.spawn().map(|_| ())
}

fn stop_child_group(child: &mut Child) {
    #[cfg(unix)]
    {
        let group = format!("-{}", child.id());
        let _ = Command::new("kill")
            .args(["-TERM", "--", &group])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        std::thread::sleep(Duration::from_millis(120));
        let _ = Command::new("kill")
            .args(["-KILL", "--", &group])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Polls loopback `/api/health` and `/ui/zenith-shell/` until the booted
/// `zenithd` proves matching version, matching home, open store, available
/// settings and a 200 shell page.
pub fn wait_for_healthy_boot(
    port: u16,
    expected_version: &str,
    expected_home_id: &str,
    timeout: Duration,
    mut child: Option<&mut Child>,
) -> Result<(), String> {
    let start = Instant::now();
    let mut last_err = "zenithd did not answer in time".to_string();
    while start.elapsed() < timeout {
        if let Some(c) = child.as_deref_mut() {
            if let Ok(Some(status)) = c.try_wait() {
                return Err(format!("zenithd exited during start ({status})"));
            }
        }
        match local_get(port, "/api/health") {
            Ok((200, body)) => match json::parse(&body) {
                Ok(v) => {
                    let ok_name = v.str_of("name") == Some(crate::NAME);
                    let ok_ver = v.str_of("version") == Some(expected_version);
                    let ok_home = v.str_of("home") == Some(expected_home_id);
                    let ok_store = v.str_of("store") == Some("open");
                    let ok_settings = v.str_of("settings") == Some("available");
                    if ok_name && ok_ver && ok_home && ok_store && ok_settings {
                        match local_get(port, "/ui/zenith-shell/") {
                            Ok((200, html))
                                if html.contains("<!doctype html>") || html.contains("<html") =>
                            {
                                return Ok(());
                            }
                            Ok((code, _)) => {
                                last_err = format!("shell returned HTTP {code}");
                            }
                            Err(e) => {
                                last_err = format!("shell check failed ({e})");
                            }
                        }
                    } else {
                        last_err = format!(
                            "health check mismatch (ver={:?}, home={:?}, store={:?}, settings={:?})",
                            v.str_of("version"),
                            v.str_of("home"),
                            v.str_of("store"),
                            v.str_of("settings")
                        );
                    }
                }
                Err(e) => last_err = format!("invalid health JSON ({e})"),
            },
            Ok((code, _)) => last_err = format!("health returned HTTP {code}"),
            Err(e) => last_err = e,
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    Err(last_err)
}

fn local_get(port: u16, path: &str) -> Result<(u16, String), String> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(400))
        .map_err(|e| format!("connect failed ({e})"))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| "incomplete HTTP response".to_string())?;
    let code = head
        .get(9..12)
        .and_then(|c| c.parse::<u16>().ok())
        .ok_or_else(|| "invalid HTTP status".to_string())?;
    Ok((code, body.to_string()))
}

/// Re-verifies a `BundleSlot` before executing its daemon in `run_finish_handoff`:
/// refuses symlinks, verifies `daemon_path` stays inside `bundle_path`, and checks
/// `zenith-release.json` schema, product, version and `zenithd` SHA-256 digest.
fn verify_slot_for_handoff(slot: &BundleSlot) -> Result<(), String> {
    for p in [&slot.bundle_path, &slot.daemon_path] {
        let meta = fs::symlink_metadata(p)
            .map_err(|e| format!("handoff path {} unreadable ({e})", p.display()))?;
        if meta.file_type().is_symlink() {
            return Err(format!("refused symlink handoff path {}", p.display()));
        }
    }
    let canon_bundle = fs::canonicalize(&slot.bundle_path)
        .map_err(|e| format!("could not resolve bundle folder ({e})"))?;
    let canon_daemon = fs::canonicalize(&slot.daemon_path)
        .map_err(|e| format!("could not resolve daemon binary ({e})"))?;
    if !canon_daemon.starts_with(&canon_bundle) || !canon_daemon.is_file() {
        return Err("handoff daemon path lies outside its bundle folder".to_string());
    }
    let prov_path = canon_bundle.join("zenith-release.json");
    let prov_meta = fs::symlink_metadata(&prov_path)
        .map_err(|e| format!("missing zenith-release.json in bundle ({e})"))?;
    if prov_meta.file_type().is_symlink() || !prov_meta.is_file() {
        return Err("zenith-release.json in bundle is not a regular file".to_string());
    }
    let raw = fs::read_to_string(&prov_path)
        .map_err(|e| format!("could not read zenith-release.json ({e})"))?;
    let doc = json::parse(&raw).map_err(|e| format!("malformed zenith-release.json ({e})"))?;
    if doc.get("schema").and_then(Value::as_f64) != Some(1.0)
        || doc.str_of("product") != Some("Zenith")
        || doc.str_of("version") != Some(slot.version.as_str())
    {
        return Err(
            "bundle zenith-release.json does not match pending handoff version".to_string(),
        );
    }
    let want_hash = doc
        .get("binaries")
        .and_then(|b| b.str_of("zenithd"))
        .filter(|h| is_hex64(h))
        .ok_or_else(|| "bundle zenith-release.json missing zenithd digest".to_string())?;
    let got_hash = crypto::sha256_file(&canon_daemon)
        .map_err(|e| format!("could not hash handoff daemon ({e})"))?;
    if got_hash != want_hash {
        return Err("handoff zenithd digest does not match zenith-release.json".to_string());
    }
    Ok(())
}

/// Refreshes `$XDG_DATA_HOME/applications/zenith.desktop` (or `~/.local/share/applications/zenith.desktop`)
/// ONLY when it already exists as a regular non-symlink file pointing into `old_bundle`,
/// so desktop launchers stay aligned with the active side-by-side bundle after upgrade/rollback.
#[cfg(target_os = "linux")]
fn refresh_linux_desktop_entry(old_bundle: &Path, new_bundle: &Path) {
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|h| PathBuf::from(h).join(".local").join("share"))
                .filter(|p| p.is_absolute())
        });
    let Some(data_dir) = data else { return };
    let entry = data_dir.join("applications").join("zenith.desktop");
    let Ok(meta) = fs::symlink_metadata(&entry) else {
        return;
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return;
    }
    let Ok(text) = fs::read_to_string(&entry) else {
        return;
    };
    let old_canon = fs::canonicalize(old_bundle).unwrap_or_else(|_| old_bundle.to_path_buf());
    let old_raw = old_bundle.to_string_lossy();
    let old_canon_s = old_canon.to_string_lossy();
    let new_launcher = new_bundle.join("bin").join("zenith");
    let new_exec = if new_launcher.is_file() {
        new_launcher
    } else {
        new_bundle.join("bin").join("zenith-host")
    };
    if !new_exec.is_file() {
        return;
    }
    let formatted_exec = format_desktop_exec(&new_exec);
    let mut changed = false;
    let mut out = String::with_capacity(text.len() + 64);
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Exec=") {
            if rest.contains(old_raw.as_ref()) || rest.contains(old_canon_s.as_ref()) {
                out.push_str("Exec=");
                out.push_str(&formatted_exec);
                out.push('\n');
                changed = true;
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    if changed {
        let _ = write_atomic(&entry, out.as_bytes());
    }
}

#[cfg(target_os = "linux")]
fn format_desktop_exec(path: &Path) -> String {
    let text = path.to_string_lossy();
    let plain = text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+,:@".contains(c));
    if plain {
        return text.into_owned();
    }
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '`' | '$' => out.push_str(&format!("\\\\{c}")),
            '\\' => out.push_str("\\\\\\\\"),
            '%' => out.push_str("%%"),
            '\n' | '\r' | '\t' => out.push(' '),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Supervised handoff executed as `zenithd finish-handoff <port> <old_pid>`.
/// Reads verified paths strictly from `ZENITH_HOME/updates/state.json`, re-verifies
/// bundle integrity, waits for the old daemon to exit, starts the new daemon on `port`,
/// verifies real first-boot health + shell, and automatically rolls back to `fallback`
/// (always clearing `pending`) if spawning or booting fails.
pub fn run_finish_handoff(config: &Config, port: u16, old_pid: u32) -> Result<String, String> {
    let mut persisted = PersistedState::load(&config.home);
    let Some(pending) = persisted.pending.clone() else {
        return Err("no pending update handoff recorded in state.json".to_string());
    };

    // Wait up to 6 s for the old daemon to finish flushing and release the port.
    let wait_start = Instant::now();
    while wait_start.elapsed() < Duration::from_secs(6) {
        if local_get(port, "/api/health").is_err() {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    let _ = old_pid;

    let home_id = signin::home_id(&config.home);
    let boot = verify_slot_for_handoff(&pending.target).and_then(|()| {
        let mut child = spawn_detached_daemon(&pending.target, &config.home, port)?;
        match wait_for_healthy_boot(
            port,
            &pending.target.version,
            &home_id,
            Duration::from_secs(10),
            Some(&mut child),
        ) {
            Ok(()) => Ok(()),
            Err(why) => {
                stop_child_group(&mut child);
                Err(why)
            }
        }
    });
    match boot {
        Ok(()) => {
            persisted.active = Some(pending.target.clone());
            persisted.previous = Some(pending.fallback.clone());
            persisted.pending = None;
            persisted.last_result = Some(if pending.action == "rollback" {
                "rolled-back".to_string()
            } else {
                "upgraded".to_string()
            });
            persisted.last_message = Some(if pending.action == "rollback" {
                format!(
                    "Switched back to Zenith {}. Your settings and saves were kept.",
                    pending.target.version
                )
            } else {
                format!(
                    "Zenith {} is running and verified. Version {} stays ready for rollback.",
                    pending.target.version, pending.fallback.version
                )
            });
            persisted.last_at = now_ms();
            let _ = persisted.save(&config.home);
            let _ = write_host_handoff(&config.home, &pending.target, port);
            #[cfg(target_os = "linux")]
            refresh_linux_desktop_entry(&pending.fallback.bundle_path, &pending.target.bundle_path);
            Ok(persisted.last_message.clone().unwrap_or_default())
        }
        Err(why) => {
            let recovered = verify_slot_for_handoff(&pending.fallback).and_then(|()| {
                let mut back = spawn_detached_daemon(&pending.fallback, &config.home, port)?;
                match wait_for_healthy_boot(
                    port,
                    &pending.fallback.version,
                    &home_id,
                    Duration::from_secs(10),
                    Some(&mut back),
                ) {
                    Ok(()) => Ok(()),
                    Err(re) => {
                        stop_child_group(&mut back);
                        Err(re)
                    }
                }
            });
            // Always clear pending so zenith-host's watcher can never wedge indefinitely.
            persisted.pending = None;
            persisted.last_at = now_ms();
            match recovered {
                Ok(()) => {
                    persisted.active = Some(pending.fallback.clone());
                    persisted.last_result = Some("auto-rolled-back".to_string());
                    persisted.last_message = Some(format!(
                        "Zenith {} failed its first start ({why}), so Zenith automatically restored {}.",
                        pending.target.version, pending.fallback.version
                    ));
                    let _ = persisted.save(&config.home);
                    let _ = write_host_handoff(&config.home, &pending.fallback, port);
                    #[cfg(target_os = "linux")]
                    refresh_linux_desktop_entry(
                        &pending.target.bundle_path,
                        &pending.fallback.bundle_path,
                    );
                    Err(format!(
                        "rolled back to {} after first-boot failure: {why}",
                        pending.fallback.version
                    ))
                }
                Err(re) => {
                    persisted.last_result = Some("handoff-failed".to_string());
                    persisted.last_message = Some(format!(
                        "Zenith {} failed to start ({why}) and fallback {} also failed ({re}).",
                        pending.target.version, pending.fallback.version
                    ));
                    let _ = persisted.save(&config.home);
                    Err(format!(
                        "first boot failed ({why}) and fallback recovery failed ({re})"
                    ))
                }
            }
        }
    }
}

fn spawn_detached_daemon(slot: &BundleSlot, home: &Path, port: u16) -> Result<Child, String> {
    let mut cmd = Command::new(&slot.daemon_path);
    cmd.arg("serve")
        .env("ZENITH_HOME", home)
        .env("ZENITH_REPO", &slot.bundle_path)
        .env("ZENITH_PORT", port.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    cmd.creation_flags(0x0000_0200 | 0x0800_0000);
    cmd.spawn()
        .map_err(|e| format!("could not start {} ({e})", slot.daemon_path.display()))
}

fn write_host_handoff(home: &Path, slot: &BundleSlot, port: u16) -> io::Result<()> {
    let dir = home.join("updates");
    signin::private_dir(&dir)?;
    let doc = json::obj([
        ("version", Value::from(slot.version.as_str())),
        ("port", Value::from(u64::from(port))),
        (
            "bundlePath",
            Value::from(slot.bundle_path.to_string_lossy().as_ref()),
        ),
        (
            "hostPath",
            Value::from(slot.host_path.to_string_lossy().as_ref()),
        ),
        (
            "daemonPath",
            Value::from(slot.daemon_path.to_string_lossy().as_ref()),
        ),
        ("at", Value::from(now_ms())),
    ]);
    write_private(
        &dir.join("handoff.json"),
        format!("{}\n", doc.to_json()).as_bytes(),
    )
}

/// Writes `ZENITH_HOME/runtime/service.json` (0600 inside 0700 dir, rejecting
/// symlinks) so `zenith-host` can authenticate a clean local shutdown of a
/// stale `zenithd` for the same `ZENITH_HOME` instead of trusting `/api/health`.
pub fn write_service_key(
    home: &Path,
    port: u16,
    home_id: &str,
    version: &str,
    exe_id: Option<&str>,
) -> io::Result<String> {
    let dir = home.join("runtime");
    signin::private_dir(&dir)?;
    let secret = crypto::hex(&random_bytes::<32>()?);
    let doc = json::obj([
        ("pid", Value::from(u64::from(std::process::id()))),
        ("port", Value::from(u64::from(port))),
        ("home", Value::from(home_id)),
        ("version", Value::from(version)),
        ("exeId", exe_id.map(Value::from).unwrap_or(Value::Null)),
        ("controlKey", Value::from(secret.as_str())),
    ]);
    write_private(
        &dir.join("service.json"),
        format!("{}\n", doc.to_json()).as_bytes(),
    )?;
    Ok(secret)
}

/// Returns true when `zenithd` should shut itself down right after launching an
/// OS installer handoff so Windows NTFS unlocks `zenithd.exe` before Setup writes.
pub fn windows_setup_should_shutdown(kind: &str, dry: bool) -> bool {
    kind == "exe" && !dry && cfg!(windows)
}

/// Gracefully stops the running local `zenithd` belonging to `home` using its
/// authenticated `ZENITH_HOME/runtime/service.json` control key. Used by
/// external Windows Setup installers (`zenithd.exe stop --for-update` in
/// `PrepareToInstall`) before overwriting files. When `pause_watcher` is true,
/// also records a bounded `osHandoff` pause marker in `updates/state.json` so
/// `zenith-host` does not respawn `zenithd` while Setup writes. Safe no-op when
/// no `zenithd` for `home` is running; refuses to stop another home's service.
pub fn stop_local_service(
    home: &Path,
    fallback_port: u16,
    pause_watcher: bool,
) -> Result<String, String> {
    let want_home = signin::home_id(home);
    let runtime_dir = home.join("runtime");
    if fs::symlink_metadata(&runtime_dir)
        .ok()
        .is_some_and(|m| m.file_type().is_symlink())
    {
        return Err("runtime directory is a symlink; refusing to stop service".to_string());
    }
    let record_pause = || -> Result<(), String> {
        if !pause_watcher {
            return Ok(());
        }
        let mut persisted = PersistedState::load(home);
        persisted.os_handoff = Some(OsHandoff {
            kind: "windows-setup".to_string(),
            target_version: "external".to_string(),
            installer_path: String::new(),
            started_at: now_ms(),
        });
        persisted
            .save(home)
            .map_err(|e| format!("could not save update pause state ({e})"))
    };
    let key_path = runtime_dir.join("service.json");
    let rec = match fs::symlink_metadata(&key_path) {
        Ok(m) if !m.file_type().is_symlink() && m.is_file() => {
            let raw = fs::read_to_string(&key_path)
                .map_err(|e| format!("could not read runtime/service.json ({e})"))?;
            let doc = json::parse(&raw)
                .map_err(|e| format!("runtime/service.json is malformed ({e})"))?;
            let rec_port = doc
                .get("port")
                .and_then(Value::as_f64)
                .map(|n| n as u16)
                .filter(|&p| p > 0)
                .ok_or_else(|| "runtime/service.json missing valid port".to_string())?;
            let rec_home = doc.str_of("home").unwrap_or("").to_string();
            let control_key = doc
                .str_of("controlKey")
                .filter(|k| k.len() >= 32)
                .ok_or_else(|| "runtime/service.json missing control key".to_string())?
                .to_string();
            if rec_home != want_home {
                return Err(
                    "runtime/service.json belongs to a different Zenith home; refusing to stop"
                        .to_string(),
                );
            }
            Some((rec_port, control_key))
        }
        Ok(_) => {
            return Err("runtime/service.json is not a regular file".to_string());
        }
        Err(_) => None,
    };

    let Some((port, control_key)) = rec else {
        match local_get(fallback_port, "/api/health") {
            Ok((200, body)) => {
                if let Ok(v) = json::parse(&body) {
                    if v.str_of("name") == Some("zenithd")
                        && v.str_of("home") == Some(want_home.as_str())
                    {
                        return Err(format!(
                            "zenithd for this home is running on port {fallback_port} without runtime/service.json"
                        ));
                    }
                }
                if home.is_dir() {
                    record_pause()?;
                }
                return Ok("zenithd for this home is not running.".to_string());
            }
            _ => {
                if home.is_dir() {
                    record_pause()?;
                }
                return Ok("zenithd is not running.".to_string());
            }
        }
    };

    match local_get(port, "/api/health") {
        Ok((200, body)) => {
            let Ok(v) = json::parse(&body) else {
                return Err(format!("unexpected service answering on port {port}"));
            };
            if v.str_of("name") != Some("zenithd") {
                return Err(format!("another program is answering on port {port}"));
            }
            if v.str_of("home") != Some(want_home.as_str()) {
                return Err(format!(
                    "zenithd on port {port} belongs to a different Zenith home; refusing to stop"
                ));
            }
        }
        _ => {
            let _ = fs::remove_file(&key_path);
            if home.is_dir() {
                record_pause()?;
            }
            return Ok("zenithd is not running.".to_string());
        }
    }

    let (scode, sbody) = local_get(port, "/api/session")
        .map_err(|e| format!("could not read session token ({e})"))?;
    if scode != 200 {
        return Err(format!("zenithd refused /api/session (HTTP {scode})"));
    }
    let token = json::parse(&sbody)
        .ok()
        .and_then(|v| v.str_of("token").map(str::to_string))
        .ok_or_else(|| "zenithd returned no session token".to_string())?;

    record_pause()?;

    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|e| format!("could not connect to zenithd ({e})"))?;
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let req = format!(
        "POST /api/system/shutdown HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\
         X-Zenith-Token: {token}\r\nX-Zenith-Control: {control_key}\r\n\
         Content-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("could not send shutdown request ({e})"))?;
    let mut raw = String::new();
    let _ = stream.read_to_string(&mut raw);
    let status = raw
        .split_once("\r\n\r\n")
        .and_then(|(head, _)| head.get(9..12))
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(0);
    if status != 200 {
        return Err(format!("zenithd refused shutdown request (HTTP {status})"));
    }

    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if local_get(port, "/api/health").is_err() {
            return Ok(format!("Stopped zenithd on port {port} cleanly."));
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    Err(format!(
        "zenithd accepted shutdown on port {port} but did not exit within 4 s"
    ))
}

/// Removes `ZENITH_HOME/runtime/service.json` on clean exit if it still names our PID.
pub fn clear_service_key_if_ours(home: &Path) {
    let path = home.join("runtime").join("service.json");
    let Ok(raw) = fs::read_to_string(&path) else {
        return;
    };
    if let Ok(v) = json::parse(&raw) {
        let mine = f64::from(std::process::id());
        if v.get("pid").and_then(Value::as_f64) == Some(mine) {
            let _ = fs::remove_file(&path);
        }
    }
}

// ---------------------------------------------------------------------------
// Streaming HTTP/HTTPS transfer (pure stdlib TCP for loopback test feeds;
// pinned HTTPS-only `curl` with manual allowlisted redirect verification for
// remote feeds so zero external crates are needed).
// ---------------------------------------------------------------------------

fn fetch_bytes(
    url: &str,
    rules: &Rules,
    prov: &Provenance,
    max_bytes: u64,
    cancel: &Arc<AtomicBool>,
) -> Result<Vec<u8>, UpdateError> {
    let mut out = Vec::new();
    let noop = |_: u64, _: u64| {};
    fetch_into(url, rules, prov, max_bytes, cancel, &noop, |chunk| {
        out.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn fetch_to_file(
    url: &str,
    dest: &Path,
    rules: &Rules,
    prov: &Provenance,
    expected_max: u64,
    cancel: &Arc<AtomicBool>,
    progress: &dyn Fn(u64, u64),
) -> Result<(u64, String), UpdateError> {
    let mut fh = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(|e| UpdateError::verify(format!("Could not create download file ({e}).")))?;
    let mut hasher = Sha256::new();
    let mut written = 0u64;
    let limit = expected_max.max(
        rules
            .limits
            .max_package_bytes
            .min(expected_max.saturating_add(1024)),
    );
    fetch_into(url, rules, prov, limit, cancel, progress, |chunk| {
        fh.write_all(chunk)
            .map_err(|e| UpdateError::verify(format!("Could not write download ({e}).")))?;
        hasher.update(chunk);
        written += chunk.len() as u64;
        Ok(())
    })?;
    fh.flush()
        .map_err(|e| UpdateError::verify(format!("Could not flush download ({e}).")))?;
    Ok((written, crypto::hex(&hasher.finalize())))
}

fn fetch_into<F>(
    start_url: &str,
    rules: &Rules,
    prov: &Provenance,
    max_bytes: u64,
    cancel: &Arc<AtomicBool>,
    progress: &dyn Fn(u64, u64),
    mut sink: F,
) -> Result<(), UpdateError>
where
    F: FnMut(&[u8]) -> Result<(), UpdateError>,
{
    if cancel.load(Ordering::SeqCst) {
        return Err(UpdateError::cancelled());
    }
    if prov.is_loopback_feed && is_loopback_http(start_url) {
        return fetch_loopback_http(
            start_url,
            rules.limits.connect_timeout_secs,
            rules.limits.download_timeout_secs,
            max_bytes,
            cancel,
            progress,
            &mut sink,
        );
    }
    if !is_valid_https(start_url) {
        return Err(UpdateError::verify(
            "Refused non-HTTPS update URL outside local test mode.",
        ));
    }
    fetch_https_curl(
        start_url, rules, prov, max_bytes, cancel, progress, &mut sink,
    )
}

fn fetch_loopback_http<F>(
    url: &str,
    connect_secs: u64,
    total_secs: u64,
    max_bytes: u64,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64),
    sink: &mut F,
) -> Result<(), UpdateError>
where
    F: FnMut(&[u8]) -> Result<(), UpdateError>,
{
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| UpdateError::verify("Invalid loopback URL."))?;
    let (host_port, path) = match rest.split_once('/') {
        Some((hp, p)) => (hp, format!("/{p}")),
        None => (rest, "/".to_string()),
    };
    let (host, port_s) = host_port
        .split_once(':')
        .ok_or_else(|| UpdateError::verify("Loopback URL must include a port."))?;
    if host != "127.0.0.1" && host != "localhost" {
        return Err(UpdateError::verify("Non-loopback HTTP is refused."));
    }
    let port: u16 = port_s
        .parse()
        .map_err(|_| UpdateError::verify("Invalid loopback port."))?;
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream =
        TcpStream::connect_timeout(&addr, Duration::from_secs(connect_secs)).map_err(|_| {
            UpdateError::offline(
                "Could not reach the update source. Check your connection and try again.",
            )
        })?;
    let deadline = Instant::now() + Duration::from_secs(total_secs);
    let _ = stream.set_write_timeout(Some(Duration::from_secs(connect_secs)));
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUser-Agent: Zenith/{INSTALLED_VERSION}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).map_err(|_| {
        UpdateError::offline("Connection closed before the update server answered.")
    })?;

    // Read headers first.
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    let head_end;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(UpdateError::cancelled());
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(UpdateError::offline("Update request timed out."));
        }
        let _ = stream.set_read_timeout(Some(left.min(Duration::from_millis(250))));
        match stream.read(&mut buf) {
            Ok(0) => {
                return Err(UpdateError::offline(
                    "Update server closed the connection before responding.",
                ));
            }
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    head_end = pos + 4;
                    break;
                }
                if raw.len() > 32_768 {
                    return Err(UpdateError::verify("Update server sent oversized headers."));
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(_) => {
                return Err(UpdateError::offline(
                    "Connection interrupted while contacting the update source.",
                ));
            }
        }
    }

    let head_str = String::from_utf8_lossy(&raw[..head_end]);
    let status = head_str
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .ok_or_else(|| UpdateError::verify("Update server returned an unreadable HTTP status."))?;
    if status != 200 {
        return Err(UpdateError::verify(format!(
            "Update source returned HTTP {status}."
        )));
    }
    let content_len = head_str
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse::<u64>().ok())
                .flatten()
        })
        .unwrap_or(0);
    if content_len > max_bytes {
        return Err(UpdateError::verify(
            "Update payload exceeds Zenith's size limit.",
        ));
    }

    let mut received = 0u64;
    let initial = &raw[head_end..];
    if !initial.is_empty() {
        received += initial.len() as u64;
        if received > max_bytes {
            return Err(UpdateError::verify("Update payload exceeded size limit."));
        }
        sink(initial)?;
        progress(received, content_len);
    }

    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(UpdateError::cancelled());
        }
        if content_len > 0 && received >= content_len {
            break;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(UpdateError::offline("Update download timed out."));
        }
        let _ = stream.set_read_timeout(Some(left.min(Duration::from_millis(200))));
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                received += n as u64;
                if received > max_bytes {
                    return Err(UpdateError::verify("Update payload exceeded size limit."));
                }
                sink(&buf[..n])?;
                progress(received, content_len);
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(_) => {
                return Err(UpdateError::offline(
                    "Connection dropped during download. Try again once back online.",
                ));
            }
        }
    }
    if content_len > 0 && received != content_len {
        return Err(UpdateError::offline(
            "Download ended early before all bytes arrived. Try again.",
        ));
    }
    Ok(())
}

fn redirect_allowed(rules: &Rules, prov: &Provenance, current_url: &str, next_url: &str) -> bool {
    if !is_valid_https(next_url) || next_url.contains("/../") || next_url.ends_with("/..") {
        return false;
    }
    if prov.visibility == "private" {
        return url_origin(current_url) == url_origin(next_url);
    }
    let Some(rest) = next_url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains(':') {
        return false;
    }
    let host_ok = rules
        .allowed_hosts
        .iter()
        .any(|h| h.eq_ignore_ascii_case(authority));
    let prefix_ok = rules
        .allowed_url_prefixes
        .iter()
        .any(|p| next_url.starts_with(p));
    host_ok && prefix_ok
}

#[cfg(windows)]
fn windows_system_root() -> PathBuf {
    std::env::var_os("SystemRoot")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

#[cfg(windows)]
fn windows_system32_exe(name: &str) -> PathBuf {
    windows_system_root().join("System32").join(name)
}

#[cfg(windows)]
fn spawn_windows_installer(installer: &Path) -> io::Result<Child> {
    let ps = windows_system32_exe("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    if ps.is_file() {
        return Command::new(&ps)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Start-Process -FilePath $env:ZENITH_HANDOFF_INSTALLER",
            ])
            .env("ZENITH_HANDOFF_INSTALLER", installer)
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
    Command::new(windows_system_root().join("explorer.exe"))
        .arg(installer)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

fn curl_program() -> PathBuf {
    #[cfg(windows)]
    {
        windows_system32_exe("curl.exe")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("curl")
    }
}

fn kill_pid_now(pid: u32) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-KILL", "--", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        let _ = Command::new(windows_system32_exe("taskkill.exe"))
            .args(["/F", "/PID", &pid.to_string()])
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn find_header_end(buf: &[u8]) -> Option<(usize, usize)> {
    for i in 0..buf.len() {
        if i + 4 <= buf.len() && &buf[i..i + 4] == b"\r\n\r\n" {
            return Some((i, i + 4));
        }
        if i + 2 <= buf.len() && &buf[i..i + 2] == b"\n\n" {
            return Some((i, i + 2));
        }
    }
    None
}

/// Parses one HTTP header block from `curl --include` stdout.
/// Returns `(status, is_interim_or_proxy_connect, location, content_length)`.
fn parse_http_head_block(block: &[u8]) -> (u16, bool, Option<String>, Option<u64>) {
    let text = String::from_utf8_lossy(block);
    let mut lines = text.lines();
    let status_line = lines.next().unwrap_or("").trim();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let lower_status = status_line.to_ascii_lowercase();
    let is_interim = (100..200).contains(&status)
        || (status == 200 && lower_status.contains("connection established"));
    let mut location = None;
    let mut content_len = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("location") {
                location = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("content-length") {
                content_len = val.parse().ok();
            }
        }
    }
    (status, is_interim, location, content_len)
}

fn fetch_https_curl<F>(
    start_url: &str,
    rules: &Rules,
    prov: &Provenance,
    max_bytes: u64,
    cancel: &Arc<AtomicBool>,
    progress: &dyn Fn(u64, u64),
    sink: &mut F,
) -> Result<(), UpdateError>
where
    F: FnMut(&[u8]) -> Result<(), UpdateError>,
{
    let mut url = start_url.to_string();
    for hop in 0..=rules.limits.max_redirects {
        if cancel.load(Ordering::SeqCst) {
            return Err(UpdateError::cancelled());
        }
        let mut cmd = Command::new(curl_program());
        cmd.args([
            "-sS",
            "--include",
            "--no-progress-meter",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--max-redirs",
            "0",
            "--connect-timeout",
            &rules.limits.connect_timeout_secs.to_string(),
            "--max-time",
            &rules.limits.download_timeout_secs.to_string(),
            "--user-agent",
            &format!("Zenith/{INSTALLED_VERSION}"),
            "--output",
            "-",
            "--",
            &url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);

        let mut child = cmd
            .spawn()
            .map_err(|e| UpdateError::offline(format!("Could not launch HTTPS client ({e}).")))?;
        let child_pid = child.id();
        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| UpdateError::offline("HTTPS client stdout unavailable."))?;

        // Watch cancel flag and terminate curl promptly so stalled TLS/DNS/HTTP reads never block 300s.
        let done = Arc::new(AtomicBool::new(false));
        let reaped = Arc::new(Mutex::new(false));
        let watcher = {
            let cancel_w = Arc::clone(cancel);
            let done_w = Arc::clone(&done);
            let reaped_w = Arc::clone(&reaped);
            std::thread::spawn(move || {
                while !done_w.load(Ordering::SeqCst) {
                    if cancel_w.load(Ordering::SeqCst) {
                        let guard = reaped_w.lock().unwrap_or_else(|e| e.into_inner());
                        if !*guard {
                            kill_pid_now(child_pid);
                        }
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
            })
        };

        let mut buf = [0u8; 16_384];
        let mut head_buf: Vec<u8> = Vec::new();
        let mut headers_done = false;
        let mut status = 0u16;
        let mut location: Option<String> = None;
        let mut total_hint = 0u64;
        let mut got = 0u64;
        let mut stream_err: Option<UpdateError> = None;

        'read_loop: loop {
            if cancel.load(Ordering::SeqCst) {
                let _ = child.kill();
                stream_err = Some(UpdateError::cancelled());
                break;
            }
            match stdout.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let mut slice = &buf[..n];
                    if !headers_done {
                        head_buf.extend_from_slice(slice);
                        if head_buf.len() > 65_536 {
                            let _ = child.kill();
                            stream_err = Some(UpdateError::verify(
                                "Update server sent oversized HTTP headers.",
                            ));
                            break;
                        }
                        loop {
                            let Some((head_end, body_start)) = find_header_end(&head_buf) else {
                                slice = &[];
                                break;
                            };
                            let (code, is_interim, loc, cl) =
                                parse_http_head_block(&head_buf[..head_end]);
                            head_buf.drain(..body_start);
                            if is_interim {
                                continue;
                            }
                            headers_done = true;
                            status = code;
                            location = loc;
                            total_hint = cl.unwrap_or(0);
                            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                                // Redirect response: ignore body and follow verified Location below.
                                let _ = child.kill();
                                break 'read_loop;
                            }
                            if status != 200 {
                                let _ = child.kill();
                                stream_err = Some(UpdateError::verify(format!(
                                    "Update source returned HTTP {status}."
                                )));
                                break 'read_loop;
                            }
                            if total_hint > max_bytes {
                                let _ = child.kill();
                                stream_err = Some(UpdateError::verify(
                                    "Update payload exceeds Zenith's size limit.",
                                ));
                                break 'read_loop;
                            }
                            if !head_buf.is_empty() {
                                got += head_buf.len() as u64;
                                if got > max_bytes {
                                    let _ = child.kill();
                                    stream_err = Some(UpdateError::verify(
                                        "Update payload exceeded Zenith's size limit.",
                                    ));
                                    break 'read_loop;
                                }
                                if let Err(e) = sink(&head_buf) {
                                    let _ = child.kill();
                                    stream_err = Some(e);
                                    break 'read_loop;
                                }
                                progress(got, total_hint);
                                head_buf.clear();
                            }
                            slice = &[];
                            break;
                        }
                    }
                    if headers_done && !slice.is_empty() {
                        got += slice.len() as u64;
                        if got > max_bytes {
                            let _ = child.kill();
                            stream_err = Some(UpdateError::verify(
                                "Update payload exceeded Zenith's size limit.",
                            ));
                            break;
                        }
                        if let Err(e) = sink(slice) {
                            let _ = child.kill();
                            stream_err = Some(e);
                            break;
                        }
                        progress(got, total_hint);
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => {
                    let _ = child.kill();
                    stream_err = Some(UpdateError::offline(
                        "Connection interrupted during download.",
                    ));
                    break;
                }
            }
        }

        done.store(true, Ordering::SeqCst);
        {
            let mut guard = reaped.lock().unwrap_or_else(|e| e.into_inner());
            *guard = true;
        }
        let output = child.wait_with_output();
        let _ = watcher.join();

        if let Some(e) = stream_err {
            return Err(e);
        }
        if cancel.load(Ordering::SeqCst) {
            return Err(UpdateError::cancelled());
        }

        if headers_done && matches!(status, 301 | 302 | 303 | 307 | 308) {
            let Some(next) = location else {
                return Err(UpdateError::verify(
                    "Update server sent a redirect without a destination.",
                ));
            };
            if hop >= rules.limits.max_redirects {
                return Err(UpdateError::verify("Too many update redirects."));
            }
            if !redirect_allowed(rules, prov, &url, &next) {
                return Err(UpdateError::verify(
                    "Update source redirected to an unapproved host or path. Refused.",
                ));
            }
            url = next;
            continue;
        }

        let output =
            output.map_err(|e| UpdateError::offline(format!("HTTPS client failed ({e}).")))?;
        if !output.status.success() {
            let code = output.status.code().unwrap_or(1);
            if matches!(code, 6 | 7 | 28 | 52 | 56) {
                return Err(UpdateError::offline(
                    "Could not reach the update source. Check your connection and try again.",
                ));
            }
            if matches!(code, 35 | 51 | 58 | 60 | 77 | 83 | 90) {
                return Err(UpdateError::verify(
                    "Could not verify the update server's HTTPS certificate.",
                ));
            }
            return Err(UpdateError::offline(
                "Could not complete the HTTPS update request. Try again later.",
            ));
        }

        if !headers_done || status != 200 {
            return Err(UpdateError::verify(format!(
                "Update source returned HTTP {status}."
            )));
        }
        return Ok(());
    }
    Err(UpdateError::verify("Too many update redirects."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rules() -> Rules {
        let raw = include_str!("../registry/updates.json");
        Rules::from(&json::parse(raw).unwrap())
    }

    fn fake_elf() -> Vec<u8> {
        let mut out = vec![0u8; 160];
        out[0..4].copy_from_slice(b"\x7fELF");
        out[4] = 2;
        out[5] = 1;
        out[6] = 1;
        out[16..18].copy_from_slice(&2u16.to_le_bytes());
        out[18..20].copy_from_slice(&0x3Eu16.to_le_bytes());
        out[32..40].copy_from_slice(&64u64.to_le_bytes());
        out[52..54].copy_from_slice(&64u16.to_le_bytes());
        out[54..56].copy_from_slice(&56u16.to_le_bytes());
        out[56..58].copy_from_slice(&1u16.to_le_bytes());
        // PT_LOAD covering full 160 bytes
        out[64..68].copy_from_slice(&1u32.to_le_bytes());
        out[68..72].copy_from_slice(&5u32.to_le_bytes());
        out[72..80].copy_from_slice(&0u64.to_le_bytes());
        out[96..104].copy_from_slice(&160u64.to_le_bytes());
        out[104..112].copy_from_slice(&160u64.to_le_bytes());
        out
    }

    fn fake_pe() -> Vec<u8> {
        let mut out = vec![0u8; 0x200];
        out[0..2].copy_from_slice(b"MZ");
        out[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        out[0x80..0x84].copy_from_slice(b"PE\0\0");
        out[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        out[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
        out[0x94..0x96].copy_from_slice(&0xF0u16.to_le_bytes());
        out[0x96..0x98].copy_from_slice(&0x0022u16.to_le_bytes());
        out[0x98..0x9A].copy_from_slice(&0x020Bu16.to_le_bytes());
        out
    }

    fn fake_pe32(extra: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; 0x200];
        out[0..2].copy_from_slice(b"MZ");
        out[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        out[0x80..0x84].copy_from_slice(b"PE\0\0");
        out[0x84..0x86].copy_from_slice(&0x014Cu16.to_le_bytes());
        out[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
        out[0x94..0x96].copy_from_slice(&0xE0u16.to_le_bytes());
        out[0x96..0x98].copy_from_slice(&0x0102u16.to_le_bytes());
        out[0x98..0x9A].copy_from_slice(&0x010Bu16.to_le_bytes());
        let sec_off = 0x80 + 24 + 0xE0;
        out[sec_off..sec_off + 5].copy_from_slice(b".rsrc");
        out[sec_off + 16..sec_off + 20].copy_from_slice(&0x60u32.to_le_bytes());
        out[sec_off + 20..sec_off + 24].copy_from_slice(&0x1A0u32.to_le_bytes());
        let n = extra.len().min(0x60);
        out[0x1A0..0x1A0 + n].copy_from_slice(&extra[..n]);
        out
    }

    fn pack_inno_raw_block(raw: &[u8]) -> Vec<u8> {
        let mut chunks = Vec::new();
        for part in raw.chunks(4096) {
            chunks.extend_from_slice(&pkg_verify::crc32(part).to_le_bytes());
            chunks.extend_from_slice(part);
        }
        let mut hdr_body = Vec::with_capacity(9);
        hdr_body.extend_from_slice(&(chunks.len() as u64).to_le_bytes());
        hdr_body.push(0); // uncompressed
        let mut out = Vec::new();
        out.extend_from_slice(&pkg_verify::crc32(&hdr_body).to_le_bytes());
        out.extend_from_slice(&hdr_body);
        out.extend_from_slice(&chunks);
        out
    }

    fn fake_inno_setup_x64(
        app_name: &str,
        app_version: &str,
        arch_allowed: &str,
        arch_64: &str,
        extra_entries: &[&str],
        authenticode: &[u8],
    ) -> Vec<u8> {
        let mut hdr_strs = vec![""; 32];
        hdr_strs[0] = app_name;
        hdr_strs[9] = app_version;
        hdr_strs[30] = arch_allowed;
        hdr_strs[31] = arch_64;
        let mut b0 = Vec::new();
        for s in hdr_strs
            .iter()
            .copied()
            .chain(extra_entries.iter().copied())
        {
            let units: Vec<u16> = s.encode_utf16().collect();
            b0.extend_from_slice(&((units.len() * 2) as u32).to_le_bytes());
            for u in units {
                b0.extend_from_slice(&u.to_le_bytes());
            }
        }
        let enc_body = [0u8; 49];
        let mut setup0 = Vec::new();
        let mut banner = [0u8; 64];
        let ver_b = b"Inno Setup Setup Data (6.7.0)";
        banner[..ver_b.len()].copy_from_slice(ver_b);
        setup0.extend_from_slice(&banner);
        setup0.extend_from_slice(&pkg_verify::crc32(&enc_body).to_le_bytes());
        setup0.extend_from_slice(&enc_body);
        setup0.extend_from_slice(&pack_inno_raw_block(&b0));
        setup0.extend_from_slice(&pack_inno_raw_block(b"entries"));
        let mut setup1 = b"zlb\x1a".to_vec();
        setup1.extend_from_slice(&[0u8; 32]);
        let setup_exe = pack_inno_raw_block(b"MZ_SETUP_E32_STUB");

        let raw_ptr = 0x80 + 24 + 0xE0 + 40;
        let rsrc_len = 128usize;
        let pe_end = raw_ptr + rsrc_len;
        let off1 = pe_end;
        let off0 = off1 + setup1.len();
        let off_exe = off0 + setup0.len();
        let total_sz = off_exe + setup_exe.len();

        let mut dos_pe = vec![0u8; pe_end];
        dos_pe[0..2].copy_from_slice(b"MZ");
        dos_pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        dos_pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        dos_pe[0x84..0x86].copy_from_slice(&0x014Cu16.to_le_bytes());
        dos_pe[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
        dos_pe[0x94..0x96].copy_from_slice(&0xE0u16.to_le_bytes());
        dos_pe[0x96..0x98].copy_from_slice(&0x0102u16.to_le_bytes());
        dos_pe[0x98..0x9A].copy_from_slice(&0x010Bu16.to_le_bytes());
        // NumberOfRvaAndSizes = 16
        dos_pe[0x98 + 92..0x98 + 96].copy_from_slice(&16u32.to_le_bytes());
        let mut cert_pad = Vec::new();
        if !authenticode.is_empty() {
            let pad = (8 - (total_sz % 8)) % 8;
            cert_pad.resize(pad, 0);
            let cert_off = total_sz + pad;
            dos_pe[0x98 + 128..0x98 + 132].copy_from_slice(&(cert_off as u32).to_le_bytes());
            dos_pe[0x98 + 132..0x98 + 136]
                .copy_from_slice(&(authenticode.len() as u32).to_le_bytes());
        }
        let sec = 0x80 + 24 + 0xE0;
        dos_pe[sec..sec + 5].copy_from_slice(b".rsrc");
        dos_pe[sec + 16..sec + 20].copy_from_slice(&(rsrc_len as u32).to_le_bytes());
        dos_pe[sec + 20..sec + 24].copy_from_slice(&(raw_ptr as u32).to_le_bytes());

        let mut tbl = Vec::with_capacity(64);
        tbl.extend_from_slice(b"rDlPtS\xcd\xe6\xd7{\x0b*");
        tbl.extend_from_slice(&2u32.to_le_bytes());
        tbl.extend_from_slice(&(total_sz as u64).to_le_bytes());
        tbl.extend_from_slice(&(off_exe as u64).to_le_bytes());
        tbl.extend_from_slice(&17u32.to_le_bytes());
        tbl.extend_from_slice(&0x1234_5678u32.to_le_bytes());
        tbl.extend_from_slice(&(off0 as u64).to_le_bytes());
        tbl.extend_from_slice(&(off1 as u64).to_le_bytes());
        tbl.extend_from_slice(&0u32.to_le_bytes());
        let crc = pkg_verify::crc32(&tbl);
        tbl.extend_from_slice(&crc.to_le_bytes());
        dos_pe[raw_ptr + 16..raw_ptr + 16 + 64].copy_from_slice(&tbl);

        let mut out = dos_pe;
        out.extend_from_slice(&setup1);
        out.extend_from_slice(&setup0);
        out.extend_from_slice(&setup_exe);
        out.extend_from_slice(&cert_pad);
        out.extend_from_slice(authenticode);
        out
    }

    fn fake_macho_slice(cputype: u32, code_byte: u8, sig_bytes: Option<&[u8]>) -> Vec<u8> {
        let first_sect_off = 0x1000usize;
        let text_code = vec![code_byte; 64];
        let text_filesize = first_sect_off + text_code.len();
        let sym_data = b"sym\0sym\0sym\0sym\0";
        let le_off = text_filesize;
        let ncmds: u32 = if sig_bytes.is_some() { 4 } else { 3 };
        let mut cmds = Vec::new();
        // __TEXT LC_SEGMENT_64 (72) + __text section (80) = 152
        cmds.extend_from_slice(&0x19u32.to_le_bytes());
        cmds.extend_from_slice(&152u32.to_le_bytes());
        let mut name = [0u8; 16];
        name[..6].copy_from_slice(b"__TEXT");
        cmds.extend_from_slice(&name);
        cmds.extend_from_slice(&0x1_0000_0000u64.to_le_bytes());
        cmds.extend_from_slice(&0x2000u64.to_le_bytes());
        cmds.extend_from_slice(&0u64.to_le_bytes());
        cmds.extend_from_slice(&(text_filesize as u64).to_le_bytes());
        cmds.extend_from_slice(&5u32.to_le_bytes());
        cmds.extend_from_slice(&5u32.to_le_bytes());
        cmds.extend_from_slice(&1u32.to_le_bytes());
        cmds.extend_from_slice(&0u32.to_le_bytes());
        let mut sname = [0u8; 16];
        sname[..6].copy_from_slice(b"__text");
        cmds.extend_from_slice(&sname);
        cmds.extend_from_slice(&name);
        cmds.extend_from_slice(&(0x1_0000_0000u64 + first_sect_off as u64).to_le_bytes());
        cmds.extend_from_slice(&(text_code.len() as u64).to_le_bytes());
        cmds.extend_from_slice(&(first_sect_off as u32).to_le_bytes());
        cmds.extend_from_slice(&4u32.to_le_bytes());
        cmds.extend_from_slice(&0u32.to_le_bytes());
        cmds.extend_from_slice(&0u32.to_le_bytes());
        cmds.extend_from_slice(&0x8000_0400u32.to_le_bytes());
        cmds.extend_from_slice(&[0u8; 12]);
        // __LINKEDIT LC_SEGMENT_64 (72)
        let mut cs_off = le_off + sym_data.len();
        let pad = if sig_bytes.is_some() {
            (16 - (cs_off % 16)) % 16
        } else {
            0
        };
        cs_off += pad;
        let le_filesize = sym_data.len() + pad + sig_bytes.map_or(0, |s| s.len());
        cmds.extend_from_slice(&0x19u32.to_le_bytes());
        cmds.extend_from_slice(&72u32.to_le_bytes());
        let mut le_name = [0u8; 16];
        le_name[..10].copy_from_slice(b"__LINKEDIT");
        cmds.extend_from_slice(&le_name);
        cmds.extend_from_slice(&0x1_0000_4000u64.to_le_bytes());
        cmds.extend_from_slice(&((0x4000 + le_filesize) as u64).to_le_bytes());
        cmds.extend_from_slice(&(le_off as u64).to_le_bytes());
        cmds.extend_from_slice(&(le_filesize as u64).to_le_bytes());
        cmds.extend_from_slice(&1u32.to_le_bytes());
        cmds.extend_from_slice(&1u32.to_le_bytes());
        cmds.extend_from_slice(&0u32.to_le_bytes());
        cmds.extend_from_slice(&0u32.to_le_bytes());
        // LC_SYMTAB (24)
        cmds.extend_from_slice(&0x02u32.to_le_bytes());
        cmds.extend_from_slice(&24u32.to_le_bytes());
        cmds.extend_from_slice(&0u32.to_le_bytes());
        cmds.extend_from_slice(&0u32.to_le_bytes());
        cmds.extend_from_slice(&(le_off as u32).to_le_bytes());
        cmds.extend_from_slice(&(sym_data.len() as u32).to_le_bytes());
        if let Some(sig) = sig_bytes {
            cmds.extend_from_slice(&0x1Du32.to_le_bytes());
            cmds.extend_from_slice(&16u32.to_le_bytes());
            cmds.extend_from_slice(&(cs_off as u32).to_le_bytes());
            cmds.extend_from_slice(&(sig.len() as u32).to_le_bytes());
        }

        let mut sl = vec![0u8; le_off + le_filesize];
        sl[0..4].copy_from_slice(&0xFEED_FACFu32.to_le_bytes());
        sl[4..8].copy_from_slice(&cputype.to_le_bytes());
        let sub: u32 = if cputype == 0x0100_0007 { 3 } else { 0 };
        sl[8..12].copy_from_slice(&sub.to_le_bytes());
        sl[12..16].copy_from_slice(&2u32.to_le_bytes());
        sl[16..20].copy_from_slice(&ncmds.to_le_bytes());
        sl[20..24].copy_from_slice(&(cmds.len() as u32).to_le_bytes());
        sl[24..28].copy_from_slice(&0x0020_0085u32.to_le_bytes());
        sl[32..32 + cmds.len()].copy_from_slice(&cmds);
        sl[first_sect_off..first_sect_off + text_code.len()].copy_from_slice(&text_code);
        sl[le_off..le_off + sym_data.len()].copy_from_slice(sym_data);
        if let Some(sig) = sig_bytes {
            sl[cs_off..cs_off + sig.len()].copy_from_slice(sig);
        }
        sl
    }

    fn fake_universal_macho(code_byte: u8, sig_bytes: Option<&[u8]>) -> Vec<u8> {
        let sl0 = fake_macho_slice(0x0100_0007, code_byte, sig_bytes);
        let sl1 = fake_macho_slice(0x0100_000C, code_byte, sig_bytes);
        let off0 = 0x4000usize;
        let off1 = (off0 + sl0.len() + 0x3FFF) & !0x3FFF;
        let mut out = vec![0u8; off1 + sl1.len()];
        out[0..4].copy_from_slice(&0xCAFE_BABEu32.to_be_bytes());
        out[4..8].copy_from_slice(&2u32.to_be_bytes());
        let put_arch = |buf: &mut [u8], pos: usize, cpu: u32, sub: u32, off: usize, sz: usize| {
            buf[pos..pos + 4].copy_from_slice(&cpu.to_be_bytes());
            buf[pos + 4..pos + 8].copy_from_slice(&sub.to_be_bytes());
            buf[pos + 8..pos + 12].copy_from_slice(&(off as u32).to_be_bytes());
            buf[pos + 12..pos + 16].copy_from_slice(&(sz as u32).to_be_bytes());
            buf[pos + 16..pos + 20].copy_from_slice(&14u32.to_be_bytes());
        };
        put_arch(&mut out, 8, 0x0100_0007, 3, off0, sl0.len());
        put_arch(&mut out, 28, 0x0100_000C, 0, off1, sl1.len());
        out[off0..off0 + sl0.len()].copy_from_slice(&sl0);
        out[off1..off1 + sl1.len()].copy_from_slice(&sl1);
        out
    }

    fn fake_udif_dmg() -> Vec<u8> {
        let body_len = 128usize;
        let xml = b"<plist><dict/></plist>";
        let mut out = vec![0u8; body_len + xml.len() + 512];
        out[body_len..body_len + xml.len()].copy_from_slice(xml);
        let k = body_len + xml.len();
        out[k..k + 4].copy_from_slice(b"koly");
        out[k + 4..k + 8].copy_from_slice(&4u32.to_be_bytes());
        out[k + 8..k + 12].copy_from_slice(&512u32.to_be_bytes());
        out[k + 24..k + 32].copy_from_slice(&0u64.to_be_bytes());
        out[k + 32..k + 40].copy_from_slice(&(body_len as u64).to_be_bytes());
        out[k + 216..k + 224].copy_from_slice(&(body_len as u64).to_be_bytes());
        out[k + 224..k + 232].copy_from_slice(&(xml.len() as u64).to_be_bytes());
        out
    }

    fn make_bundle(
        dir: &Path,
        version: &str,
        target: &str,
        visibility: &str,
        channel: &str,
    ) -> PathBuf {
        let (res_root, app_root) = if target.starts_with("macos") {
            let res = dir.join("Contents/Resources");
            (res, dir.to_path_buf())
        } else {
            (dir.to_path_buf(), dir.to_path_buf())
        };
        fs::create_dir_all(res_root.join("crates/zenithd/registry")).unwrap();
        fs::create_dir_all(res_root.join("packages/zenith-shell")).unwrap();
        fs::write(res_root.join("crates/zenithd/registry/faces.json"), "{}").unwrap();
        let (daemon_rel, host_rel, bytes, digest_mode, hash) = if target.starts_with("windows") {
            let b = fake_pe();
            let h = crypto::hex(&crypto::sha256(&b));
            ("zenithd.exe", "zenith.exe", b, "sha256", h)
        } else if target.starts_with("macos") {
            let b = fake_universal_macho(0x90, None);
            let h = pkg_verify::macho_code_sha256("mac", &b).unwrap();
            (
                "Contents/MacOS/zenithd",
                "Contents/MacOS/zenith",
                b,
                "macho-code-sha256",
                h,
            )
        } else {
            let b = fake_elf();
            let h = crypto::hex(&crypto::sha256(&b));
            ("bin/zenithd", "bin/zenith-host", b, "sha256", h)
        };
        let d_path = app_root.join(daemon_rel);
        let h_path = app_root.join(host_rel);
        fs::create_dir_all(d_path.parent().unwrap()).unwrap();
        fs::create_dir_all(h_path.parent().unwrap()).unwrap();
        fs::write(&d_path, &bytes).unwrap();
        fs::write(&h_path, &bytes).unwrap();
        let (os, arch) = if target.starts_with("windows") {
            ("windows", "x86_64")
        } else if target.starts_with("macos") {
            ("macos", "universal")
        } else {
            ("linux", "x86_64")
        };
        let prov = json::obj([
            ("schema", Value::from(1u64)),
            ("product", Value::from("Zenith")),
            ("version", Value::from(version)),
            ("channel", Value::from(channel)),
            ("target", Value::from(target)),
            ("os", Value::from(os)),
            ("arch", Value::from(arch)),
            ("visibility", Value::from(visibility)),
            ("repo", Value::from("TANK-12/Zenith")),
            ("binary_digest_mode", Value::from(digest_mode)),
            (
                "binaries",
                json::obj([
                    ("zenithd", Value::from(hash.as_str())),
                    ("zenith-host", Value::from(hash.as_str())),
                ]),
            ),
            ("build_id", Value::from("0123456789abcdef")),
        ]);
        fs::write(res_root.join("zenith-release.json"), prov.to_json()).unwrap();
        d_path
    }

    #[test]
    fn semver_ordering_handles_final_and_prerelease() {
        let v = |s| SemVer::parse(s).unwrap();
        assert!(v("0.2.0") > v("0.1.0"));
        assert!(v("0.1.1") > v("0.1.0"));
        assert!(v("0.2.0") > v("0.2.0-rc.1"));
        assert!(v("0.2.0-rc.2") > v("0.2.0-rc.1"));
        assert!(v("0.2.0-rc.10") > v("0.2.0-rc.2"));
        assert_eq!(v("0.1.0"), v("0.1.0"));
        assert!(SemVer::parse("01.0.0").is_none());
        assert!(SemVer::parse("0.1").is_none());
    }

    #[test]
    fn provenance_excludes_source_private_and_tampered_binaries() {
        let rules = sample_rules();
        let tmp = std::env::temp_dir().join(format!("zenith-prov-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);

        // 1. Public Linux bundle matches digests -> eligible.
        let pub_dir = tmp.join("pub");
        let daemon = make_bundle(&pub_dir, "0.1.0", "linux-x86_64", "public", "stable");
        let p = detect_provenance(
            &rules,
            Some(daemon.clone()),
            "0.1.0",
            "linux",
            "x86_64",
            None,
            None,
        );
        assert!(p.eligible, "expected eligible public bundle: {}", p.reason);
        assert_eq!(p.channel_id, "linux-x86_64");

        // 2. Tampering companion host breaks eligibility -> zero public requests.
        fs::write(pub_dir.join("bin/zenith-host"), b"tampered").unwrap();
        let p_bad = detect_provenance(&rules, Some(daemon), "0.1.0", "linux", "x86_64", None, None);
        assert!(!p_bad.eligible);
        assert_eq!(p_bad.kind, "conflicting");
        assert!(p_bad.manifest_url.is_none());

        // 3. Private bundle without explicit feed -> ineligible, no public fallback.
        let priv_dir = tmp.join("priv");
        let p_daemon = make_bundle(&priv_dir, "0.1.0", "linux-x86_64", "private", "private");
        let p_priv = detect_provenance(
            &rules,
            Some(p_daemon),
            "0.1.0",
            "linux",
            "x86_64",
            None,
            None,
        );
        assert!(!p_priv.eligible);
        assert_eq!(p_priv.kind, "private");
        assert!(p_priv.manifest_url.is_none());

        // 4. Source checkout (.git present) -> ineligible even if zenith-release.json was dropped in.
        let src_dir = tmp.join("src");
        let s_daemon = make_bundle(&src_dir, "0.1.0", "linux-x86_64", "public", "stable");
        fs::create_dir_all(src_dir.join(".git")).unwrap();
        let p_src = detect_provenance(
            &rules,
            Some(s_daemon),
            "0.1.0",
            "linux",
            "x86_64",
            None,
            None,
        );
        assert!(!p_src.eligible);
        assert_eq!(p_src.kind, "source");

        // 5. macOS Homebrew managed bundle keeps Homebrew channel and never uses raw DMG handoff.
        let mac_dir = tmp.join("Caskroom/zenith/0.1.0/Zenith.app");
        let mac_daemon = make_bundle(&mac_dir, "0.1.0", "macos-universal", "public", "stable");
        let p_brew = detect_provenance(
            &rules,
            Some(mac_daemon.clone()),
            "0.1.0",
            "macos",
            "aarch64",
            None,
            Some("homebrew"),
        );
        assert!(
            p_brew.eligible,
            "expected eligible Homebrew bundle: {}",
            p_brew.reason
        );
        assert_eq!(p_brew.channel_id, "macos-homebrew");
        assert_eq!(p_brew.install_mode, "package-manager");
        assert_eq!(p_brew.manifest_target, "macos-universal");

        // 6. Non-Homebrew signed macOS universal .app (post-codesign larger LC_CODE_SIGNATURE
        //    shifting slice 1) stays eligible on macos-universal via macho-code-sha256!
        let mac_app_dir = tmp.join("Apps/Zenith.app");
        let mac_app_daemon =
            make_bundle(&mac_app_dir, "0.1.0", "macos-universal", "public", "stable");
        let signed_mac = fake_universal_macho(0x90, Some(&[0xFA, 0xDE, 0x0C, 0xC0].repeat(256)));
        fs::write(mac_app_dir.join("Contents/MacOS/zenith"), &signed_mac).unwrap();
        fs::write(mac_app_dir.join("Contents/MacOS/zenithd"), &signed_mac).unwrap();
        let p_signed_mac = detect_provenance(
            &rules,
            Some(mac_app_daemon.clone()),
            "0.1.0",
            "macos",
            "x86_64",
            None,
            None,
        );
        assert!(
            p_signed_mac.eligible,
            "signed mac app should stay eligible: {}",
            p_signed_mac.reason
        );
        assert_eq!(p_signed_mac.channel_id, "macos-universal");
        assert_eq!(p_signed_mac.manifest_target, "macos-universal");
        assert_eq!(p_signed_mac.install_mode, "os-handoff");

        // 7. Tampering 1 byte of __TEXT in signed macOS binary breaks eligibility!
        let tampered_mac = fake_universal_macho(0x91, Some(&[0xFA, 0xDE, 0x0C, 0xC0].repeat(256)));
        fs::write(mac_dir.join("Contents/MacOS/zenith"), &tampered_mac).unwrap();
        let p_tamp_mac = detect_provenance(
            &rules,
            Some(mac_daemon.clone()),
            "0.1.0",
            "macos",
            "aarch64",
            None,
            Some("homebrew"),
        );
        assert!(!p_tamp_mac.eligible);
        assert_eq!(p_tamp_mac.kind, "conflicting");

        // 8. macOS .app with NO receipt at Contents/Resources stays ineligible EVEN under Homebrew!
        fs::remove_file(mac_dir.join("Contents/Resources/zenith-release.json")).unwrap();
        let p_no_receipt = detect_provenance(
            &rules,
            Some(mac_daemon),
            "0.1.0",
            "macos",
            "aarch64",
            None,
            Some("homebrew"),
        );
        assert!(!p_no_receipt.eligible);
        assert_eq!(p_no_receipt.kind, "source");

        // 9. Windows Setup bundle requests windows-x86_64-setup (NOT portable ZIP windows-x86_64)!
        let win_setup_dir = tmp.join("win-setup");
        let win_setup_daemon = make_bundle(
            &win_setup_dir,
            "0.1.0",
            "windows-x86_64-setup",
            "public",
            "stable",
        );
        let p_setup = detect_provenance(
            &rules,
            Some(win_setup_daemon),
            "0.1.0",
            "windows",
            "x86_64",
            None,
            None,
        );
        assert!(
            p_setup.eligible,
            "expected eligible Setup bundle: {}",
            p_setup.reason
        );
        assert_eq!(p_setup.channel_id, "windows-x86_64-setup");
        assert_eq!(p_setup.manifest_target, "windows-x86_64-setup");
        assert_eq!(p_setup.install_mode, "os-handoff");

        // 10. Windows portable ZIP bundle stays on windows-x86_64 (never swaps to Setup).
        let win_zip_dir = tmp.join("win-zip");
        let win_zip_daemon =
            make_bundle(&win_zip_dir, "0.1.0", "windows-x86_64", "public", "stable");
        let p_zip = detect_provenance(
            &rules,
            Some(win_zip_daemon),
            "0.1.0",
            "windows",
            "x86_64",
            None,
            None,
        );
        assert!(p_zip.eligible);
        assert_eq!(p_zip.channel_id, "windows-x86_64");
        assert_eq!(p_zip.manifest_target, "windows-x86_64");

        // 11. macho-code-sha256 is NEVER accepted on Windows or Linux!
        let bad_mode_dir = tmp.join("bad-mode-win");
        let bad_mode_daemon = make_bundle(
            &bad_mode_dir,
            "0.1.0",
            "windows-x86_64-setup",
            "public",
            "stable",
        );
        let raw_p = fs::read_to_string(bad_mode_dir.join("zenith-release.json")).unwrap();
        fs::write(
            bad_mode_dir.join("zenith-release.json"),
            raw_p.replace("\"sha256\"", "\"macho-code-sha256\""),
        )
        .unwrap();
        let p_bad_mode = detect_provenance(
            &rules,
            Some(bad_mode_daemon),
            "0.1.0",
            "windows",
            "x86_64",
            None,
            None,
        );
        assert!(!p_bad_mode.eligible);
        assert_eq!(p_bad_mode.kind, "conflicting");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn manifest_validation_rejects_wrong_product_duplicate_target_downgrade_and_bad_url() {
        let rules = sample_rules();
        let tmp = std::env::temp_dir().join(format!("zenith-man-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let pub_dir = tmp.join("pub");
        let daemon = make_bundle(&pub_dir, "0.1.0", "linux-x86_64", "public", "stable");
        let prov = detect_provenance(&rules, Some(daemon), "0.1.0", "linux", "x86_64", None, None);
        let url = prov.manifest_url.clone().unwrap();
        let sha = "a".repeat(64);

        // Valid newer release passes.
        let good = format!(
            r#"{{"project":"Zenith","version":"0.2.0","tag":"v0.2.0","visibility":"public","files":[{{"target":"linux-x86_64","os":"linux","arch":"x86_64","name":"zenith-0.2.0-linux-x86_64.tar.gz","size_bytes":2048,"sha256":"{sha}","asset_url":"https://github.com/TANK-12/Zenith/releases/download/v0.2.0/zenith-0.2.0-linux-x86_64.tar.gz"}}]}}"#
        );
        assert!(matches!(
            validate_manifest(&rules, &prov, &url, good.as_bytes()),
            Ok(ManifestOutcome::Available(c)) if c.version == "0.2.0"
        ));

        // Same version -> UpToDate, never offered.
        let same = good.replace("0.2.0", "0.1.0");
        assert!(matches!(
            validate_manifest(&rules, &prov, &url, same.as_bytes()),
            Ok(ManifestOutcome::UpToDate { .. })
        ));

        // Older version -> UpToDate, never downgrade.
        let older = good.replace("0.2.0", "0.0.9");
        assert!(matches!(
            validate_manifest(&rules, &prov, &url, older.as_bytes()),
            Ok(ManifestOutcome::UpToDate { .. })
        ));

        // Untrusted download host -> CannotVerify.
        let evil_url = good.replace(
            "https://github.com/TANK-12/Zenith",
            "https://evil.example/Zenith",
        );
        assert!(matches!(
            validate_manifest(&rules, &prov, &url, evil_url.as_bytes()),
            Err(UpdateError {
                kind: UpdateErrorKind::CannotVerify,
                ..
            })
        ));

        // Wrong product -> CannotVerify.
        let wrong_prod = good.replace("\"Zenith\"", "\"OtherApp\"");
        assert!(matches!(
            validate_manifest(&rules, &prov, &url, wrong_prod.as_bytes()),
            Err(UpdateError {
                kind: UpdateErrorKind::CannotVerify,
                ..
            })
        ));

        // Duplicate target -> CannotVerify.
        let dup = format!(
            r#"{{"project":"Zenith","version":"0.2.0","files":[{{"target":"linux-x86_64","os":"linux","arch":"x86_64","name":"zenith-0.2.0-linux-x86_64.tar.gz","size_bytes":2048,"sha256":"{sha}","asset_url":"https://github.com/TANK-12/Zenith/releases/download/v0.2.0/zenith-0.2.0-linux-x86_64.tar.gz"}},{{"target":"linux-x86_64","os":"linux","arch":"x86_64","name":"zenith-0.2.0-linux-x86_64-b.tar.gz","size_bytes":2048,"sha256":"{sha}","asset_url":"https://github.com/TANK-12/Zenith/releases/download/v0.2.0/zenith-0.2.0-linux-x86_64-b.tar.gz"}}]}}"#
        );
        assert!(matches!(
            validate_manifest(&rules, &prov, &url, dup.as_bytes()),
            Err(UpdateError {
                kind: UpdateErrorKind::CannotVerify,
                ..
            })
        ));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn binary_header_and_tar_traversal_checks_reject_bad_inputs() {
        assert!(validate_binary_bytes("ok", &fake_elf(), "elf-x86_64").is_ok());
        assert!(validate_binary_bytes("trunc", &fake_elf()[..100], "elf-x86_64").is_err());
        assert!(validate_binary_bytes("pe-as-elf", &fake_pe(), "elf-x86_64").is_err());
        assert!(validate_binary_bytes("ok-pe", &fake_pe(), "pe-x86_64").is_ok());
        assert!(validate_binary_bytes("elf-as-pe", &fake_elf(), "pe-x86_64").is_err());
        assert!(
            validate_archive_member_path("../etc/passwd", "zenith-0.2.0-linux-x86_64").is_err()
        );
        assert!(validate_archive_member_path("/etc/passwd", "zenith-0.2.0-linux-x86_64").is_err());
        assert!(
            validate_archive_member_path("other-top/bin/zenithd", "zenith-0.2.0-linux-x86_64")
                .is_err()
        );
        assert!(validate_archive_member_path(
            "zenith-0.2.0-linux-x86_64/bin/zenithd",
            "zenith-0.2.0-linux-x86_64"
        )
        .is_ok());

        // Reject ELF ET_REL object file, PE DLL renamed to .exe, and DMG missing koly trailer.
        let mut rel_elf = fake_elf();
        rel_elf[16..18].copy_from_slice(&1u16.to_le_bytes());
        assert!(validate_binary_bytes("rel-elf", &rel_elf, "elf-x86_64").is_err());

        let mut dll_pe = fake_pe();
        dll_pe[0x96..0x98].copy_from_slice(&0x2022u16.to_le_bytes());
        assert!(validate_binary_bytes("dll-as-exe", &dll_pe, "pe-x86_64").is_err());

        let mut trunc_dmg = vec![0u8; 600];
        trunc_dmg[0..4].copy_from_slice(b"xar!");
        assert!(validate_binary_bytes("trunc-dmg", &trunc_dmg, "dmg").is_err());
        let mut zero_koly_dmg = vec![0u8; 600];
        let koly_off = zero_koly_dmg.len() - 512;
        zero_koly_dmg[koly_off..koly_off + 4].copy_from_slice(b"koly");
        assert!(validate_binary_bytes("zero-koly", &zero_koly_dmg, "dmg").is_err());
        assert!(validate_binary_bytes("ok-dmg", &fake_udif_dmg(), "dmg").is_ok());

        // Inno Setup 6 x64 wrapper vs strict pe-x86_64 application binary distinction.
        let valid_inno = fake_inno_setup_x64(
            "Zenith",
            "0.2.0",
            "x64compatible",
            "x64compatible",
            &[r"{app}\zenith.exe", r"{app}\zenithd.exe"],
            &[],
        );
        assert!(
            validate_binary_bytes("Zenith-Setup-0.2.0.exe", &valid_inno, "inno-setup-x64").is_ok()
        );
        assert!(
            validate_binary_bytes("zenith.exe", &valid_inno, "pe-x86_64").is_err(),
            "PE32 Inno wrapper must NEVER pass strict pe-x86_64 check"
        );
        let signed_inno = fake_inno_setup_x64(
            "Zenith",
            "0.2.0",
            "x64compatible",
            "x64compatible",
            &[r"{app}\zenith.exe", r"{app}\zenithd.exe"],
            &[0x30u8; 64],
        );
        assert!(validate_binary_bytes("signed.exe", &signed_inno, "inno-setup-x64").is_ok());
        // Arbitrary PE32 rejected by BOTH pe-x86_64 and inno-setup-x64!
        let arb_pe32 = fake_pe32(b"Inno Setup Setup Data (6.7.0)");
        assert!(validate_binary_bytes("arb.exe", &arb_pe32, "inno-setup-x64").is_err());
        assert!(validate_binary_bytes("arb.exe", &arb_pe32, "pe-x86_64").is_err());
        // Truncated or extra unauthenticated byte rejected!
        assert!(validate_binary_bytes(
            "trunc.exe",
            &valid_inno[..valid_inno.len() - 1],
            "inno-setup-x64"
        )
        .is_err());
        let mut with_extra = valid_inno.clone();
        with_extra.push(0);
        assert!(validate_binary_bytes("extra.exe", &with_extra, "inno-setup-x64").is_err());
        // Wrong-architecture Inno payloads rejected!
        for (bad_allowed, bad_64) in [
            ("x86", "x64compatible"),
            ("x86compatible", "x64compatible"),
            ("arm64", "arm64"),
            ("x64compatible", ""),
            ("", ""),
            ("win64", "win64"),
            ("not x86", "x64compatible"),
        ] {
            let bad = fake_inno_setup_x64(
                "Zenith",
                "0.2.0",
                bad_allowed,
                bad_64,
                &[r"{app}\zenith.exe", r"{app}\zenithd.exe"],
                &[],
            );
            assert!(
                validate_binary_bytes("bad-arch.exe", &bad, "inno-setup-x64").is_err(),
                "expected rejection for ({bad_allowed:?}, {bad_64:?})"
            );
        }

        // Universal Mach-O signature-invariant digest checks.
        let m_unsigned = fake_universal_macho(0x90, None);
        let m_signed = fake_universal_macho(0x90, Some(&[0xFA, 0xDE, 0x0C, 0xC0].repeat(128)));
        let m_tampered = fake_universal_macho(0x91, Some(&[0xFA, 0xDE, 0x0C, 0xC0].repeat(128)));
        let d_u = pkg_verify::macho_code_sha256("u", &m_unsigned).unwrap();
        let d_s = pkg_verify::macho_code_sha256("s", &m_signed).unwrap();
        let d_t = pkg_verify::macho_code_sha256("t", &m_tampered).unwrap();
        assert_eq!(d_u, d_s);
        assert_ne!(d_u, d_t);
        assert!(validate_binary_bytes("mac", &m_signed, "macho-universal").is_ok());
        let mut m_trailing = m_signed.clone();
        m_trailing.push(0);
        assert!(validate_binary_bytes("mac-trail", &m_trailing, "macho-universal").is_err());
    }

    #[test]
    fn redirect_prefixes_pax_bytes_proxy_headers_and_caskroom_work() {
        let rules = sample_rules();
        let tmp = std::env::temp_dir().join(format!("zenith-upd-hard-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let pub_dir = tmp.join("pub");
        let daemon = make_bundle(&pub_dir, "0.1.0", "linux-x86_64", "public", "stable");
        let prov = detect_provenance(&rules, Some(daemon), "0.1.0", "linux", "x86_64", None, None);

        // Redirects must honour allowed_url_prefixes and reject non-default ports or foreign repos.
        assert!(redirect_allowed(
            &rules,
            &prov,
            "https://github.com/TANK-12/Zenith/releases/latest/download/release-manifest.json",
            "https://objects.githubusercontent.com/github-production-release-asset/123"
        ));
        assert!(redirect_allowed(
            &rules,
            &prov,
            "https://github.com/TANK-12/Zenith/releases/latest/download/release-manifest.json",
            "https://release-assets.githubusercontent.com/github-production-release-asset/123"
        ));
        assert!(!redirect_allowed(
            &rules,
            &prov,
            "https://github.com/TANK-12/Zenith/releases/latest/download/release-manifest.json",
            "https://github.com/evil/other-repo/releases/download/v1.0.0/x.tar.gz"
        ));
        assert!(!redirect_allowed(
            &rules,
            &prov,
            "https://github.com/TANK-12/Zenith/releases/latest/download/release-manifest.json",
            "https://github.com:8443/TANK-12/Zenith/releases/download/v0.2.0/x.tar.gz"
        ));

        // Malformed multi-byte UTF-8 PAX length must return Err without panicking.
        let bad_pax = b"9 path=\xE2\x82\xAC\n";
        assert!(parse_pax_path(bad_pax).is_err());
        let good_pax = b"14 path=a/\xE2\x82\xAC\n";
        assert_eq!(parse_pax_path(good_pax).unwrap().as_deref(), Some("a/€"));

        // Proxy CONNECT 200 header is treated as interim, not final 200 body.
        let (code1, interim1, _, _) =
            parse_http_head_block(b"HTTP/1.1 200 Connection established\r\nProxy-Agent: test");
        assert_eq!(code1, 200);
        assert!(interim1);
        let (code2, interim2, loc2, _) = parse_http_head_block(
            b"HTTP/1.1 302 Found\r\nLocation: https://objects.githubusercontent.com/asset",
        );
        assert_eq!(code2, 302);
        assert!(!interim2);
        assert_eq!(
            loc2.as_deref(),
            Some("https://objects.githubusercontent.com/asset")
        );

        // macOS Homebrew receipt detection works when Zenith.app moved to /Applications.
        let cask_dir = tmp.join("homebrew/Caskroom/zenith");
        fs::create_dir_all(cask_dir.join(".metadata")).unwrap();
        assert!(has_homebrew_caskroom(
            Path::new("/Applications/Zenith.app/Contents/MacOS/zenithd"),
            std::slice::from_ref(&cask_dir)
        ));
        assert!(!has_homebrew_caskroom(
            Path::new("/Applications/Zenith.app/Contents/MacOS/zenithd"),
            &[tmp.join("homebrew/Caskroom/missing")]
        ));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn finish_handoff_clears_pending_and_rolls_back_when_target_spawn_fails() {
        let tmp = std::env::temp_dir().join(format!("zenith-handoff-fail-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let home = tmp.join("home");
        let missing_bundle = tmp.join("missing-0.2.0");
        let fallback_bundle = tmp.join("fallback-0.1.0");
        fs::create_dir_all(&home).unwrap();
        let fb_daemon = make_bundle(
            &fallback_bundle,
            "0.1.0",
            "linux-x86_64",
            "public",
            "stable",
        );

        let persisted = PersistedState {
            pending: Some(PendingHandoff {
                action: "upgrade".to_string(),
                target: BundleSlot {
                    version: "0.2.0".to_string(),
                    target: "linux-x86_64".to_string(),
                    bundle_path: missing_bundle.clone(),
                    daemon_path: missing_bundle.join("bin/zenithd"),
                    host_path: missing_bundle.join("bin/zenith-host"),
                    build_id: "new".to_string(),
                    recorded_at: now_ms(),
                },
                fallback: BundleSlot {
                    version: "0.1.0".to_string(),
                    target: "linux-x86_64".to_string(),
                    bundle_path: fallback_bundle.clone(),
                    daemon_path: fb_daemon,
                    host_path: fallback_bundle.join("bin/zenith-host"),
                    build_id: "old".to_string(),
                    recorded_at: now_ms(),
                },
                started_at: now_ms(),
            }),
            ..PersistedState::default()
        };
        persisted.save(&home).unwrap();

        let mut cfg = Config::from_env();
        cfg.home = home.clone();
        let port = TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let res = run_finish_handoff(&cfg, port, 0);
        assert!(res.is_err());
        let after = PersistedState::load(&home);
        assert!(
            after.pending.is_none(),
            "pending must ALWAYS be cleared even when target and fallback fail"
        );
        assert_eq!(after.last_result.as_deref(), Some("handoff-failed"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn provenance_rejects_channel_os_arch_mismatch_and_symlinked_host() {
        let rules = sample_rules();
        let tmp = std::env::temp_dir().join(format!("zenith-prov-l8-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);

        // 1. Target "linux-x86_64" claiming os="macos", arch="aarch64" on macOS must be rejected.
        let mis_dir = tmp.join("mismatch");
        let mis_daemon = make_bundle(&mis_dir, "0.1.0", "linux-x86_64", "public", "stable");
        let prov_path = mis_dir.join("zenith-release.json");
        let patched = fs::read_to_string(&prov_path)
            .unwrap()
            .replace(r#""os":"linux""#, r#""os":"macos""#)
            .replace(r#""arch":"x86_64""#, r#""arch":"aarch64""#);
        fs::write(&prov_path, patched).unwrap();
        let p_mis = detect_provenance(
            &rules,
            Some(mis_daemon),
            "0.1.0",
            "macos",
            "aarch64",
            None,
            None,
        );
        assert!(!p_mis.eligible);
        assert_eq!(p_mis.kind, "conflicting");

        // 2. Symlinked companion host binary must be rejected even with matching digest.
        #[cfg(unix)]
        {
            let sym_dir = tmp.join("sym-host");
            let sym_daemon = make_bundle(&sym_dir, "0.1.0", "linux-x86_64", "public", "stable");
            let real_host = sym_dir.join("bin/zenith-host");
            let outside_host = tmp.join("outside-host");
            fs::copy(&real_host, &outside_host).unwrap();
            fs::remove_file(&real_host).unwrap();
            std::os::unix::fs::symlink(&outside_host, &real_host).unwrap();
            let p_sym = detect_provenance(
                &rules,
                Some(sym_daemon),
                "0.1.0",
                "linux",
                "x86_64",
                None,
                None,
            );
            assert!(!p_sym.eligible);
            assert_eq!(p_sym.kind, "conflicting");
        }

        let _ = fs::remove_dir_all(&tmp);
    }
}
