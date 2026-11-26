//! Music: the sound files in the folders the `music.folders` setting names,
//! listed and played through zenithd. What counts as sound, the limits and
//! the sound levels that let music play come from `registry/music.json`.
//!
//! A track is asked for by its id (a hash of its path), never by a path, and
//! before it is served its path is checked again: with every link followed
//! it must still be a file inside the folder it was found in.

use crate::json::{self, Value};
use std::fs::{self, File};
use std::path::{Path, PathBuf};

/// The rules from `registry/music.json`.
#[derive(Clone, Debug)]
pub struct Rules {
    types: Vec<(String, String)>,
    max_depth: usize,
    max_tracks: usize,
    max_entries: usize,
    plays_at: Vec<String>,
}

impl Rules {
    /// Reads the rules; anything missing takes a safe default (no types,
    /// so nothing is listed, and music plays at no level).
    pub fn from(v: &Value) -> Rules {
        let num = |k: &str, d: usize, top: f64| {
            v.get(k)
                .and_then(Value::as_f64)
                .filter(|n| *n >= 1.0 && *n <= top)
                .map_or(d, |n| n as usize)
        };
        Rules {
            types: v
                .get("types")
                .and_then(Value::as_object)
                .unwrap_or(&[])
                .iter()
                .filter_map(|(ext, t)| Some((ext.to_lowercase(), t.as_str()?.to_string())))
                .collect(),
            max_depth: num("maxDepth", 6, 32.0),
            max_tracks: num("maxTracks", 5000, 100_000.0),
            max_entries: num("maxEntries", 50_000, 1_000_000.0),
            plays_at: v
                .get("playsAt")
                .and_then(Value::as_array)
                .unwrap_or(&[])
                .iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect(),
        }
    }

    /// Whether music plays at this sound level.
    pub fn plays_at(&self, level: &str) -> bool {
        self.plays_at.iter().any(|l| l == level)
    }

    fn type_of(&self, name: &str) -> Option<&str> {
        let ext = Path::new(name).extension()?.to_str()?.to_lowercase();
        self.types
            .iter()
            .find(|(e, _)| *e == ext)
            .map(|(_, t)| t.as_str())
    }
}

/// One sound file.
#[derive(Clone, Debug)]
pub struct Track {
    /// Its id: a hash of its path.
    pub id: String,
    /// Its name without the extension.
    pub title: String,
    /// The folder setting it was found under, as written.
    pub folder: String,
    /// Its path inside that folder.
    pub rel: String,
    /// Its size in bytes when listed.
    pub size: u64,
    /// The type it is served as.
    pub kind: String,
    path: PathBuf,
    root: PathBuf,
}

/// What was found in one folder.
#[derive(Clone, Debug)]
pub struct Folder {
    /// The folder as the setting names it.
    pub folder: String,
    /// How many tracks it gave.
    pub tracks: usize,
    /// Why nothing could be read there, if so.
    pub problem: Option<String>,
}

/// The tracks of every music folder.
#[derive(Clone, Debug, Default)]
pub struct Library {
    /// Every track, folder by folder, in name order.
    pub tracks: Vec<Track>,
    /// Each folder and what it gave.
    pub folders: Vec<Folder>,
    /// Whether a limit stopped the listing early.
    pub truncated: bool,
    /// Whether it has been listed at all.
    pub listed: bool,
    /// The folders it was listed from.
    pub from: Vec<String>,
}

/// `~` and `~/...` under the user's home; other paths as they are.
pub fn expand(folder: &str, user_home: &Path) -> PathBuf {
    if folder == "~" {
        user_home.to_path_buf()
    } else if let Some(rest) = folder
        .strip_prefix("~/")
        .or_else(|| cfg!(windows).then(|| folder.strip_prefix("~\\")).flatten())
    {
        user_home.join(rest)
    } else {
        PathBuf::from(folder)
    }
}

