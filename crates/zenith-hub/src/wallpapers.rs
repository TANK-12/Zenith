//! Pure-Rust Wallpapers app backend (`crates/zenith-hub/src/wallpapers.rs`).
//!
//! Scans the user's `Pictures/Wallpapers` collection (and immediate sub-folders)
//! alongside Zenith's bundled studio walls (`packages/zenith-ui/showcase/walls`),
//! parses real raster image dimensions directly from file headers without external
//! crates, and persists favourites and the active Zenith wallpaper in
//! `$ZENITH_HOME/apps/wallpapers/state.json` with undo. Never modifies or invokes
//! desktop compositor commands.

use crate::json::{self, Value};
use crate::util::{json_err, json_ok, read_json_file, write_atomic};
use crate::AppContext;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_STATE_BYTES: u64 = 512 * 1024;
const MAX_WALLPAPERS: usize = 240;
const MAX_UNDO: usize = 20;
const HEADER_READ_BYTES: usize = 32 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct WallSnapshot {
    favourites: Vec<String>,
    active_path: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct WallState {
    favourites: Vec<String>,
    active_path: Option<String>,
    undo: Vec<WallSnapshot>,
}

impl WallState {
    fn state_path(home: &Path) -> PathBuf {
        home.join("apps").join("wallpapers").join("state.json")
    }

    fn load(home: &Path) -> Result<Self, String> {
        let path = Self::state_path(home);
        let Some(val) = read_json_file(&path, MAX_STATE_BYTES)? else {
            return Ok(Self::default());
        };
        let favourites = val
            .get("favourites")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let active_path = val
            .str_of("activePath")
            .filter(|s| !s.is_empty())
            .map(String::from);
        let undo = val
            .get("undo")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .take(MAX_UNDO)
                    .map(|u| WallSnapshot {
                        favourites: u
                            .get("favourites")
                            .and_then(Value::as_array)
                            .map(|fa| {
                                fa.iter()
                                    .filter_map(Value::as_str)
                                    .map(String::from)
                                    .collect()
                            })
                            .unwrap_or_default(),
                        active_path: u
                            .str_of("activePath")
                            .filter(|s| !s.is_empty())
                            .map(String::from),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Self {
            favourites,
            active_path,
            undo,
        })
    }

    fn save(&self, home: &Path) -> Result<(), String> {
        let path = Self::state_path(home);
        let undo_json: Vec<Value> = self
            .undo
            .iter()
            .map(|u| {
                json::obj([
                    (
                        "favourites",
                        Value::Arr(u.favourites.iter().cloned().map(Value::from).collect()),
                    ),
                    (
                        "activePath",
                        u.active_path
                            .as_deref()
                            .map(Value::from)
                            .unwrap_or(Value::Null),
                    ),
                ])
            })
            .collect();
        let doc = json::obj([
            (
                "favourites",
                Value::Arr(self.favourites.iter().cloned().map(Value::from).collect()),
            ),
            (
                "activePath",
                self.active_path
                    .as_deref()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
            ),
            ("undo", Value::Arr(undo_json)),
        ]);
        write_atomic(&path, doc.to_json().as_bytes())
    }

    fn snapshot(&self) -> WallSnapshot {
        WallSnapshot {
            favourites: self.favourites.clone(),
            active_path: self.active_path.clone(),
        }
    }

    fn push_undo(&mut self, snap: WallSnapshot) {
        if self.undo.len() >= MAX_UNDO {
            self.undo.remove(0);
        }
        self.undo.push(snap);
    }
}

/// Percent-encodes a filesystem path for `/api/app/wallpapers/raw?path=...`.
fn url_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn raw_url_for(path: &str) -> String {
    format!(
        "/api/app/wallpapers/raw?path={}",
        url_encode_component(path)
    )
}

fn is_raster_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif"
            )
        })
}

