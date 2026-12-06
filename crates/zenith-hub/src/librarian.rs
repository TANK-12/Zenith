//! Pure-Rust Librarian full-text search backend (`crates/zenith-hub/src/librarian.rs`).
//!
//! Splits Markdown and plain-text documents at `#` headings so search results open
//! directly at the matching section with 1-based line numbers. Searches Zenith's
//! own docs & unit READMEs, Studio Markdown notes (`$ZENITH_HOME/studio/notes`),
//! read-only Forge guides (`$FORGE_ROOT/docs` and `apps/*/README.md`), and optional
//! user-added folders under `$HOME` (`$ZENITH_HOME/apps/librarian/state.json`),
//! strictly refusing symlinks, hidden/secret directories, and out-of-source reads.

use crate::json::{self, Value};
use crate::util::{json_err, json_ok, parse_query, read_json_file, write_atomic};
use crate::AppContext;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_STATE_BYTES: u64 = 512 * 1024;
const MAX_FILE_BYTES: u64 = 192 * 1024;
const MAX_DOC_BYTES: u64 = 256 * 1024;
const MAX_FILES: usize = 320;
const MAX_HITS: usize = 50;
const MAX_UNDO: usize = 20;

const STOPWORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "for", "from", "how", "in", "is", "it", "of",
    "on", "or", "that", "the", "this", "to", "was", "what", "when", "where", "who", "why", "with",
];

const PROTECTED_SEGMENTS: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".secrets",
    ".git",
    ".venv",
    "venv",
    "node_modules",
    "target",
    "__pycache__",
    "keyrings",
    "signin",
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Bookmark {
    path: String,
    display_path: String,
    heading: String,
    line: usize,
}

#[derive(Clone, Debug, Default)]
struct LibSnapshot {
    folders: Vec<String>,
    bookmarks: Vec<Bookmark>,
}

#[derive(Clone, Debug, Default)]
struct LibState {
    folders: Vec<String>,
    bookmarks: Vec<Bookmark>,
    undo: Vec<LibSnapshot>,
}

impl LibState {
    fn state_path(home: &Path) -> PathBuf {
        home.join("apps").join("librarian").join("state.json")
    }

