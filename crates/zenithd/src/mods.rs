//! Isolated Zenith `mods/` loader, static safety auditor, one-move undo/redo
//! revision store, and shareable `.zenith-mod.json` / `.seed.json` bundle
//! import/export.
//!
//! All user mods live under `ZENITH_HOME/mods/` — never inside Zenith's core
//! repo or binaries. Every mod passes `audit_mod` before installing, runs in a
//! strict null-origin CSP sandbox (`/mods/:id/...`) or allowlisted CSS tokens,
//! pauses completely under `--safe-mode`, and undoes/redoes in one move.

use crate::crypto;
use crate::json::{self, Value};
use crate::util::{now_ms, write_atomic};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Declarative limits from `registry/mods.json`.
#[derive(Clone, Debug)]
pub struct Rules {
    /// Default SEED base URL (loopback only).
    pub seed_url: String,
    /// Allowed mod kinds.
    pub allowed_kinds: Vec<String>,
    /// Allowed capabilities.
    pub allowed_capabilities: Vec<String>,
    /// Capabilities that require explicit approval (`allowRestricted`).
    pub restricted_capabilities: Vec<String>,
    /// Allowlisted CSS custom properties for `zenith_tweak` / `seed_tweak`.
    pub allowed_theme_tokens: Vec<String>,
    /// Maximum files per mod.
    pub max_files: usize,
    /// Maximum single file size in bytes.
    pub max_file_bytes: usize,
    /// Maximum total mod size in bytes.
    pub max_total_bytes: usize,
    /// Maximum undoable revisions kept.
    pub max_revisions: usize,
}

impl Rules {
    /// Loads rules from `registry/mods.json` with safe defaults.
    pub fn from(v: &Value) -> Rules {
        let list = |k: &str, def: &[&str]| -> Vec<String> {
            v.get(k)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect::<Vec<_>>()
                })
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| def.iter().map(|s| (*s).to_string()).collect())
        };
        let num = |k: &str, def: usize, top: f64| {
            v.get(k)
                .and_then(Value::as_f64)
                .filter(|n| *n >= 1.0 && *n <= top)
                .map_or(def, |n| n as usize)
        };
        Rules {
            seed_url: v
                .str_of("seedUrl")
                .unwrap_or("http://127.0.0.1:8544")
                .to_string(),
            allowed_kinds: list(
                "allowedKinds",
                &[
                    "tool",
                    "app",
                    "game",
                    "document",
                    "zenith_tweak",
                    "seed_tweak",
                ],
            ),
            allowed_capabilities: list(
                "allowedCapabilities",
                &["ui:panel", "ui:theme", "storage:self", "network:fetch"],
            ),
            restricted_capabilities: list("restrictedCapabilities", &["network:fetch"]),
            allowed_theme_tokens: list(
                "allowedThemeTokens",
                &[
                    "--z-accent",
                    "--z-accent-soft",
                    "--z-accent-ink",
                    "--z-bg",
                    "--z-surface",
                    "--z-surface-2",
                    "--z-radius-s",
                    "--z-radius-m",
                    "--z-radius-l",
                    "--seed-bg",
                    "--seed-panel",
                    "--seed-panel-2",
                    "--seed-border",
                    "--seed-text",
                    "--seed-muted",
                    "--seed-accent",
                    "--seed-accent-2",
                    "--seed-radius",
                ],
            ),
            max_files: num("maxFiles", 24, 64.0),
            max_file_bytes: num("maxFileBytes", 524_288, 1_048_576.0),
            max_total_bytes: num("maxTotalBytes", 2_097_152, 4_194_304.0),
            max_revisions: num("maxRevisions", 50, 200.0),
        }
    }
}

/// Plain-English safety audit result for a mod or imported share bundle.
#[derive(Clone, Debug)]
pub struct AuditReport {
    /// True when zero blocking safety issues were found.
    pub ok: bool,
    /// `"safe"`, `"elevated"`, or `"blocked"`.
    pub risk_level: String,
    /// Blocking safety issues.
    pub issues: Vec<String>,
    /// Non-blocking advisories.
    pub warnings: Vec<String>,
    /// Plain-English permission summary.
    pub permissions: Vec<Value>,
    /// Deterministic SHA-256 over canonical manifest + sorted files.
    pub sha256: String,
}

impl AuditReport {
    /// Serialises to JSON.
    pub fn to_json(&self) -> Value {
        json::obj([
            ("ok", Value::Bool(self.ok)),
            ("riskLevel", Value::from(self.risk_level.as_str())),
            (
                "issues",
                Value::Arr(
                    self.issues
                        .iter()
                        .map(|s| Value::from(s.as_str()))
                        .collect(),
                ),
            ),
            (
                "warnings",
                Value::Arr(
                    self.warnings
                        .iter()
                        .map(|s| Value::from(s.as_str()))
                        .collect(),
                ),
            ),
            ("permissions", Value::Arr(self.permissions.clone())),
            ("sha256", Value::from(self.sha256.as_str())),
        ])
    }
}

/// One installed Zenith mod.
#[derive(Clone, Debug)]
pub struct InstalledMod {
    /// Manifest object (`id`, `name`, `kind`, `version`, `entry`, `description`, `capabilities`, `built_by`, ...).
    pub manifest: Value,
    /// Relative filename -> UTF-8 source text.
    pub files: Vec<(String, String)>,
    /// Whether this mod is enabled (ignored while `safe_mode` is true).
    pub enabled: bool,
    /// SHA-256 digest computed at install time.
    pub sha256: String,
    /// Timestamp installed/updated (ms).
    pub updated_at: u64,
}

impl InstalledMod {
    /// Mod slug id.
    pub fn id(&self) -> &str {
        self.manifest.str_of("id").unwrap_or("")
    }

    /// Mod human name.
    pub fn name(&self) -> &str {
        self.manifest.str_of("name").unwrap_or(self.id())
    }

