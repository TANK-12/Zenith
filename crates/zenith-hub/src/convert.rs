//! Native Rust Convert app (`convert`): re-saves local files in another format
//! into `~/Downloads/Converted` without overwriting existing files, combining
//! pure-stdlib Rust converters (CSV, JSON, Markdown, HTML, plain text, PDF 1.4)
//! with optional local tools (`ffmpeg`, `magick`, `pdftotext`) and one-move undo.

use crate::json::{self, Value};
use crate::util::{json_err, json_ok, next_id, now_ms, read_json_file, write_atomic};
use crate::AppContext;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const MAX_STATE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PURE_INPUT_BYTES: u64 = 16 * 1024 * 1024;
const MAX_MEDIA_INPUT_BYTES: u64 = 250 * 1024 * 1024;
const MAX_JOBS: usize = 150;
const MAX_UNDO: usize = 25;
const SUBPROCESS_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Clone, Debug)]
struct JobRecord {
    id: String,
    source_path: String,
    source_name: String,
    output_path: String,
    output_name: String,
    from_ext: String,
    to_format: String,
    engine: String,
    bytes_in: u64,
    bytes_out: u64,
    created_at: u64,
}

impl JobRecord {
    fn to_json(&self) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("sourcePath", Value::from(self.source_path.as_str())),
            ("sourceName", Value::from(self.source_name.as_str())),
            ("outputPath", Value::from(self.output_path.as_str())),
            ("outputName", Value::from(self.output_name.as_str())),
            ("fromExt", Value::from(self.from_ext.as_str())),
            ("toFormat", Value::from(self.to_format.as_str())),
            ("engine", Value::from(self.engine.as_str())),
            ("bytesIn", Value::from(self.bytes_in)),
            ("bytesOut", Value::from(self.bytes_out)),
            ("createdAt", Value::from(self.created_at)),
        ])
    }

    fn from_json(v: &Value) -> Option<Self> {
        Some(Self {
            id: v.str_of("id")?.to_string(),
            source_path: v.str_of("sourcePath")?.to_string(),
            source_name: v.str_of("sourceName")?.to_string(),
            output_path: v.str_of("outputPath")?.to_string(),
            output_name: v.str_of("outputName")?.to_string(),
            from_ext: v.str_of("fromExt").unwrap_or("").to_string(),
            to_format: v.str_of("toFormat")?.to_string(),
            engine: v.str_of("engine").unwrap_or("rust").to_string(),
            bytes_in: v.u64_of("bytesIn").unwrap_or(0),
            bytes_out: v.u64_of("bytesOut").unwrap_or(0),
            created_at: v.u64_of("createdAt").unwrap_or(0),
        })
    }
}

#[derive(Clone, Debug)]
struct UndoEntry {
    what: String,
    jobs: Vec<JobRecord>,
    created_file: Option<String>,
    trashed_file: Option<String>,
}

impl UndoEntry {
    fn to_json(&self) -> Value {
        json::obj([
            ("what", Value::from(self.what.as_str())),
            (
                "jobs",
                Value::Arr(self.jobs.iter().map(JobRecord::to_json).collect()),
            ),
            (
                "createdFile",
                match &self.created_file {
                    Some(p) => Value::from(p.as_str()),
                    None => Value::Null,
                },
            ),
            (
                "trashedFile",
                match &self.trashed_file {
                    Some(p) => Value::from(p.as_str()),
                    None => Value::Null,
                },
            ),
        ])
    }

    fn from_json(v: &Value) -> Option<Self> {
        let jobs = v
            .get("jobs")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(JobRecord::from_json).collect())
            .unwrap_or_default();
        Some(Self {
            what: v.str_of("what")?.to_string(),
            jobs,
            created_file: v.str_of("createdFile").map(str::to_string),
            trashed_file: v.str_of("trashedFile").map(str::to_string),
        })
    }
}

#[derive(Default)]
struct ConvertState {
    jobs: Vec<JobRecord>,
    undo: Vec<UndoEntry>,
}

fn state_path(home: &Path) -> PathBuf {
    home.join("apps").join("convert").join("state.json")
}

fn trash_dir(home: &Path) -> PathBuf {
    home.join("apps").join("convert").join("trash")
}

fn load_state(home: &Path) -> Result<ConvertState, String> {
    let Some(v) = read_json_file(&state_path(home), MAX_STATE_BYTES)? else {
        return Ok(ConvertState::default());
    };
    let jobs = v
        .get("jobs")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(JobRecord::from_json).collect())
        .unwrap_or_default();
    let undo = v
        .get("undo")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(UndoEntry::from_json).collect())
        .unwrap_or_default();
    Ok(ConvertState { jobs, undo })
}