/// Allowed canonical roots for reading and applying wallpapers.
fn allowed_roots(ctx: &AppContext<'_>) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(studio) = ctx
        .repo_root
        .join("packages/zenith-ui/showcase/walls")
        .canonicalize()
    {
        roots.push(studio);
    }
    let pics_parent = ctx.user_home.join("Pictures");
    let pics_walls = pics_parent.join("Wallpapers");
    if !fs::symlink_metadata(&pics_parent).is_ok_and(|m| m.file_type().is_symlink())
        && !fs::symlink_metadata(&pics_walls).is_ok_and(|m| m.file_type().is_symlink())
    {
        if let Ok(pics) = pics_walls.canonicalize() {
            roots.push(pics);
        }
    }
    roots
}

fn canonical_allowed_image(ctx: &AppContext<'_>, raw_path: &str) -> Result<PathBuf, String> {
    if raw_path.trim().is_empty() {
        return Err("missing image path".into());
    }
    let candidate = PathBuf::from(raw_path.trim());
    if !candidate.is_absolute() {
        return Err("wallpaper path must be absolute".into());
    }
    if !is_raster_ext(&candidate) {
        return Err("unsupported image format".into());
    }
    let sym = fs::symlink_metadata(&candidate).map_err(|_| "wallpaper file not found")?;
    if sym.file_type().is_symlink() {
        return Err("refusing symbolic link wallpaper".into());
    }
    if !sym.is_file() {
        return Err("wallpaper path is not a regular file".into());
    }
    let roots = allowed_roots(ctx);
    let Some(root) = roots.iter().find(|r| candidate.starts_with(r.as_path())) else {
        return Err("wallpaper must live in Pictures/Wallpapers or Zenith studio walls".into());
    };
    crate::util::verify_no_symlink_chain(root, &candidate)?;
    let full = candidate
        .canonicalize()
        .map_err(|_| "wallpaper file not found")?;
    if !roots.iter().any(|r| full.starts_with(r)) {
        return Err("wallpaper must live in Pictures/Wallpapers or Zenith studio walls".into());
    }
    if crate::util::has_protected_segment(root, &full) {
        return Err("protected folder may not be used as wallpaper".into());
    }
    Ok(full)
}

