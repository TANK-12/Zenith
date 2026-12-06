//! Native Rust Mission Control app (`mission`): live read-only dashboard of Relay
//! tasks, Zenith wishes & gated changes, and undoable Workflow starters.

use crate::json::{self, Value};
use crate::util::{json_err, json_ok, next_id, read_json_file, write_atomic};
use crate::AppContext;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_SCAN_TASKS: usize = 80;
const MAX_TASK_READ_BYTES: usize = 32_768;
const MAX_WORKFLOWS: usize = 100;
const MAX_UNDO: usize = 25;

#[derive(Clone, Debug)]
struct Workflow {
    id: String,
    title: String,
    folder: String,
    prompt: String,
    builtin: bool,
}

impl Workflow {
    fn to_json(&self) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("title", Value::from(self.title.as_str())),
            ("folder", Value::from(self.folder.as_str())),
            ("prompt", Value::from(self.prompt.as_str())),
            ("builtin", Value::from(self.builtin)),
        ])
    }

    fn from_json(v: &Value) -> Option<Workflow> {
        let id = v.str_of("id")?.trim();
        let title = v.str_of("title")?.trim();
        let prompt = v.str_of("prompt")?.trim();
        if id.is_empty() || title.is_empty() || prompt.is_empty() {
            return None;
        }
        Some(Workflow {
            id: id.chars().take(64).collect(),
            title: title.chars().take(120).collect(),
            folder: v
                .str_of("folder")
                .unwrap_or("~/Zenith")
                .trim()
                .chars()
                .take(160)
                .collect(),
            prompt: prompt.chars().take(2000).collect(),
            builtin: false,
        })
    }
}

fn starter_workflows() -> Vec<Workflow> {
    vec![
        Workflow {
            id: "starter-zenith-check".into(),
            title: "Zenith full verification & release audit".into(),
            folder: "~/Zenith".into(),
            prompt: "Run bin/zenith-dev check --tests and bin/zenith-dev release --audit-repo, fix any regressions, and update docs/STATUS.json.".into(),
            builtin: true,
        },
        Workflow {
            id: "starter-port-app".into(),
            title: "Port next Forge app to Zenith Rust hub".into(),
            folder: "~/Zenith".into(),
            prompt: "Pick the next unported Forge app, add its pure-Rust backend in crates/zenith-hub, its plain ES module in packages/zenith-apps, and one entry in crates/zenithd/registry/hub-apps.json with tests and headless screenshot.".into(),
            builtin: true,
        },
        Workflow {
            id: "starter-ui-review".into(),
            title: "Headless visual check across Zenith looks".into(),
            folder: "~/Zenith".into(),
            prompt: "Capture headless screenshots across Zenith, Khora, Solis and Chiral looks at 1536x864 and 390x844 phone width, and fix any layout or contrast issues.".into(),
            builtin: true,
        },
    ]
}

#[derive(Clone, Debug, Default)]
struct WorkflowStore {
    custom: Vec<Workflow>,
    undo: Vec<(String, Vec<Workflow>)>,
}

impl WorkflowStore {
    fn path(home: &Path) -> PathBuf {
        home.join("apps").join("mission").join("workflows.json")
    }

    fn load(home: &Path) -> Result<WorkflowStore, String> {
        let Some(v) = read_json_file(&Self::path(home), 1024 * 1024)? else {
            return Ok(WorkflowStore::default());
        };
        let custom = v
            .get("workflows")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Workflow::from_json)
                    .take(MAX_WORKFLOWS)
                    .collect()
            })
            .unwrap_or_default();
        let undo = v
            .get("undo")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|u| {
                        let why = u.str_of("why")?.to_string();
                        let list = u
                            .get("workflows")
                            .and_then(Value::as_array)?
                            .iter()
                            .filter_map(Workflow::from_json)
                            .take(MAX_WORKFLOWS)
                            .collect();
                        Some((why, list))
                    })
                    .take(MAX_UNDO)
                    .collect()
            })
            .unwrap_or_default();
        Ok(WorkflowStore { custom, undo })
    }

    fn save(&self, home: &Path) -> Result<(), String> {
        let doc = json::obj([
            (
                "workflows",
                Value::Arr(self.custom.iter().map(Workflow::to_json).collect()),
            ),
            (
                "undo",
                Value::Arr(
                    self.undo
                        .iter()
                        .map(|(why, list)| {
                            json::obj([
                                ("why", Value::from(why.as_str())),
                                (
                                    "workflows",
                                    Value::Arr(list.iter().map(Workflow::to_json).collect()),
                                ),
                            ])
                        })
                        .collect(),
                ),
            ),
        ]);
        write_atomic(&Self::path(home), doc.to_pretty().as_bytes())
    }
}

