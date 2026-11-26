//! File steps for the store. Every call that changes the disk is one step:
//! it flushes what it wrote before it returns, so the order of steps is the
//! order a crash can see. In tests a failure-injection hook can stop an
//! operation after any step, leaving its partial files behind.

use crate::error::{Error, Result};
#[cfg(test)]
use std::cell::Cell;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Wraps a system error with what the store was doing and where.
pub(crate) fn io(what: &'static str, path: &Path) -> impl FnOnce(io::Error) -> Error {
    let path = path.to_path_buf();
    move |source| Error::Io { what, path, source }
}

/// Flushes a folder, so the names created or renamed in it survive a crash.
#[cfg(unix)]
pub(crate) fn sync_dir(path: &Path) -> Result<()> {
    File::open(path)
        .and_then(|dir| dir.sync_all())
        .map_err(io("flush the folder", path))
}

#[cfg(not(unix))]
pub(crate) fn sync_dir(path: &Path) -> Result<()> {
    let meta = fs::metadata(path).map_err(io("flush the folder", path))?;
    if !meta.is_dir() {
        return Err(io("flush the folder", path)(io::Error::other(
            "not a folder",
        )));
    }
    Ok(())
}

fn sync_parent(path: &Path) -> Result<()> {
    match path.parent() {
        Some(parent) => sync_dir(parent),
        None => Ok(()),
    }
}

/// The temp file an atomic write goes through: the same name plus ".tmp".
pub(crate) fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".tmp");
    PathBuf::from(name)
}