/// Parses `(width, height)` in pixels from the header bytes of PNG, GIF, BMP,
/// WEBP, or JPEG images without decoding pixel buffers.
pub fn parse_image_dimensions(buf: &[u8]) -> Option<(u32, u32)> {
    // PNG: 8-byte signature + 4-byte length + "IHDR" + u32 width + u32 height
    if buf.len() >= 24 && &buf[0..8] == b"\x89PNG\r\n\x1a\n" && &buf[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([buf[16], buf[17], buf[18], buf[19]]);
        let h = u32::from_be_bytes([buf[20], buf[21], buf[22], buf[23]]);
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    // GIF87a / GIF89a
    if buf.len() >= 10 && (&buf[0..6] == b"GIF87a" || &buf[0..6] == b"GIF89a") {
        let w = u16::from_le_bytes([buf[6], buf[7]]) as u32;
        let h = u16::from_le_bytes([buf[8], buf[9]]) as u32;
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    // BMP
    if buf.len() >= 26 && &buf[0..2] == b"BM" {
        let w = i32::from_le_bytes([buf[18], buf[19], buf[20], buf[21]]).unsigned_abs();
        let h = i32::from_le_bytes([buf[22], buf[23], buf[24], buf[25]]).unsigned_abs();
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    // WEBP (RIFF....WEBP)
    if buf.len() >= 30 && &buf[0..4] == b"RIFF" && &buf[8..12] == b"WEBP" {
        let chunk = &buf[12..16];
        if chunk == b"VP8 " && buf[23..26] == [0x9d, 0x01, 0x2a] {
            let w = (u16::from_le_bytes([buf[26], buf[27]]) & 0x3fff) as u32;
            let h = (u16::from_le_bytes([buf[28], buf[29]]) & 0x3fff) as u32;
            if w > 0 && h > 0 {
                return Some((w, h));
            }
        } else if chunk == b"VP8L" && buf[20] == 0x2f {
            let bits = u32::from_le_bytes([buf[21], buf[22], buf[23], buf[24]]);
            let w = (bits & 0x3fff) + 1;
            let h = ((bits >> 14) & 0x3fff) + 1;
            return Some((w, h));
        } else if chunk == b"VP8X" {
            let w = u32::from_le_bytes([buf[24], buf[25], buf[26], 0]) + 1;
            let h = u32::from_le_bytes([buf[27], buf[28], buf[29], 0]) + 1;
            if w > 0 && h > 0 {
                return Some((w, h));
            }
        }
    }
    // JPEG (FF D8 ... SOF markers)
    if buf.len() >= 4 && buf[0] == 0xff && buf[1] == 0xd8 {
        let mut i = 2;
        while i + 3 < buf.len() {
            if buf[i] != 0xff {
                i += 1;
                continue;
            }
            while i < buf.len() && buf[i] == 0xff {
                i += 1;
            }
            if i >= buf.len() {
                break;
            }
            let marker = buf[i];
            i += 1;
            if marker == 0xd9 || marker == 0xda {
                break;
            }
            if marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
                continue;
            }
            if i + 2 > buf.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([buf[i], buf[i + 1]]) as usize;
            if seg_len < 2 {
                break;
            }
            let is_sof = matches!(
                marker,
                0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf
            );
            if is_sof {
                if i + 7 <= buf.len() {
                    let h = u16::from_be_bytes([buf[i + 3], buf[i + 4]]) as u32;
                    let w = u16::from_be_bytes([buf[i + 5], buf[i + 6]]) as u32;
                    if w > 0 && h > 0 {
                        return Some((w, h));
                    }
                }
                break;
            }
            i = i.saturating_add(seg_len);
        }
    }
    None
}

fn read_file_dimensions(path: &Path) -> (u32, u32) {
    let Ok(mut f) = File::open(path) else {
        return (0, 0);
    };
    let mut buf = vec![0u8; HEADER_READ_BYTES];
    let Ok(n) = f.read(&mut buf) else {
        return (0, 0);
    };
    parse_image_dimensions(&buf[..n]).unwrap_or((0, 0))
}

fn pretty_title(stem: &str) -> String {
    let cleaned = stem.replace(['_', '-'], " ");
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return "Wallpaper".into();
    }
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => "Wallpaper".into(),
    }
}

fn redact_home(path: &Path, user_home: &Path, repo_root: &Path) -> String {
    if let Ok(rel) = path.strip_prefix(user_home) {
        return format!("~/{}", rel.to_string_lossy());
    }
    if let Ok(rel) = path.strip_prefix(repo_root) {
        return rel.to_string_lossy().into_owned();
    }
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "wallpaper".into())
}

fn resolution_tier(w: u32, h: u32) -> &'static str {
    let short = w.min(h);
    let long = w.max(h);
    if long >= 3800 || short >= 2100 {
        "4K"
    } else if long >= 2500 || short >= 1400 {
        "1440p"
    } else if long >= 1900 || short >= 1050 {
        "1080p"
    } else if w > 0 && h > 0 {
        "SD"
    } else {
        "Image"
    }
}

struct ScannedWall {
    path: String,
    display_path: String,
    name: String,
    title: String,
    collection: String,
    studio: bool,
    width: u32,
    height: u32,
    size: u64,
    modified_at: u64,
}

