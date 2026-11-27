//! Zenith Media: local videos, readable documents and images listed and
//! streamed through zenithd beside `music.rs`, plus persisted favourites,
//! playlists and carry-on resume positions in `<home>/records/media-state.json`.
//!
//! Security model matches `music.rs`: every item is addressed by an FNV-1a
//! hash id (never a path), hidden files and directory symlinks are skipped,
//! and every open re-checks that the canonical file stays inside its root.

use crate::json::{self, Value};
use crate::music::expand;
use crate::util::{now_ms, random_token};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

const MAX_FAVOURITES: usize = 1000;
const MAX_PLAYLISTS: usize = 50;
const MAX_PLAYLIST_ITEMS: usize = 500;
const MAX_POSITIONS: usize = 100;
const MAX_STATE_BYTES: u64 = 1024 * 1024;

/// Declarative scan rules read from `registry/media.json`.
#[derive(Clone, Debug)]
pub struct Rules {
    /// Folders scanned for video files.
    pub video_folders: Vec<String>,
    /// Folders scanned for readable documents.
    pub read_folders: Vec<String>,
    /// Folders scanned for images.
    pub image_folders: Vec<String>,
    video_types: Vec<(String, String)>,
    read_types: Vec<(String, String)>,
    image_types: Vec<(String, String)>,
    max_depth: usize,
    max_items: usize,
    max_entries: usize,
    /// Maximum text size returned inline for Markdown/plain text preview.
    pub max_read_bytes: u64,
}

impl Rules {
    /// Parses `registry/media.json`; missing fields take safe empty defaults.
    pub fn from(v: &Value) -> Rules {
        let num = |k: &str, d: usize, top: f64| {
            v.get(k)
                .and_then(Value::as_f64)
                .filter(|n| *n >= 1.0 && *n <= top)
                .map_or(d, |n| n as usize)
        };
        let folders = |k: &str| -> Vec<String> {
            v.get(k)
                .and_then(Value::as_array)
                .unwrap_or(&[])
                .iter()
                .filter_map(|x| x.as_str().map(str::trim).filter(|s| !s.is_empty()))
                .map(String::from)
                .collect()
        };
        let types = |k: &str| -> Vec<(String, String)> {
            v.get(k)
                .and_then(Value::as_object)
                .unwrap_or(&[])
                .iter()
                .filter_map(|(ext, mime)| Some((ext.to_lowercase(), mime.as_str()?.to_string())))
                .collect()
        };
        Rules {
            video_folders: folders("videoFolders"),
            read_folders: folders("readFolders"),
            image_folders: folders("imageFolders"),
            video_types: types("videoTypes"),
            read_types: types("readTypes"),
            image_types: types("imageTypes"),
            max_depth: num("maxDepth", 5, 16.0),
            max_items: num("maxItems", 2000, 50_000.0),
            max_entries: num("maxEntries", 30_000, 500_000.0),
            max_read_bytes: num("maxReadBytes", 2_097_152, 16_777_216.0) as u64,
        }
    }

    fn mime_for<'a>(&'a self, kind: &str, name: &str) -> Option<(String, &'a str)> {
        let ext = Path::new(name).extension()?.to_str()?.to_lowercase();
        let table = match kind {
            "video" => &self.video_types,
            "read" => &self.read_types,
            "image" => &self.image_types,
            _ => return None,
        };
        table
            .iter()
            .find(|(e, _)| *e == ext)
            .map(|(_, m)| (ext, m.as_str()))
    }
}

/// One scanned video, readable document or image file.
#[derive(Clone, Debug)]
pub struct Item {
    /// Stable hash id derived from kind and full path.
    pub id: String,
    /// `"video"`, `"read"` or `"image"`.
    pub kind: String,
    /// Filename without extension.
    pub title: String,
    /// Configured folder label (for example `~/Videos`).
    pub folder: String,
    /// Relative path inside the folder, `/` separated.
    pub rel: String,
    /// File size in bytes when scanned.
    pub size: u64,
    /// Lowercase extension (for example `"mp4"`, `"md"`, `"pdf"`).
    pub ext: String,
    /// MIME type used when streaming.
    pub mime: String,
    path: PathBuf,
    root: PathBuf,
}

