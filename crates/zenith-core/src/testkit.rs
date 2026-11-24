//! Helpers shared by the unit tests and the sweep: temp folders that clean
//! up after themselves, tree readers and a seeded xorshift generator.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// A fresh folder under the system temp folder, removed when dropped.
pub(crate) struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub(crate) fn new(label: &str) -> TempDir {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("zenith-core-test-{}-{label}-{n}", std::process::id());
        let path = std::env::temp_dir().join(name);
        if path.exists() {
            fs::remove_dir_all(&path).expect("clear an old test folder");
        }
        fs::create_dir_all(&path).expect("create a test folder");
        TempDir { path }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf, fs::FileType)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let entry = entry.expect("list a test folder");
        let rel = format!("{prefix}{}", entry.file_name().to_string_lossy());
        let kind = entry.file_type().expect("look at a test file");
        if kind.is_dir() {
            walk(&entry.path(), &format!("{rel}/"), out);
        }
        out.push((rel, entry.path(), kind));
    }
}

/// Every regular file under `dir` (none if `dir` is missing), keyed by its
/// path relative to `dir`.
pub(crate) fn read_files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = Vec::new();
    walk(dir, "", &mut found);
    found
        .into_iter()
        .filter(|(_, _, kind)| kind.is_file())
        .map(|(rel, path, _)| (rel, fs::read(path).expect("read a test file")))
        .collect()
}

/// Everything under `dir`: folders (as None), file contents, link targets
/// and a fixed stand-in for anything else (such as a socket).
pub(crate) fn digest(dir: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    let mut found = Vec::new();
    walk(dir, "", &mut found);
    found
        .into_iter()
        .map(|(rel, path, kind)| {
            let content = if kind.is_dir() {
                None
            } else if kind.is_symlink() {
                let target = fs::read_link(&path).expect("read a test link");
                Some(target.to_string_lossy().into_owned().into_bytes())
            } else if kind.is_file() {
                Some(fs::read(&path).expect("read a test file"))
            } else {
                Some(b"(not a file, folder or link)".to_vec())
            };
            (rel, content)
        })
        .collect()
}

/// xorshift64, seeded through splitmix64 so nearby seeds diverge at once.
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        let mut z = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        Rng((z ^ (z >> 31)) | 1)
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// A number in 0..n.
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }

    pub(crate) fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    pub(crate) fn bytes(&mut self, max_len: u64) -> Vec<u8> {
        let len = self.below(max_len + 1);
        (0..len).map(|_| self.next_u64() as u8).collect()
    }
}
