//! Changes (Phase 2, the loop): every new version of a versioned face is a
//! change. It runs the gates in `registry/gates.json`, cheapest first;
//! passes go live on ring 0 (this computer) at once and are watched for the
//! ring's quiet period (`registry/rings.json`). Health (health.rs) can put
//! the last good version back by itself while a change is new; you can undo
//! it, put it back, or let through one a gate stopped for you.
//!
//! A change is one JSON file in `changes/` (outside the undo store, like
//! wishes); a change waiting for your yes keeps its files in
//! `changes/<id>/` until it goes live or is refused.

use crate::core::Core;
use crate::faces::{self, Versioned};
use crate::health::Action;
use crate::json::{self, Value};
use crate::records::valid_id;
use crate::util::{now_ms, random_u64, write_atomic};
use std::fs;
use std::path::{Path, PathBuf};

/// The most change records listed.
const LIST_LIMIT: usize = 200;

/// Where a change came from.
pub const SOURCES: [&str; 4] = ["repo", "ai", "wish", "you"];

/// What a gate checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Every file is there, safely named, and every JSON file parses.
    Files,
    /// The version fits its size budget and does not grow too fast.
    Budget,
    /// The page still loads the health script first.
    HealthHook,
    /// No new web addresses or code-from-text.
    Permissions,
    /// No fewer tests than the version in use.
    TestsKept,
    /// A critic's and the screenshots' verdicts, as the builder reports them.
    Reported,
    /// Every changed script parses (Node checks it).
    JsCheck,
}

/// One gate from the registry.
#[derive(Clone, Debug)]
pub struct Gate {
    /// Its id.
    pub id: String,
    /// What it checks.
    pub kind: Kind,
    /// What it is called in Changes.
    pub label: String,
    /// Sources it applies to; empty means every source.
    pub sources: Vec<String>,
    /// Whether a miss stops the change for a human (else it is refused).
    pub human: bool,
    /// Its own settings from the registry.
    pub params: Value,
}

/// One ring from the registry.
#[derive(Clone, Debug)]
pub struct Ring {
    /// Its id.
    pub id: String,
    /// What it is called in Changes.
    pub label: String,
    /// How long a change is watched there, in milliseconds.
    pub quiet_ms: u64,
    /// Set while the ring cannot be reached yet, saying why.
    pub waiting: Option<String>,
}

/// `registry/gates.json` and `registry/rings.json`.
#[derive(Clone, Debug, Default)]
pub struct Rules {
    /// The gates, cheapest first.
    pub gates: Vec<Gate>,
    /// The rings, this computer first.
    pub rings: Vec<Ring>,
}

impl Rules {
    /// Reads both registries; with no rings, ring 0 is this computer.
    pub fn from(gates: &Value, rings: &Value) -> Rules {
        let mut out = Rules::default();
        for g in gates.get("gates").and_then(Value::as_array).unwrap_or(&[]) {
            let kind = match g.str_of("kind") {
                Some("files") => Kind::Files,
                Some("budget") => Kind::Budget,
                Some("health-hook") => Kind::HealthHook,
                Some("permissions") => Kind::Permissions,
                Some("tests-kept") => Kind::TestsKept,
                Some("reported") => Kind::Reported,
                Some("js-check") => Kind::JsCheck,
                _ => continue,
            };
            out.gates.push(Gate {
                id: g.str_of("id").unwrap_or("gate").to_string(),
                kind,
                label: g.str_of("label").unwrap_or("Check").to_string(),
                sources: strings(g.get("sources")),
                human: g.str_of("stops") == Some("human"),
                params: g.get("params").cloned().unwrap_or(Value::Null),
            });
        }
        for r in rings.get("rings").and_then(Value::as_array).unwrap_or(&[]) {
            out.rings.push(Ring {
                id: r.str_of("id").unwrap_or("ring").to_string(),
                label: r.str_of("label").unwrap_or("Ring").to_string(),
                quiet_ms: r
                    .get("quietMinutes")
                    .and_then(Value::as_f64)
                    .map(|m| (m.max(0.0) * 60_000.0) as u64)
                    .unwrap_or(1_800_000),
                waiting: r.str_of("waiting").map(str::to_string),
            });
        }
        if out.rings.is_empty() {
            out.rings.push(Ring {
                id: "this-computer".into(),
                label: "This computer".into(),
                quiet_ms: 1_800_000,
                waiting: None,
            });
        }
        out
    }