fn save_state(home: &Path, st: &ConvertState) -> Result<(), String> {
    let val = json::obj([
        (
            "jobs",
            Value::Arr(st.jobs.iter().map(JobRecord::to_json).collect()),
        ),
        (
            "undo",
            Value::Arr(st.undo.iter().map(UndoEntry::to_json).collect()),
        ),
    ]);
    write_atomic(&state_path(home), val.to_json().as_bytes())
}

#[derive(Clone, Debug)]
struct Engines {
    ffmpeg: Option<PathBuf>,
    magick: Option<PathBuf>,
    pdftotext: Option<PathBuf>,
}

fn find_in_path(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn detect_engines() -> Engines {
    Engines {
        ffmpeg: find_in_path("ffmpeg"),
        magick: find_in_path("magick").or_else(|| find_in_path("convert")),
        pdftotext: find_in_path("pdftotext"),
    }
}

fn validate_source_file(user_home: &Path, raw_path: &str) -> Result<(PathBuf, u64), String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err("enter or pick a file to convert".into());
    }
    let canon_home = user_home
        .canonicalize()
        .map_err(|_| "user home folder is unavailable".to_string())?;
    let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
        canon_home.join(rest)
    } else {
        let p = PathBuf::from(trimmed);
        if !p.is_absolute() {
            return Err("file path must start with ~/ or /".into());
        }
        if let Ok(rel) = p.strip_prefix(user_home) {
            canon_home.join(rel)
        } else {
            p
        }
    };
    if crate::util::has_protected_segment(&canon_home, &expanded) {
        return Err("refusing protected or credential folder".into());
    }
    let lmeta =
        fs::symlink_metadata(&expanded).map_err(|_| "source file was not found".to_string())?;
    if lmeta.file_type().is_symlink() {
        return Err("refusing symbolic link source file".into());
    }
    crate::util::verify_no_symlink_chain(&canon_home, &expanded)?;
    let canon = expanded
        .canonicalize()
        .map_err(|_| "could not resolve source path".to_string())?;
    if !canon.starts_with(&canon_home) {
        return Err("source file must sit inside your home folder".into());
    }
    if crate::util::has_protected_segment(&canon_home, &canon) {
        return Err("refusing protected or credential folder".into());
    }
    let meta = fs::metadata(&canon).map_err(|_| "could not inspect source file".to_string())?;
    if !meta.is_file() {
        return Err("source path is not a regular file".into());
    }
    Ok((canon, meta.len()))
}

fn ensure_output_dir(user_home: &Path) -> Result<PathBuf, String> {
    let downloads = user_home.join("Downloads");
    if fs::symlink_metadata(&downloads).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("refusing symbolic link Downloads folder".into());
    }
    let out = downloads.join("Converted");
    if fs::symlink_metadata(&out).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("refusing symbolic link Converted folder".into());
    }
    fs::create_dir_all(&out).map_err(|e| format!("could not create Converted folder: {e}"))?;
    Ok(out)
}