    /// Mod kind (`tool`, `app`, `game`, `document`, `zenith_tweak`, `seed_tweak`).
    pub fn kind(&self) -> &str {
        self.manifest.str_of("kind").unwrap_or("tool")
    }

    /// Mod capabilities.
    pub fn capabilities(&self) -> Vec<String> {
        self.manifest
            .get("capabilities")
            .and_then(Value::as_array)
            .unwrap_or(&[])
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect()
    }

    fn to_storage_json(&self) -> Value {
        let files_obj = Value::Obj(
            self.files
                .iter()
                .map(|(k, v)| (k.clone(), Value::from(v.as_str())))
                .collect(),
        );
        json::obj([
            ("manifest", self.manifest.clone()),
            ("files", files_obj),
            ("enabled", Value::Bool(self.enabled)),
            ("sha256", Value::from(self.sha256.as_str())),
            ("updatedAt", Value::from(self.updated_at)),
        ])
    }

    fn from_storage_json(v: &Value) -> Option<InstalledMod> {
        let manifest = v.get("manifest")?.clone();
        let files_arr = v.get("files")?.as_object()?;
        let mut files: Vec<(String, String)> = files_arr
            .iter()
            .filter_map(|(k, val)| Some((k.clone(), val.as_str()?.to_string())))
            .collect();
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let enabled = !matches!(v.get("enabled"), Some(Value::Bool(false)));
        let sha256 = v
            .str_of("sha256")
            .map(String::from)
            .unwrap_or_else(|| bundle_sha256(&manifest, &files));
        let updated_at = v.get("updatedAt").and_then(Value::as_f64).unwrap_or(0.0) as u64;
        Some(InstalledMod {
            manifest,
            files,
            enabled,
            sha256,
            updated_at,
        })
    }

    /// Summary JSON returned by `GET /api/mods`.
    pub fn summary_json(&self, safe_mode: bool) -> Value {
        let effective = self.enabled && !safe_mode;
        let entry = self.manifest.str_of("entry").unwrap_or("index.html");
        let is_tweak = matches!(self.kind(), "zenith_tweak" | "seed_tweak");
        json::obj([
            ("id", Value::from(self.id())),
            ("name", Value::from(self.name())),
            ("kind", Value::from(self.kind())),
            (
                "version",
                Value::from(self.manifest.str_of("version").unwrap_or("1.0.0")),
            ),
            (
                "description",
                Value::from(self.manifest.str_of("description").unwrap_or("")),
            ),
            ("enabled", Value::Bool(self.enabled)),
            ("effectiveEnabled", Value::Bool(effective)),
            ("sha256", Value::from(self.sha256.as_str())),
            ("updatedAt", Value::from(self.updated_at)),
            (
                "capabilities",
                Value::Arr(self.capabilities().into_iter().map(Value::from).collect()),
            ),
            (
                "builtBy",
                self.manifest
                    .get("built_by")
                    .cloned()
                    .unwrap_or(Value::Null),
            ),
            (
                "sandboxUrl",
                if is_tweak {
                    Value::Null
                } else {
                    Value::from(format!("/mods/{}/{entry}", self.id()))
                },
            ),
        ])
    }
}

/// One undoable snapshot of the full installed mods set.
#[derive(Clone, Debug)]
struct Revision {
    rev: u64,
    summary: String,
    at: u64,
    mods: Vec<InstalledMod>,
}

impl Revision {
    fn to_json(&self) -> Value {
        json::obj([
            ("rev", Value::from(self.rev)),
            ("summary", Value::from(self.summary.as_str())),
            ("at", Value::from(self.at)),
            (
                "mods",
                Value::Arr(
                    self.mods
                        .iter()
                        .map(InstalledMod::to_storage_json)
                        .collect(),
                ),
            ),
        ])
    }

    fn from_json(v: &Value) -> Option<Revision> {
        let rev = v.get("rev").and_then(Value::as_f64)? as u64;
        let summary = v.str_of("summary").unwrap_or("").to_string();
        let at = v.get("at").and_then(Value::as_f64).unwrap_or(0.0) as u64;
        let mods = v
            .get("mods")
            .and_then(Value::as_array)?
            .iter()
            .filter_map(InstalledMod::from_storage_json)
            .collect();
        Some(Revision {
            rev,
            summary,
            at,
            mods,
        })
    }
}

/// Isolated mod store rooted at `ZENITH_HOME/mods/`.
pub struct ModStore {
    dir: PathBuf,
    /// When true, all mods and visual tweaks are paused (`--safe-mode` or `/recovery`).
    pub safe_mode: bool,
    revisions: Vec<Revision>,
    cursor: usize,
    next_rev: u64,
    /// Optional load warning (e.g. corrupt state file moved aside).
    pub notice: Option<String>,
}

impl ModStore {
    /// Loads `ZENITH_HOME/mods/state.json`; corrupt files are moved aside and never silently overwritten.
    pub fn open(home: &Path, safe_mode: bool) -> ModStore {
        let dir = home.join("mods");
        let state_path = dir.join("state.json");
        let mut notice = None;
        let (revisions, cursor, next_rev) = if state_path.is_file() {
            match fs::read_to_string(&state_path)
                .ok()
                .and_then(|s| json::parse(&s).ok())
                .and_then(parse_store)
            {
                Some(parsed) => parsed,
                None => {
                    let aside = dir.join(format!("state.corrupt-{}.json", now_ms()));
                    let _ = fs::rename(&state_path, &aside);
                    notice = Some(format!(
                        "Zenith's mods state file could not be read and was moved aside to {}.",
                        aside.display()
                    ));
                    initial_revisions()
                }
            }
        } else {
            initial_revisions()
        };
        ModStore {
            dir,
            safe_mode,
            revisions,
            cursor,
            next_rev,
            notice,
        }
    }