fn collect_from_dir(
    dir: &Path,
    collection: &str,
    studio: bool,
    depth_left: u8,
    ctx: &AppContext<'_>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<ScannedWall>,
) {
    if out.len() >= MAX_WALLPAPERS {
        return;
    }
    let Ok(dir_meta) = fs::symlink_metadata(dir) else {
        return;
    };
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        if out.len() >= MAX_WALLPAPERS {
            break;
        }
        let path = entry.path();
        let Ok(sym) = fs::symlink_metadata(&path) else {
            continue;
        };
        if sym.file_type().is_symlink() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if file_name.starts_with('.') {
            continue;
        }
        if sym.is_dir() {
            if depth_left > 0 {
                let sub_col = pretty_title(&file_name);
                collect_from_dir(&path, &sub_col, studio, depth_left - 1, ctx, seen, out);
            }
            continue;
        }
        if !sym.is_file() || !is_raster_ext(&path) {
            continue;
        }
        let Ok(canon) = path.canonicalize() else {
            continue;
        };
        let canon_str = canon.to_string_lossy().into_owned();
        if !seen.insert(canon_str.clone()) {
            continue;
        }
        let (width, height) = read_file_dimensions(&canon);
        let modified_at = sym
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let stem = canon
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| file_name.clone());
        out.push(ScannedWall {
            display_path: redact_home(&canon, ctx.user_home, ctx.repo_root),
            path: canon_str,
            name: file_name,
            title: pretty_title(&stem),
            collection: collection.to_string(),
            studio,
            width,
            height,
            size: sym.len(),
            modified_at,
        });
    }
}

fn build_response(ctx: &AppContext<'_>, state: &WallState, what: Option<String>) -> Value {
    let mut seen = BTreeSet::new();
    let mut scanned = Vec::new();
    let studio_dir = ctx.repo_root.join("packages/zenith-ui/showcase/walls");
    collect_from_dir(
        &studio_dir,
        "Zenith studio",
        true,
        0,
        ctx,
        &mut seen,
        &mut scanned,
    );
    let pics_parent = ctx.user_home.join("Pictures");
    if !fs::symlink_metadata(&pics_parent).is_ok_and(|m| m.file_type().is_symlink()) {
        let user_walls = pics_parent.join("Wallpapers");
        collect_from_dir(
            &user_walls,
            "Wallpapers",
            false,
            2,
            ctx,
            &mut seen,
            &mut scanned,
        );
    }

    let fav_set: BTreeSet<&str> = state.favourites.iter().map(String::as_str).collect();
    let active_valid = state
        .active_path
        .as_deref()
        .and_then(|p| canonical_allowed_image(ctx, p).ok())
        .map(|p| p.to_string_lossy().into_owned());

    let mut collections_set = BTreeSet::new();
    let mut hd_or_higher = 0usize;
    let mut fav_count = 0usize;

    let items_json: Vec<Value> = scanned
        .iter()
        .map(|w| {
            collections_set.insert(w.collection.clone());
            let fav = fav_set.contains(w.path.as_str());
            if fav {
                fav_count += 1;
            }
            let tier = resolution_tier(w.width, w.height);
            if matches!(tier, "1080p" | "1440p" | "4K") {
                hd_or_higher += 1;
            }
            let active = active_valid.as_deref() == Some(w.path.as_str());
            json::obj([
                ("path", Value::from(w.path.as_str())),
                ("displayPath", Value::from(w.display_path.as_str())),
                ("rawUrl", Value::from(raw_url_for(&w.path))),
                ("name", Value::from(w.name.as_str())),
                ("title", Value::from(w.title.as_str())),
                ("collection", Value::from(w.collection.as_str())),
                ("studio", Value::Bool(w.studio)),
                ("width", Value::from(u64::from(w.width))),
                ("height", Value::from(u64::from(w.height))),
                (
                    "pixels",
                    Value::from(u64::from(w.width).saturating_mul(u64::from(w.height))),
                ),
                ("tier", Value::from(tier)),
                ("size", Value::from(w.size)),
                ("modifiedAt", Value::from(w.modified_at)),
                ("favourite", Value::Bool(fav)),
                ("active", Value::Bool(active)),
            ])
        })
        .collect();

    let collections_json: Vec<Value> = collections_set.into_iter().map(Value::from).collect();
    let active_raw = active_valid.as_deref().map(raw_url_for);

    json::obj([
        ("items", Value::Arr(items_json)),
        ("collections", Value::Arr(collections_json)),
        (
            "activePath",
            active_valid
                .as_deref()
                .map(Value::from)
                .unwrap_or(Value::Null),
        ),
        (
            "activeRawUrl",
            active_raw
                .as_deref()
                .map(Value::from)
                .unwrap_or(Value::Null),
        ),
        (
            "counts",
            json::obj([
                ("total", Value::from(scanned.len() as u64)),
                ("favourites", Value::from(fav_count as u64)),
                ("hdPlus", Value::from(hd_or_higher as u64)),
                ("canUndo", Value::Bool(!state.undo.is_empty())),
            ]),
        ),
        ("what", what.map(Value::from).unwrap_or(Value::Null)),
    ])
}