/// Chooses a collision-free output path (`song.mp3`, `song (2).mp3`, ...).
pub fn unique_output_path(dir: &Path, stem: &str, target_ext: &str) -> PathBuf {
    let clean_stem: String = stem
        .chars()
        .map(|c| {
            if c == '/' || c == '\\' || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .take(120)
        .collect();
    let base = if clean_stem.trim().is_empty() {
        "converted"
    } else {
        clean_stem.trim()
    };
    let ext = target_ext.trim_start_matches('.');
    let first = dir.join(format!("{base}.{ext}"));
    if fs::symlink_metadata(&first).is_err() {
        return first;
    }
    for n in 2..=9999 {
        let candidate = dir.join(format!("{base} ({n}).{ext}"));
        if fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
    }
    dir.join(format!("{base}-{}.{ext}", now_ms()))
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn targets_for_ext(ext: &str, eng: &Engines) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    match ext {
        "md" | "markdown" => out.extend(["html", "pdf", "txt"]),
        "txt" | "log" => out.extend(["html", "pdf", "md"]),
        "csv" => out.push("json"),
        "json" => out.extend(["csv", "min.json", "pretty.json"]),
        "pdf" => {
            if eng.pdftotext.is_some() {
                out.push("txt");
            }
            if eng.magick.is_some() {
                out.push("png");
            }
        }
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" => {
            if eng.ffmpeg.is_some() || eng.magick.is_some() {
                for t in ["png", "jpg", "webp", "bmp"] {
                    if t != ext && !(ext == "jpeg" && t == "jpg") {
                        out.push(t);
                    }
                }
            }
            if eng.magick.is_some() {
                out.push("pdf");
            }
        }
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" if eng.ffmpeg.is_some() => {
            for t in ["mp3", "wav", "flac", "ogg"] {
                if t != ext {
                    out.push(t);
                }
            }
        }
        "mp4" | "mkv" | "webm" | "mov" if eng.ffmpeg.is_some() => {
            for t in ["mp4", "webm", "mp3", "wav", "gif"] {
                if t != ext {
                    out.push(t);
                }
            }
        }
        _ => {}
    }
    out
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn render_inline_md(text: &str) -> String {
    let escaped = html_escape(text);
    let mut out = String::with_capacity(escaped.len());
    let mut in_code = false;
    for ch in escaped.chars() {
        if ch == '`' {
            if in_code {
                out.push_str("</code>");
            } else {
                out.push_str("<code>");
            }
            in_code = !in_code;
        } else {
            out.push(ch);
        }
    }
    if in_code {
        out.push_str("</code>");
    }
    out
}

/// Pure-Rust Markdown/text to clean standalone HTML5 converter.
fn markdown_to_html(title: &str, md: &str) -> String {
    let mut body = String::new();
    let mut in_list = false;
    let mut in_pre = false;

    for raw_line in md.lines() {
        let line = raw_line.trim_end();
        if line.trim_start().starts_with("```") {
            if in_list {
                body.push_str("</ul>\n");
                in_list = false;
            }
            if in_pre {
                body.push_str("</code></pre>\n");
            } else {
                body.push_str("<pre><code>");
            }
            in_pre = !in_pre;
            continue;
        }
        if in_pre {
            body.push_str(&html_escape(raw_line));
            body.push('\n');
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if in_list {
                body.push_str("</ul>\n");
                in_list = false;
            }
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("### ") {
            if in_list {
                body.push_str("</ul>\n");
                in_list = false;
            }
            body.push_str(&format!("<h3>{}</h3>\n", render_inline_md(h)));
        } else if let Some(h) = trimmed.strip_prefix("## ") {
            if in_list {
                body.push_str("</ul>\n");
                in_list = false;
            }
            body.push_str(&format!("<h2>{}</h2>\n", render_inline_md(h)));
        } else if let Some(h) = trimmed.strip_prefix("# ") {
            if in_list {
                body.push_str("</ul>\n");
                in_list = false;
            }
            body.push_str(&format!("<h1>{}</h1>\n", render_inline_md(h)));
        } else if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            if !in_list {
                body.push_str("<ul>\n");
                in_list = true;
            }
            body.push_str(&format!("  <li>{}</li>\n", render_inline_md(item)));
        } else {
            if in_list {
                body.push_str("</ul>\n");
                in_list = false;
            }
            body.push_str(&format!("<p>{}</p>\n", render_inline_md(trimmed)));
        }
    }
    if in_list {
        body.push_str("</ul>\n");
    }
    if in_pre {
        body.push_str("</code></pre>\n");
    }

    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>\nbody {{ font-family: system-ui, sans-serif; max-width: 46rem; margin: 2.5rem auto; padding: 0 1.25rem; line-height: 1.6; color: #181a1f; background: #fbfbfc; }}\nh1, h2, h3 {{ line-height: 1.25; margin-top: 1.6em; }}\ncode {{ background: #eef0f4; padding: 0.12em 0.35em; border-radius: 4px; font-size: 0.92em; }}\npre {{ background: #eef0f4; padding: 1rem; border-radius: 8px; overflow-x: auto; }}\npre code {{ background: none; padding: 0; }}\n</style>\n</head>\n<body>\n{body}</body>\n</html>\n",
        html_escape(title)
    )
}

fn markdown_to_plain(md: &str) -> String {
    let mut out = String::new();
    for line in md.lines() {
        let t = line.trim_start();
        if t.starts_with("```") {
            continue;
        }
        let stripped = t
            .strip_prefix("### ")
            .or_else(|| t.strip_prefix("## "))
            .or_else(|| t.strip_prefix("# "))
            .unwrap_or(line);
        let clean: String = stripped.chars().filter(|&c| c != '`' && c != '*').collect();
        out.push_str(&clean);
        out.push('\n');
    }
    out
}

/// Pure-Rust PDF 1.4 writer using built-in Type1 Helvetica (zero external deps).
fn text_to_pdf_bytes(text: &str) -> Vec<u8> {
    let mut wrapped: Vec<String> = Vec::new();
    for raw in text.lines() {
        let ascii: String = raw
            .chars()
            .map(|c| {
                if (' '..='~').contains(&c) {
                    c
                } else if c == '\t' {
                    ' '
                } else {
                    '?'
                }
            })
            .collect();
        if ascii.is_empty() {
            wrapped.push(String::new());
            continue;
        }
        let chars: Vec<char> = ascii.chars().collect();
        let mut idx = 0;
        while idx < chars.len() {
            let end = (idx + 86).min(chars.len());
            wrapped.push(chars[idx..end].iter().collect());
            idx = end;
        }
    }
    if wrapped.is_empty() {
        wrapped.push(String::new());
    }

    let lines_per_page = 48usize;
    let pages: Vec<&[String]> = wrapped.chunks(lines_per_page).collect();
    let num_pages = pages.len();

    // Object layout:
    // 1: Catalog, 2: Pages, 3: Font, then for each page i: (4 + i*2) Page, (5 + i*2) Contents
    let total_objs = 3 + num_pages * 2;
    let mut objects: Vec<Vec<u8>> = vec![Vec::new(); total_objs + 1];

    objects[1] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    objects[3] = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec();

    let mut kids = String::new();
    for (i, page_lines) in pages.iter().enumerate() {
        let page_id = 4 + i * 2;
        let content_id = 5 + i * 2;
        kids.push_str(&format!("{page_id} 0 R "));

        let mut stream = String::from("BT\n/F1 10.5 Tf\n14 TL\n50 760 Td\n");
        for (li, line) in page_lines.iter().enumerate() {
            let mut esc = String::with_capacity(line.len());
            for ch in line.chars() {
                if ch == '\\' || ch == '(' || ch == ')' {
                    esc.push('\\');
                }
                esc.push(ch);
            }
            if li == 0 {
                stream.push_str(&format!("({esc}) Tj\n"));
            } else {
                stream.push_str(&format!("T* ({esc}) Tj\n"));
            }
        }
        stream.push_str("ET\n");
        let stream_bytes = stream.into_bytes();
        let mut content_obj =
            format!("<< /Length {} >>\nstream\n", stream_bytes.len()).into_bytes();
        content_obj.extend_from_slice(&stream_bytes);
        content_obj.extend_from_slice(b"endstream");

        objects[content_id] = content_obj;
        objects[page_id] = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>"
        )
        .into_bytes();
    }

    objects[2] = format!("<< /Type /Pages /Kids [ {kids}] /Count {num_pages} >>").into_bytes();

    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0usize; total_objs + 1];
    for id in 1..=total_objs {
        offsets[id] = pdf.len();
        pdf.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
        pdf.extend_from_slice(&objects[id]);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref_pos = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n", total_objs + 1).as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for offset in offsets.iter().take(total_objs + 1).skip(1) {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            total_objs + 1
        )
        .as_bytes(),
    );
    pdf
}