impl Item {
    /// Opens the file only if its canonical path still lives inside `root`.
    pub fn open(&self) -> Option<(File, u64)> {
        let (file, size) = open_inside(&self.path, &self.root, true)?;
        Some((file?, size))
    }

    /// Returns the canonical path only if it is a regular file still inside `root`.
    pub fn canonical_path(&self) -> Option<PathBuf> {
        let root = self.root.canonicalize().ok()?;
        let canon = self.path.canonicalize().ok()?;
        if !canon.starts_with(&root) {
            return None;
        }
        let meta = fs::symlink_metadata(&canon).ok()?;
        meta.file_type().is_file().then_some(canon)
    }

    fn to_json(&self) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("kind", Value::from(self.kind.as_str())),
            ("title", Value::from(self.title.as_str())),
            ("folder", Value::from(self.folder.as_str())),
            ("rel", Value::from(self.rel.as_str())),
            ("size", Value::from(self.size)),
            ("ext", Value::from(self.ext.as_str())),
            ("type", Value::from(self.mime.as_str())),
        ])
    }
}

/// Scan outcome for one configured folder.
#[derive(Clone, Debug)]
pub struct FolderReport {
    /// `"video"`, `"read"` or `"image"`.
    pub kind: String,
    /// Configured folder path.
    pub folder: String,
    /// Count of matching files found.
    pub count: usize,
    /// Plain explanation if the folder could not be read.
    pub problem: Option<String>,
}

/// Scanned videos, readable documents and images.
#[derive(Clone, Debug, Default)]
pub struct Library {
    /// Local videos.
    pub videos: Vec<Item>,
    /// Local Markdown, text and PDF files.
    pub reads: Vec<Item>,
    /// Local raster images.
    pub images: Vec<Item>,
    /// Per-folder counts and problems.
    pub folders: Vec<FolderReport>,
    /// True if any scan limit stopped the listing early.
    pub truncated: bool,
    /// True once scanned at least once.
    pub listed: bool,
}

impl Library {
    /// Finds any video, document or image by its id.
    pub fn find(&self, id: &str) -> Option<&Item> {
        self.videos
            .iter()
            .chain(self.reads.iter())
            .chain(self.images.iter())
            .find(|i| i.id == id)
    }