/// Normalises Relay task statuses into Mission Control's five calm buckets.
pub fn bucket_of(status: &str) -> &'static str {
    let low = status.trim().to_ascii_lowercase();
    if low.starts_with("blocked") {
        "needs_you"
    } else if low == "running" {
        "running"
    } else if low.starts_with("waiting") || low == "continue" || low == "queued" || low == "pending"
    {
        "waiting"
    } else if low == "done" {
        "done"
    } else if low == "failed" || low == "stopped" || low == "error" {
        "failed"
    } else {
        "waiting"
    }
}

/// Parses a Relay Markdown task file's frontmatter and `## State` tail safely.
pub fn parse_relay_task(
    text: &str,
    fallback_name: &str,
    mtime_ms: u64,
    home_prefix: &str,
) -> Value {
    let mut id = String::new();
    let mut title = String::new();
    let mut goal = "inbox".to_string();
    let mut fm_status = String::new();
    let mut folder = String::new();
    let mut model = String::new();
    let mut attempts = 0u64;

    let mut lines = text.lines();
    if lines.next().map(str::trim) == Some("---") {
        for line in lines.by_ref() {
            if line.trim() == "---" {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim();
                let val = v.trim().trim_matches('"').trim_matches('\'');
                match key {
                    "id" => id = val.to_string(),
                    "title" => title = val.to_string(),
                    "goal" => goal = val.to_string(),
                    "status" => fm_status = val.to_string(),
                    "folder" => folder = redact_home(val, home_prefix),
                    "rh_label" => model = val.to_string(),
                    "ran_on" if model.is_empty() => model = val.to_string(),
                    "attempts" => attempts = val.parse().unwrap_or(0),
                    _ => {}
                }
            }
        }
    }

    // Extract ## State section and trailing `- status: ...` line if present.
    let mut state_lines = Vec::new();
    let mut state_status = String::new();
    if let Some(idx) = text.find("\n## State") {
        for l in text[idx + "\n## State".len()..].lines() {
            let trimmed = l.trim();
            if trimmed.starts_with("## ") {
                break;
            }
            if let Some(rest) = trimmed
                .strip_prefix("- status:")
                .or_else(|| trimmed.strip_prefix("status:"))
            {
                state_status = rest.trim().to_string();
            } else if !trimmed.is_empty() {
                state_lines.push(redact_home(trimmed, home_prefix));
            }
        }
    }

    let effective_status = if fm_status == "running" {
        "running".to_string()
    } else if !state_status.is_empty() && state_status != "not started" {
        state_status
    } else if !fm_status.is_empty() {
        fm_status
    } else {
        "queued".to_string()
    };

    if id.is_empty() {
        id = fallback_name
            .split('-')
            .next()
            .unwrap_or(fallback_name)
            .to_string();
    }
    if title.is_empty() {
        title = fallback_name.trim_end_matches(".md").replace('-', " ");
    }
    let summary: String = state_lines
        .into_iter()
        .rev()
        .take(5)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .take(900)
        .collect();

    let bucket = bucket_of(&effective_status);
    json::obj([
        ("id", Value::from(id)),
        ("title", Value::from(title)),
        ("goal", Value::from(goal)),
        ("status", Value::from(effective_status)),
        ("bucket", Value::from(bucket)),
        ("folder", Value::from(folder)),
        ("model", Value::from(model)),
        ("attempts", Value::from(attempts)),
        ("updatedAt", Value::from(mtime_ms)),
        ("summary", Value::from(summary)),
    ])
}

fn redact_home(s: &str, home_prefix: &str) -> String {
    if !home_prefix.is_empty() && home_prefix != "/" && s.contains(home_prefix) {
        s.replace(home_prefix, "~")
    } else {
        s.to_string()
    }
}