/// Parses RFC-4180 CSV rows (supporting quoted commas and `""` escapes).
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cell.push(ch);
            }
        } else {
            match ch {
                '"' => in_quotes = true,
                ',' => {
                    row.push(std::mem::take(&mut cell));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut cell));
                    if row.iter().any(|c| !c.is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                '\n' => {
                    row.push(std::mem::take(&mut cell));
                    if row.iter().any(|c| !c.is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                _ => cell.push(ch),
            }
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        if row.iter().any(|c| !c.is_empty()) {
            rows.push(row);
        }
    }
    rows
}

fn csv_to_json_text(csv_text: &str) -> Result<String, String> {
    let rows = parse_csv(csv_text);
    if rows.is_empty() {
        return Ok("[]\n".into());
    }
    let headers = &rows[0];
    let mut arr = Vec::new();
    for r in rows.iter().skip(1) {
        let mut pairs: Vec<(String, Value)> = Vec::new();
        for (i, h) in headers.iter().enumerate() {
            let key = if h.trim().is_empty() {
                format!("col_{}", i + 1)
            } else {
                h.trim().to_string()
            };
            let raw = r.get(i).map(String::as_str).unwrap_or("");
            let val = if let Ok(n) = raw.parse::<i64>() {
                Value::from(n)
            } else if let Ok(f) = raw.parse::<f64>() {
                if f.is_finite() {
                    Value::Num(f)
                } else {
                    Value::from(raw)
                }
            } else if raw.eq_ignore_ascii_case("true") {
                Value::Bool(true)
            } else if raw.eq_ignore_ascii_case("false") {
                Value::Bool(false)
            } else {
                Value::from(raw)
            };
            pairs.push((key, val));
        }
        arr.push(Value::Obj(pairs));
    }
    Ok(Value::Arr(arr).to_pretty())
}

fn csv_escape_cell(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn scalar_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => {
            if n.fract() == 0.0 && n.abs() < 9e15 {
                format!("{}", *n as i64)
            } else {
                n.to_string()
            }
        }
        Value::Str(s) => s.clone(),
        other => other.to_json(),
    }
}

fn json_to_csv_text(json_text: &str) -> Result<String, String> {
    let val = json::parse(json_text).map_err(|e| format!("invalid JSON file: {e}"))?;
    let Some(arr) = val.as_array() else {
        return Err("JSON to CSV expects a top-level array of objects".into());
    };
    if arr.is_empty() {
        return Ok(String::new());
    }
    let mut cols: Vec<String> = Vec::new();
    let mut seen = BTreeSet::new();
    for item in arr {
        if let Value::Obj(pairs) = item {
            for (k, _) in pairs {
                if seen.insert(k.clone()) {
                    cols.push(k.clone());
                }
            }
        } else {
            return Err("JSON to CSV expects each array item to be an object".into());
        }
    }
    let mut out = cols
        .iter()
        .map(|c| csv_escape_cell(c))
        .collect::<Vec<_>>()
        .join(",");
    out.push('\n');
    for item in arr {
        let row = cols
            .iter()
            .map(|c| {
                let text = item.get(c).map(scalar_text).unwrap_or_default();
                csv_escape_cell(&text)
            })
            .collect::<Vec<_>>()
            .join(",");
        out.push_str(&row);
        out.push('\n');
    }
    Ok(out)
}