    /// JSON view for `GET /api/media`.
    pub fn to_json(&self) -> Value {
        json::obj([
            ("truncated", Value::from(self.truncated)),
            (
                "videos",
                Value::Arr(self.videos.iter().map(Item::to_json).collect()),
            ),
            (
                "reads",
                Value::Arr(self.reads.iter().map(Item::to_json).collect()),
            ),
            (
                "images",
                Value::Arr(self.images.iter().map(Item::to_json).collect()),
            ),
            (
                "folders",
                Value::Arr(
                    self.folders
                        .iter()
                        .map(|f| {
                            json::obj([
                                ("kind", Value::from(f.kind.as_str())),
                                ("folder", Value::from(f.folder.as_str())),
                                ("count", Value::from(f.count)),
                                (
                                    "problem",
                                    f.problem.as_deref().map(Value::from).unwrap_or(Value::Null),
                                ),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }
}

/// Stable FNV-1a id over kind + path.
pub fn item_id(kind: &str, path: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in kind.as_bytes().iter().chain(std::iter::once(&b':')) {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    for b in path.as_os_str().as_encoded_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Scans configured video, read and image folders outside the core lock.
pub fn scan(user_home: &Path, rules: &Rules) -> Library {
    let mut lib = Library {
        listed: true,
        ..Library::default()
    };
    // Each media kind gets its own entry budget so a large video/music tree
    // never starves Documents or Pictures.
    let mut video_seen = 0usize;
    scan_kind(
        "video",
        &rules.video_folders,
        user_home,
        rules,
        &mut lib.videos,
        &mut lib.folders,
        &mut lib.truncated,
        &mut video_seen,
    );
    let mut read_seen = 0usize;
    scan_kind(
        "read",
        &rules.read_folders,
        user_home,
        rules,
        &mut lib.reads,
        &mut lib.folders,
        &mut lib.truncated,
        &mut read_seen,
    );
    let mut image_seen = 0usize;
    scan_kind(
        "image",
        &rules.image_folders,
        user_home,
        rules,
        &mut lib.images,
        &mut lib.folders,
        &mut lib.truncated,
        &mut image_seen,
    );
    lib
}

#[allow(clippy::too_many_arguments)]
fn scan_kind(
    kind: &str,
    folders: &[String],
    user_home: &Path,
    rules: &Rules,
    out: &mut Vec<Item>,
    reports: &mut Vec<FolderReport>,
    truncated: &mut bool,
    seen: &mut usize,
) {
    let mut roots: Vec<PathBuf> = Vec::new();
    for folder in folders {
        let before = out.len();
        let root = expand(folder, user_home);
        let problem = match root.canonicalize() {
            Ok(r) if roots.contains(&r) => Some("it is the same folder as one above".into()),
            Ok(r) if r.is_dir() => {
                roots.push(r.clone());
                walk(kind, &r, folder, rules, out, truncated, seen);
                None
            }
            Ok(_) => Some("it is not a folder".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some("it is not there".into()),
            Err(e) => Some(format!("it cannot be read ({e})")),
        };
        out[before..].sort_by_key(|t| t.rel.to_lowercase());
        reports.push(FolderReport {
            kind: kind.to_string(),
            folder: folder.clone(),
            count: out.len() - before,
            problem,
        });
    }
}

fn walk(
    kind: &str,
    root: &Path,
    folder: &str,
    rules: &Rules,
    out: &mut Vec<Item>,
    truncated: &mut bool,
    seen: &mut usize,
) {
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            *seen += 1;
            if *seen > rules.max_entries || out.len() >= rules.max_items {
                *truncated = true;
                return;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if ft.is_dir() {
                if depth + 1 < rules.max_depth {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            let Some((ext, mime)) = rules.mime_for(kind, &name) else {
                continue;
            };
            let Some((_, size)) = open_inside(&path, root, false) else {
                continue;
            };
            let id = item_id(kind, &path);
            if out.iter().any(|x| x.id == id) {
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
                .unwrap_or_else(|| name.clone());
            out.push(Item {
                id,
                kind: kind.to_string(),
                title,
                folder: folder.to_string(),
                rel,
                size,
                ext,
                mime: mime.to_string(),
                path,
                root: root.to_path_buf(),
            });
        }
    }
}

fn open_inside(path: &Path, root: &Path, open: bool) -> Option<(Option<File>, u64)> {
    let real = path.canonicalize().ok()?;
    if !real.starts_with(root) {
        return None;
    }
    // Check regular file before opening so a swapped FIFO cannot block a worker thread.
    let pre = fs::metadata(&real).ok()?;
    if !pre.is_file() {
        return None;
    }
    if open {
        let file = File::open(&real).ok()?;
        let meta = file.metadata().ok()?;
        meta.is_file().then(|| (Some(file), meta.len()))
    } else {
        Some((None, pre.len()))
    }
}

/// One user playlist persisted in `records/media-state.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Playlist {
    /// Unique playlist id.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// Ordered list of track/media ids.
    pub items: Vec<String>,
}

/// Saved carry-on timestamp for one audio track, video or document.
#[derive(Clone, Debug)]
pub struct Position {
    /// Track or media item id.
    pub id: String,
    /// `"audio"`, `"video"` or `"read"`.
    pub kind: String,
    /// Display title at the time it was saved.
    pub title: String,
    /// Position in seconds (or scroll/page units for read).
    pub seconds: f64,
    /// Total duration in seconds when known.
    pub duration: f64,
    /// Epoch milliseconds when last updated.
    pub updated_at: u64,
}

/// Persisted favourites, playlists and resume positions.
#[derive(Clone, Debug)]
pub struct MediaState {
    path: PathBuf,
    /// Favourited track/item ids.
    pub favourites: Vec<String>,
    /// User playlists.
    pub playlists: Vec<Playlist>,
    /// Recent carry-on positions, newest first.
    pub positions: Vec<Position>,
    /// True if an existing state file could not be parsed (refuses to overwrite it).
    pub unreadable: bool,
}

impl MediaState {
    /// Loads `<home>/records/media-state.json`, or starts empty when absent.
    pub fn load(home: &Path) -> (MediaState, Option<String>) {
        let path = home.join("records").join("media-state.json");
        let mut st = MediaState {
            path: path.clone(),
            favourites: Vec::new(),
            playlists: Vec::new(),
            positions: Vec::new(),
            unreadable: false,
        };
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (st, None),
            Err(e) => {
                st.unreadable = true;
                return (
                    st,
                    Some(format!(
                        "Media state could not be checked ({e}); kept untouched."
                    )),
                );
            }
        };
        if !meta.file_type().is_file() || meta.len() > MAX_STATE_BYTES {
            st.unreadable = true;
            return (
                st,
                Some("Media state file is not a usable plain file; kept untouched.".into()),
            );
        }
        let parsed = fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| json::parse(&t).map_err(|e| e.to_string()));
        let Ok(doc) = parsed else {
            st.unreadable = true;
            return (
                st,
                Some("Media state file could not be read; Zenith kept it untouched.".into()),
            );
        };
        if !matches!(doc, Value::Obj(_)) {
            st.unreadable = true;
            return (
                st,
                Some("Media state file is not a JSON object; Zenith kept it untouched.".into()),
            );
        }
        if let Some(favs) = doc.get("favourites").and_then(Value::as_array) {
            for f in favs {
                if let Some(id) = f.as_str() {
                    if valid_id(id)
                        && !st.favourites.iter().any(|x| x == id)
                        && st.favourites.len() < MAX_FAVOURITES
                    {
                        st.favourites.push(id.to_string());
                    }
                }
            }
        }
        if let Some(pls) = doc.get("playlists").and_then(Value::as_array) {
            for p in pls {
                if st.playlists.len() >= MAX_PLAYLISTS {
                    break;
                }
                let (Some(id), Some(name)) = (p.str_of("id"), p.str_of("name")) else {
                    continue;
                };
                if !valid_id(id) || clean_name(name).is_none() {
                    continue;
                }
                let mut items = Vec::new();
                for it in p.get("items").and_then(Value::as_array).unwrap_or(&[]) {
                    if let Some(x) = it.as_str() {
                        if valid_id(x)
                            && !items.iter().any(|y| y == x)
                            && items.len() < MAX_PLAYLIST_ITEMS
                        {
                            items.push(x.to_string());
                        }
                    }
                }
                if !st.playlists.iter().any(|x| x.id == id) {
                    st.playlists.push(Playlist {
                        id: id.to_string(),
                        name: name.trim().to_string(),
                        items,
                    });
                }
            }
        }
        if let Some(pos) = doc.get("positions").and_then(Value::as_array) {
            for p in pos {
                if st.positions.len() >= MAX_POSITIONS {
                    break;
                }
                let (Some(id), Some(kind), Some(title)) =
                    (p.str_of("id"), p.str_of("kind"), p.str_of("title"))
                else {
                    continue;
                };
                let seconds = p.get("seconds").and_then(Value::as_f64).unwrap_or(0.0);
                let duration = p.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
                let updated_at = p.get("updatedAt").and_then(Value::as_f64).unwrap_or(0.0) as u64;
                if valid_id(id)
                    && valid_kind(kind)
                    && seconds.is_finite()
                    && seconds >= 0.0
                    && duration.is_finite()
                    && duration >= 0.0
                {
                    st.positions.push(Position {
                        id: id.to_string(),
                        kind: kind.to_string(),
                        title: title.chars().take(160).collect(),
                        seconds,
                        duration,
                        updated_at,
                    });
                }
            }
        }
        (st, None)
    }

    /// JSON representation sent with `/api/media` and mutation responses.
    pub fn to_json(&self) -> Value {
        json::obj([
            ("unreadable", Value::Bool(self.unreadable)),
            (
                "favourites",
                Value::Arr(
                    self.favourites
                        .iter()
                        .map(|s| Value::from(s.as_str()))
                        .collect(),
                ),
            ),
            (
                "playlists",
                Value::Arr(
                    self.playlists
                        .iter()
                        .map(|p| {
                            json::obj([
                                ("id", Value::from(p.id.as_str())),
                                ("name", Value::from(p.name.as_str())),
                                (
                                    "items",
                                    Value::Arr(
                                        p.items.iter().map(|i| Value::from(i.as_str())).collect(),
                                    ),
                                ),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "positions",
                Value::Arr(
                    self.positions
                        .iter()
                        .map(|p| {
                            json::obj([
                                ("id", Value::from(p.id.as_str())),
                                ("kind", Value::from(p.kind.as_str())),
                                ("title", Value::from(p.title.as_str())),
                                ("seconds", Value::Num(p.seconds)),
                                ("duration", Value::Num(p.duration)),
                                ("updatedAt", Value::from(p.updated_at)),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }

    /// Adds or removes an id from favourites; returns whether it is now a favourite.
    pub fn toggle_favourite(&mut self, id: &str) -> Result<bool, String> {
        self.check_writable()?;
        if !valid_id(id) {
            return Err("send a valid media id".into());
        }
        let now_on = if let Some(pos) = self.favourites.iter().position(|x| x == id) {
            self.favourites.remove(pos);
            false
        } else {
            if self.favourites.len() >= MAX_FAVOURITES {
                return Err("favourites list is full".into());
            }
            self.favourites.push(id.to_string());
            true
        };
        self.save()?;
        Ok(now_on)
    }

    /// Creates a new playlist or renames an existing one.
    pub fn save_playlist(
        &mut self,
        id: Option<&str>,
        name: &str,
        items: Option<Vec<String>>,
    ) -> Result<Playlist, String> {
        self.check_writable()?;
        let clean = clean_name(name).ok_or("playlist name must be 1 to 64 plain characters")?;
        let clean_items = items.map(|list| {
            let mut out = Vec::new();
            for x in list {
                if valid_id(&x) && !out.iter().any(|y| y == &x) && out.len() < MAX_PLAYLIST_ITEMS {
                    out.push(x);
                }
            }
            out
        });
        if let Some(pid) = id.filter(|s| !s.is_empty()) {
            let Some(existing) = self.playlists.iter_mut().find(|p| p.id == pid) else {
                return Err("there is no playlist with that id".into());
            };
            existing.name = clean;
            if let Some(it) = clean_items {
                existing.items = it;
            }
            let out = existing.clone();
            self.save()?;
            return Ok(out);
        }
        if self.playlists.len() >= MAX_PLAYLISTS {
            return Err("you already have the maximum number of playlists".into());
        }
        let pl = Playlist {
            id: format!("pl-{}", &random_token()[..12]),
            name: clean,
            items: clean_items.unwrap_or_default(),
        };
        self.playlists.push(pl.clone());
        self.save()?;
        Ok(pl)
    }

    /// Adds or removes a single item id in a playlist.
    pub fn edit_playlist_item(
        &mut self,
        playlist_id: &str,
        item_id: &str,
        remove: bool,
    ) -> Result<(), String> {
        self.check_writable()?;
        if !valid_id(item_id) {
            return Err("send a valid media id".into());
        }
        let Some(pl) = self.playlists.iter_mut().find(|p| p.id == playlist_id) else {
            return Err("there is no playlist with that id".into());
        };
        if remove {
            pl.items.retain(|x| x != item_id);
        } else if !pl.items.iter().any(|x| x == item_id) {
            if pl.items.len() >= MAX_PLAYLIST_ITEMS {
                return Err("that playlist is full".into());
            }
            pl.items.push(item_id.to_string());
        }
        self.save()
    }

    /// Removes a playlist by id.
    pub fn delete_playlist(&mut self, id: &str) -> Result<bool, String> {
        self.check_writable()?;
        let before = self.playlists.len();
        self.playlists.retain(|p| p.id != id);
        if self.playlists.len() == before {
            return Ok(false);
        }
        self.save()?;
        Ok(true)
    }

    /// Saves or clears a carry-on resume position.
    pub fn set_position(
        &mut self,
        id: &str,
        kind: &str,
        title: &str,
        seconds: f64,
        duration: f64,
        clear: bool,
    ) -> Result<(), String> {
        self.check_writable()?;
        if !valid_id(id) {
            return Err("send a valid media id".into());
        }
        // Validate every field before mutating in-memory positions.
        let next_pos = if clear {
            None
        } else {
            if !valid_kind(kind) {
                return Err("kind must be audio, video or read".into());
            }
            if !seconds.is_finite() || seconds < 0.0 || !duration.is_finite() || duration < 0.0 {
                return Err("seconds and duration must be non-negative numbers".into());
            }
            let clean_title: String = title
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(160)
                .collect();
            if seconds >= 1.0 && (duration <= 0.0 || seconds < (duration - 5.0).max(1.0)) {
                Some(Position {
                    id: id.to_string(),
                    kind: kind.to_string(),
                    title: if clean_title.is_empty() {
                        id.to_string()
                    } else {
                        clean_title
                    },
                    seconds: (seconds * 10.0).round() / 10.0,
                    duration: (duration * 10.0).round() / 10.0,
                    updated_at: now_ms(),
                })
            } else {
                None
            }
        };
        let prev = self.positions.clone();
        self.positions.retain(|p| p.id != id);
        if let Some(pos) = next_pos {
            self.positions.insert(0, pos);
            self.positions.truncate(MAX_POSITIONS);
        }
        if let Err(e) = self.save() {
            self.positions = prev;
            return Err(e);
        }
        Ok(())
    }

    fn check_writable(&self) -> Result<(), String> {
        if self.unreadable {
            return Err(
                "media-state.json could not be read, so Zenith will not overwrite it".into(),
            );
        }
        Ok(())
    }

    fn save(&self) -> Result<(), String> {
        let Some(parent) = self.path.parent() else {
            return Err("media state path has no folder".into());
        };
        fs::create_dir_all(parent).map_err(|e| format!("could not create records folder: {e}"))?;
        let tmp = parent.join(format!("media-state.{}.tmp", random_token()));
        let bytes = self.to_json().to_pretty();
        let mut f = File::create(&tmp).map_err(|e| format!("could not write media state: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = f.set_permissions(fs::Permissions::from_mode(0o600));
        }
        f.write_all(bytes.as_bytes())
            .and_then(|()| f.write_all(b"\n"))
            .and_then(|()| f.sync_all())
            .map_err(|e| {
                let _ = fs::remove_file(&tmp);
                format!("could not save media state: {e}")
            })?;
        drop(f);
        fs::rename(&tmp, &self.path).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("could not replace media state: {e}")
        })
    }
}

fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control)
}

fn valid_kind(s: &str) -> bool {
    matches!(s, "audio" | "video" | "read")
}

fn clean_name(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() || t.chars().count() > 64 || t.chars().any(char::is_control) {
        return None;
    }
    Some(t.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rules() -> Rules {
        Rules::from(
            &json::parse(
                r#"{
                    "videoFolders": ["~/Videos"],
                    "readFolders": ["~/Docs"],
                    "imageFolders": ["~/Pics"],
                    "videoTypes": {"mp4": "video/mp4"},
                    "readTypes": {"md": "text/plain; charset=utf-8", "pdf": "application/pdf"},
                    "imageTypes": {"png": "image/png"},
                    "maxDepth": 3,
                    "maxItems": 20,
                    "maxEntries": 100
                }"#,
            )
            .unwrap(),
        )
    }

    #[test]
    fn scans_video_read_and_image_and_blocks_outside_links() {
        let root = std::env::temp_dir().join(format!("zenithd-media-{}", random_token()));
        fs::create_dir_all(root.join("Videos/clips")).unwrap();
        fs::create_dir_all(root.join("Docs")).unwrap();
        fs::create_dir_all(root.join("Pics")).unwrap();
        fs::write(root.join("Videos/clips/demo.mp4"), b"mp4data").unwrap();
        fs::write(root.join("Docs/readme.md"), b"# Hello").unwrap();
        fs::write(root.join("Docs/guide.pdf"), b"%PDF-1.4").unwrap();
        fs::write(root.join("Pics/cover.png"), b"png").unwrap();
        fs::write(root.join("Pics/evil.svg"), b"<svg/>").unwrap();
        fs::write(root.join("secret.mp4"), b"nope").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("secret.mp4"), root.join("Videos/escape.mp4"))
                .unwrap();
        }
        let lib = scan(&root, &sample_rules());
        assert_eq!(lib.videos.len(), 1);
        assert_eq!(lib.videos[0].rel, "clips/demo.mp4");
        assert_eq!(lib.reads.len(), 2);
        assert_eq!(lib.images.len(), 1);
        assert_eq!(lib.images[0].title, "cover");
        assert!(lib.find(&lib.videos[0].id).unwrap().open().is_some());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn state_persists_favourites_playlists_and_positions_and_respects_corrupt_file() {
        let home = std::env::temp_dir().join(format!("zenithd-mstate-{}", random_token()));
        let (mut st, note) = MediaState::load(&home);
        assert!(note.is_none());
        assert!(st.toggle_favourite("trk1").unwrap());
        let pl = st.save_playlist(None, "Night Drive", None).unwrap();
        st.edit_playlist_item(&pl.id, "trk1", false).unwrap();
        st.set_position("trk1", "audio", "Song One", 42.3, 210.0, false)
            .unwrap();

        let (reloaded, note2) = MediaState::load(&home);
        assert!(note2.is_none());
        assert_eq!(reloaded.favourites, vec!["trk1"]);
        assert_eq!(reloaded.playlists.len(), 1);
        assert_eq!(reloaded.playlists[0].items, vec!["trk1"]);
        assert_eq!(reloaded.positions.len(), 1);
        assert_eq!(reloaded.positions[0].seconds, 42.3);

        // Invalid position update must not erase the existing saved position.
        let mut st2 = reloaded;
        assert!(st2
            .set_position("trk1", "bad-kind", "Song One", 10.0, 210.0, false)
            .is_err());
        assert_eq!(st2.positions.len(), 1);
        assert_eq!(st2.positions[0].seconds, 42.3);

        // Near-end position clears automatically.
        st2.set_position("trk1", "audio", "Song One", 208.0, 210.0, false)
            .unwrap();
        assert!(st2.positions.is_empty());

        // Corrupted file is never overwritten.
        fs::write(home.join("records/media-state.json"), b"{bad json").unwrap();
        let (mut broken, warn) = MediaState::load(&home);
        assert!(broken.unreadable);
        assert!(warn.is_some());
        assert!(broken.toggle_favourite("trk2").is_err());
        assert_eq!(
            fs::read_to_string(home.join("records/media-state.json")).unwrap(),
            "{bad json"
        );
        let _ = fs::remove_dir_all(&home);
    }
}