fn scan_relay_tasks(user_home: &Path) -> Vec<Value> {
    let tasks_root = user_home.join(".local/share/forge/relay/tasks");
    let Ok(top) = fs::read_dir(&tasks_root) else {
        return Vec::new();
    };
    let home_str = user_home.to_string_lossy().into_owned();
    let mut candidates: Vec<(u64, PathBuf)> = Vec::new();

    for entry in top.flatten() {
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        let dir_name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if matches!(dir_name, "artifacts" | "evidence")
            || dir_name.ends_with("-harness")
            || dir_name.ends_with("-evidence")
        {
            continue;
        }
        let Ok(sub) = fs::read_dir(&p) else {
            continue;
        };
        for f in sub.flatten() {
            let fp = f.path();
            if fp.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let Ok(fmeta) = fs::symlink_metadata(&fp) else {
                continue;
            };
            if !fmeta.is_file() || fmeta.file_type().is_symlink() {
                continue;
            }
            let mtime = fmeta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            candidates.push((mtime, fp));
        }
    }

    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    candidates.truncate(MAX_SCAN_TASKS);

    let mut out = Vec::new();
    for (mtime, path) in candidates {
        let Ok(mut file) = fs::File::open(&path) else {
            continue;
        };
        let mut buf = vec![0u8; MAX_TASK_READ_BYTES];
        let Ok(n) = file.read(&mut buf) else {
            continue;
        };
        buf.truncate(n);
        let text = String::from_utf8_lossy(&buf);
        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("task.md");
        out.push(parse_relay_task(&text, fname, mtime, &home_str));
    }
    out
}

fn scan_zenith_records(dir: &Path, limit: usize) -> Vec<Value> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(u64, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("json") {
                return None;
            }
            let m = fs::symlink_metadata(&p).ok()?;
            if !m.is_file() || m.file_type().is_symlink() || m.len() > 131_072 {
                return None;
            }
            let mt = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            Some((mt, p))
        })
        .collect();
    files.sort_by_key(|a| std::cmp::Reverse(a.0));
    files
        .into_iter()
        .take(limit)
        .filter_map(|(_, p)| {
            let txt = fs::read_to_string(p).ok()?;
            json::parse(&txt).ok()
        })
        .collect()
}

fn build_payload(ctx: &AppContext<'_>, wf_store: &WorkflowStore, what: Option<String>) -> Value {
    let tasks = scan_relay_tasks(ctx.user_home);
    let mut needs_you = 0usize;
    let mut running = 0usize;
    let mut waiting = 0usize;
    let mut done = 0usize;
    let mut failed = 0usize;
    for t in &tasks {
        match t.str_of("bucket").unwrap_or("waiting") {
            "needs_you" => needs_you += 1,
            "running" => running += 1,
            "done" => done += 1,
            "failed" => failed += 1,
            _ => waiting += 1,
        }
    }

    let wishes = scan_zenith_records(&ctx.home.join("records/wishes"), 25);
    let changes = scan_zenith_records(&ctx.home.join("changes"), 25);

    let mut workflows: Vec<Value> = starter_workflows().iter().map(Workflow::to_json).collect();
    workflows.extend(wf_store.custom.iter().map(Workflow::to_json));

    let mut out = json::obj([
        ("tasks", Value::Arr(tasks)),
        ("wishes", Value::Arr(wishes)),
        ("changes", Value::Arr(changes)),
        ("workflows", Value::Arr(workflows)),
        (
            "counts",
            json::obj([
                ("needsYou", Value::from(needs_you)),
                ("running", Value::from(running)),
                ("waiting", Value::from(waiting)),
                ("done", Value::from(done)),
                ("failed", Value::from(failed)),
                ("canUndo", Value::from(!wf_store.undo.is_empty())),
            ]),
        ),
    ]);
    if let Some(w) = what {
        out.set("what", Value::from(w));
    }
    out
}