fn run_bounded_tool(bin: &Path, args: &[&str]) -> Result<(), String> {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY");
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("could not launch converter tool: {e}"))?;
    let deadline = Instant::now() + SUBPROCESS_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return Ok(());
                }
                return Err(format!("converter exited with status {status}"));
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("conversion timed out after 25 seconds".into());
                }
                thread::sleep(Duration::from_millis(30));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("failed waiting on converter: {e}"));
            }
        }
    }
}

fn convert_one(
    src: &Path,
    bytes_in: u64,
    from_ext: &str,
    target: &str,
    dst: &Path,
    eng: &Engines,
) -> Result<&'static str, String> {
    match (from_ext, target) {
        ("csv", "json") => {
            if bytes_in > MAX_PURE_INPUT_BYTES {
                return Err("CSV file exceeds 16 MiB in-memory limit".into());
            }
            let text = fs::read_to_string(src).map_err(|e| format!("could not read CSV: {e}"))?;
            let out = csv_to_json_text(&text)?;
            fs::write(dst, out.as_bytes()).map_err(|e| format!("could not write JSON: {e}"))?;
            Ok("rust-stdlib")
        }
        ("json", "csv") => {
            if bytes_in > MAX_PURE_INPUT_BYTES {
                return Err("JSON file exceeds 16 MiB in-memory limit".into());
            }
            let text = fs::read_to_string(src).map_err(|e| format!("could not read JSON: {e}"))?;
            let out = json_to_csv_text(&text)?;
            fs::write(dst, out.as_bytes()).map_err(|e| format!("could not write CSV: {e}"))?;
            Ok("rust-stdlib")
        }
        ("json", "min.json") | ("json", "pretty.json") => {
            if bytes_in > MAX_PURE_INPUT_BYTES {
                return Err("JSON file exceeds 16 MiB in-memory limit".into());
            }
            let text = fs::read_to_string(src).map_err(|e| format!("could not read JSON: {e}"))?;
            let val = json::parse(&text).map_err(|e| format!("invalid JSON: {e}"))?;
            let rendered = if target == "min.json" {
                format!("{}\n", val.to_json())
            } else {
                val.to_pretty()
            };
            fs::write(dst, rendered.as_bytes())
                .map_err(|e| format!("could not write JSON: {e}"))?;
            Ok("rust-stdlib")
        }
        ("md" | "markdown" | "txt" | "log", "html") => {
            if bytes_in > MAX_PURE_INPUT_BYTES {
                return Err("text file exceeds 16 MiB limit".into());
            }
            let text = fs::read_to_string(src).map_err(|e| format!("could not read text: {e}"))?;
            let title = src
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Document".into());
            let html = markdown_to_html(&title, &text);
            fs::write(dst, html.as_bytes()).map_err(|e| format!("could not write HTML: {e}"))?;
            Ok("rust-stdlib")
        }
        ("md" | "markdown", "txt") => {
            if bytes_in > MAX_PURE_INPUT_BYTES {
                return Err("Markdown file exceeds 16 MiB limit".into());
            }
            let text =
                fs::read_to_string(src).map_err(|e| format!("could not read Markdown: {e}"))?;
            let plain = markdown_to_plain(&text);
            fs::write(dst, plain.as_bytes()).map_err(|e| format!("could not write text: {e}"))?;
            Ok("rust-stdlib")
        }
        ("txt" | "log", "md") => {
            if bytes_in > MAX_PURE_INPUT_BYTES {
                return Err("text file exceeds 16 MiB limit".into());
            }
            let text = fs::read_to_string(src).map_err(|e| format!("could not read text: {e}"))?;
            let title = src
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Note".into());
            let out = format!("# {title}\n\n{text}");
            fs::write(dst, out.as_bytes()).map_err(|e| format!("could not write Markdown: {e}"))?;
            Ok("rust-stdlib")
        }
        ("md" | "markdown" | "txt" | "log", "pdf") => {
            if bytes_in > MAX_PURE_INPUT_BYTES {
                return Err("text file exceeds 16 MiB limit".into());
            }
            let text = fs::read_to_string(src).map_err(|e| format!("could not read text: {e}"))?;
            let plain = if matches!(from_ext, "md" | "markdown") {
                markdown_to_plain(&text)
            } else {
                text
            };
            let pdf = text_to_pdf_bytes(&plain);
            fs::write(dst, &pdf).map_err(|e| format!("could not write PDF: {e}"))?;
            Ok("rust-pdf")
        }
        ("pdf", "txt") => {
            let Some(bin) = &eng.pdftotext else {
                return Err("pdftotext is not installed on this machine".into());
            };
            let s = src.to_str().ok_or("non-UTF-8 source path")?;
            let d = dst.to_str().ok_or("non-UTF-8 output path")?;
            run_bounded_tool(bin, &[s, d])?;
            Ok("pdftotext")
        }
        ("pdf", "png") => {
            if bytes_in > MAX_MEDIA_INPUT_BYTES {
                return Err("PDF file exceeds 250 MiB limit".into());
            }
            let Some(bin) = &eng.magick else {
                return Err("ImageMagick is required for PDF-to-PNG conversion".into());
            };
            let s = src.to_str().ok_or("non-UTF-8 source path")?;
            let d = dst.to_str().ok_or("non-UTF-8 output path")?;
            run_bounded_tool(bin, &[s, "-delete", "1--1", d])?;
            Ok("imagemagick")
        }
        _ => {
            if bytes_in > MAX_MEDIA_INPUT_BYTES {
                return Err("media file exceeds 250 MiB limit".into());
            }
            let s = src.to_str().ok_or("non-UTF-8 source path")?;
            let d = dst.to_str().ok_or("non-UTF-8 output path")?;
            if target == "pdf" {
                let Some(bin) = &eng.magick else {
                    return Err("ImageMagick is required for image-to-PDF conversion".into());
                };
                run_bounded_tool(bin, &[s, d])?;
                return Ok("imagemagick");
            }
            if let Some(bin) = &eng.ffmpeg {
                if matches!(target, "png" | "jpg" | "webp" | "bmp") {
                    run_bounded_tool(
                        bin,
                        &[
                            "-nostdin",
                            "-hide_banner",
                            "-loglevel",
                            "error",
                            "-n",
                            "-i",
                            s,
                            "-frames:v",
                            "1",
                            d,
                        ],
                    )?;
                } else {
                    run_bounded_tool(
                        bin,
                        &[
                            "-nostdin",
                            "-hide_banner",
                            "-loglevel",
                            "error",
                            "-n",
                            "-i",
                            s,
                            d,
                        ],
                    )?;
                }
                Ok("ffmpeg")
            } else if let Some(bin) = &eng.magick {
                run_bounded_tool(bin, &[s, "-delete", "1--1", d])?;
                Ok("imagemagick")
            } else {
                Err(format!(
                    "unsupported conversion from .{from_ext} to .{target}"
                ))
            }
        }
    }
}