    /// Ring 0's quiet period.
    pub fn quiet_ms(&self) -> u64 {
        self.rings.first().map(|r| r.quiet_ms).unwrap_or(1_800_000)
    }
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

type Files = Vec<(String, Vec<u8>)>;

/// What a builder says it checked (critic and screens), as sent.
fn reported_ok(reported: &Value, need: &str) -> Result<(), (bool, String)> {
    let Some(r) = reported.get(need) else {
        return Err((true, format!("waiting for a {need} verdict")));
    };
    let by = r.str_of("by").unwrap_or("");
    match r.str_of("verdict") {
        Some("pass") if !by.is_empty() => Ok(()),
        Some("pass") => Err((true, format!("the {need} verdict does not say who gave it"))),
        Some("fail") => Err((false, format!("the {need} ({by}) said no"))),
        _ => Err((true, format!("the {need} verdict is neither pass nor fail"))),
    }
}

fn is_code(path: &str) -> bool {
    !path.starts_with("tests/")
        && [".js", ".mjs", ".html", ".css"]
            .iter()
            .any(|x| path.ends_with(x))
}

/// Web addresses the code and pages use (in quotes, an attribute or
/// url(...), so prose in a comment is passed over), besides this machine's
/// own: `scheme://host`, any case, and protocol-relative `//host`.
fn origins(files: &Files, known: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (path, bytes) in files {
        if !is_code(path) {
            continue;
        }
        let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
        let mut at = 0;
        while let Some(i) = text[at..].find("//") {
            let start = at + i;
            at = start + 2;
            // What stands before the slashes: a scheme, then a quote or the like.
            let before = &text[..start];
            let lead = before.trim_end_matches(|c: char| {
                c.is_ascii_alphanumeric() || c == ':' || c == '+' || c == '-' || c == '.'
            });
            let scheme = &before[lead.len()..];
            let scheme = match scheme {
                "" => "",
                "http:" | "https:" | "ws:" | "wss:" => scheme,
                _ => continue,
            };
            let opener = lead.trim_end_matches([' ', '\t']).chars().next_back();
            if !opener.is_some_and(|c| "\"'`(=".contains(c)) {
                continue;
            }
            let host: String = text[at..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || "-.:[]_".contains(*c))
                .collect();
            let host = host.trim_end_matches(['.', ':']);
            if host.is_empty() {
                continue;
            }
            let bare = if host.starts_with('[') {
                host.split(']')
                    .next()
                    .map(|h| format!("{h}]"))
                    .unwrap_or_default()
            } else {
                host.split(':').next().unwrap_or(host).to_string()
            };
            if matches!(bare.as_str(), "127.0.0.1" | "localhost" | "[::1]") {
                continue;
            }
            let origin = format!("{scheme}//{host}");
            if known
                .iter()
                .any(|k| k == &origin || k == host || *k == bare)
            {
                continue;
            }
            if !out.contains(&origin) {
                out.push(origin);
            }
        }
    }
    out.sort();
    out
}

/// Ways to run text as code or outlive the page, counted with spaces taken out.
fn risky(files: &Files) -> usize {
    const SIGNS: [&str; 13] = [
        "eval(",
        "newfunction(",
        "document.write(",
        "navigator.serviceworker",
        ".constructor(",
        "settimeout(\"",
        "settimeout('",
        "settimeout(`",
        "setinterval(\"",
        "setinterval('",
        "setinterval(`",
        "data:text/html",
        "<iframe",
    ];
    files
        .iter()
        .filter(|(p, _)| is_code(p))
        .map(|(_, b)| {
            let t: String = String::from_utf8_lossy(b)
                .to_ascii_lowercase()
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            SIGNS.iter().map(|n| t.matches(n).count()).sum::<usize>()
        })
        .sum()
}

/// Test files and test calls, leaving out lines that are comments.
fn tests_count(files: &Files) -> (usize, usize) {
    let tests: Vec<&(String, Vec<u8>)> = files
        .iter()
        .filter(|(p, _)| p.starts_with("tests/"))
        .collect();
    let calls = tests
        .iter()
        .map(|(_, b)| {
            String::from_utf8_lossy(b)
                .lines()
                .map(str::trim_start)
                .filter(|l| !l.starts_with("//") && !l.starts_with('*') && !l.starts_with("/*"))
                .map(|l| {
                    l.matches("test(").count()
                        + l.matches(" it(").count()
                        + usize::from(l.starts_with("it("))
                })
                .sum::<usize>()
        })
        .sum();
    (tests.len(), calls)
}

fn total(files: &Files) -> u64 {
    files.iter().map(|(_, b)| b.len() as u64).sum()
}

/// Runs every gate that applies to `source`, cheapest first, and returns
/// each result plus the overall outcome: passed, held or refused.
pub fn run_gates(
    rules: &Rules,
    source: &str,
    files: &Files,
    current: Option<&Files>,
    reported: &Value,
) -> (Vec<Value>, &'static str) {
    let mut results = Vec::new();
    let mut outcome = "passed";
    for g in &rules.gates {
        if !g.sources.is_empty() && !g.sources.iter().any(|s| s == source) {
            results.push(gate_json(
                g,
                "skipped",
                &format!("not needed for a change from {}", source_words(source)),
            ));
            continue;
        }
        let miss: Option<String> = match g.kind {
            Kind::Files => {
                let entry = g.params.str_of("entry").unwrap_or("index.html");
                if files.is_empty() {
                    Some("there are no files".into())
                } else if !files.iter().any(|(p, _)| p == entry) {
                    Some(format!("{entry} is missing"))
                } else {
                    // zenithd serves these as text: one that is not UTF-8
                    // would not load at all, health script included.
                    files.iter().filter(|(p, _)| is_text(p)).find_map(|(p, b)| {
                        match std::str::from_utf8(b) {
                            Err(_) => Some(format!("{p} is not UTF-8 text")),
                            Ok(t) if p.ends_with(".json") || p.ends_with(".webmanifest") => json::parse(t)
                                .err()
                                .map(|e| format!("{p} is not JSON ({e})")),
                            Ok(_) => None,
                        }
                    })
                }
            }
            Kind::Budget => {
                let most = g.params.get("maxBytes").and_then(Value::as_f64).unwrap_or(4e6) as u64;
                let growth = g
                    .params
                    .get("maxGrowthPercent")
                    .and_then(Value::as_f64)
                    .unwrap_or(50.0);
                let size = total(files);
                if size > most {
                    Some(format!(
                        "{} KiB is over the {} KiB budget",
                        size / 1024,
                        most / 1024
                    ))
                } else {
                    current.and_then(|c| {
                        let was = total(c).max(1);
                        let pct = (size as f64 - was as f64) * 100.0 / was as f64;
                        (pct > growth).then(|| {
                            format!("it grows by {pct:.0}% (the budget allows {growth:.0}%)")
                        })
                    })
                }
            }
            Kind::HealthHook => {
                let entry = g.params.str_of("entry").unwrap_or("index.html");
                let page = files
                    .iter()
                    .find(|(p, _)| p == entry)
                    .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
                    .unwrap_or_default();
                page_problem(&page).map(|w| format!("{entry} {w}, so Zenith could not watch it"))
            }
            Kind::JsCheck => {
                let node = g.params.str_of("node").unwrap_or("node");
                let here = std::process::Command::new(node)
                    .arg("--version")
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success());
                if !here && g.params.str_of("withoutNode") == Some("pass") {
                    results.push(gate_json(
                        g,
                        "skipped",
                        "Node is not installed here, so the scripts were not checked",
                    ));
                    continue;
                }
                js_check(&g.params, files, current)
            }
            Kind::Permissions => {
                let known = strings(g.params.get("knownOrigins"));
                let now = origins(files, &known);
                let was = current.map(|c| origins(c, &known)).unwrap_or_default();
                let fresh: Vec<String> = now.into_iter().filter(|o| !was.contains(o)).collect();
                let more_risky = risky(files) > current.map(risky).unwrap_or(0);
                match (fresh.is_empty(), more_risky) {
                    (true, false) => None,
                    (false, false) => Some(format!(
                        "it reaches new web addresses: {}",
                        fresh.join(", ")
                    )),
                    (true, true) => Some(
                        "it runs text as code, frames other pages or adds a service worker".into(),
                    ),
                    (false, true) => Some(format!(
                        "it reaches new web addresses ({}) and runs text as code",
                        fresh.join(", ")
                    )),
                }
            }
            Kind::TestsKept => current.and_then(|c| {
                let (files_now, calls_now) = tests_count(files);
                let (files_was, calls_was) = tests_count(c);
                (files_now < files_was || calls_now < calls_was).then(|| {
                    format!(
                        "it has fewer tests ({files_now} files, {calls_now} tests; before {files_was} and {calls_was})"
                    )
                })
            }),
            Kind::Reported => {
                // Every verdict is read: one "no" refuses, whatever else is missing.
                let mut why = None;
                let mut refuse = None;
                for need in strings(g.params.get("needs")) {
                    match reported_ok(reported, &need) {
                        Ok(()) => {}
                        Err((false, w)) => {
                            refuse.get_or_insert(w);
                        }
                        Err((true, w)) => {
                            why.get_or_insert(w);
                        }
                    }
                }
                if let Some(w) = refuse {
                    results.push(gate_json(g, "refused", &w));
                    outcome = "refused";
                    continue;
                }
                why
            }
        };
        match miss {
            None => results.push(gate_json(g, "passed", "")),
            Some(why) if g.human => {
                results.push(gate_json(g, "stopped", &why));
                if outcome == "passed" {
                    outcome = "held";
                }
            }
            Some(why) => {
                results.push(gate_json(g, "refused", &why));
                outcome = "refused";
            }
        }
    }
    (results, outcome)
}