/// Dispatches `/api/app/mission/*` requests.
pub fn handle(
    ctx: &AppContext<'_>,
    method: &str,
    subpath: &str,
    _query: &str,
    body_str: &str,
) -> (u16, String) {
    if ctx.remote {
        return json_err(403, "Mission Control runs only on the main machine");
    }
    let mut store = match WorkflowStore::load(ctx.home) {
        Ok(s) => s,
        Err(e) => {
            return json_err(
                500,
                format!("could not load Mission Control workflows: {e}"),
            )
        }
    };

    match (method, subpath) {
        ("GET", "") => json_ok(&build_payload(ctx, &store, None)),
        ("POST", "workflow") => {
            let Ok(body) = json::parse(body_str) else {
                return json_err(400, "invalid JSON");
            };
            let action = body.str_of("action").unwrap_or("add");
            let prev = store.custom.clone();
            let what = match action {
                "add" => {
                    if store.custom.len() >= MAX_WORKFLOWS {
                        return json_err(400, "maximum custom workflows reached");
                    }
                    let title = body.str_of("title").unwrap_or("").trim();
                    let prompt = body.str_of("prompt").unwrap_or("").trim();
                    let folder = body.str_of("folder").unwrap_or("~/Zenith").trim();
                    if title.is_empty() || prompt.is_empty() {
                        return json_err(400, "enter both a workflow title and prompt");
                    }
                    let wf = Workflow {
                        id: next_id("wf"),
                        title: title.chars().take(120).collect(),
                        folder: if folder.is_empty() {
                            "~/Zenith".into()
                        } else {
                            folder.chars().take(160).collect()
                        },
                        prompt: prompt.chars().take(2000).collect(),
                        builtin: false,
                    };
                    let said = format!("Saved workflow {}", wf.title);
                    store.custom.insert(0, wf);
                    said
                }
                "delete" => {
                    let id = body.str_of("id").unwrap_or("");
                    let Some(pos) = store.custom.iter().position(|w| w.id == id) else {
                        return json_err(404, "custom workflow not found");
                    };
                    let removed = store.custom.remove(pos);
                    format!("Removed workflow {}", removed.title)
                }
                _ => return json_err(400, "unknown workflow action"),
            };
            store.undo.push((what.clone(), prev));
            if store.undo.len() > MAX_UNDO {
                store.undo.remove(0);
            }
            if let Err(e) = store.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&build_payload(ctx, &store, Some(what)))
        }
        ("POST", "undo") => {
            let Some((why, prev)) = store.undo.pop() else {
                return json_ok(&build_payload(ctx, &store, Some("Nothing to undo".into())));
            };
            store.custom = prev;
            if let Err(e) = store.save(ctx.home) {
                return json_err(500, e);
            }
            json_ok(&build_payload(ctx, &store, Some(format!("Undid: {why}"))))
        }
        _ => json_err(404, "unknown Mission Control endpoint"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::now_ms;

    #[test]
    fn mission_scans_relay_tasks_redacts_home_and_manages_workflows_with_undo() {
        let root = std::env::temp_dir().join(format!(
            "zenith-mission-test-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let zhome = root.join("zhome");
        let uhome = root.join("uhome");
        let inbox = uhome.join(".local/share/forge/relay/tasks/inbox");
        fs::create_dir_all(&inbox).unwrap();
        let sample = format!(
            "---\nid: 1850\ntitle: Zenith Rust Hub\nstatus: running\nfolder: {}/Zenith\nrh_label: Gemini 4 Carbon\n---\n\n## State\n- Built hub\n- status: continue\n",
            uhome.display()
        );
        fs::write(inbox.join("1850-zenith.md"), sample).unwrap();

        let ctx = AppContext {
            home: &zhome,
            user_home: &uhome,
            forge_root: &root,
            repo_root: &root,
            remote: false,
            activity: &[],
            notices: &[],
        };

        let (c, b) = handle(&ctx, "GET", "", "", "");
        assert_eq!(c, 200);
        let v = json::parse(&b).unwrap();
        let tasks = v.get("tasks").unwrap().as_array().unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].str_of("bucket"), Some("running"));
        assert_eq!(tasks[0].str_of("folder"), Some("~/Zenith"));

        let (cw, bw) = handle(
            &ctx,
            "POST",
            "workflow",
            "",
            r#"{"action":"add","title":"Nightly sweep","folder":"~/Zenith","prompt":"Run sweep"}"#,
        );
        assert_eq!(cw, 200);
        assert!(bw.contains("Nightly sweep"));

        let (cu, bu) = handle(&ctx, "POST", "undo", "", "{}");
        assert_eq!(cu, 200);
        let vu = json::parse(&bu).unwrap();
        assert!(!vu
            .get("workflows")
            .unwrap()
            .to_json()
            .contains("Nightly sweep"));

        let _ = fs::remove_dir_all(&root);
    }
}