fn scan_suggestions(user_home: &Path, eng: &Engines) -> Vec<Value> {
    let base_home = user_home
        .canonicalize()
        .unwrap_or_else(|_| user_home.to_path_buf());
    let mut candidates: Vec<(u64, PathBuf, u64, String, Vec<&'static str>)> = Vec::new();
    for folder_name in ["Documents", "Downloads", "Pictures", "Music"] {
        let dir = base_home.join(folder_name);
        if fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink() || !m.is_dir()) {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten().take(60) {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let ext = ext_of(&path);
            let targets = targets_for_ext(&ext, eng);
            if targets.is_empty() {
                continue;
            }
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            candidates.push((mtime, path, meta.len(), ext, targets));
        }
    }
    candidates.sort_by_key(|a| std::cmp::Reverse(a.0));
    candidates
        .into_iter()
        .take(24)
        .map(|(_, path, size, ext, targets)| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            json::obj([
                ("path", Value::from(path.to_string_lossy().as_ref())),
                ("name", Value::from(name.as_str())),
                ("size", Value::from(size)),
                ("ext", Value::from(ext.as_str())),
                (
                    "targets",
                    Value::Arr(targets.into_iter().map(Value::from).collect()),
                ),
            ])
        })
        .collect()
}

fn build_overview(ctx: &AppContext<'_>, st: &ConvertState, what: Option<&str>) -> Value {
    let eng = detect_engines();
    let out_dir = ctx.user_home.join("Downloads").join("Converted");
    let engines = json::obj([
        ("rustStdlib", Value::Bool(true)),
        ("rustPdf", Value::Bool(true)),
        ("ffmpeg", Value::Bool(eng.ffmpeg.is_some())),
        ("imagemagick", Value::Bool(eng.magick.is_some())),
        ("pdftotext", Value::Bool(eng.pdftotext.is_some())),
    ]);
    let suggestions = scan_suggestions(ctx.user_home, &eng);
    let mut out = json::obj([
        ("outputDir", Value::from(out_dir.to_string_lossy().as_ref())),
        ("engines", engines),
        ("suggestions", Value::Arr(suggestions)),
        (
            "jobs",
            Value::Arr(st.jobs.iter().map(JobRecord::to_json).collect()),
        ),
        ("canUndo", Value::Bool(!st.undo.is_empty())),
        (
            "undoWhat",
            match st.undo.last() {
                Some(u) => Value::from(u.what.as_str()),
                None => Value::Null,
            },
        ),
    ]);
    if let Some(w) = what {
        out.set("what", Value::from(w));
    }
    out
}