/// Files zenithd serves as text.
fn is_text(path: &str) -> bool {
    const TEXT: [&str; 9] = [
        ".html",
        ".htm",
        ".js",
        ".mjs",
        ".css",
        ".svg",
        ".json",
        ".webmanifest",
        ".txt",
    ];
    let p = path.to_ascii_lowercase();
    TEXT.iter().any(|x| p.ends_with(x))
}

/// Where the doctype ends, if the page starts with one: blank space and
/// whole comments may come before it, as browsers allow.
fn doctype_end(page: &str) -> Option<usize> {
    let mut at = 0;
    loop {
        let rest = &page[at..];
        let trimmed = rest.trim_start_matches(['\u{feff}', ' ', '\t', '\r', '\n', '\x0c']);
        at += rest.len() - trimmed.len();
        if let Some(body) = trimmed.strip_prefix("<!--") {
            at += 4 + body.find("-->")? + 3;
            continue;
        }
        let head = trimmed.get(..9)?;
        if !head.eq_ignore_ascii_case("<!doctype") {
            return None;
        }
        return Some(at + trimmed.find('>')? + 1);
    }
}

/// Where zenithd puts its health script in a page: right after the
/// doctype, before anything the page itself runs. A page without one gets
/// it first (the gates keep such a page out of a versioned face).
pub fn inject_at(page: &str) -> usize {
    doctype_end(page).unwrap_or(0)
}

/// What in a page would stop zenithd watching it, if anything. zenithd puts
/// its own health script first (`inject_at`), so the page must start with
/// a doctype, and may not set a base address, an http-equiv rule (its own
/// security policy, a refresh) or a data-ready of its own, anywhere: the
/// text is read as it is, comments and all, so no quoting or entity trick
/// hides one.
pub fn page_problem(page: &str) -> Option<&'static str> {
    if doctype_end(page).is_none() {
        return Some("does not start with a doctype");
    }
    let html = page.to_ascii_lowercase();
    if html.contains("<base") {
        return Some("sets a base address");
    }
    if html.contains("http-equiv") {
        return Some("sets an http-equiv rule (such as its own security policy)");
    }
    if html.contains("data-ready") || html.contains("dataset.ready") {
        return Some("says it is ready before its code has run");
    }
    None
}

/// Checks the syntax of every script that changed with Node, four at a
/// time. Node gets this process's PATH and nothing else.
fn js_check(params: &Value, files: &Files, current: Option<&Files>) -> Option<String> {
    use std::io::{Read as _, Write as _};
    use std::process::{Command, Stdio};
    let node = params.str_of("node").unwrap_or("node");
    let path = std::env::var_os("PATH").unwrap_or_default();
    let changed: Vec<&(String, Vec<u8>)> = files
        .iter()
        .filter(|(p, _)| p.ends_with(".js") || p.ends_with(".mjs"))
        .filter(|(p, b)| !current.is_some_and(|c| c.iter().any(|(q, d)| q == p && d == b)))
        .collect();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    for batch in changed.chunks(4) {
        let mut running = Vec::new();
        for (name, bytes) in batch {
            let child = Command::new(node)
                .args(["--input-type=module", "--check"])
                .env_clear()
                .env("PATH", &path)
                .env("NODE_NO_WARNINGS", "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn();
            let mut child = match child {
                Ok(c) => c,
                Err(e) => return Some(format!("Node could not run to check the scripts ({e})")),
            };
            let input = bytes.clone();
            let stdin = child.stdin.take();
            // Written from its own thread, so a big script never blocks on a full pipe.
            let writer = std::thread::spawn(move || {
                if let Some(mut s) = stdin {
                    let _ = s.write_all(&input);
                }
            });
            running.push((name.as_str(), child, writer));
        }
        let mut problem = None;
        for (name, mut child, writer) in running {
            let status = loop {
                match child.try_wait() {
                    Ok(Some(s)) => break Some(s),
                    Ok(None) if std::time::Instant::now() < deadline => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break None;
                    }
                }
            };
            let _ = writer.join();
            let mut err = String::new();
            if let Some(e) = child.stderr.take() {
                let _ = e.take(8192).read_to_string(&mut err);
            }
            if problem.is_some() {
                continue;
            }
            match status {
                Some(s) if s.success() => {}
                Some(_) => {
                    let line = err
                        .lines()
                        .find(|l| l.contains("Error"))
                        .unwrap_or("a syntax error")
                        .trim()
                        .chars()
                        .take(160)
                        .collect::<String>();
                    problem = Some(format!("{name} does not parse: {line}"));
                }
                None => problem = Some(format!("checking {name} took too long")),
            }
        }
        if problem.is_some() {
            return problem;
        }
    }
    None
}

fn gate_json(g: &Gate, state: &str, why: &str) -> Value {
    json::obj([
        ("id", Value::from(g.id.as_str())),
        ("label", Value::from(g.label.as_str())),
        ("state", Value::from(state)),
        ("why", Value::from(why)),
    ])
}

fn source_words(source: &str) -> &'static str {
    match source {
        "repo" => "the repo",
        "ai" => "an AI builder",
        "wish" => "a wish",
        _ => "you",
    }
}

/// The change records and the files of changes waiting for a yes.
pub struct ChangeStore {
    dir: PathBuf,
}