    fn load(home: &Path) -> Result<Self, String> {
        let path = Self::state_path(home);
        let Some(val) = read_json_file(&path, MAX_STATE_BYTES)? else {
            return Ok(Self::default());
        };
        let folders = Self::parse_folders(val.get("folders"));
        let bookmarks = Self::parse_bookmarks(val.get("bookmarks"));
        let undo = val
            .get("undo")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .take(MAX_UNDO)
                    .map(|u| LibSnapshot {
                        folders: Self::parse_folders(u.get("folders")),
                        bookmarks: Self::parse_bookmarks(u.get("bookmarks")),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Self {
            folders,
            bookmarks,
            undo,
        })
    }

    fn parse_folders(v: Option<&Value>) -> Vec<String> {
        v.and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn parse_bookmarks(v: Option<&Value>) -> Vec<Bookmark> {
        v.and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|b| {
                        let path = b.str_of("path")?.to_string();
                        if path.is_empty() {
                            return None;
                        }
                        let display_path = b.str_of("displayPath").unwrap_or(&path).to_string();
                        let heading = b.str_of("heading").unwrap_or("Document").to_string();
                        let line = b.u64_of("line").unwrap_or(1).max(1) as usize;
                        Some(Bookmark {
                            path,
                            display_path,
                            heading,
                            line,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn bookmark_json(b: &Bookmark) -> Value {
        json::obj([
            ("path", Value::from(b.path.as_str())),
            ("displayPath", Value::from(b.display_path.as_str())),
            ("heading", Value::from(b.heading.as_str())),
            ("line", Value::from(b.line as u64)),
        ])
    }

    fn save(&self, home: &Path) -> Result<(), String> {
        let path = Self::state_path(home);
        let undo_json: Vec<Value> = self
            .undo
            .iter()
            .map(|u| {
                json::obj([
                    (
                        "folders",
                        Value::Arr(u.folders.iter().cloned().map(Value::from).collect()),
                    ),
                    (
                        "bookmarks",
                        Value::Arr(u.bookmarks.iter().map(Self::bookmark_json).collect()),
                    ),
                ])
            })
            .collect();
        let doc = json::obj([
            (
                "folders",
                Value::Arr(self.folders.iter().cloned().map(Value::from).collect()),
            ),
            (
                "bookmarks",
                Value::Arr(self.bookmarks.iter().map(Self::bookmark_json).collect()),
            ),
            ("undo", Value::Arr(undo_json)),
        ]);
        write_atomic(&path, doc.to_json().as_bytes())
    }

    fn snapshot(&self) -> LibSnapshot {
        LibSnapshot {
            folders: self.folders.clone(),
            bookmarks: self.bookmarks.clone(),
        }
    }

    fn push_undo(&mut self, snap: LibSnapshot) {
        if self.undo.len() >= MAX_UNDO {
            self.undo.remove(0);
        }
        self.undo.push(snap);
    }
}

/// One heading-delimited section of a Markdown or plain-text file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionChunk {
    /// Section heading text without leading `#` markers.
    pub heading: String,
    /// Markdown heading depth (`1..=4`).
    pub level: u8,
    /// 1-based starting line number in the file.
    pub start_line: usize,
    /// 1-based inclusive ending line number in the file.
    pub end_line: usize,
    /// Raw Markdown body of the section.
    pub body: String,
}

/// Splits Markdown/text into sections at `#`..`####` headings (outside fenced code blocks).
pub fn chunk_markdown(text: &str, fallback_title: &str) -> Vec<SectionChunk> {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return Vec::new();
    }
    let mut chunks = Vec::new();
    let mut cur_heading = fallback_title.to_string();
    let mut cur_level = 1u8;
    let mut cur_start = 1usize;
    let mut cur_lines: Vec<&str> = Vec::new();
    let mut in_fence = false;

    for (idx, &raw_line) in lines.iter().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            cur_lines.push(raw_line);
            continue;
        }
        if !in_fence && trimmed.starts_with('#') {
            let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
            if (1..=4).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
                let title = trimmed[hashes..].trim().trim_end_matches('#').trim();
                if !title.is_empty() {
                    if !cur_lines.is_empty() && cur_lines.iter().any(|l| !l.trim().is_empty()) {
                        chunks.push(SectionChunk {
                            heading: cur_heading,
                            level: cur_level,
                            start_line: cur_start,
                            end_line: line_no.saturating_sub(1).max(cur_start),
                            body: cur_lines.join("\n"),
                        });
                    }
                    cur_heading = title.to_string();
                    cur_level = hashes as u8;
                    cur_start = line_no;
                    cur_lines.clear();
                    cur_lines.push(raw_line);
                    continue;
                }
            }
        }
        cur_lines.push(raw_line);
    }

    if !cur_lines.is_empty() && cur_lines.iter().any(|l| !l.trim().is_empty()) {
        chunks.push(SectionChunk {
            heading: cur_heading,
            level: cur_level,
            start_line: cur_start,
            end_line: lines.len().max(cur_start),
            body: cur_lines.join("\n"),
        });
    }
    chunks
}

/// One parsed search token from a Librarian query string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryToken {
    /// Quoted multi-word phrase (`"exact words"`).
    Phrase(String),
    /// Prefix wildcard (`revers*`).
    Prefix(String),
    /// Whole-word token (`undo`).
    Word(String),
}

/// Parses a search string into `"quoted phrases"`, `prefix*` wildcards and plain words.
pub fn parse_search_query(q: &str) -> Vec<QueryToken> {
    let mut raw_tokens = Vec::new();
    let mut chars = q.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch == '"' {
            chars.next();
            let mut phrase = String::new();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                phrase.push(c);
            }
            let clean = phrase.trim().to_lowercase();
            if !clean.is_empty() {
                raw_tokens.push((true, clean));
            }
        } else {
            let mut word = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() || c == '"' {
                    break;
                }
                word.push(c);
                chars.next();
            }
            let clean = word
                .trim_matches(|c: char| !c.is_alphanumeric() && c != '*' && c != '-' && c != '_')
                .to_lowercase();
            if !clean.is_empty() {
                raw_tokens.push((false, clean));
            }
        }
    }

    let non_stop: Vec<(bool, String)> = raw_tokens
        .iter()
        .filter(|(is_phrase, w)| *is_phrase || !STOPWORDS.contains(&w.as_str()))
        .cloned()
        .collect();
    let chosen = if non_stop.is_empty() {
        raw_tokens
    } else {
        non_stop
    };

    chosen
        .into_iter()
        .filter_map(|(is_phrase, text)| {
            if is_phrase {
                Some(QueryToken::Phrase(text))
            } else if let Some(stem) = text.strip_suffix('*') {
                if stem.is_empty() {
                    None
                } else {
                    Some(QueryToken::Prefix(stem.to_string()))
                }
            } else {
                Some(QueryToken::Word(text))
            }
        })
        .collect()
}

