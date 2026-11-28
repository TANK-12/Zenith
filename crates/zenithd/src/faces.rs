//! Faces as versioned units (Phase 2, the loop): a face whose entry in
//! `registry/faces.json` names a `unit` is copied into the undo store, and
//! zenithd serves the store's current version of it instead of the repo
//! folder. The repo is one source of changes among others: when its copy
//! differs from the copy last taken, that becomes a change that runs the
//! gates (changes.rs) before it goes live, and health (health.rs) watches it.

use crate::crypto::{hex, sha256};
use crate::json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// The most files one face version may hold.
pub const MAX_FILES: usize = 400;
/// The most bytes one face version may hold, whatever the budget gate says.
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// A face that lives in the store as a unit.
#[derive(Clone, Debug)]
pub struct Versioned {
    /// Where it is served: `/ui/<mount>/`.
    pub mount: String,
    /// Its store unit, for example `face.zenith-shell`.
    pub unit: String,
    /// The repo folder it is taken from.
    pub dir: PathBuf,
    /// Top-level names left out of a version (docs nobody serves).
    pub exclude: Vec<String>,
    /// Repo folders the page also loads, live (`dependsOn`, as
    /// "mount/subfolder"): when they change under a new version, its failure
    /// is not blamed on it.
    pub depends: Vec<PathBuf>,
}

impl Versioned {
    /// Reads the `unit` and `exclude` of one faces.json entry, when it has them.
    pub fn from(entry: &Value, mount: &str, dir: PathBuf) -> Option<Versioned> {
        let unit = entry.str_of("unit")?;
        let ok = !unit.is_empty()
            && unit.len() <= 64
            && unit
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
            && unit
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric());
        if !ok {
            return None;
        }
        let exclude = entry
            .get("exclude")
            .and_then(Value::as_array)
            .unwrap_or(&[])
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        // "zenith-ui/src" is the zenith-ui face's folder's src: faces sit side by side.
        let depends = entry
            .get("dependsOn")
            .and_then(Value::as_array)
            .unwrap_or(&[])
            .iter()
            .filter_map(Value::as_str)
            .filter(|d| d.split('/').all(|p| !p.is_empty() && p != ".." && p != "."))
            .filter_map(|d| dir.parent().map(|parent| parent.join(d)))
            .collect();
        Some(Versioned {
            mount: mount.to_string(),
            unit: unit.to_string(),
            dir,
            exclude,
            depends,
        })
    }
}

/// Whether a name is left out of every version: hidden files and editor
/// leftovers (`name~`, `#name#`).
fn skipped(name: &str) -> bool {
    name.starts_with('.') || name.ends_with('~') || (name.starts_with('#') && name.ends_with('#'))
}

/// A fingerprint of the folders a face depends on.
/// By content, so a rebuild or checkout that writes the same bytes again
/// is no change (a folder too big to read falls back to names and times).
pub fn stamp_all(dirs: &[PathBuf]) -> String {
    let parts: Vec<String> = dirs
        .iter()
        .map(|d| match collect(d, &[]) {
            Ok(files) => digest(&files),
            Err(_) => stamp(d, &[]),
        })
        .collect();
    hex(&sha256(parts.join(" ").as_bytes()))
}

/// The files of a folder as a version would hold them: relative paths with
/// "/" between folders, sorted. Hidden names, editor leftovers and links are
/// left out (a link could lead outside the folder), as are the top-level
/// `exclude` names.
pub fn collect(dir: &Path, exclude: &[String]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut out = Vec::new();
    let mut total = 0u64;
    walk(dir, "", exclude, &mut out, &mut total)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn walk(
    dir: &Path,
    prefix: &str,
    exclude: &[String],
    out: &mut Vec<(String, Vec<u8>)>,
    total: &mut u64,
) -> Result<(), String> {
    let entries =
        fs::read_dir(dir).map_err(|e| format!("could not read {}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if skipped(&name) || (prefix.is_empty() && exclude.iter().any(|x| x == &name)) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if meta.is_dir() {
            walk(&entry.path(), &rel, exclude, out, total)?;
        } else if meta.is_file() {
            *total += meta.len();
            if out.len() >= MAX_FILES || *total > MAX_BYTES {
                return Err(format!(
                    "more than {MAX_FILES} files or {} MiB",
                    MAX_BYTES / 1024 / 1024
                ));
            }
            let bytes = fs::read(entry.path()).map_err(|e| format!("could not read {rel}: {e}"))?;
            out.push((rel, bytes));
        }
    }
    Ok(())
}

/// One digest for a set of files: SHA-256 over every path, length and body.
pub fn digest(files: &[(String, Vec<u8>)]) -> String {
    let mut sorted: Vec<&(String, Vec<u8>)> = files.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut all = Vec::new();
    for (path, bytes) in sorted {
        all.extend_from_slice(path.as_bytes());
        all.push(0);
        all.extend_from_slice(bytes.len().to_string().as_bytes());
        all.push(0);
        all.extend_from_slice(bytes);
    }
    hex(&sha256(&all))
}

/// A cheap fingerprint of a folder (names, sizes and change times), so a
/// request can tell whether the repo copy changed without reading it all.
pub fn stamp(dir: &Path, exclude: &[String]) -> String {
    let mut parts: Vec<String> = Vec::new();
    stamp_walk(dir, "", exclude, &mut parts);
    parts.sort();
    hex(&sha256(parts.join("\n").as_bytes()))
}

fn stamp_walk(dir: &Path, prefix: &str, exclude: &[String], parts: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if skipped(&name) || (prefix.is_empty() && exclude.iter().any(|x| x == &name)) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let rel = format!("{prefix}/{name}");
        if meta.is_dir() {
            if parts.len() < MAX_FILES * 2 {
                stamp_walk(&entry.path(), &rel, exclude, parts);
            }
        } else if meta.is_file() {
            let at = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            parts.push(format!("{rel} {} {at}", meta.len()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::random_token;

    #[test]
    fn collect_leaves_out_hidden_files_links_and_excluded_names() {
        let root = std::env::temp_dir().join(format!("zenithd-faces-{}", random_token()));
        fs::create_dir_all(root.join("src/deep")).unwrap();
        fs::write(root.join("index.html"), "<p>hi</p>").unwrap();
        fs::write(root.join("src/deep/a.js"), "a").unwrap();
        fs::write(root.join(".hidden"), "no").unwrap();
        fs::write(root.join("index.html~"), "no").unwrap();
        fs::write(root.join("#index.html#"), "no").unwrap();
        fs::write(root.join("DESIGN.md"), "no").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/hostname", root.join("link.txt")).unwrap();
        let files = collect(&root, &["DESIGN.md".to_string()]).unwrap();
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["index.html", "src/deep/a.js"]);
        let before = stamp(&root, &[]);
        let d1 = digest(&files);
        fs::write(root.join("src/deep/a.js"), "ab").unwrap();
        assert_ne!(
            stamp(&root, &[]),
            before,
            "a changed size changes the stamp"
        );
        let d2 = digest(&collect(&root, &[]).unwrap());
        assert_ne!(d1, d2);
        let _ = fs::remove_dir_all(&root);
    }
}