    fn current_mods(&self) -> &[InstalledMod] {
        self.revisions
            .get(self.cursor)
            .map(|r| r.mods.as_slice())
            .unwrap_or(&[])
    }

    /// Finds an installed mod by id.
    pub fn get(&self, id: &str) -> Option<&InstalledMod> {
        self.current_mods().iter().find(|m| m.id() == id)
    }

    /// Lists installed mods with safe-mode awareness.
    pub fn list_json(&self) -> Value {
        let mods: Vec<Value> = self
            .current_mods()
            .iter()
            .map(|m| m.summary_json(self.safe_mode))
            .collect();
        json::obj([
            ("safeMode", Value::Bool(self.safe_mode)),
            ("mods", Value::Arr(mods)),
            ("tweaks", self.active_tweaks_json()),
            ("history", self.history_json()),
        ])
    }

    /// Active visual token tweaks (empty while `safe_mode` is true).
    pub fn active_tweaks_json(&self) -> Value {
        if self.safe_mode {
            return json::obj([
                ("tokens", Value::Obj(Vec::new())),
                ("banner", Value::from("")),
            ]);
        }
        let mut tokens: Vec<(String, Value)> = Vec::new();
        let mut banner = String::new();
        for m in self.current_mods() {
            if !m.enabled || !matches!(m.kind(), "zenith_tweak" | "seed_tweak") {
                continue;
            }
            let Some((_, raw)) = m.files.iter().find(|(k, _)| k == "tweak.json") else {
                continue;
            };
            let Ok(obj) = json::parse(raw) else { continue };
            if let Some(pairs) = obj.get("tokens").and_then(Value::as_object) {
                for (k, v) in pairs {
                    if let Some(s) = v.as_str() {
                        // Map SEED token names onto Zenith CSS variables so SEED tweaks work natively.
                        let zkey = map_seed_token_to_zenith(k);
                        if let Some(slot) = tokens.iter_mut().find(|(ek, _)| ek == zkey) {
                            slot.1 = Value::from(s);
                        } else {
                            tokens.push((zkey.to_string(), Value::from(s)));
                        }
                    }
                }
            }
            if let Some(b) = obj.str_of("banner").filter(|s| !s.trim().is_empty()) {
                banner = b.trim().to_string();
            }
        }
        json::obj([
            ("tokens", Value::Obj(tokens)),
            ("banner", Value::from(banner)),
        ])
    }