fn token_matches(tok: &QueryToken, lower_text: &str) -> usize {
    match tok {
        QueryToken::Phrase(p) => lower_text.matches(p.as_str()).count(),
        QueryToken::Prefix(pref) => lower_text
            .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
            .filter(|w| w.starts_with(pref.as_str()))
            .count(),
        QueryToken::Word(w) => lower_text
            .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
            .filter(|cand| *cand == w.as_str())
            .count(),
    }
}

fn has_protected_component(path: &Path, root: Option<&Path>) -> bool {
    let rel = root.and_then(|r| path.strip_prefix(r).ok()).unwrap_or(path);
    for comp in rel.components() {
        if let Component::Normal(os) = comp {
            let s = os.to_string_lossy();
            if s.starts_with('.')
                || PROTECTED_SEGMENTS
                    .iter()
                    .any(|&p| p.eq_ignore_ascii_case(&s))
            {
                return true;
            }
        }
    }
    false
}

fn is_doc_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "md" | "txt"))
}

fn redact_display_path(path: &Path, ctx: &AppContext<'_>) -> String {
    if let Ok(rel) = path.strip_prefix(ctx.repo_root) {
        return format!("zenith/{}", rel.to_string_lossy());
    }
    if let Ok(rel) = path.strip_prefix(ctx.home) {
        return format!("$ZENITH_HOME/{}", rel.to_string_lossy());
    }
    if let Ok(rel) = path.strip_prefix(ctx.forge_root) {
        return format!("forge/{}", rel.to_string_lossy());
    }
    if let Ok(rel) = path.strip_prefix(ctx.user_home) {
        return format!("~/{}", rel.to_string_lossy());
    }
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document.md".into())
}

struct IndexedFile {
    path: PathBuf,
    canon: String,
    display_path: String,
    title: String,
    source: &'static str,
    modified_at: u64,
}

fn add_single_doc(
    path: &Path,
    source: &'static str,
    ctx: &AppContext<'_>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<IndexedFile>,
) {
    if out.len() >= MAX_FILES || !is_doc_ext(path) {
        return;
    }
    let Ok(sym) = fs::symlink_metadata(path) else {
        return;
    };
    if sym.file_type().is_symlink() || !sym.is_file() || sym.len() > MAX_FILE_BYTES {
        return;
    }
    let Ok(canon) = path.canonicalize() else {
        return;
    };
    let canon_str = canon.to_string_lossy().into_owned();
    if !seen.insert(canon_str.clone()) {
        return;
    }
    let modified_at = sym
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let title = doc_title_for(&canon);
    out.push(IndexedFile {
        display_path: redact_display_path(&canon, ctx),
        path: canon,
        canon: canon_str,
        title,
        source,
        modified_at,
    });
}

fn doc_title_for(path: &Path) -> String {
    let fname = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Document".into());
    if fname.eq_ignore_ascii_case("README.md") || fname.eq_ignore_ascii_case("DESIGN.md") {
        if let Some(parent) = path.parent().and_then(|p| p.file_name()) {
            return format!("{}/{}", parent.to_string_lossy(), fname);
        }
    }
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or(fname)
}

fn walk_docs(
    dir: &Path,
    root: &Path,
    source: &'static str,
    depth_left: u8,
    ctx: &AppContext<'_>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<IndexedFile>,
) {
    if out.len() >= MAX_FILES {
        return;
    }
    let Ok(sym_dir) = fs::symlink_metadata(dir) else {
        return;
    };
    if sym_dir.file_type().is_symlink() || !sym_dir.is_dir() {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        if out.len() >= MAX_FILES {
            break;
        }
        let p = entry.path();
        if has_protected_component(&p, Some(root)) {
            continue;
        }
        let Ok(sym) = fs::symlink_metadata(&p) else {
            continue;
        };
        if sym.file_type().is_symlink() {
            continue;
        }
        if sym.is_dir() {
            if depth_left > 0 {
                walk_docs(&p, root, source, depth_left - 1, ctx, seen, out);
            }
        } else if sym.is_file() {
            add_single_doc(&p, source, ctx, seen, out);
        }
    }
}