/// HTTP entry point for `/api/app/convert` and `/api/app/convert/<subpath>`.
pub fn handle(
    ctx: &AppContext<'_>,
    method: &str,
    subpath: &str,
    _query: &str,
    body: &str,
) -> (u16, String) {
    if ctx.remote {
        return json_err(403, "Convert runs only on the main machine");
    }
    let mut st = match load_state(ctx.home) {
        Ok(s) => s,
        Err(e) => return json_err(500, format!("Convert state could not open: {e}")),
    };

    match (method, subpath) {
        ("GET", "") => json_ok(&build_overview(ctx, &st, None)),
        ("POST", "run") => {
            let Ok(payload) = json::parse(body) else {
                return json_err(400, "invalid JSON body");
            };
            let raw_path = payload.str_of("path").unwrap_or("");
            let target = payload
                .str_of("targetFormat")
                .unwrap_or("")
                .trim()
                .trim_start_matches('.')
                .to_ascii_lowercase();
            if target.is_empty() {
                return json_err(400, "pick a target format");
            }
            let (src, bytes_in) = match validate_source_file(ctx.user_home, raw_path) {
                Ok(v) => v,
                Err(e) => return json_err(400, e),
            };
            let from_ext = ext_of(&src);
            let eng = detect_engines();
            let allowed = targets_for_ext(&from_ext, &eng);
            if !allowed.iter().any(|&a| a == target) {
                return json_err(
                    400,
                    format!("converting .{from_ext} to .{target} is not supported on this machine"),
                );
            }
            let out_dir = match ensure_output_dir(ctx.user_home) {
                Ok(d) => d,
                Err(e) => return json_err(500, e),
            };
            let stem = src
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "converted".into());
            let dst = unique_output_path(&out_dir, &stem, &target);
            let used_engine = match convert_one(&src, bytes_in, &from_ext, &target, &dst, &eng) {
                Ok(name) => name,
                Err(e) => {
                    let _ = fs::remove_file(&dst);
                    return json_err(400, e);
                }
            };
            let bytes_out = fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);
            let source_name = src
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let output_name = dst
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let prev_jobs = st.jobs.clone();
            let job = JobRecord {
                id: next_id("conv"),
                source_path: src.to_string_lossy().into_owned(),
                source_name: source_name.clone(),
                output_path: dst.to_string_lossy().into_owned(),
                output_name: output_name.clone(),
                from_ext,
                to_format: target,
                engine: used_engine.to_string(),
                bytes_in,
                bytes_out,
                created_at: now_ms(),
            };
            st.jobs.insert(0, job);
            st.jobs.truncate(MAX_JOBS);
            let what = format!("Saved {output_name} in Downloads/Converted");
            st.undo.push(UndoEntry {
                what: format!("convert {source_name} -> {output_name}"),
                jobs: prev_jobs,
                created_file: Some(dst.to_string_lossy().into_owned()),
                trashed_file: None,
            });
            if st.undo.len() > MAX_UNDO {
                st.undo.remove(0);
            }
            if let Err(e) = save_state(ctx.home, &st) {
                return json_err(500, e);
            }
            json_ok(&build_overview(ctx, &st, Some(&what)))
        }
        ("POST", "clear") => {
            if st.jobs.is_empty() {
                return json_ok(&build_overview(ctx, &st, Some("History is already empty")));
            }
            let prev = st.jobs.clone();
            st.jobs.clear();
            st.undo.push(UndoEntry {
                what: "clear conversion history".into(),
                jobs: prev,
                created_file: None,
                trashed_file: None,
            });
            if st.undo.len() > MAX_UNDO {
                st.undo.remove(0);
            }
            if let Err(e) = save_state(ctx.home, &st) {
                return json_err(500, e);
            }
            json_ok(&build_overview(
                ctx,
                &st,
                Some("Cleared conversion history"),
            ))
        }
        ("POST", "undo") => {
            let Some(entry) = st.undo.pop() else {
                return json_err(400, "nothing to undo");
            };
            if let Some(created) = &entry.created_file {
                let p = PathBuf::from(created);
                if fs::symlink_metadata(&p)
                    .is_ok_and(|m| m.is_file() && !m.file_type().is_symlink())
                {
                    let tdir = trash_dir(ctx.home);
                    if let Err(e) = crate::util::ensure_private_dir(&tdir) {
                        st.undo.push(entry);
                        return json_err(500, e);
                    }
                    let fname = p
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "output".into());
                    let dest = tdir.join(format!("{}-{fname}", now_ms()));
                    if fs::rename(&p, &dest).is_err() {
                        // Cross-filesystem fallback: copy bytes into private trash then remove regular file.
                        let copied = fs::copy(&p, &dest).is_ok();
                        if !copied
                            || !fs::symlink_metadata(&p)
                                .is_ok_and(|m| m.is_file() && !m.file_type().is_symlink())
                            || fs::remove_file(&p).is_err()
                        {
                            let _ = fs::remove_file(&dest);
                            st.undo.push(entry);
                            return json_err(
                                500,
                                "could not stage converted file into Zenith trash",
                            );
                        }
                    }
                }
            }
            st.jobs = entry.jobs;
            if let Err(e) = save_state(ctx.home, &st) {
                return json_err(500, e);
            }
            let msg = format!("Undone: {}", entry.what);
            json_ok(&build_overview(ctx, &st, Some(&msg)))
        }
        _ => json_err(404, "unknown Convert route"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dirs(tag: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "zenith-convert-test-{tag}-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let zh = root.join("zh");
        let uh = root.join("uh");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(uh.join("Documents")).unwrap();
        fs::create_dir_all(&zh).unwrap();
        (zh, uh)
    }

    #[test]
    fn converts_csv_json_markdown_pdf_without_overwriting_and_undoes_to_trash() {
        let (zh, uh) = test_dirs("pure");
        let ctx = AppContext {
            home: &zh,
            user_home: &uh,
            forge_root: &uh,
            repo_root: &uh,
            remote: false,
            activity: &[],
            notices: &[],
        };

        let csv_path = uh.join("Documents").join("scores.csv");
        fs::write(&csv_path, "name,score,Note\nKanako,95,\"calm, clean\"\n").unwrap();

        let body = json::obj([
            ("path", Value::from(csv_path.to_str().unwrap())),
            ("targetFormat", Value::from("json")),
        ])
        .to_json();
        let (code, res) = handle(&ctx, "POST", "run", "", &body);
        assert_eq!(code, 200, "{res}");

        let out1 = uh.join("Downloads/Converted/scores.json");
        assert!(out1.is_file());
        let parsed = json::parse(&fs::read_to_string(&out1).unwrap()).unwrap();
        assert_eq!(parsed.as_array().unwrap()[0].str_of("name"), Some("Kanako"));
        assert_eq!(parsed.as_array().unwrap()[0].u64_of("score"), Some(95));

        // Second run creates scores (2).json rather than overwriting scores.json.
        let (code2, _) = handle(&ctx, "POST", "run", "", &body);
        assert_eq!(code2, 200);
        let out2 = uh.join("Downloads/Converted/scores (2).json");
        assert!(out2.is_file());

        // Undo moves scores (2).json into Zenith's private trash while keeping scores.json.
        let (uc, _) = handle(&ctx, "POST", "undo", "", "{}");
        assert_eq!(uc, 200);
        assert!(!out2.exists());
        assert!(out1.is_file());

        // Markdown -> HTML escapes tags, and Markdown -> PDF emits valid PDF 1.4.
        let md_path = uh.join("Documents").join("brief.md");
        fs::write(
            &md_path,
            "# Zenith <script>alert(1)</script>\n\n- Fast `Rust` core\n",
        )
        .unwrap();
        let (hc, _) = handle(
            &ctx,
            "POST",
            "run",
            "",
            &json::obj([
                ("path", Value::from(md_path.to_str().unwrap())),
                ("targetFormat", Value::from("html")),
            ])
            .to_json(),
        );
        assert_eq!(hc, 200);
        let html = fs::read_to_string(uh.join("Downloads/Converted/brief.html")).unwrap();
        assert!(html.contains("&lt;script&gt;"));
        assert!(!html.contains("<script>"));

        let (pc, _) = handle(
            &ctx,
            "POST",
            "run",
            "",
            &json::obj([
                ("path", Value::from(md_path.to_str().unwrap())),
                ("targetFormat", Value::from("pdf")),
            ])
            .to_json(),
        );
        assert_eq!(pc, 200);
        let pdf = fs::read(uh.join("Downloads/Converted/brief.pdf")).unwrap();
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));

        // Protected folders and symlinks are refused.
        let sec_dir = uh.join(".secrets");
        fs::create_dir_all(&sec_dir).unwrap();
        let sec_file = sec_dir.join("key.txt");
        fs::write(&sec_file, "nope").unwrap();
        let (sc, _) = handle(
            &ctx,
            "POST",
            "run",
            "",
            &json::obj([
                ("path", Value::from(sec_file.to_str().unwrap())),
                ("targetFormat", Value::from("html")),
            ])
            .to_json(),
        );
        assert_eq!(sc, 400);

        let _ = fs::remove_dir_all(zh.parent().unwrap());
    }
}