impl ChangeStore {
    /// The change records under this home.
    pub fn open(home: &Path) -> ChangeStore {
        ChangeStore {
            dir: home.join("changes"),
        }
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    /// One change.
    pub fn get(&self, id: &str) -> Option<Value> {
        if !valid_id(id) {
            return None;
        }
        json::parse(&fs::read_to_string(self.path(id)).ok()?).ok()
    }

    /// Saves a change in one atomic write.
    pub fn save(&self, change: &Value) -> Result<(), String> {
        let id = change.str_of("id").unwrap_or("");
        if !valid_id(id) {
            return Err("a change needs a good id".into());
        }
        write_atomic(&self.path(id), change.to_pretty().as_bytes())
            .map_err(|e| format!("could not save the change: {e}"))
    }

    /// Every change, newest first (the ids start with their time).
    pub fn list(&self) -> Vec<Value> {
        let mut ids: Vec<String> = fs::read_dir(&self.dir)
            .map(|d| {
                d.flatten()
                    .filter_map(|e| {
                        let n = e.file_name().to_string_lossy().into_owned();
                        n.strip_suffix(".json")
                            .filter(|i| valid_id(i))
                            .map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();
        ids.sort();
        ids.reverse();
        ids.into_iter()
            .take(LIST_LIMIT)
            .filter_map(|id| self.get(&id))
            .collect()
    }

    /// The digest of the repo copy last taken for `unit`.
    pub fn repo_seen(&self, unit: &str) -> Option<String> {
        let v = json::parse(&fs::read_to_string(self.dir.join("repo.json")).ok()?).ok()?;
        v.str_of(unit).map(str::to_string)
    }

    /// Remembers the repo copy just taken.
    pub fn set_repo_seen(&self, unit: &str, digest: &str) {
        let path = self.dir.join("repo.json");
        let mut v = fs::read_to_string(&path)
            .ok()
            .and_then(|t| json::parse(&t).ok())
            .filter(|v| v.as_object().is_some())
            .unwrap_or(Value::Obj(Vec::new()));
        v.set(unit, Value::from(digest));
        let _ = write_atomic(&path, v.to_pretty().as_bytes());
    }

    fn files_dir(&self, id: &str) -> PathBuf {
        self.dir.join(id)
    }

    /// Keeps the files of a change waiting for a yes.
    pub fn stash(&self, id: &str, files: &Files) -> Result<(), String> {
        let base = self.files_dir(id);
        for (rel, bytes) in files {
            let p = base.join(rel);
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::write(&p, bytes).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// The kept files of a change waiting for a yes.
    pub fn unstash(&self, id: &str) -> Result<Files, String> {
        faces::collect(&self.files_dir(id), &[])
    }

    /// Lets the kept files go.
    pub fn drop_files(&self, id: &str) {
        let _ = fs::remove_dir_all(self.files_dir(id));
    }
}

/// What a proposed change says about itself.
pub struct Proposal<'a> {
    /// What it changes, in a few words.
    pub title: &'a str,
    /// Where it came from (see SOURCES).
    pub source: &'a str,
    /// The wish it answers, when there is one.
    pub wish: Option<&'a str>,
    /// What its builder says it checked.
    pub reported: Value,
}

fn new_id() -> String {
    format!("{:013}-{:06x}", now_ms(), random_u64() & 0x00ff_ffff)
}

fn set_state(change: &mut Value, state: &str, why: &str) {
    change.set("state", Value::from(state));
    change.set("why", Value::from(why));
}

impl Core {
    /// The versioned face served at `mount`, if any.
    pub fn versioned(&self, mount: &str) -> Option<Versioned> {
        self.faces.iter().find(|f| f.mount == mount).cloned()
    }

    fn versioned_unit(&self, unit: &str) -> Option<Versioned> {
        self.faces.iter().find(|f| f.unit == unit).cloned()
    }

    /// The store version and folder to serve `mount` from, when its unit is
    /// installed and the store is open; `None` serves the repo folder.
    pub fn face_version(&self, mount: &str) -> Option<(String, u64, PathBuf)> {
        let f = self.versioned(mount)?;
        let store = self.store.as_ref()?;
        let v = store.current(&f.unit).ok()?;
        let dir = store.version_files(&f.unit, v).ok()?;
        Some((f.unit, v, dir))
    }

    fn current_files(&self, unit: &str) -> Option<(u64, Files)> {
        let store = self.store.as_ref()?;
        let v = store.current(unit).ok()?;
        let dir = store.version_files(unit, v).ok()?;
        faces::collect(&dir, &[]).ok().map(|f| (v, f))
    }

    /// Takes the repo copy of every versioned face whose folder changed
    /// since it was last looked at (zenithd's start, and each time a face's
    /// page is asked for, so editing the repo still shows on a reload).
    pub fn sync_faces(&mut self) {
        let faces: Vec<(String, String)> = self
            .faces
            .iter()
            .map(|f| (f.mount.clone(), f.unit.clone()))
            .collect();
        for (mount, unit) in faces {
            // A rollback from the terminal while zenithd was stopped shows here.
            self.reconcile(&unit);
            self.sync_face(&mount);
        }
    }

    /// One face: see [`Core::sync_faces`].
    pub fn sync_face(&mut self, mount: &str) {
        let Some(face) = self.versioned(mount) else {
            return;
        };
        if self.store.is_none() {
            return;
        }
        let stamp = faces::stamp(&face.dir, &face.exclude);
        if self
            .face_stamps
            .iter()
            .any(|(u, s)| u == &face.unit && s == &stamp)
        {
            return;
        }
        self.face_stamps.retain(|(u, _)| u != &face.unit);
        self.face_stamps.push((face.unit.clone(), stamp));
        let files = match faces::collect(&face.dir, &face.exclude) {
            Ok(f) => f,
            Err(e) => {
                self.notice(format!(
                    "Could not take the {} face from the repo ({e}); Zenith keeps the version it has.",
                    face.mount
                ));
                return;
            }
        };
        let digest = faces::digest(&files);
        let installed = self
            .store
            .as_ref()
            .and_then(|s| s.units().ok())
            .is_some_and(|u| u.iter().any(|n| n == &face.unit));
        if installed {
            match self.changes.repo_seen(&face.unit) {
                Some(seen) if seen == digest => return,
                None => {
                    // Made before changes were recorded: the copy in use may be this one.
                    if self
                        .current_files(&face.unit)
                        .is_some_and(|(_, c)| faces::digest(&c) == digest)
                    {
                        self.changes.set_repo_seen(&face.unit, &digest);
                        return;
                    }
                }
                Some(_) => {}
            }
        }
        let title = if installed {
            format!("The {} face changed in the repo", face.mount)
        } else {
            format!("First copy of the {} face", face.mount)
        };
        let proposal = Proposal {
            title: &title,
            source: "repo",
            wish: None,
            reported: Value::Null,
        };
        match self.propose(&face.unit, files, &proposal) {
            // Taken once, whatever the gates said: a new edit makes a new digest.
            Ok(_) => self.changes.set_repo_seen(&face.unit, &digest),
            Err(e) => self.notice(format!(
                "Could not take the {} face from the repo: {e}.",
                face.mount
            )),
        }
    }

    /// Brings the change records in line with the version in use after a
    /// rollback or roll forward made outside Changes (the recovery page, the
    /// terminal): the change that made the live version is in use again, and
    /// one still marked live that is not is marked undone or replaced.
    pub fn reconcile(&mut self, unit: &str) {
        let Some(live) = self.store.as_ref().and_then(|s| s.current(unit).ok()) else {
            return;
        };
        for mut c in self.changes.list() {
            if c.str_of("unit") != Some(unit) {
                continue;
            }
            let Some(v) = c.get("version").and_then(Value::as_f64).map(|n| n as u64) else {
                continue;
            };
            let state = c.str_of("state").unwrap_or("").to_string();
            let now = now_ms();
            let next = match (v == live, state.as_str()) {
                (true, "undone" | "rolled-back") => {
                    // Rolled forward outside Changes: judged afresh and
                    // watched again, as Put it back does.
                    self.health.forget_alarms(unit, v, now);
                    c.set("installedAt", Value::from(now));
                    c.set(
                        "watchUntil",
                        Value::from(now + self.change_rules.quiet_ms()),
                    );
                    c.set("endedAt", Value::Null);
                    Some((
                        "watching",
                        "Rolled forward outside Changes; watched again while it is new.",
                    ))
                }
                (true, "replaced") => Some((
                    self.back_in_use(&c, unit, v, now),
                    "In use again after a rollback outside Changes.",
                )),
                (false, "watching" | "settled") if v > live => Some((
                    "undone",
                    "Rolled back outside Changes (the recovery page or the terminal).",
                )),
                (false, "watching" | "settled") => {
                    Some(("replaced", "A newer version went live on top of it."))
                }
                _ => None,
            };
            if let Some((state, why)) = next {
                set_state(&mut c, state, why);
                let _ = self.changes.save(&c);
            }
        }
    }

    /// Proposes a new version of a versioned face's unit: the gates decide
    /// whether it goes live now, waits for your yes, or is refused.
    pub fn propose(&mut self, unit: &str, files: Files, p: &Proposal) -> Result<Value, String> {
        let face = self
            .versioned_unit(unit)
            .ok_or_else(|| format!("{unit} is not a face Zenith keeps versions of"))?;
        if !SOURCES.contains(&p.source) {
            return Err(format!("source is one of {}", SOURCES.join(", ")));
        }
        if self.store.is_none() {
            return Err("the store is not open".into());
        }
        let current = self.current_files(unit);
        let (gates, outcome) = run_gates(
            &self.change_rules,
            p.source,
            &files,
            current.as_ref().map(|(_, f)| f),
            &p.reported,
        );
        let id = new_id();
        let title: String = p
            .title
            .chars()
            .filter(|c| !c.is_control())
            .take(120)
            .collect();
        let mut change = json::obj([
            ("id", Value::from(id.as_str())),
            ("unit", Value::from(unit)),
            ("face", Value::from(face.mount.as_str())),
            (
                "title",
                Value::from(if title.trim().is_empty() {
                    "A change"
                } else {
                    title.trim()
                }),
            ),
            ("source", Value::from(p.source)),
            ("wish", p.wish.map(Value::from).unwrap_or(Value::Null)),
            ("createdAt", Value::from(now_ms())),
            ("digest", Value::from(faces::digest(&files))),
            ("files", Value::from(files.len())),
            ("bytes", Value::from(total(&files))),
            ("gates", Value::Arr(gates)),
            ("reported", p.reported.clone()),
            (
                "base",
                current
                    .as_ref()
                    .map(|(v, _)| Value::from(*v))
                    .unwrap_or(Value::Null),
            ),
        ]);
        match outcome {
            "passed" => self.go_live(&mut change, &files)?,
            "held" => {
                self.changes.stash(&id, &files)?;
                set_state(&mut change, "held", "A check stopped it for your yes.");
            }
            _ => set_state(
                &mut change,
                "refused",
                "A check refused it; it never went live.",
            ),
        }
        self.changes.save(&change)?;
        match outcome {
            "held" => self.notice(format!(
                "A change to the {} face is waiting for your yes: {}. Changes has it.",
                face.mount,
                first_problem(&change)
            )),
            "refused" => self.notice(format!(
                "A change to the {} face was refused: {}. The version in use stays.",
                face.mount,
                first_problem(&change)
            )),
            _ => {}
        }
        Ok(change)
    }

    fn go_live(&mut self, change: &mut Value, files: &Files) -> Result<(), String> {
        let unit = change.str_of("unit").unwrap_or("").to_string();
        let store = self.store.as_ref().ok_or("the store is not open")?;
        let refs: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(p, b)| (p.as_str(), b.as_slice()))
            .collect();
        let installed = store
            .units()
            .map_err(|e| e.to_string())?
            .iter()
            .any(|n| n == &unit);
        let (from, to) = if installed {
            let from = store.current(&unit).map_err(|e| e.to_string())?;
            (
                Some(from),
                store.update(&unit, &refs).map_err(|e| e.to_string())?,
            )
        } else {
            (
                None,
                store.install(&unit, &refs).map_err(|e| e.to_string())?,
            )
        };
        let now = now_ms();
        change.set("version", Value::from(to));
        change.set("from", from.map(Value::from).unwrap_or(Value::Null));
        // What the page also loads, live, as it stood when this went live.
        if let Some(f) = self.versioned_unit(&unit) {
            change.set("dependsStamp", Value::from(faces::stamp_all(&f.depends)));
        }
        change.set("installedAt", Value::from(now));
        change.set(
            "watchUntil",
            Value::from(now + self.change_rules.quiet_ms()),
        );
        set_state(
            change,
            "watching",
            "Live on this computer and watched while it is new.",
        );
        // The change it replaces is no longer the one in use.
        let id = change.str_of("id").unwrap_or("").to_string();
        for mut older in self.changes.list() {
            if older.str_of("unit") == Some(unit.as_str())
                && older.str_of("id") != Some(id.as_str())
                && matches!(older.str_of("state"), Some("watching" | "settled"))
            {
                set_state(
                    &mut older,
                    "replaced",
                    "A newer change went live on top of it.",
                );
                let _ = self.changes.save(&older);
            }
        }
        Ok(())
    }

    /// Lets a change a gate stopped go live (your yes).
    pub fn allow_change(&mut self, id: &str) -> Result<Value, String> {
        let mut change = self
            .changes
            .get(id)
            .ok_or("There is no change with that id")?;
        if change.str_of("state") != Some("held") {
            return Err("Only a change waiting for your yes can be let through".into());
        }
        let unit = change.str_of("unit").unwrap_or("").to_string();
        let live = self.store.as_ref().and_then(|s| s.current(&unit).ok());
        let base = change.get("base").and_then(Value::as_f64).map(|n| n as u64);
        if live != base && change.str_of("source") != Some("repo") {
            return Err(
                "Another version went live since it was checked; propose it again so the checks see the version in use".into(),
            );
        }
        let files = self.changes.unstash(id)?;
        if faces::digest(&files) != change.str_of("digest").unwrap_or("") {
            return Err("Its files are not the ones the checks saw, so it stays waiting".into());
        }
        if live != base {
            // The repo copy is never proposed again by itself (its digest is
            // seen), so the checks run again here, against the version in use.
            let current = self.current_files(&unit).map(|(_, f)| f);
            let (gates, outcome) = run_gates(
                &self.change_rules,
                "repo",
                &files,
                current.as_ref(),
                &Value::Null,
            );
            change.set("gates", Value::Arr(gates));
            change.set("base", live.map(Value::from).unwrap_or(Value::Null));
            match outcome {
                "passed" => {}
                "held" => {
                    set_state(
                        &mut change,
                        "held",
                        "Checked again against the version in use; it still waits for your yes.",
                    );
                    self.changes.save(&change)?;
                    return Ok(change);
                }
                _ => {
                    set_state(
                        &mut change,
                        "refused",
                        "Checked again against the version in use: a check refused it.",
                    );
                    self.changes.save(&change)?;
                    self.changes.drop_files(id);
                    return Ok(change);
                }
            }
        }
        self.go_live(&mut change, &files)?;
        change.set("allowedAt", Value::from(now_ms()));
        self.changes.save(&change)?;
        self.changes.drop_files(id);
        Ok(change)
    }

    /// Refuses a change waiting for your yes.
    pub fn refuse_change(&mut self, id: &str) -> Result<Value, String> {
        let mut change = self
            .changes
            .get(id)
            .ok_or("There is no change with that id")?;
        if change.str_of("state") != Some("held") {
            return Err("Only a change waiting for your yes can be refused".into());
        }
        set_state(&mut change, "refused", "You said no; it never went live.");
        self.changes.save(&change)?;
        self.changes.drop_files(id);
        Ok(change)
    }

    /// The state of a change whose version is in use again: settled only
    /// when it started well, has no failures and its watch ran out (as
    /// `health_tick` settles); otherwise watched for the rest of it.
    fn back_in_use(&self, c: &Value, unit: &str, version: u64, now: u64) -> &'static str {
        let watch_over = c
            .get("watchUntil")
            .and_then(Value::as_f64)
            .is_none_or(|t| t as u64 <= now);
        if watch_over
            && self.health.is_good(unit, version)
            && self.health.failures(unit, version) == 0
        {
            "settled"
        } else {
            "watching"
        }
    }

    /// After a rollback lands on `version`, the change that made it is the
    /// one in use again (it had been replaced); a put-back change on top of
    /// it replaces it once more (`again`).
    fn below_changed(&mut self, unit: &str, version: Option<u64>, again: bool) {
        let Some(version) = version else {
            return;
        };
        for mut c in self.changes.list() {
            let same = c.str_of("unit") == Some(unit)
                && c.get("version").and_then(Value::as_f64).map(|n| n as u64) == Some(version);
            if !same {
                continue;
            }
            match (again, c.str_of("state")) {
                (false, Some("replaced")) => {
                    let state = self.back_in_use(&c, unit, version, now_ms());
                    set_state(
                        &mut c,
                        state,
                        "In use again: the change on top of it was put back.",
                    );
                }
                (true, Some("settled" | "watching")) => {
                    set_state(&mut c, "replaced", "A newer change went live on top of it.");
                }
                _ => continue,
            }
            let _ = self.changes.save(&c);
            return;
        }
    }

    /// Marks a change as seen, so Home stops pointing at it.
    pub fn change_seen(&mut self, id: &str) -> Result<Value, String> {
        let mut change = self
            .changes
            .get(id)
            .ok_or("There is no change with that id")?;
        change.set("seen", Value::Bool(true));
        self.changes.save(&change)?;
        Ok(change)
    }

    /// Undoes a live change in one move: its unit goes back to the version
    /// before it.
    pub fn undo_change(&mut self, id: &str) -> Result<Value, String> {
        let mut change = self
            .changes
            .get(id)
            .ok_or("There is no change with that id")?;
        let unit = change.str_of("unit").unwrap_or("").to_string();
        let version = change
            .get("version")
            .and_then(Value::as_f64)
            .map(|n| n as u64);
        let live = self.store.as_ref().and_then(|s| s.current(&unit).ok());
        if version.is_none() || version != live {
            return Err(
                "This change is not the one in use, so there is nothing to undo here".into(),
            );
        }
        if change.get("from").and_then(Value::as_f64).is_none() {
            return Err(
                "This was the first copy; there is no earlier version to go back to".into(),
            );
        }
        self.rollback(&unit)?;
        set_state(
            &mut change,
            "undone",
            "You undid it; the version before it is back.",
        );
        change.set("endedAt", Value::from(now_ms()));
        self.changes.save(&change)?;
        let from = change.get("from").and_then(Value::as_f64).map(|n| n as u64);
        self.below_changed(&unit, from, false);
        Ok(change)
    }

    /// Puts an undone or rolled-back change back in one move, and watches it again.
    pub fn forward_change(&mut self, id: &str) -> Result<Value, String> {
        let mut change = self
            .changes
            .get(id)
            .ok_or("There is no change with that id")?;
        if !matches!(change.str_of("state"), Some("undone" | "rolled-back")) {
            return Err("Only an undone or rolled-back change can be put back".into());
        }
        let unit = change.str_of("unit").unwrap_or("").to_string();
        let version = change
            .get("version")
            .and_then(Value::as_f64)
            .map(|n| n as u64);
        let from = change.get("from").and_then(Value::as_f64).map(|n| n as u64);
        let live = self.store.as_ref().and_then(|s| s.current(&unit).ok());
        if from.is_none() || live != from {
            return Err(
                "Something else changed since, so it cannot be put back in one move".into(),
            );
        }
        let store = self.store.as_ref().ok_or("the store is not open")?;
        let to = store.roll_forward(&unit).map_err(|e| e.to_string())?;
        if Some(to) != version {
            // Not the version this change made: undo the step and say so.
            let _ = store.rollback(&unit);
            return Err(
                "The version it would bring back is not this change's, so nothing changed".into(),
            );
        }
        if let Some(v) = version {
            self.health.forget_alarms(&unit, v, now_ms());
        }
        let now = now_ms();
        set_state(
            &mut change,
            "watching",
            "Put back by you; watched again while it is new.",
        );
        change.set("installedAt", Value::from(now));
        change.set(
            "watchUntil",
            Value::from(now + self.change_rules.quiet_ms()),
        );
        change.set("endedAt", Value::Null);
        self.changes.save(&change)?;
        self.below_changed(&unit, from, true);
        Ok(change)
    }

    /// Acts on health alarms and settles changes whose quiet period passed.
    /// Called about twice a second by zenithd's watch thread.
    pub fn health_tick(&mut self, now: u64, locked: bool) {
        for alarm in self.health.tick(now, locked) {
            self.on_alarm(&alarm, now);
        }
        if now < self.settle_at {
            return;
        }
        self.settle_at = now + 15_000;
        for mut c in self.changes.list() {
            let due = c
                .get("watchUntil")
                .and_then(Value::as_f64)
                .is_some_and(|w| (w as u64) <= now);
            let started = c.get("version").and_then(Value::as_f64).is_some_and(|v| {
                self.health
                    .is_good(c.str_of("unit").unwrap_or(""), v as u64)
            });
            let unit = c.str_of("unit").unwrap_or("").to_string();
            let v = c.get("version").and_then(Value::as_f64).map(|n| n as u64);
            let live = v.is_some() && self.store.as_ref().and_then(|s| s.current(&unit).ok()) == v;
            let clean = v.is_some_and(|v| self.health.failures(&unit, v) == 0);
            // A laptop asleep all through the watch proves nothing: it settles
            // only once it is in use, has started well and has not failed since.
            if c.str_of("state") == Some("watching") && due && started && live && clean {
                set_state(
                    &mut c,
                    "settled",
                    "Quiet on this computer for its whole watch.",
                );
                let _ = self.changes.save(&c);
            }
        }
    }

    fn on_alarm(&mut self, alarm: &crate::health::Alarm, now: u64) {
        let face = self
            .versioned_unit(&alarm.unit)
            .map(|f| f.mount)
            .unwrap_or_else(|| alarm.unit.clone());
        let why = if alarm.why.is_empty() {
            alarm.label.clone()
        } else {
            format!("{} ({})", alarm.label, alarm.why)
        };
        let change = self.changes.list().into_iter().find(|c| {
            c.str_of("unit") == Some(alarm.unit.as_str())
                && c.get("version").and_then(Value::as_f64).map(|n| n as u64) == Some(alarm.version)
        });
        let live = self
            .store
            .as_ref()
            .and_then(|s| s.current(&alarm.unit).ok());
        if alarm.action == Action::Note {
            self.notice(format!(
                "The {face} face, version {}, {why}.",
                alarm.version
            ));
            return;
        }
        let from = change
            .as_ref()
            .and_then(|c| c.get("from"))
            .and_then(Value::as_f64)
            .map(|n| n as u64);
        let watching = change.as_ref().and_then(|c| c.str_of("state")) == Some("watching");
        if live != Some(alarm.version) {
            // An old page of a version no longer in use: nothing to do or say.
            return;
        }
        let deps_now = self
            .versioned_unit(&alarm.unit)
            .map(|f| faces::stamp_all(&f.depends));
        let deps_then = change
            .as_ref()
            .and_then(|c| c.str_of("dependsStamp"))
            .map(str::to_string);
        let reason_not = if deps_then.is_some() && deps_now != deps_then {
            Some(
                "what it loads from the repo (zenith-ui) changed since it went live, so the trouble may be there"
                    .to_string(),
            )
        } else if !watching {
            Some("it is not a new change being watched".to_string())
        } else if from.is_none() {
            Some("there is no earlier version".to_string())
        } else if !from.is_some_and(|f| self.health.is_good(&alarm.unit, f)) {
            Some(
                "the version before it never started well either, so the trouble may be elsewhere"
                    .to_string(),
            )
        } else if !self.health.may_roll_back(&alarm.unit, now) {
            Some("Zenith already put an earlier version back a few minutes ago".to_string())
        } else {
            None
        };
        if let Some(not) = reason_not {
            self.notice(format!(
                "The {face} face, version {}, {why}. Zenith did not roll it back by itself: {not}. The recovery page can.",
                alarm.version
            ));
            return;
        }
        match self.rollback(&alarm.unit) {
            Ok(_) => {
                self.health.rolled_back(&alarm.unit, alarm.version, &why, now);
                if let Some(mut c) = change {
                    set_state(&mut c, "rolled-back", &format!("Put back by itself: it {why}."));
                    c.set("endedAt", Value::from(now));
                    let _ = self.changes.save(&c);
                }
                self.below_changed(&alarm.unit, from, false);
                self.notice(format!(
                    "Zenith put the last good {face} face (version {}) back by itself: version {} {why}. Changes can put it back if you want.",
                    from.unwrap_or(0),
                    alarm.version
                ));
            }
            Err(e) => self.notice(format!(
                "The {face} face, version {}, {why}, and rolling it back did not work: {e}. The recovery page can try.",
                alarm.version
            )),
        }
    }

    /// Everything the Changes dialog shows.
    pub fn changes_json(&self) -> Value {
        let now = now_ms();
        let live = |unit: &str| self.store.as_ref().and_then(|s| s.current(unit).ok());
        let all = self.changes.list();
        // Put it back works only for the newest change a rollback left, while
        // the version it went back to is still the one in use.
        let can_forward = |c: &Value| {
            let unit = c.str_of("unit").unwrap_or("");
            let from = c.get("from").and_then(Value::as_f64).map(|n| n as u64);
            matches!(c.str_of("state"), Some("undone" | "rolled-back"))
                && from.is_some()
                && from == live(unit)
                && all
                    .iter()
                    .find(|o| {
                        o.str_of("unit") == Some(unit)
                            && matches!(o.str_of("state"), Some("undone" | "rolled-back"))
                            && o.get("from").and_then(Value::as_f64).map(|n| n as u64) == from
                    })
                    .and_then(|o| o.str_of("id"))
                    == c.str_of("id")
        };
        let list: Vec<Value> = all
            .iter()
            .cloned()
            .map(|mut c| {
                let unit = c.str_of("unit").unwrap_or("").to_string();
                let v = c.get("version").and_then(Value::as_f64).map(|n| n as u64);
                c.set("canForward", Value::Bool(can_forward(&c)));
                c.set("live", Value::Bool(v.is_some() && v == live(&unit)));
                c.set(
                    "health",
                    v.map(|v| self.health.summary(&unit, v))
                        .unwrap_or(Value::Null),
                );
                c
            })
            .collect();
        let watching = list
            .iter()
            .filter(|c| c.str_of("state") == Some("watching"))
            .count();
        // What Home points at: a change put back by itself, or one waiting for
        // your yes, not yet seen.
        let attention: Vec<Value> = list
            .iter()
            .filter(|c| {
                matches!(c.str_of("state"), Some("rolled-back" | "held"))
                    && c.get("seen") != Some(&Value::Bool(true))
            })
            .take(3)
            .cloned()
            .collect();
        let rings: Vec<Value> = self
            .change_rules
            .rings
            .iter()
            .enumerate()
            .map(|(i, r)| {
                json::obj([
                    ("id", Value::from(r.id.as_str())),
                    ("label", Value::from(r.label.as_str())),
                    ("quietMinutes", Value::from(r.quiet_ms / 60_000)),
                    (
                        "waiting",
                        r.waiting.as_deref().map(Value::from).unwrap_or(Value::Null),
                    ),
                    ("watching", Value::from(if i == 0 { watching } else { 0 })),
                ])
            })
            .collect();
        let units: Vec<Value> = self
            .faces
            .iter()
            .map(|f| {
                let v = live(&f.unit);
                json::obj([
                    ("unit", Value::from(f.unit.as_str())),
                    ("face", Value::from(f.mount.as_str())),
                    ("version", v.map(Value::from).unwrap_or(Value::Null)),
                    (
                        "servedFrom",
                        Value::from(if v.is_some() { "store" } else { "repo" }),
                    ),
                ])
            })
            .collect();
        json::obj([
            ("now", Value::from(now)),
            ("changes", Value::Arr(list)),
            ("attention", Value::Arr(attention)),
            ("rings", Value::Arr(rings)),
            ("units", Value::Arr(units)),
        ])
    }
}

fn first_problem(change: &Value) -> String {
    change
        .get("gates")
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .find(|g| matches!(g.str_of("state"), Some("stopped" | "refused")))
        .and_then(|g| g.str_of("why"))
        .unwrap_or("a check did not pass")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> Rules {
        Rules::from(
            &json::parse(include_str!("../registry/gates.json")).unwrap(),
            &json::parse(include_str!("../registry/rings.json")).unwrap(),
        )
    }

    fn files(pairs: &[(&str, &str)]) -> Files {
        pairs
            .iter()
            .map(|(p, t)| (p.to_string(), t.as_bytes().to_vec()))
            .collect()
    }

    const PAGE: &str = "<!doctype html><title>shell</title><script src=\"src/app.js\"></script>";

    #[test]
    fn the_health_script_goes_right_after_the_doctype() {
        fn at(p: &str) -> &str {
            &p[..inject_at(p)]
        }
        assert_eq!(at("<!doctype html><title>x"), "<!doctype html>");
        assert_eq!(
            at("\u{feff}\n <!DOCTYPE html>\n<html>"),
            "\u{feff}\n <!DOCTYPE html>"
        );
        assert_eq!(
            at("<!-- SPDX -->\n<!-- two --><!doctype html><p>"),
            "<!-- SPDX -->\n<!-- two --><!doctype html>"
        );
        assert_eq!(at("<p>no doctype</p>"), "");
        assert_eq!(at("<!-- never closed <!doctype html>"), "");
        assert_eq!(at(""), "");
    }

    #[test]
    fn gates_pass_stop_or_refuse_as_the_registry_says() {
        let r = rules();
        let base = files(&[
            ("index.html", PAGE),
            (
                "src/app.js",
                "fetch('/api/x'); const ns = 'http://www.w3.org/2000/svg';",
            ),
            ("tests/a.test.mjs", "test('a'); test('b');"),
        ]);
        let (_, out) = run_gates(&r, "repo", &base, Some(&base), &Value::Null);
        assert_eq!(out, "passed");
        // A new web address stops for a human; so does text run as code.
        let mut far = base.clone();
        far[1].1 = b"fetch('https://tracker.example/x')".to_vec();
        let (g, out) = run_gates(&r, "repo", &far, Some(&base), &Value::Null);
        assert_eq!(out, "held");
        assert!(g.iter().any(|x| x
            .str_of("why")
            .unwrap_or("")
            .contains("https://tracker.example")));
        let mut ev = base.clone();
        ev[1].1 = b"eval('1')".to_vec();
        assert_eq!(
            run_gates(&r, "repo", &ev, Some(&base), &Value::Null).1,
            "held"
        );
        // Protocol-relative and upper-case addresses are new web addresses too.
        for far_js in [
            "fetch('//evil.example/x')",
            "fetch('HTTPS://Tracker.Example/x')",
        ] {
            let mut t = base.clone();
            t[1].1 = far_js.as_bytes().to_vec();
            assert_eq!(
                run_gates(&r, "repo", &t, Some(&base), &Value::Null).1,
                "held",
                "{far_js}"
            );
        }
        // Fewer tests stop; a page zenithd cannot watch or broken JSON is refused.
        let mut fewer = base.clone();
        fewer[2].1 = b"test('a');".to_vec();
        assert_eq!(
            run_gates(&r, "repo", &fewer, Some(&base), &Value::Null).1,
            "held"
        );
        let mut blind = base.clone();
        blind[0].1 = b"<p>no doctype</p>".to_vec();
        assert_eq!(
            run_gates(&r, "repo", &blind, Some(&base), &Value::Null).1,
            "refused"
        );
        let mut bad = base.clone();
        bad.push(("src/settings.json".into(), b"{nope".to_vec()));
        assert_eq!(
            run_gates(&r, "repo", &bad, Some(&base), &Value::Null).1,
            "refused"
        );
        // An AI builder's change needs a critic's pass and screens; a fail refuses.
        assert_eq!(
            run_gates(&r, "ai", &base, Some(&base), &Value::Null).1,
            "held"
        );
        let ok = json::parse(
            r#"{"critic":{"by":"gemini-neon","verdict":"pass"},"screens":{"by":"forge_shot","verdict":"pass"}}"#,
        )
        .unwrap();
        assert_eq!(run_gates(&r, "ai", &base, Some(&base), &ok).1, "passed");
        let no = json::parse(r#"{"critic":{"by":"gemini-neon","verdict":"fail"}}"#).unwrap();
        assert_eq!(run_gates(&r, "ai", &base, Some(&base), &no).1, "refused");
        // A page that would blind the health watch is refused: a base address,
        // its own security policy (any quoting), or saying it is ready early.
        for page in [
            r#"<!doctype html><head><base href="http://x/"></head>"#,
            r#"<!doctype html><meta http-equiv='Content-Security-Policy' content="script-src 'none'">"#,
            r#"<!doctype html><meta http-equiv=content-security-policy content=x>"#,
            r#"<!doctype html><html data-ready="true"><body></body></html>"#,
            r#"<!-- <!doctype html> --><p>doctype only in a comment</p>"#,
        ] {
            let mut t = base.clone();
            t[0].1 = page.as_bytes().to_vec();
            assert_eq!(
                run_gates(&r, "repo", &t, Some(&base), &Value::Null).1,
                "refused",
                "{page}"
            );
        }
        // ... and the tricks around the plain checks: an entity in the
        // policy's name, a '>' inside an earlier attribute, a second <html>.
        for page in [
            r#"<!doctype html><meta http-equiv="Content&#45;Security-Policy" content="x">"#,
            r#"<!doctype html><meta content="a>b" http-equiv=refresh>"#,
            r#"<!doctype html><html lang=en><body></body><html data-ready="true">"#,
            r#"<!-- not closed <!doctype html><title>x</title>"#,
        ] {
            let mut t = base.clone();
            t[0].1 = page.as_bytes().to_vec();
            assert_eq!(
                run_gates(&r, "repo", &t, Some(&base), &Value::Null).1,
                "refused",
                "{page}"
            );
        }
        // A comment before the doctype is fine, as in browsers.
        let mut spdx = base.clone();
        spdx[0].1 = b"<!-- SPDX: GPL-3.0 -->\n<!doctype html><title>x</title>".to_vec();
        assert_eq!(
            run_gates(&r, "repo", &spdx, Some(&base), &Value::Null).1,
            "passed"
        );
        // Text zenithd serves that is not UTF-8 would not load at all.
        for (i, name) in [(0, "index.html"), (1, "src/app.js")] {
            let mut t = base.clone();
            t[i].1 = b"<!doctype html><title>Caf\xe9</title>".to_vec();
            let (g, out) = run_gates(&r, "repo", &t, Some(&base), &Value::Null);
            assert_eq!(out, "refused", "{name}: {g:?}");
        }
        // A web address in a comment is prose, not a new permission.
        let mut prose = base.clone();
        prose[1].1 = b"// see https://developer.mozilla.org/x\nfetch('/api/x');".to_vec();
        assert_eq!(
            run_gates(&r, "repo", &prose, Some(&base), &Value::Null).1,
            "passed"
        );
        // A script that does not parse is refused (when Node is here to check it).
        let mut broken = base.clone();
        broken[1].1 = b"export const = ;".to_vec();
        let (g, out) = run_gates(&r, "repo", &broken, Some(&base), &Value::Null);
        let node_here = std::process::Command::new("node")
            .arg("--version")
            .output()
            .is_ok();
        if node_here {
            assert_eq!(out, "refused", "{g:?}");
        }
        // The size budget.
        let mut big = base.clone();
        big.push(("src/big.js".into(), vec![b'a'; 5_000_000]));
        assert_eq!(
            run_gates(&r, "repo", &big, Some(&base), &Value::Null).1,
            "held"
        );
    }
}