fn collect_all_files(ctx: &AppContext<'_>, state: &LibState) -> Vec<IndexedFile> {
    let mut seen = BTreeSet::new();
    let mut files = Vec::new();

    // 1. Zenith repository docs & unit READMEs
    for top in ["README.md", "INDEX.md", "AGENTS.md"] {
        add_single_doc(
            &ctx.repo_root.join(top),
            "zenith",
            ctx,
            &mut seen,
            &mut files,
        );
    }
    let z_docs = ctx.repo_root.join("docs");
    walk_docs(&z_docs, &z_docs, "zenith", 3, ctx, &mut seen, &mut files);
    for group in ["crates", "packages", "tools"] {
        let base = ctx.repo_root.join(group);
        walk_docs(&base, &base, "zenith", 2, ctx, &mut seen, &mut files);
    }

    // 2. Studio Markdown notes ($ZENITH_HOME/studio/notes)
    let studio_notes = ctx.home.join("studio").join("notes");
    walk_docs(
        &studio_notes,
        &studio_notes,
        "studio",
        2,
        ctx,
        &mut seen,
        &mut files,
    );

    // 3. Forge read-only docs & app READMEs
    add_single_doc(
        &ctx.forge_root.join("README.md"),
        "forge",
        ctx,
        &mut seen,
        &mut files,
    );
    let f_docs = ctx.forge_root.join("docs");
    walk_docs(&f_docs, &f_docs, "forge", 3, ctx, &mut seen, &mut files);
    let f_apps = ctx.forge_root.join("apps");
    if let Ok(rd) = fs::read_dir(&f_apps) {
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            if files.len() >= MAX_FILES {
                break;
            }
            let p = entry.path();
            if fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
                add_single_doc(&p.join("README.md"), "forge", ctx, &mut seen, &mut files);
            }
        }
    }

    // 4. User-added custom folders
    for folder in &state.folders {
        let dir = PathBuf::from(folder);
        if validate_user_folder(ctx, &dir).is_ok() {
            walk_docs(&dir, &dir, "folders", 2, ctx, &mut seen, &mut files);
        }
    }

    files
}

fn validate_user_folder(ctx: &AppContext<'_>, candidate: &Path) -> Result<PathBuf, String> {
    let sym = fs::symlink_metadata(candidate).map_err(|_| "folder does not exist")?;
    if sym.file_type().is_symlink() {
        return Err("refusing symbolic link folder".into());
    }
    if !sym.is_dir() {
        return Err("path is not a directory".into());
    }
    let home_canon = ctx
        .user_home
        .canonicalize()
        .map_err(|_| "could not resolve home folder")?;
    let full = candidate
        .canonicalize()
        .map_err(|_| "could not resolve folder")?;
    if !full.starts_with(&home_canon) {
        return Err("custom folders must live inside your home directory".into());
    }
    if full == home_canon {
        return Err(
            "choose a specific folder such as ~/Documents rather than your whole home folder"
                .into(),
        );
    }
    if has_protected_component(&full, Some(&home_canon)) {
        return Err("refusing hidden or protected folder".into());
    }
    Ok(full)
}

fn expand_tilde(raw: &str, user_home: &Path) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/") {
        user_home.join(rest)
    } else {
        PathBuf::from(trimmed)
    }
}

fn best_match_line_and_snippet(chunk: &SectionChunk, tokens: &[QueryToken]) -> (usize, String) {
    let lines: Vec<&str> = chunk.body.lines().collect();
    let mut hit_idx = 0usize;
    let mut best_line_hits = 0usize;
    for (idx, &line) in lines.iter().enumerate() {
        let lower = line.to_lowercase();
        let count: usize = tokens.iter().map(|t| token_matches(t, &lower)).sum();
        if count > best_line_hits {
            best_line_hits = count;
            hit_idx = idx;
        }
    }
    let abs_line = chunk.start_line + hit_idx;
    let start = hit_idx.saturating_sub(1);
    let end = (hit_idx + 3).min(lines.len());
    let mut snippet = lines[start..end]
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    if snippet.chars().count() > 220 {
        snippet = snippet.chars().take(220).collect::<String>() + "…";
    }
    (abs_line, snippet)
}

struct HitCandidate {
    score: u64,
    matched_terms: usize,
    source: &'static str,
    path: String,
    display_path: String,
    title: String,
    heading: String,
    line: usize,
    start_line: usize,
    end_line: usize,
    snippet: String,
    modified_at: u64,
}