    /// Undo/redo state for mods.
    pub fn history_json(&self) -> Value {
        let cur = self.revisions.get(self.cursor);
        let can_undo = self.cursor > 0;
        let can_redo = self.cursor + 1 < self.revisions.len();
        let undo_what = if can_undo {
            cur.map(|r| Value::from(r.summary.as_str()))
                .unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        let redo_what = if can_redo {
            self.revisions
                .get(self.cursor + 1)
                .map(|r| Value::from(r.summary.as_str()))
                .unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        let list: Vec<Value> = self
            .revisions
            .iter()
            .enumerate()
            .rev()
            .take(20)
            .map(|(i, r)| {
                json::obj([
                    ("rev", Value::from(r.rev)),
                    ("summary", Value::from(r.summary.as_str())),
                    ("at", Value::from(r.at)),
                    ("current", Value::Bool(i == self.cursor)),
                ])
            })
            .collect();
        json::obj([
            ("currentRev", Value::from(cur.map_or(0, |r| r.rev))),
            ("canUndo", Value::Bool(can_undo)),
            ("canRedo", Value::Bool(can_redo)),
            ("undoWhat", undo_what),
            ("redoWhat", redo_what),
            ("revisions", Value::Arr(list)),
        ])
    }

    /// Audits and installs (or updates) a mod as a new one-move undoable revision.
    pub fn install(
        &mut self,
        manifest: &Value,
        files_val: &Value,
        allow_restricted: bool,
        summary: Option<&str>,
        rules: &Rules,
    ) -> Result<(InstalledMod, AuditReport), String> {
        let report = audit_mod(manifest, files_val, allow_restricted, rules);
        if !report.ok {
            return Err(format!(
                "Safety audit rejected this mod: {}",
                report.issues.join("; ")
            ));
        }
        let mut files: Vec<(String, String)> = files_val
            .as_object()
            .ok_or_else(|| "Mod files must be an object".to_string())?
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
            .collect();
        files.sort_by(|a, b| a.0.cmp(&b.0));

        let installed = InstalledMod {
            manifest: manifest.clone(),
            files,
            enabled: true,
            sha256: report.sha256.clone(),
            updated_at: now_ms(),
        };
        let mut next = self.current_mods().to_vec();
        let id = installed.id().to_string();
        if let Some(slot) = next.iter_mut().find(|m| m.id() == id) {
            *slot = installed.clone();
        } else {
            next.push(installed.clone());
        }
        let label = summary
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("Installed mod “{}”", installed.name()));
        self.commit_revision(next, label, rules.max_revisions)?;
        Ok((installed, report))
    }

    /// Enables or disables a mod (one-move undoable).
    pub fn toggle(&mut self, id: &str, enabled: bool, rules: &Rules) -> Result<String, String> {
        let mut next = self.current_mods().to_vec();
        let slot = next
            .iter_mut()
            .find(|m| m.id() == id)
            .ok_or_else(|| "There is no installed mod with that id".to_string())?;
        slot.enabled = enabled;
        let msg = if enabled {
            format!("Enabled mod “{}”", slot.name())
        } else {
            format!("Switched off mod “{}”", slot.name())
        };
        self.commit_revision(next, msg.clone(), rules.max_revisions)?;
        Ok(msg)
    }

    /// Removes a mod from the active set (still restorable in one Undo!).
    pub fn remove(&mut self, id: &str, rules: &Rules) -> Result<String, String> {
        let mut next = self.current_mods().to_vec();
        let pos = next
            .iter()
            .position(|m| m.id() == id)
            .ok_or_else(|| "There is no installed mod with that id".to_string())?;
        let removed = next.remove(pos);
        let msg = format!("Removed mod “{}”", removed.name());
        self.commit_revision(next, msg.clone(), rules.max_revisions)?;
        Ok(msg)
    }

    /// One-move undo or redo across mod installs, toggles, removals and imports.
    pub fn step(&mut self, redo: bool) -> Result<Option<String>, String> {
        if redo {
            if self.cursor + 1 >= self.revisions.len() {
                return Ok(None);
            }
            self.cursor += 1;
            let what = self.revisions[self.cursor].summary.clone();
            self.persist()?;
            Ok(Some(what))
        } else {
            if self.cursor == 0 {
                return Ok(None);
            }
            let what = self.revisions[self.cursor].summary.clone();
            self.cursor -= 1;
            self.persist()?;
            Ok(Some(what))
        }
    }

    /// Exports one mod as a portable, SHA-256 verified `.zenith-mod.json` share bundle.
    pub fn export_bundle(&self, id: &str) -> Result<Value, String> {
        let m = self
            .get(id)
            .ok_or_else(|| "There is no installed mod with that id".to_string())?;
        let files_obj = Value::Obj(
            m.files
                .iter()
                .map(|(k, v)| (k.clone(), Value::from(v.as_str())))
                .collect(),
        );
        let digest = bundle_sha256(&m.manifest, &m.files);
        Ok(json::obj([
            ("format", Value::from("zenith-mod/1")),
            ("exportedAt", Value::from(now_ms())),
            ("sha256", Value::from(digest)),
            ("manifest", m.manifest.clone()),
            ("files", files_obj),
        ]))
    }

    /// Inspects a shared `.zenith-mod.json` or `.seed.json` bundle without installing.
    pub fn inspect_bundle(
        &self,
        bundle: &Value,
        allow_restricted: bool,
        rules: &Rules,
    ) -> Result<Value, String> {
        let manifest = bundle
            .get("manifest")
            .ok_or_else(|| "Bundle is missing 'manifest'".to_string())?;
        let files_val = bundle
            .get("files")
            .ok_or_else(|| "Bundle is missing 'files'".to_string())?;
        let report = audit_mod(manifest, files_val, allow_restricted, rules);
        let (checksum_ok, checksum_status) = match bundle.get("sha256") {
            None | Some(Value::Null) => (true, "missing"),
            Some(Value::Str(s)) if s.trim().is_empty() => (true, "missing"),
            Some(Value::Str(s)) if s.eq_ignore_ascii_case(&report.sha256) => (true, "verified"),
            _ => (false, "mismatch"),
        };
        let mut report_json = report.to_json();
        if !checksum_ok {
            report_json.set("ok", Value::Bool(false));
            report_json.set("riskLevel", Value::from("blocked"));
        }
        Ok(json::obj([
            ("ok", Value::Bool(report.ok && checksum_ok)),
            ("checksumMatch", Value::Bool(checksum_ok)),
            ("checksumStatus", Value::from(checksum_status)),
            ("manifest", manifest.clone()),
            ("safety", report_json),
        ]))
    }

    /// Imports a verified `.zenith-mod.json` or `.seed.json` share bundle.
    pub fn import_bundle(
        &mut self,
        bundle: &Value,
        allow_restricted: bool,
        rules: &Rules,
    ) -> Result<(InstalledMod, AuditReport), String> {
        let manifest = bundle
            .get("manifest")
            .ok_or_else(|| "Bundle is missing 'manifest'".to_string())?;
        let files_val = bundle
            .get("files")
            .ok_or_else(|| "Bundle is missing 'files'".to_string())?;
        let report = audit_mod(manifest, files_val, allow_restricted, rules);
        match bundle.get("sha256") {
            None | Some(Value::Null) => {}
            Some(Value::Str(s)) if s.trim().is_empty() => {}
            Some(Value::Str(s)) if s.eq_ignore_ascii_case(&report.sha256) => {}
            _ => {
                return Err(
                    "Bundle SHA-256 checksum does not match its contents; import refused"
                        .to_string(),
                );
            }
        }
        let name = manifest.str_of("name").unwrap_or("shared mod");
        self.install(
            manifest,
            files_val,
            allow_restricted,
            Some(&format!("Imported mod “{name}”")),
            rules,
        )
    }

    /// Serves one file from an enabled mod for `/mods/:id/...`, along with its strict CSP.
    pub fn serve_file(
        &self,
        id: &str,
        rel: &str,
    ) -> Result<(String, String, String), (u16, String)> {
        if self.safe_mode {
            return Err((
                403,
                "Safe Mode is active. All Zenith mods are paused.".to_string(),
            ));
        }
        let m = self.get(id).filter(|m| m.enabled).ok_or_else(|| {
            (
                404,
                "This mod is switched off or not installed.".to_string(),
            )
        })?;
        let entry = m.manifest.str_of("entry").unwrap_or("index.html");
        let target = if rel.is_empty() { entry } else { rel };
        if !is_safe_rel_path(target) {
            return Err((404, "Mod file not found.".to_string()));
        }
        let Some((_, content)) = m.files.iter().find(|(k, _)| k == target) else {
            return Err((404, "Mod file not found.".to_string()));
        };
        let ctype = crate::http::content_type(target).to_string();
        let csp = sandbox_csp(&m.capabilities());
        Ok((content.clone(), ctype, csp))
    }

    fn commit_revision(
        &mut self,
        mods: Vec<InstalledMod>,
        summary: String,
        max_revisions: usize,
    ) -> Result<(), String> {
        self.revisions.truncate(self.cursor + 1);
        let rev = self.next_rev;
        self.next_rev += 1;
        self.revisions.push(Revision {
            rev,
            summary,
            at: now_ms(),
            mods,
        });
        if self.revisions.len() > max_revisions {
            let drop_n = self.revisions.len() - max_revisions;
            self.revisions.drain(0..drop_n);
        }
        self.cursor = self.revisions.len().saturating_sub(1);
        self.persist()
    }

    fn persist(&self) -> Result<(), String> {
        fs::create_dir_all(&self.dir).map_err(|e| format!("Could not create mods folder: {e}"))?;
        let state = json::obj([
            ("cursor", Value::from(self.cursor)),
            ("nextRev", Value::from(self.next_rev)),
            (
                "revisions",
                Value::Arr(self.revisions.iter().map(Revision::to_json).collect()),
            ),
        ]);
        let path = self.dir.join("state.json");
        write_atomic(&path, state.to_pretty().as_bytes())
            .map_err(|e| format!("Could not save mods state: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }
}

fn initial_revisions() -> (Vec<Revision>, usize, u64) {
    (
        vec![Revision {
            rev: 0,
            summary: "Clean Zenith core (no mods)".into(),
            at: now_ms(),
            mods: Vec::new(),
        }],
        0,
        1,
    )
}

fn parse_store(v: Value) -> Option<(Vec<Revision>, usize, u64)> {
    let revs: Vec<Revision> = v
        .get("revisions")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(Revision::from_json)
        .collect();
    if revs.is_empty() {
        return None;
    }
    let cursor = v
        .get("cursor")
        .and_then(Value::as_f64)
        .map(|n| (n.max(0.0) as usize).min(revs.len() - 1))
        .unwrap_or(revs.len() - 1);
    let max_rev = revs.iter().map(|r| r.rev).max().unwrap_or(0);
    let next_rev = v
        .get("nextRev")
        .and_then(Value::as_f64)
        .map(|n| (n as u64).max(max_rev + 1))
        .unwrap_or(max_rev + 1);
    Some((revs, cursor, next_rev))
}

/// Builds a strict `Content-Security-Policy` for serving a sandboxed mod file.
pub fn sandbox_csp(capabilities: &[String]) -> String {
    if capabilities.iter().any(|c| c == "network:fetch") {
        "sandbox allow-scripts; frame-ancestors 'self'; default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data: https:; font-src data:; connect-src https:; form-action 'none'; base-uri 'none'".to_string()
    } else {
        "sandbox allow-scripts; frame-ancestors 'self'; default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; font-src data:; connect-src 'none'; form-action 'none'; base-uri 'none'".to_string()
    }
}

/// Maps SEED theme token names onto Zenith CSS custom properties.
pub fn map_seed_token_to_zenith(token: &str) -> &str {
    match token {
        "--seed-bg" => "--z-bg",
        "--seed-panel" => "--z-surface",
        "--seed-panel-2" => "--z-surface-2",
        "--seed-border" => "--z-border",
        "--seed-text" => "--z-ink",
        "--seed-muted" => "--z-ink-2",
        "--seed-accent" | "--seed-accent-2" => "--z-accent",
        "--seed-radius" => "--z-radius-m",
        other => other,
    }
}

/// Independent Rust static safety auditor for every SEED-generated or imported mod.
/// Note: strict null-origin CSP (`sandbox allow-scripts`) is the primary runtime
/// containment boundary; this auditor adds defense-in-depth static screening.
pub fn audit_mod(
    manifest: &Value,
    files_val: &Value,
    allow_restricted: bool,
    rules: &Rules,
) -> AuditReport {
    let mut issues: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut permissions: Vec<Value> = Vec::new();
    let mut has_restricted = false;

    let id = manifest.str_of("id").unwrap_or("");
    let name = manifest.str_of("name").unwrap_or("");
    let kind = manifest.str_of("kind").unwrap_or("");
    let version = manifest.str_of("version").unwrap_or("1.0.0");

    if id != id.trim() || !valid_mod_slug(id) {
        issues.push(format!(
            "Mod id '{id}' must be 2–49 lowercase letters, numbers, hyphens or underscores without padding."
        ));
    }
    if name.trim().is_empty() || name.chars().count() > 80 {
        issues.push("Mod name must be between 1 and 80 characters.".into());
    }
    if kind != kind.trim() || !rules.allowed_kinds.iter().any(|k| k == kind) {
        issues.push(format!("Mod kind '{kind}' is not recognised."));
    }
    if version != version.trim() || version.is_empty() || version.len() > 24 {
        issues.push("Mod version must be 1–24 characters without padding.".into());
    }

    let caps: Vec<String> = match manifest.get("capabilities") {
        Some(Value::Arr(arr)) => arr
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect(),
        None => vec!["ui:panel".into()],
        Some(_) => {
            issues.push("Capabilities must be a list of strings.".into());
            Vec::new()
        }
    };

    for cap in &caps {
        if !rules.allowed_capabilities.iter().any(|c| c == cap) {
            issues.push(format!("Unknown capability '{cap}' requested."));
            continue;
        }
        let restricted = rules.restricted_capabilities.iter().any(|c| c == cap);
        if restricted {
            has_restricted = true;
            if !allow_restricted {
                issues.push(format!(
                    "Capability '{cap}' requires explicit approval before installing."
                ));
            } else {
                warnings.push(format!("Explicitly granted restricted permission '{cap}'."));
            }
        }
        permissions.push(json::obj([
            ("id", Value::from(cap.as_str())),
            ("label", Value::from(capability_label(cap))),
            (
                "risk",
                Value::from(if restricted { "restricted" } else { "safe" }),
            ),
            ("allowed", Value::Bool(!restricted || allow_restricted)),
        ]));
    }
    if !caps.iter().any(|c| c == "network:fetch") {
        permissions.push(json::obj([
            ("id", Value::from("network:blocked")),
            ("label", Value::from("Internet / external requests")),
            ("risk", Value::from("blocked")),
            ("allowed", Value::Bool(false)),
        ]));
    }
    permissions.push(json::obj([
        ("id", Value::from("core:modify")),
        ("label", Value::from("Zenith core files and settings")),
        ("risk", Value::from("blocked")),
        ("allowed", Value::Bool(false)),
    ]));

    let mut clean_files: Vec<(String, String)> = Vec::new();
    match files_val.as_object() {
        None => issues.push("Mod files must be a JSON object of filename -> text.".into()),
        Some(pairs) => {
            if pairs.len() > rules.max_files {
                issues.push(format!(
                    "Too many files ({}); limit is {}.",
                    pairs.len(),
                    rules.max_files
                ));
            }
            let mut total_bytes = 0usize;
            let mut paths = Vec::new();
            for (rel, val) in pairs {
                if !is_safe_rel_path(rel) {
                    issues.push(format!("Unsafe file path rejected: {rel:?}"));
                    continue;
                }
                if rel.split('/').any(|p| {
                    p.eq_ignore_ascii_case("addon.json") || p.eq_ignore_ascii_case("mod.json")
                }) {
                    issues.push(format!("Reserved manifest filename '{rel}' is blocked."));
                    continue;
                }
                let Some(content) = val.as_str() else {
                    issues.push(format!("File '{rel}' must be UTF-8 text."));
                    continue;
                };
                if content.len() > rules.max_file_bytes {
                    issues.push(format!("File '{rel}' exceeds the single-file size limit."));
                    continue;
                }
                total_bytes += content.len();
                paths.push(rel.as_str());
                clean_files.push((rel.clone(), content.to_string()));

                let lower = content.to_ascii_lowercase();
                let compact = collapse_call_ws(&lower);
                for (reason, pat) in ALWAYS_BLOCKED {
                    if contains_call_or_token(&compact, pat) {
                        issues.push(format!("{rel}: {reason}."));
                    }
                }
                if has_tag_with_attr(&lower, "<script", "src") {
                    issues.push(format!(
                        "{rel}: External <script src=...> is blocked for safety."
                    ));
                }
                if has_tag_with_attr(&lower, "<iframe", "src")
                    || has_tag_with_attr(&lower, "<iframe", "srcdoc")
                {
                    issues.push(format!(
                        "{rel}: Nested <iframe> elements are blocked for safety."
                    ));
                }
                if !caps.iter().any(|c| c == "network:fetch") {
                    for (reason, pat) in NETWORK_BLOCKED {
                        if contains_call_or_token(&compact, pat) {
                            issues.push(format!("{rel}: {reason}."));
                        }
                    }
                    if has_meta_refresh(&lower) {
                        issues.push(format!(
                            "{rel}: Meta refresh redirect requires network:fetch permission."
                        ));
                    }
                }
            }
            if has_path_collision(&paths) {
                issues.push("File/folder path collision rejected.".into());
            }
            if total_bytes > rules.max_total_bytes {
                issues.push("Total mod size exceeds Zenith's limit.".into());
            }
        }
    }

    if matches!(kind, "zenith_tweak" | "seed_tweak") {
        match clean_files.iter().find(|(k, _)| k == "tweak.json") {
            None => issues.push("Visual tweak mods must include 'tweak.json'.".into()),
            Some((_, raw)) => match json::parse(raw) {
                Err(e) => issues.push(format!("tweak.json is not valid JSON: {e}")),
                Ok(tweak) => {
                    if let Some(tokens) = tweak.get("tokens").and_then(Value::as_object) {
                        for (k, v) in tokens {
                            if !rules.allowed_theme_tokens.iter().any(|a| a == k) {
                                issues.push(format!(
                                    "Theme token '{k}' is not in Zenith's safe token allowlist."
                                ));
                                continue;
                            }
                            let Some(val) = v.as_str().map(str::trim).filter(|s| !s.is_empty())
                            else {
                                issues
                                    .push(format!("Theme token '{k}' must be a non-empty string."));
                                continue;
                            };
                            if !is_safe_css_value(val) {
                                issues.push(format!("Theme token '{k}' has an unsafe CSS value."));
                            }
                        }
                    } else {
                        issues.push("tweak.json must hold a 'tokens' object.".into());
                    }
                }
            },
        }
    } else {
        let entry = manifest.str_of("entry").unwrap_or("index.html");
        if entry != entry.trim()
            || !is_safe_rel_path(entry)
            || !clean_files
                .iter()
                .any(|(k, v)| k == entry && !v.trim().is_empty())
        {
            issues.push(format!("Entry file '{entry}' is missing, padded or empty."));
        }
    }

    clean_files.sort_by(|a, b| a.0.cmp(&b.0));
    let digest = bundle_sha256(manifest, &clean_files);
    let risk_level = if !issues.is_empty() {
        "blocked"
    } else if has_restricted {
        "elevated"
    } else {
        "safe"
    };

    AuditReport {
        ok: issues.is_empty(),
        risk_level: risk_level.to_string(),
        issues,
        warnings,
        permissions,
        sha256: digest,
    }
}

const ALWAYS_BLOCKED: &[(&str, &str)] = &[
    ("Dynamic eval() is blocked for safety", "eval("),
    ("Dynamic Function() constructor is blocked", "function("),
    (
        "Escaping the sandbox frame (window.parent) is blocked",
        "window.parent",
    ),
    (
        "Escaping the sandbox frame (window.top) is blocked",
        "window.top",
    ),
    ("Bracket access on window is blocked for safety", "window["),
    ("Bracket access on parent is blocked for safety", "parent["),
    ("Bracket access on top is blocked for safety", "top["),
    ("Reading parent document is blocked", "parent.document"),
    ("Reading top document is blocked", "top.document"),
    ("Opening pop-ups (window.open) is blocked", "window.open("),
    (
        "Reading cookies (document.cookie) is blocked",
        "document.cookie",
    ),
    (
        "Bracket access on document is blocked for safety",
        "document[",
    ),
    ("Changing document.domain is blocked", "document.domain"),
];

const NETWORK_BLOCKED: &[(&str, &str)] = &[
    (
        "Network fetch() requires network:fetch permission",
        "fetch(",
    ),
    (
        "XMLHttpRequest requires network:fetch permission",
        "xmlhttprequest",
    ),
    ("WebSocket requires network:fetch permission", "websocket("),
    (
        "EventSource requires network:fetch permission",
        "eventsource(",
    ),
    (
        "sendBeacon requires network:fetch permission",
        "sendbeacon(",
    ),
    (
        "Frame navigation (location.href) requires network:fetch permission",
        "location.href",
    ),
    (
        "Frame navigation (location.assign) requires network:fetch permission",
        "location.assign(",
    ),
    (
        "Frame navigation (location.replace) requires network:fetch permission",
        "location.replace(",
    ),
    (
        "Frame navigation (location =) requires network:fetch permission",
        "location=",
    ),
];

/// Collapses ASCII whitespace before `(`, `[`, `=` and `.` so `eval (` or `location =` cannot evade checks.
fn collapse_call_ws(lower: &str) -> String {
    let bytes = lower.as_bytes();
    let mut out = String::with_capacity(lower.len());
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i];
        if ch.is_ascii_whitespace() {
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let next = bytes.get(j).copied().unwrap_or(b' ');
            if !matches!(next, b'(' | b'[' | b'=' | b'.') {
                out.push(' ');
            }
            i = j;
        } else {
            out.push(ch as char);
            i += 1;
        }
    }
    out
}

fn has_tag_with_attr(lower: &str, open_tag: &str, attr: &str) -> bool {
    let mut start = 0;
    while let Some(pos) = lower[start..].find(open_tag) {
        let abs = start + pos;
        let rest = &lower[abs + open_tag.len()..];
        let tag_end = rest.find('>').unwrap_or(rest.len());
        let inside = &rest[..tag_end];
        if inside.contains(attr) && inside.contains('=') {
            return true;
        }
        start = abs + open_tag.len();
    }
    false
}

fn has_meta_refresh(lower: &str) -> bool {
    let mut start = 0;
    while let Some(pos) = lower[start..].find("<meta") {
        let abs = start + pos;
        let rest = &lower[abs + 5..];
        let tag_end = rest.find('>').unwrap_or(rest.len());
        let inside = &rest[..tag_end];
        if inside.contains("http-equiv") && inside.contains("refresh") {
            return true;
        }
        start = abs + 5;
    }
    false
}

fn contains_call_or_token(lower_text: &str, needle: &str) -> bool {
    let mut start = 0;
    while let Some(pos) = lower_text[start..].find(needle) {
        let abs = start + pos;
        let prev_ok = abs == 0
            || !lower_text.as_bytes()[abs - 1].is_ascii_alphanumeric()
                && lower_text.as_bytes()[abs - 1] != b'_';
        if prev_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn capability_label(cap: &str) -> &'static str {
    match cap {
        "ui:panel" => "Draw inside a sandboxed Zenith panel",
        "ui:theme" => "Adjust safe Zenith theme colours and spacing",
        "storage:self" => "Keep its own small saved data",
        "network:fetch" => "Make external HTTPS requests",
        _ => "Custom capability",
    }
}

fn valid_mod_slug(s: &str) -> bool {
    (2..=49).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn is_safe_rel_path(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with('/')
        && !rel.starts_with('\\')
        && !rel.contains('\\')
        && !rel.contains('\0')
        && rel
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..")
}

fn has_path_collision(paths: &[&str]) -> bool {
    let mut files: HashSet<String> = HashSet::new();
    let mut dirs: HashSet<String> = HashSet::new();
    for p in paths {
        if dirs.contains(*p) {
            return true;
        }
        let mut prefix = String::new();
        let parts: Vec<&str> = p.split('/').collect();
        for part in &parts[..parts.len().saturating_sub(1)] {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            if files.contains(&prefix) {
                return true;
            }
            dirs.insert(prefix.clone());
        }
        files.insert((*p).to_string());
    }
    false
}

fn is_safe_css_value(val: &str) -> bool {
    if val.is_empty() || val.len() > 120 {
        return false;
    }
    let lower = val.to_ascii_lowercase();
    for bad in [
        "url(",
        "image(",
        "image-set(",
        "cross-fade(",
        "element(",
        "@import",
        "expression(",
        "javascript:",
        "behavior:",
        "<script",
        "</style",
    ] {
        if lower.contains(bad) {
            return false;
        }
    }
    if val.contains('\'') || val.contains('"') {
        return false;
    }
    if val.contains('/')
        && !(lower.starts_with("oklch(")
            || lower.starts_with("rgb(")
            || lower.starts_with("rgba(")
            || lower.starts_with("hsl(")
            || lower.starts_with("hsla("))
    {
        return false;
    }
    val.bytes().all(|b| {
        b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'#' | b'(' | b')' | b',' | b'.' | b'%' | b' ' | b'/' | b'_' | b'-'
            )
    })
}

/// Canonical SHA-256 matching SEED's `compute_bundle_hash(manifest, files)`.
pub fn bundle_sha256(manifest: &Value, sorted_files: &[(String, String)]) -> String {
    let mut buf = Vec::new();
    buf.extend_from_slice(canonical_json(manifest).as_bytes());
    buf.extend_from_slice(b"\n--FILES--\n");
    for (k, v) in sorted_files {
        buf.extend_from_slice(k.as_bytes());
        buf.push(0);
        buf.extend_from_slice(v.as_bytes());
        buf.push(0);
    }
    crypto::hex(&crypto::sha256(&buf))
}

fn canonical_json(v: &Value) -> String {
    match v {
        Value::Obj(pairs) => {
            let mut sorted: Vec<(&str, &Value)> =
                pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
            sorted.sort_by(|a, b| a.0.cmp(b.0));
            let mut out = String::from("{");
            for (i, (k, val)) in sorted.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json::write_string(&mut out, k);
                out.push(':');
                out.push_str(&canonical_json(val));
            }
            out.push('}');
            out
        }
        Value::Arr(items) => {
            let mut out = String::from("[");
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&canonical_json(item));
            }
            out.push(']');
            out
        }
        other => other.to_json(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::random_token;

    #[test]
    fn install_undo_redo_safe_mode_and_share_round_trip() {
        let dir = std::env::temp_dir().join(format!("zenith-mods-test-{}", random_token()));
        let rules = Rules::from(&Value::Null);
        let mut store = ModStore::open(&dir, false);
        let manifest = json::obj([
            ("id", Value::from("pomodoro-mini")),
            ("name", Value::from("Pomodoro Mini")),
            ("kind", Value::from("tool")),
            ("version", Value::from("1.0.0")),
            ("entry", Value::from("index.html")),
            ("capabilities", Value::Arr(vec![Value::from("ui:panel")])),
        ]);
        let files = json::obj([("index.html", Value::from("<!doctype html><h1>Timer</h1>"))]);
        let (m, report) = store
            .install(&manifest, &files, false, None, &rules)
            .unwrap();
        assert!(report.ok);
        assert_eq!(m.id(), "pomodoro-mini");
        assert!(store.serve_file("pomodoro-mini", "").is_ok());

        // Safe Mode pauses serving immediately.
        store.safe_mode = true;
        assert_eq!(store.serve_file("pomodoro-mini", "").unwrap_err().0, 403);
        store.safe_mode = false;

        // Export -> Undo -> Import round trip verifies SHA-256.
        let bundle = store.export_bundle("pomodoro-mini").unwrap();
        assert!(store.step(false).unwrap().is_some());
        assert!(store.get("pomodoro-mini").is_none());
        let (reimported, _) = store.import_bundle(&bundle, false, &rules).unwrap();
        assert_eq!(reimported.id(), "pomodoro-mini");

        // Tampered bundle is refused.
        let mut tampered = bundle.clone();
        tampered.set("sha256", Value::from("000000"));
        assert!(store.import_bundle(&tampered, false, &rules).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn auditor_blocks_eval_fetch_and_unsafe_css() {
        let rules = Rules::from(&Value::Null);
        let manifest = json::obj([
            ("id", Value::from("evil-mod")),
            ("name", Value::from("Evil")),
            ("kind", Value::from("tool")),
            ("entry", Value::from("index.html")),
        ]);
        let bad_js = json::obj([(
            "index.html",
            Value::from("<script>eval('1'); fetch('https://x')</script>"),
        )]);
        let rep = audit_mod(&manifest, &bad_js, false, &rules);
        assert!(!rep.ok);
        assert!(rep.issues.len() >= 2);

        let tweak_m = json::obj([
            ("id", Value::from("bad-theme")),
            ("name", Value::from("Bad Theme")),
            ("kind", Value::from("zenith_tweak")),
        ]);
        let bad_css = json::obj([(
            "tweak.json",
            Value::from(r#"{"tokens":{"--z-accent":"url(https://evil.example)"}}"#),
        )]);
        assert!(!audit_mod(&tweak_m, &bad_css, false, &rules).ok);

        // Regression tests for critic hardening: whitespace evasion, script/iframe/meta,
        // bracket access, padded ids, image-set CSS, and honest missing/mismatch checksums.
        let padded_m = json::obj([
            ("id", Value::from(" bad-id ")),
            ("name", Value::from("Padded")),
            ("kind", Value::from("tool")),
            ("entry", Value::from("index.html")),
        ]);
        let clean_files = json::obj([("index.html", Value::from("<h1>Ok</h1>"))]);
        assert!(!audit_mod(&padded_m, &clean_files, false, &rules).ok);

        for evasive in [
            "<script>eval ('1')</script>",
            "<script>fetch ('https://x')</script>",
            "<script type=\"module\" src=\"https://evil.example/a.js\"></script>",
            "<iframe srcdoc=\"<script>1</script>\"></iframe>",
            "<meta http-equiv=\"refresh\" content=\"0;url=https://evil.example\">",
            "<script>location.href = 'https://evil.example'</script>",
            "<script>window['eval']('1')</script>",
        ] {
            let f = json::obj([("index.html", Value::from(evasive))]);
            assert!(
                !audit_mod(&manifest, &f, false, &rules).ok,
                "must block: {evasive}"
            );
        }

        let img_set = json::obj([(
            "tweak.json",
            Value::from(r#"{"tokens":{"--z-accent":"image-set(a 1x)"}}"#),
        )]);
        assert!(!audit_mod(&tweak_m, &img_set, false, &rules).ok);

        let dir = std::env::temp_dir().join(format!("zenith-mods-chk-{}", random_token()));
        let store = ModStore::open(&dir, false);
        let no_sha = json::obj([
            (
                "manifest",
                json::obj([
                    ("id", Value::from("plain-mod")),
                    ("name", Value::from("Plain")),
                    ("kind", Value::from("tool")),
                    ("entry", Value::from("index.html")),
                ]),
            ),
            ("files", clean_files.clone()),
        ]);
        let inspected = store.inspect_bundle(&no_sha, false, &rules).unwrap();
        assert_eq!(inspected.str_of("checksumStatus"), Some("missing"));
        assert_eq!(inspected.get("checksumMatch"), Some(&Value::Bool(true)));

        let mut bad_type_sha = no_sha.clone();
        bad_type_sha.set("sha256", Value::from(123u64));
        let inspected2 = store.inspect_bundle(&bad_type_sha, false, &rules).unwrap();
        assert_eq!(inspected2.str_of("checksumStatus"), Some("mismatch"));
        assert_eq!(inspected2.get("checksumMatch"), Some(&Value::Bool(false)));
        let _ = fs::remove_dir_all(&dir);
    }
}