/// Every file and symbolic link under `dir`, as sorted paths relative to it
/// with "/" between parts.
pub(crate) fn list_files(dir: &Path) -> Result<Vec<String>> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) -> Result<()> {
        for entry in fs::read_dir(dir).map_err(io("list the folder", dir))? {
            let entry = entry.map_err(io("list the folder", dir))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = format!("{prefix}{name}");
            let kind = entry.file_type().map_err(io("look at", &entry.path()))?;
            if kind.is_dir() {
                walk(&entry.path(), &format!("{rel}/"), out)?;
            } else {
                out.push(rel);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, "", &mut out)?;
    out.sort();
    Ok(out)
}

/// Flushes `dir` and every folder below it.
pub(crate) fn sync_tree(dir: &Path) -> Result<()> {
    for entry in fs::read_dir(dir).map_err(io("list the folder", dir))? {
        let entry = entry.map_err(io("list the folder", dir))?;
        if entry
            .file_type()
            .map_err(io("look at", &entry.path()))?
            .is_dir()
        {
            sync_tree(&entry.path())?;
        }
    }
    sync_dir(dir)
}

/// The store's file steps, plus the test-only crash hook.
#[derive(Default)]
pub(crate) struct Fs {
    #[cfg(test)]
    steps: Cell<u64>,
    #[cfg(test)]
    crash_after: Cell<Option<u64>>,
}

impl Fs {
    /// Tests: count steps from zero again and stop after step `k` (or never).
    #[cfg(test)]
    pub(crate) fn arm(&self, crash_after: Option<u64>) {
        self.steps.set(0);
        self.crash_after.set(crash_after);
    }

    /// Tests: the steps taken since the last [`Fs::arm`].
    #[cfg(test)]
    pub(crate) fn steps(&self) -> u64 {
        self.steps.get()
    }

    #[cfg(test)]
    fn alive(&self) -> Result<()> {
        match self.crash_after.get() {
            Some(k) if self.steps.get() >= k => Err(Error::InjectedCrash {
                step: self.steps.get(),
            }),
            _ => Ok(()),
        }
    }

    #[cfg(not(test))]
    fn alive(&self) -> Result<()> {
        Ok(())
    }

    #[cfg(test)]
    fn step(&self) -> Result<()> {
        self.steps.set(self.steps.get() + 1);
        self.alive()
    }

    #[cfg(not(test))]
    fn step(&self) -> Result<()> {
        Ok(())
    }

    /// Creates one folder (its parent must exist) and flushes the parent.
    pub(crate) fn create_dir(&self, path: &Path) -> Result<()> {
        self.alive()?;
        fs::create_dir(path).map_err(io("create the folder", path))?;
        sync_parent(path)?;
        self.step()
    }

    /// Creates the missing folders between `base` and the file `rel`.
    pub(crate) fn create_parents(&self, base: &Path, rel: &str) -> Result<()> {
        let mut dir = base.to_path_buf();
        let parts: Vec<&str> = rel.split('/').collect();
        for part in &parts[..parts.len() - 1] {
            dir.push(part);
            if !dir.is_dir() {
                self.create_dir(&dir)?;
            }
        }
        Ok(())
    }

    /// Writes a whole file and flushes it. A crash half way leaves the
    /// first half on disk, as a real one could.
    pub(crate) fn write_new(&self, path: &Path, bytes: &[u8]) -> Result<()> {
        self.alive()?;
        let mut file = File::create(path).map_err(io("create", path))?;
        let half = bytes.len() / 2;
        if half > 0 {
            file.write_all(&bytes[..half]).map_err(io("write", path))?;
            self.step()?;
        }
        file.write_all(&bytes[half..]).map_err(io("write", path))?;
        file.sync_all().map_err(io("flush", path))?;
        self.step()
    }

    /// Replaces `path` in one atomic move: write a temp file, flush it,
    /// rename it over `path`, flush the folder.
    pub(crate) fn atomic_write(&self, path: &Path, bytes: &[u8]) -> Result<()> {
        let tmp = tmp_path(path);
        self.write_new(&tmp, bytes)?;
        fs::rename(&tmp, path).map_err(io("replace", path))?;
        sync_parent(path)?;
        self.step()
    }

    /// Renames a file or folder and flushes the folders it moved between.
    pub(crate) fn rename(&self, from: &Path, to: &Path) -> Result<()> {
        self.alive()?;
        fs::rename(from, to).map_err(io("rename", from))?;
        sync_parent(to)?;
        if from.parent() != to.parent() {
            sync_parent(from)?;
        }
        self.step()
    }

    /// Removes a file; a file that is already gone is fine.
    pub(crate) fn remove_file(&self, path: &Path) -> Result<()> {
        self.alive()?;
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(io("remove", path)(e)),
        }
        sync_parent(path)?;
        self.step()
    }

    /// Removes a folder and everything in it, one entry per step; a folder
    /// that is already gone is fine.
    pub(crate) fn remove_tree(&self, path: &Path) -> Result<()> {
        match fs::symlink_metadata(path) {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(io("look at", path)(e)),
        }
        self.remove_entry(path)?;
        sync_parent(path)
    }

    fn remove_entry(&self, path: &Path) -> Result<()> {
        self.alive()?;
        let meta = fs::symlink_metadata(path).map_err(io("look at", path))?;
        if meta.is_dir() {
            open_up(path, &meta)?;
            for entry in fs::read_dir(path).map_err(io("list the folder", path))? {
                let entry = entry.map_err(io("list the folder", path))?;
                self.remove_entry(&entry.path())?;
            }
            fs::remove_dir(path).map_err(io("remove the folder", path))?;
        } else {
            fs::remove_file(path).map_err(io("remove", path))?;
        }
        self.step()
    }

    /// Copies the folder `from` to the new folder `to`: files, folders and
    /// symbolic links, everything flushed. Sockets and FIFOs are skipped:
    /// they belong to the running unit, which makes them again when it
    /// starts. Contents only: permissions and timestamps are not kept in v0.
    pub(crate) fn copy_tree(&self, from: &Path, to: &Path) -> Result<()> {
        self.create_dir(to)?;
        let mut entries = Vec::new();
        for entry in fs::read_dir(from).map_err(io("list the folder", from))? {
            entries.push(entry.map_err(io("list the folder", from))?);
        }
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let src = entry.path();
            let dst = to.join(entry.file_name());
            let kind = entry.file_type().map_err(io("look at", &src))?;
            if kind.is_dir() {
                self.copy_tree(&src, &dst)?;
            } else if kind.is_file() {
                let bytes = fs::read(&src).map_err(io("read", &src))?;
                self.write_new(&dst, &bytes)?;
            } else if kind.is_symlink() {
                self.copy_link(&src, &dst)?;
            } else if is_socket_or_fifo(&kind) {
                continue;
            } else {
                return Err(Error::Unsupported { path: src });
            }
        }
        sync_dir(to)
    }

    #[cfg(unix)]
    fn copy_link(&self, src: &Path, dst: &Path) -> Result<()> {
        self.alive()?;
        let target = fs::read_link(src).map_err(io("read the link", src))?;
        std::os::unix::fs::symlink(&target, dst).map_err(io("make the link", dst))?;
        self.step()
    }

    #[cfg(not(unix))]
    fn copy_link(&self, src: &Path, _dst: &Path) -> Result<()> {
        Err(Error::Unsupported {
            path: src.to_path_buf(),
        })
    }
}

/// Gives the owner read, write and search rights on a folder that lacks
/// them (a read-only cache folder, say), so its entries can be removed.
#[cfg(unix)]
fn open_up(path: &Path, meta: &fs::Metadata) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = meta.permissions().mode();
    if mode & 0o700 != 0o700 {
        fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o700))
            .map_err(io("make the folder writable", path))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn open_up(path: &Path, meta: &fs::Metadata) -> Result<()> {
    if meta.permissions().readonly() {
        let mut perms = meta.permissions();
        perms.set_readonly(false);
        fs::set_permissions(path, perms).map_err(io("make the folder writable", path))?;
    }
    Ok(())
}

#[cfg(unix)]
fn is_socket_or_fifo(kind: &fs::FileType) -> bool {
    use std::os::unix::fs::FileTypeExt;
    kind.is_socket() || kind.is_fifo()
}

#[cfg(not(unix))]
fn is_socket_or_fifo(_kind: &fs::FileType) -> bool {
    false
}