fn run_search(
    files: &[IndexedFile],
    query_str: &str,
    source_filter: &str,
    sort_by: &str,
) -> (Vec<Value>, bool) {
    let filtered_files: Vec<&IndexedFile> = files
        .iter()
        .filter(|f| source_filter.is_empty() || source_filter == "all" || f.source == source_filter)
        .collect();

    // When query is empty, return the most useful overview sections so the page opens populated!
    if query_str.trim().is_empty() {
        let mut recent: Vec<&IndexedFile> = filtered_files;
        if sort_by == "newest" {
            recent.sort_by_key(|a| std::cmp::Reverse(a.modified_at));
        }
        let mut out = Vec::new();
        for f in recent.into_iter().take(24) {
            let Ok(text) = fs::read_to_string(&f.path) else {
                continue;
            };
            let chunks = chunk_markdown(&text, &f.title);
            if let Some(first) = chunks.first() {
                let (_, snippet) = best_match_line_and_snippet(first, &[]);
                out.push(json::obj([
                    ("source", Value::from(f.source)),
                    ("path", Value::from(f.canon.as_str())),
                    ("displayPath", Value::from(f.display_path.as_str())),
                    ("title", Value::from(f.title.as_str())),
                    ("heading", Value::from(first.heading.as_str())),
                    ("line", Value::from(first.start_line as u64)),
                    ("startLine", Value::from(first.start_line as u64)),
                    ("endLine", Value::from(first.end_line as u64)),
                    ("snippet", Value::from(snippet)),
                    ("score", Value::from(1u64)),
                    ("modifiedAt", Value::from(f.modified_at)),
                ]));
            }
        }
        return (out, false);
    }

    let tokens = parse_search_query(query_str);
    if tokens.is_empty() {
        return (Vec::new(), false);
    }

    let mut strict_hits = Vec::new();
    let mut partial_hits = Vec::new();

    for f in filtered_files {
        let Ok(text) = fs::read_to_string(&f.path) else {
            continue;
        };
        let title_lower = f.title.to_lowercase();
        for chunk in chunk_markdown(&text, &f.title) {
            let heading_lower = chunk.heading.to_lowercase();
            let body_lower = chunk.body.to_lowercase();
            let mut matched_terms = 0usize;
            let mut score = 0u64;

            for tok in &tokens {
                let h_cnt = token_matches(tok, &heading_lower);
                let t_cnt = token_matches(tok, &title_lower);
                let b_cnt = token_matches(tok, &body_lower);
                if h_cnt + t_cnt + b_cnt > 0 {
                    matched_terms += 1;
                    let phrase_bonus = if matches!(tok, QueryToken::Phrase(_)) {
                        25u64
                    } else {
                        0u64
                    };
                    score += phrase_bonus
                        + (h_cnt.min(3) as u64) * 18
                        + (t_cnt.min(2) as u64) * 12
                        + (b_cnt.min(8) as u64) * 3;
                }
            }

            if matched_terms == 0 {
                continue;
            }
            let (hit_line, snippet) = best_match_line_and_snippet(&chunk, &tokens);
            let cand = HitCandidate {
                score,
                matched_terms,
                source: f.source,
                path: f.canon.clone(),
                display_path: f.display_path.clone(),
                title: f.title.clone(),
                heading: chunk.heading,
                line: hit_line,
                start_line: chunk.start_line,
                end_line: chunk.end_line,
                snippet,
                modified_at: f.modified_at,
            };
            if matched_terms == tokens.len() {
                strict_hits.push(cand);
            } else {
                partial_hits.push(cand);
            }
        }
    }

    let fallback = strict_hits.is_empty() && !partial_hits.is_empty();
    let mut chosen = if fallback { partial_hits } else { strict_hits };
    if sort_by == "newest" {
        chosen.sort_by(|a, b| {
            b.modified_at
                .cmp(&a.modified_at)
                .then_with(|| b.score.cmp(&a.score))
        });
    } else {
        chosen.sort_by(|a, b| {
            b.matched_terms
                .cmp(&a.matched_terms)
                .then_with(|| b.score.cmp(&a.score))
                .then_with(|| b.modified_at.cmp(&a.modified_at))
        });
    }

    let hits_json = chosen
        .into_iter()
        .take(MAX_HITS)
        .map(|h| {
            json::obj([
                ("source", Value::from(h.source)),
                ("path", Value::from(h.path)),
                ("displayPath", Value::from(h.display_path)),
                ("title", Value::from(h.title)),
                ("heading", Value::from(h.heading)),
                ("line", Value::from(h.line as u64)),
                ("startLine", Value::from(h.start_line as u64)),
                ("endLine", Value::from(h.end_line as u64)),
                ("snippet", Value::from(h.snippet)),
                ("score", Value::from(h.score)),
                ("modifiedAt", Value::from(h.modified_at)),
            ])
        })
        .collect();
    (hits_json, fallback)
}