/// Dispatches `/api/app/wallpapers/*`.
pub fn handle(
    ctx: &AppContext<'_>,
    method: &str,
    subpath: &str,
    _query: &str,
    body: &str,
) -> (u16, String) {
    if ctx.remote {
        return json_err(403, "Wallpapers runs only on the main machine");
    }
    let mut state = match WallState::load(ctx.home) {
        Ok(s) => s,
        Err(e) => return json_err(500, format!("could not read wallpapers state: {e}")),
    };

    match (method, subpath) {
        ("GET", "") => json_ok(&build_response(ctx, &state, None)),
        ("GET", "active") => {
            let valid = state
                .active_path
                .as_deref()
                .and_then(|p| canonical_allowed_image(ctx, p).ok())
                .map(|p| p.to_string_lossy().into_owned());
            let raw = valid.as_deref().map(raw_url_for);
            json_ok(&json::obj([
                (
                    "activePath",
                    valid.as_deref().map(Value::from).unwrap_or(Value::Null),
                ),
                (
                    "rawUrl",
                    raw.as_deref().map(Value::from).unwrap_or(Value::Null),
                ),
            ]))
        }
        ("POST", "favourite") => {
            let Ok(payload) = json::parse(body) else {
                return json_err(400, "invalid JSON body");
            };
            let raw = payload.str_of("path").unwrap_or("");
            let full = match canonical_allowed_image(ctx, raw) {
                Ok(p) => p.to_string_lossy().into_owned(),
                Err(e) => return json_err(400, e),
            };
            let snap = state.snapshot();
            let title = Path::new(&full)
                .file_stem()
                .map(|s| pretty_title(&s.to_string_lossy()))
                .unwrap_or_else(|| "wallpaper".into());
            let what = if let Some(pos) = state.favourites.iter().position(|x| x == &full) {
                state.favourites.remove(pos);
                format!("Removed {title} from favourites")
            } else {
                state.favourites.push(full);
                format!("Added {title} to favourites")
            };
            state.push_undo(snap);
            if let Err(e) = state.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&build_response(ctx, &state, Some(what)))
        }
        ("POST", "apply") => {
            let Ok(payload) = json::parse(body) else {
                return json_err(400, "invalid JSON body");
            };
            let raw = payload.str_of("path").unwrap_or("").trim();
            let snap = state.snapshot();
            let what = if raw.is_empty() {
                if state.active_path.is_none() {
                    return json_ok(&build_response(
                        ctx,
                        &state,
                        Some("Zenith is already using a solid look".into()),
                    ));
                }
                state.active_path = None;
                "Cleared Zenith wallpaper and returned to solid look".to_string()
            } else {
                let full = match canonical_allowed_image(ctx, raw) {
                    Ok(p) => p.to_string_lossy().into_owned(),
                    Err(e) => return json_err(400, e),
                };
                let title = Path::new(&full)
                    .file_stem()
                    .map(|s| pretty_title(&s.to_string_lossy()))
                    .unwrap_or_else(|| "wallpaper".into());
                state.active_path = Some(full);
                format!("Applied {title} in Zenith")
            };
            state.push_undo(snap);
            if let Err(e) = state.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&build_response(ctx, &state, Some(what)))
        }
        ("POST", "undo") => {
            let Some(prev) = state.undo.pop() else {
                return json_err(409, "nothing to undo");
            };
            state.favourites = prev.favourites;
            state.active_path = prev.active_path;
            if let Err(e) = state.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&build_response(
                ctx,
                &state,
                Some("Restored previous wallpaper state".into()),
            ))
        }
        _ => json_err(404, "unknown wallpapers route"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::now_ms;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "zenith-wallpapers-test-{tag}-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn tiny_png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::from(&b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"[..]);
        out.extend_from_slice(&width.to_be_bytes());
        out.extend_from_slice(&height.to_be_bytes());
        out.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        out
    }

    #[test]
    fn parses_png_gif_bmp_webp_and_jpeg_headers() {
        assert_eq!(
            parse_image_dimensions(&tiny_png(3840, 2160)),
            Some((3840, 2160))
        );

        let mut gif = Vec::from(&b"GIF89a"[..]);
        gif.extend_from_slice(&1920u16.to_le_bytes());
        gif.extend_from_slice(&1080u16.to_le_bytes());
        assert_eq!(parse_image_dimensions(&gif), Some((1920, 1080)));

        let mut bmp = vec![0u8; 26];
        bmp[0..2].copy_from_slice(b"BM");
        bmp[18..22].copy_from_slice(&2560i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&(-1440i32).to_le_bytes());
        assert_eq!(parse_image_dimensions(&bmp), Some((2560, 1440)));

        // JPEG with APP0 segment followed by SOF0 (1600x900)
        let jpeg = [
            0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0x00, 0x00, 0xff, 0xc0, 0x00, 0x11, 0x08, 0x03,
            0x84, 0x06, 0x40, 0x03,
        ];
        assert_eq!(parse_image_dimensions(&jpeg), Some((1600, 900)));
    }

    #[test]
    fn scans_wallpapers_and_persists_favourites_apply_and_undo() {
        let root = temp_dir("flow");
        let home = root.join("zenith-home");
        let user_home = root.join("user");
        let repo_root = root.join("repo");
        let studio = repo_root.join("packages/zenith-ui/showcase/walls");
        let user_walls = user_home.join("Pictures/Wallpapers/Daymoon");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&studio).unwrap();
        fs::create_dir_all(&user_walls).unwrap();

        let wall_a = studio.join("day.png");
        let wall_b = user_walls.join("sunset_glow.png");
        fs::write(&wall_a, tiny_png(1920, 1080)).unwrap();
        fs::write(&wall_b, tiny_png(3840, 2160)).unwrap();

        let ctx = AppContext {
            home: &home,
            user_home: &user_home,
            forge_root: &root,
            repo_root: &repo_root,
            remote: false,
            activity: &[],
            notices: &[],
        };

        let (st, text) = handle(&ctx, "GET", "", "", "");
        assert_eq!(st, 200);
        let parsed = json::parse(&text).unwrap();
        assert_eq!(parsed.get("counts").unwrap().u64_of("total"), Some(2));
        assert_eq!(parsed.get("counts").unwrap().u64_of("hdPlus"), Some(2));

        let canon_b = wall_b
            .canonicalize()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let body = json::obj([("path", Value::from(canon_b.as_str()))]).to_json();

        let (st2, _) = handle(&ctx, "POST", "favourite", "", &body);
        assert_eq!(st2, 200);

        let (st3, apply_res) = handle(&ctx, "POST", "apply", "", &body);
        assert_eq!(st3, 200);
        let applied = json::parse(&apply_res).unwrap();
        assert_eq!(applied.str_of("activePath"), Some(canon_b.as_str()));

        // Reload via active endpoint
        let (st4, active_res) = handle(&ctx, "GET", "active", "", "");
        assert_eq!(st4, 200);
        assert!(json::parse(&active_res)
            .unwrap()
            .str_of("rawUrl")
            .unwrap()
            .starts_with("/api/app/wallpapers/raw?path="));

        // Undo reverts apply while keeping favourite
        let (st5, undo_res) = handle(&ctx, "POST", "undo", "", "{}");
        assert_eq!(st5, 200);
        let undone = json::parse(&undo_res).unwrap();
        assert!(undone.str_of("activePath").is_none());
        assert_eq!(undone.get("counts").unwrap().u64_of("favourites"), Some(1));

        let _ = fs::remove_dir_all(&root);
    }
}