/// A track's id: FNV-1a over its path, as 16 hex digits.
pub fn track_id(path: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.as_os_str().as_encoded_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Lists the sound files in `folders`.
pub fn scan(folders: &[String], user_home: &Path, rules: &Rules) -> Library {
    let mut lib = Library {
        listed: true,
        from: folders.to_vec(),
        ..Library::default()
    };
    let mut seen = 0usize;
    let mut roots: Vec<PathBuf> = Vec::new();
    for folder in folders {
        let before = lib.tracks.len();
        let root = expand(folder, user_home);
        let problem = match root.canonicalize() {
            Ok(r) if roots.contains(&r) => Some("it is the same folder as one above".to_string()),
            Ok(r) if r.is_dir() => {
                roots.push(r.clone());
                walk(&r, folder, rules, &mut lib, &mut seen);
                None
            }
            Ok(_) => Some("it is not a folder".to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Some("it is not there".to_string())
            }
            Err(e) => Some(format!("it cannot be read ({e})")),
        };
        lib.tracks[before..].sort_by_key(|t| t.rel.to_lowercase());
        lib.folders.push(Folder {
            folder: folder.clone(),
            tracks: lib.tracks.len() - before,
            problem,
        });
    }
    lib
}

fn walk(root: &Path, folder: &str, rules: &Rules, lib: &mut Library, seen: &mut usize) {
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            *seen += 1;
            if *seen > rules.max_entries || lib.tracks.len() >= rules.max_tracks {
                lib.truncated = true;
                return;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(ft) = entry.file_type() else { continue };
            let path = entry.path();
            if ft.is_dir() {
                if depth + 1 < rules.max_depth {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            let Some(kind) = rules.type_of(&name) else {
                continue;
            };
            let Some((_, size)) = open_inside(&path, root, false) else {
                continue;
            };
            let id = track_id(&path);
            if lib.tracks.iter().any(|t| t.id == id) {
                continue;
            }
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned();
            #[cfg(windows)]
            let rel = rel.replace('\\', "/");
            let title = Path::new(&name)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or(name.clone());
            lib.tracks.push(Track {
                id,
                title,
                folder: folder.to_string(),
                rel,
                size,
                kind: kind.to_string(),
                path,
                root: root.to_path_buf(),
            });
        }
    }
}

/// With every link followed, `path` must be a file inside `root`; then it
/// is opened (when `open`) and its size given.
fn open_inside(path: &Path, root: &Path, open: bool) -> Option<(Option<File>, u64)> {
    let real = path.canonicalize().ok()?;
    if !real.starts_with(root) {
        return None;
    }
    if !fs::metadata(&real).ok()?.is_file() {
        return None;
    }
    if open {
        let file = File::open(&real).ok()?;
        let meta = file.metadata().ok()?;
        meta.is_file().then(|| (Some(file), meta.len()))
    } else {
        let meta = fs::metadata(&real).ok()?;
        meta.is_file().then_some((None, meta.len()))
    }
}

impl Library {
    /// The track with this id.
    pub fn find(&self, id: &str) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    /// The listing as the faces get it.
    pub fn to_json(&self, level: &str, plays: bool) -> Value {
        json::obj([
            ("level", Value::from(level)),
            ("plays", Value::from(plays)),
            ("truncated", Value::from(self.truncated)),
            (
                "folders",
                Value::Arr(
                    self.folders
                        .iter()
                        .map(|f| {
                            json::obj([
                                ("folder", Value::from(f.folder.as_str())),
                                ("tracks", Value::from(f.tracks)),
                                (
                                    "problem",
                                    f.problem.as_deref().map(Value::from).unwrap_or(Value::Null),
                                ),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "tracks",
                Value::Arr(
                    self.tracks
                        .iter()
                        .map(|t| {
                            json::obj([
                                ("id", Value::from(t.id.as_str())),
                                ("title", Value::from(t.title.as_str())),
                                ("folder", Value::from(t.folder.as_str())),
                                ("rel", Value::from(t.rel.as_str())),
                                ("size", Value::from(t.size)),
                                ("type", Value::from(t.kind.as_str())),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }
}

impl Track {
    /// Opens the file after checking again that it is still inside its
    /// folder; gives the file and its size now.
    pub fn open(&self) -> Option<(File, u64)> {
        let (file, size) = open_inside(&self.path, &self.root, true)?;
        Some((file?, size))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::random_token;

    fn rules() -> Rules {
        Rules::from(
            &json::parse(
                r#"{"types":{"mp3":"audio/mpeg","FLAC":"audio/flac"},"maxDepth":2,"playsAt":["full"]}"#,
            )
            .unwrap(),
        )
    }

    #[test]
    fn lists_sound_files_skips_hidden_deep_and_outside_links() {
        let root = std::env::temp_dir().join(format!("zenithd-music-{}", random_token()));
        let m = root.join("music");
        fs::create_dir_all(m.join("album/deeper")).unwrap();
        fs::create_dir_all(m.join(".hidden")).unwrap();
        for f in [
            "b.mp3",
            "A.flac",
            "notes.txt",
            "album/c.MP3",
            "album/deeper/d.mp3",
            ".x.mp3",
            ".hidden/e.mp3",
        ] {
            fs::write(m.join(f), b"sound").unwrap();
        }
        fs::write(root.join("outside.mp3"), b"secret").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("outside.mp3"), m.join("link-out.mp3")).unwrap();
            std::os::unix::fs::symlink(m.join("b.mp3"), m.join("link-in.mp3")).unwrap();
        }
        let lib = scan(
            &["~/music".into(), "/no/such/folder".into()],
            &root,
            &rules(),
        );
        let rels: Vec<&str> = lib.tracks.iter().map(|t| t.rel.as_str()).collect();
        let mut want = vec!["A.flac", "album/c.MP3", "b.mp3"];
        if cfg!(unix) {
            want.push("link-in.mp3");
        }
        assert_eq!(rels, want);
        assert_eq!(lib.folders[0].tracks, want.len());
        assert_eq!(lib.folders[1].problem.as_deref(), Some("it is not there"));
        let t = lib.find(&lib.tracks[0].id).unwrap();
        assert_eq!(t.kind, "audio/flac");
        assert!(t.open().is_some());
        assert!(rules().plays_at("full") && !rules().plays_at("touches"));
        // a file swapped for a link that leads out is refused when played
        #[cfg(unix)]
        {
            let b = lib.tracks.iter().find(|t| t.rel == "b.mp3").unwrap();
            fs::remove_file(m.join("b.mp3")).unwrap();
            std::os::unix::fs::symlink(root.join("outside.mp3"), m.join("b.mp3")).unwrap();
            assert!(b.open().is_none());
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn ids_are_stable_and_limits_hold() {
        assert_eq!(
            track_id(Path::new("/a/b.mp3")),
            track_id(Path::new("/a/b.mp3"))
        );
        assert_ne!(
            track_id(Path::new("/a/b.mp3")),
            track_id(Path::new("/a/c.mp3"))
        );
        let root = std::env::temp_dir().join(format!("zenithd-music-{}", random_token()));
        fs::create_dir_all(&root).unwrap();
        for i in 0..5 {
            fs::write(root.join(format!("{i}.mp3")), b"x").unwrap();
        }
        let mut r = rules();
        r.max_tracks = 3;
        let lib = scan(&[root.to_string_lossy().into_owned()], &root, &r);
        assert_eq!(lib.tracks.len(), 3);
        assert!(lib.truncated);
        let _ = fs::remove_dir_all(&root);
    }
}