fn build_overview(
    ctx: &AppContext<'_>,
    state: &LibState,
    query_str: &str,
    source_filter: &str,
    sort_by: &str,
    what: Option<String>,
) -> Value {
    let files = collect_all_files(ctx, state);
    let mut c_zenith = 0u64;
    let mut c_studio = 0u64;
    let mut c_forge = 0u64;
    let mut c_folders = 0u64;
    for f in &files {
        match f.source {
            "zenith" => c_zenith += 1,
            "studio" => c_studio += 1,
            "forge" => c_forge += 1,
            "folders" => c_folders += 1,
            _ => {}
        }
    }

    let (hits, fallback) = run_search(&files, query_str, source_filter, sort_by);
    let folders_json: Vec<Value> = state
        .folders
        .iter()
        .map(|f| {
            let p = PathBuf::from(f);
            json::obj([
                ("path", Value::from(f.as_str())),
                ("displayPath", Value::from(redact_display_path(&p, ctx))),
            ])
        })
        .collect();
    let bookmarks_json: Vec<Value> = state
        .bookmarks
        .iter()
        .map(LibState::bookmark_json)
        .collect();

    json::obj([
        ("query", Value::from(query_str)),
        ("source", Value::from(source_filter)),
        ("sortBy", Value::from(sort_by)),
        ("fallback", Value::Bool(fallback)),
        ("hits", Value::Arr(hits)),
        ("folders", Value::Arr(folders_json)),
        ("bookmarks", Value::Arr(bookmarks_json)),
        (
            "counts",
            json::obj([
                ("totalFiles", Value::from(files.len() as u64)),
                ("zenith", Value::from(c_zenith)),
                ("studio", Value::from(c_studio)),
                ("forge", Value::from(c_forge)),
                ("folders", Value::from(c_folders)),
                ("bookmarks", Value::from(state.bookmarks.len() as u64)),
                ("canUndo", Value::Bool(!state.undo.is_empty())),
            ]),
        ),
        ("what", what.map(Value::from).unwrap_or(Value::Null)),
    ])
}

fn read_owned_doc(
    ctx: &AppContext<'_>,
    state: &LibState,
    raw_path: &str,
    focus_line: usize,
) -> Result<Value, (u16, String)> {
    if raw_path.trim().is_empty() {
        return Err(json_err(400, "missing path parameter"));
    }
    let candidate = PathBuf::from(raw_path.trim());
    if !candidate.is_absolute() {
        return Err(json_err(400, "document path must be absolute"));
    }
    let sym = fs::symlink_metadata(&candidate).map_err(|_| json_err(404, "document not found"))?;
    if sym.file_type().is_symlink() {
        return Err(json_err(403, "refusing symbolic link document"));
    }
    if !sym.is_file() || !is_doc_ext(&candidate) {
        return Err(json_err(
            403,
            "only indexed Markdown and text documents may be read",
        ));
    }
    if sym.len() > MAX_DOC_BYTES {
        return Err(json_err(413, "document exceeds reader size limit"));
    }
    let canon = candidate
        .canonicalize()
        .map_err(|_| json_err(404, "document not found"))?;
    let canon_str = canon.to_string_lossy().into_owned();

    // Strictly verify the document is owned by one of Librarian's indexed sources!
    let files = collect_all_files(ctx, state);
    let Some(owned) = files.iter().find(|f| f.canon == canon_str) else {
        return Err(json_err(
            403,
            "document is outside Librarian's indexed sources",
        ));
    };

    let text = fs::read_to_string(&canon)
        .map_err(|e| json_err(500, format!("could not read document: {e}")))?;
    let sections: Vec<Value> = chunk_markdown(&text, &owned.title)
        .into_iter()
        .map(|s| {
            json::obj([
                ("heading", Value::from(s.heading)),
                ("level", Value::from(u64::from(s.level))),
                ("startLine", Value::from(s.start_line as u64)),
                ("endLine", Value::from(s.end_line as u64)),
                ("body", Value::from(s.body)),
            ])
        })
        .collect();

    Ok(json::obj([
        ("path", Value::from(owned.canon.as_str())),
        ("displayPath", Value::from(owned.display_path.as_str())),
        ("title", Value::from(owned.title.as_str())),
        ("source", Value::from(owned.source)),
        ("focusLine", Value::from(focus_line.max(1) as u64)),
        ("sections", Value::Arr(sections)),
    ]))
}

/// Dispatches `/api/app/librarian/*`.
pub fn handle(
    ctx: &AppContext<'_>,
    method: &str,
    subpath: &str,
    query: &str,
    body: &str,
) -> (u16, String) {
    if ctx.remote {
        return json_err(403, "Librarian runs only on the main machine");
    }
    let mut state = match LibState::load(ctx.home) {
        Ok(s) => s,
        Err(e) => return json_err(500, format!("could not read librarian state: {e}")),
    };
    let params = parse_query(query);
    let q_str = params.get("q").map(String::as_str).unwrap_or("");
    let source = params.get("source").map(String::as_str).unwrap_or("all");
    let sort_by = params.get("sort").map(String::as_str).unwrap_or("best");

    match (method, subpath) {
        ("GET", "" | "search") => {
            json_ok(&build_overview(ctx, &state, q_str, source, sort_by, None))
        }
        ("GET", "doc") => {
            let path = params.get("path").map(String::as_str).unwrap_or("");
            let line = params
                .get("line")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(1);
            match read_owned_doc(ctx, &state, path, line) {
                Ok(doc) => json_ok(&doc),
                Err(err) => err,
            }
        }
        ("POST", "bookmark") => {
            let Ok(payload) = json::parse(body) else {
                return json_err(400, "invalid JSON body");
            };
            let raw_path = payload.str_of("path").unwrap_or("").trim();
            let line = payload.u64_of("line").unwrap_or(1).max(1) as usize;
            let heading = payload.str_of("heading").unwrap_or("Section").trim();
            if raw_path.is_empty() {
                return json_err(400, "missing bookmark path");
            }
            let files = collect_all_files(ctx, &state);
            let Some(owned) = files.iter().find(|f| f.canon == raw_path) else {
                return json_err(403, "cannot bookmark a file outside indexed sources");
            };
            let snap = state.snapshot();
            let what = if let Some(pos) = state
                .bookmarks
                .iter()
                .position(|b| b.path == owned.canon && b.line == line)
            {
                state.bookmarks.remove(pos);
                format!("Removed bookmark for {}", owned.title)
            } else {
                state.bookmarks.insert(
                    0,
                    Bookmark {
                        path: owned.canon.clone(),
                        display_path: owned.display_path.clone(),
                        heading: if heading.is_empty() {
                            owned.title.clone()
                        } else {
                            heading.to_string()
                        },
                        line,
                    },
                );
                format!("Saved bookmark {}:{}", owned.display_path, line)
            };
            state.push_undo(snap);
            if let Err(e) = state.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&build_overview(
                ctx,
                &state,
                q_str,
                source,
                sort_by,
                Some(what),
            ))
        }
        ("POST", "folders/add") => {
            let Ok(payload) = json::parse(body) else {
                return json_err(400, "invalid JSON body");
            };
            let raw = payload.str_of("path").unwrap_or("").trim();
            if raw.is_empty() {
                return json_err(400, "enter a folder path inside ~");
            }
            let expanded = expand_tilde(raw, ctx.user_home);
            let full = match validate_user_folder(ctx, &expanded) {
                Ok(p) => p,
                Err(e) => return json_err(400, e),
            };
            let full_str = full.to_string_lossy().into_owned();
            if state.folders.iter().any(|x| x == &full_str) {
                return json_err(409, "that folder is already indexed");
            }
            let disp = redact_display_path(&full, ctx);
            let snap = state.snapshot();
            state.folders.push(full_str);
            state.push_undo(snap);
            if let Err(e) = state.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&build_overview(
                ctx,
                &state,
                q_str,
                source,
                sort_by,
                Some(format!("Added folder {disp}")),
            ))
        }
        ("POST", "folders/remove") => {
            let Ok(payload) = json::parse(body) else {
                return json_err(400, "invalid JSON body");
            };
            let raw = payload.str_of("path").unwrap_or("").trim();
            let Some(pos) = state.folders.iter().position(|x| x == raw) else {
                return json_err(404, "folder not in list");
            };
            let snap = state.snapshot();
            let removed = state.folders.remove(pos);
            let disp = redact_display_path(Path::new(&removed), ctx);
            state.push_undo(snap);
            if let Err(e) = state.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&build_overview(
                ctx,
                &state,
                q_str,
                source,
                sort_by,
                Some(format!("Removed folder {disp}")),
            ))
        }
        ("POST", "undo") => {
            let Some(prev) = state.undo.pop() else {
                return json_err(409, "nothing to undo");
            };
            state.folders = prev.folders;
            state.bookmarks = prev.bookmarks;
            if let Err(e) = state.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&build_overview(
                ctx,
                &state,
                q_str,
                source,
                sort_by,
                Some("Undid last Librarian change".into()),
            ))
        }
        _ => json_err(404, "unknown librarian route"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::now_ms;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "zenith-librarian-test-{tag}-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn chunks_markdown_at_headings_ignoring_fenced_blocks() {
        let md = "# Intro\nWelcome to Zenith.\n```sh\n# comment inside code\necho hi\n```\n## Undo Store\nAppend-only journal.\n";
        let chunks = chunk_markdown(md, "README");
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].heading, "Intro");
        assert_eq!(chunks[0].start_line, 1);
        assert_eq!(chunks[0].end_line, 6);
        assert_eq!(chunks[1].heading, "Undo Store");
        assert_eq!(chunks[1].start_line, 7);
    }

    #[test]
    fn searches_phrases_prefixes_fallback_and_enforces_source_ownership() {
        let root = temp_dir("search");
        let home = root.join("zenith-home");
        let user_home = root.join("user");
        let repo_root = root.join("repo");
        let forge_root = root.join("forge");
        fs::create_dir_all(home.join("studio/notes")).unwrap();
        fs::create_dir_all(repo_root.join("docs")).unwrap();
        fs::create_dir_all(forge_root.join("docs")).unwrap();
        fs::create_dir_all(user_home.join("Notes")).unwrap();
        fs::create_dir_all(user_home.join(".secrets")).unwrap();

        let creed = repo_root.join("docs/CREED.md");
        fs::write(
            &creed,
            "# Creed\nCalm software.\n## Reversible Changes\nEvery setting uses the \"undo journal\" cleanly.\n",
        )
        .unwrap();
        fs::write(
            home.join("studio/notes/ideas.md"),
            "# Weekend Ideas\nBuild declarative hub launcher.\n",
        )
        .unwrap();
        let outside = user_home.join("outside.md");
        fs::write(&outside, "# Secret\nShould not open.\n").unwrap();
        fs::write(user_home.join(".secrets/key.md"), "top secret").unwrap();

        let ctx = AppContext {
            home: &home,
            user_home: &user_home,
            forge_root: &forge_root,
            repo_root: &repo_root,
            remote: false,
            activity: &[],
            notices: &[],
        };

        // Phrase + prefix search hits Reversible Changes at line 3+
        let (st, res) = handle(&ctx, "GET", "search", "q=%22undo+journal%22+revers*", "");
        assert_eq!(st, 200);
        let parsed = json::parse(&res).unwrap();
        assert_eq!(parsed.bool_of("fallback"), Some(false));
        let hits = parsed.get("hits").and_then(Value::as_array).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].str_of("heading"), Some("Reversible Changes"));

        // Fallback triggers when only one word matches
        let (_, fb_res) = handle(&ctx, "GET", "search", "q=declarative+nonexistentword", "");
        let fb_val = json::parse(&fb_res).unwrap();
        assert_eq!(fb_val.bool_of("fallback"), Some(true));
        assert_eq!(
            fb_val.get("hits").and_then(Value::as_array).unwrap().len(),
            1
        );

        // Source-ownership guard refuses reading unindexed `outside.md`
        let outside_canon = outside
            .canonicalize()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let (doc_st, _) = handle(
            &ctx,
            "GET",
            "doc",
            &format!("path={outside_canon}&line=1"),
            "",
        );
        assert_eq!(doc_st, 403);

        // Protected `.secrets` folder is refused when adding custom folders
        let (sec_st, _) = handle(&ctx, "POST", "folders/add", "", r#"{"path":"~/.secrets"}"#);
        assert_eq!(sec_st, 400);

        // Valid `~/Notes` folder adds cleanly and can be undone
        let (add_st, _) = handle(&ctx, "POST", "folders/add", "", r#"{"path":"~/Notes"}"#);
        assert_eq!(add_st, 200);
        let (undo_st, undo_body) = handle(&ctx, "POST", "undo", "", "{}");
        assert_eq!(undo_st, 200);
        assert_eq!(
            json::parse(&undo_body)
                .unwrap()
                .get("folders")
                .and_then(Value::as_array)
                .unwrap()
                .len(),
            0
        );

        let _ = fs::remove_dir_all(&root);
    }
}
