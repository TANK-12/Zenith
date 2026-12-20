//! zenithd's state: the undo store, the settings registry and values, the
//! records, and the notices that say what Zenith did by itself.
//!
//! Everything here runs under one lock in the server, so a settings save and
//! a store change never overlap. Reading the disk for music and Forge's apps
//! goes through [`MusicJob`] and [`ForgeJob`], which run outside that lock. When the store will not open, the core
//! still comes up without it, so the recovery page can say why and try again.

use crate::calc;
use crate::changes;
use crate::config::Config;
use crate::desk;
use crate::faces;
use crate::forge;
use crate::health;
use crate::json::{self, Value};
use crate::media;
use crate::mods;
use crate::music;
use crate::nl;
use crate::picks::Picks;
use crate::records::Records;
use crate::scrimmage::Scrimmage;
use crate::settings::{self, Registry, Settings};
use crate::studio;
use crate::util::now_ms;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use zenith_core::{Change, Reason, Repair, Store};

/// The store unit that holds the settings registry (its versions) and the
/// values (its data folder).
pub const SETTINGS_UNIT: &str = "settings";
/// How long a change waits for the store's lock before giving up.
pub const LOCK_WAIT: Duration = Duration::from_secs(10);
/// How many notices are kept.
pub const NOTICE_LIMIT: usize = 50;
/// How long a reading of Forge's manifests is used before it is read again.
pub const FORGE_FRESH: Duration = Duration::from_secs(5);

/// Something Zenith did by itself or could not do, in plain words.
#[derive(Clone, Debug)]
pub struct Notice {
    /// When, in milliseconds since the epoch.
    pub at: u64,
    /// What happened.
    pub text: String,
}

/// zenithd's state.
pub struct Core {
    /// Where it lives.
    pub config: Config,
    /// The undo store, when it opened.
    pub store: Option<Store>,
    /// Why the store did not open.
    pub store_error: Option<String>,
    /// The settings registry, from the settings unit's current version.
    pub registry: Registry,
    /// The values, when the store opened.
    pub settings: Option<Settings>,
    /// Wishes and asks.
    pub records: Records,
    /// The latest notices, oldest first.
    pub notices: Vec<Notice>,
    /// `registry/settings-sources.json`.
    pub settings_sources: Value,
    /// `registry/search-sources.json`.
    pub search_sources: Value,
    /// `registry/units.json`, for search's answers.
    pub calc_units: calc::Units,
    /// `registry/actions.json`: what search can do besides settings.
    pub actions: Value,
    /// `registry/careful.json`: what wants the passcode while behaviour
    /// sign-in's trust is low.
    pub careful: Value,
    /// `registry/wishes.json`: how a wish is cut into parts and read (wish.rs).
    pub wishes: Value,
    /// Which results were picked for which searches (`learned/search.json`).
    pub picks: Picks,
    /// `registry/music.json`.
    pub music_rules: music::Rules,
    /// The music folders as last listed.
    pub music: music::Library,
    /// `registry/media.json`: local video, read and image scan rules.
    pub media_rules: media::Rules,
    /// Local videos, readable documents and images as last scanned.
    pub media: media::Library,
    /// Persisted favourites, playlists and carry-on positions.
    pub media_state: media::MediaState,
    /// `registry/app-groups.json`: declarative consolidation map of Forge apps.
    pub app_groups: Value,
    /// `registry/hub-apps.json`: declarative Rust Hub apps and sections.
    pub hub_registry: Value,
    /// Raw JSON text of `registry/hub-apps.json` passed to `zenith-hub`.
    pub hub_registry_text: String,
    /// Hub state: pinned apps, recents, activity feed and undo stack.
    pub hub: zenith_hub::hub::HubStore,
    /// `registry/forge.json`.
    pub forge_registry: Value,
    /// Forge's apps as last read, and when.
    pub forge: forge::Listing,
    forge_at: Option<Instant>,
    /// `registry/scrimmage.json`: lanes, verdicts and optional starters.
    pub scrimmage_registry: Value,
    /// Skill map and timestamp-locked scrimmage drills.
    pub scrimmage: Scrimmage,
    /// `registry/desk.json`: lanes, focus presets and snippet kinds.
    pub desk_registry: Value,
    /// Desk limits parsed from `registry/desk.json`.
    pub desk_rules: desk::Rules,
    /// Persisted Today tasks, focus sessions, habits and Toolbox snippets.
    pub desk: desk::Desk,
    /// `registry/studio.json`: Studio Write, PDF and Canvas rules.
    pub studio_rules: studio::Rules,
    /// Zenith Studio state (notes, sketches, outputs, undo history).
    pub studio: studio::Studio,
    /// When Studio notes/sketches were last scanned from disk.
    pub studio_at: Option<Instant>,
    /// `registry/mods.json`: isolated mods and SEED bridge rules.
    pub mods_rules: mods::Rules,
    /// `registry/updates.json`: declarative host update channels and safety limits.
    pub updates_rules: Value,
    /// Isolated Zenith mods loader and one-move undo store.
    pub mods: mods::ModStore,
    /// Natural-language explorer, direct action executor, undo stack and follow-up context.
    pub nl: nl::NlState,
    /// Faces kept as versions in the store (`registry/faces.json` entries with a unit).
    pub faces: Vec<faces::Versioned>,
    /// Each versioned face's repo fingerprint when it was last looked at.
    pub face_stamps: Vec<(String, String)>,
    /// Change records (changes.rs).
    pub changes: changes::ChangeStore,
    /// `registry/gates.json` and `registry/rings.json`.
    pub change_rules: changes::Rules,
    /// Health of the versioned faces (health.rs, `registry/health.json`).
    pub health: health::Health,
    /// When the watch thread next looks for changes to settle.
    pub settle_at: u64,
}

impl Core {
    /// Opens everything, repairing the store after a crash. Never fails:
    /// what goes wrong becomes a notice.
    pub fn open(config: Config) -> Core {
        let (media_state, media_note) = media::MediaState::load(&config.home);
        let mut mods_store = mods::ModStore::open(&config.home, config.safe_mode);
        let mods_note = mods_store.notice.take();
        let studio_state = studio::Studio::open(&config.home);
        let (health_state, health_note) =
            health::Health::open(&config.home, health::Rules::from(&Value::Null));
        let (desk_store, desk_note) = desk::Desk::open(&config.home);
        let (hub_store, hub_note) = zenith_hub::hub::HubStore::open(&config.home);
        let mut core = Core {
            faces: Vec::new(),
            face_stamps: Vec::new(),
            changes: changes::ChangeStore::open(&config.home),
            change_rules: changes::Rules::default(),
            health: health_state,
            settle_at: 0,
            records: Records::new(&config.home),
            picks: Picks::load(&config.home),
            scrimmage: Scrimmage::new(&config.home),
            desk_registry: Value::Null,
            desk_rules: desk::Rules::from(&Value::Null),
            desk: desk_store,
            studio: studio_state,
            studio_at: None,
            mods: mods_store,
            config,
            store: None,
            store_error: None,
            registry: Registry::default(),
            settings: None,
            notices: Vec::new(),
            settings_sources: Value::Null,
            search_sources: Value::Null,
            calc_units: calc::Units::default(),
            actions: Value::Null,
            careful: Value::Null,
            wishes: Value::Null,
            music_rules: music::Rules::from(&Value::Null),
            music: music::Library::default(),
            media_rules: media::Rules::from(&Value::Null),
            media: media::Library::default(),
            media_state,
            app_groups: Value::Null,
            hub_registry: Value::Null,
            hub_registry_text: "{}".to_string(),
            hub: hub_store,
            forge_registry: Value::Null,
            forge: forge::Listing::default(),
            forge_at: None,
            scrimmage_registry: Value::Null,
            studio_rules: studio::Rules::from(&Value::Null),
            mods_rules: mods::Rules::from(&Value::Null),
            updates_rules: Value::Null,
            nl: nl::NlState::default(),
        };
        if let Some(note) = media_note {
            core.notice(note);
        }
        if let Some(note) = mods_note {
            core.notice(note);
        }
        if let Some(note) = health_note {
            core.notice(note);
        }
        if let Some(note) = desk_note {
            core.notice(note);
        }
        if let Some(note) = hub_note {
            core.notice(note);
        }
        if core.config.safe_mode {
            core.notice("Started in Safe Mode: all Zenith mods and visual tweaks are paused.");
        }
        core.settings_sources = core.own_registry("settings-sources.json");
        core.search_sources = core.own_registry("search-sources.json");
        core.calc_units = calc::Units::from(&core.own_registry("units.json"));
        core.actions = core.own_registry("actions.json");
        core.careful = core.own_registry("careful.json");
        core.wishes = core.own_registry("wishes.json");
        core.music_rules = music::Rules::from(&core.own_registry("music.json"));
        core.media_rules = media::Rules::from(&core.own_registry("media.json"));
        core.app_groups = core.own_registry("app-groups.json");
        core.hub_registry = core.own_registry("hub-apps.json");
        core.hub_registry_text = core.hub_registry.to_json();
        core.forge_registry = core.own_registry("forge.json");
        core.scrimmage_registry = core.own_registry("scrimmage.json");
        core.desk_registry = core.own_registry("desk.json");
        core.desk_rules = desk::Rules::from(&core.desk_registry);
        core.studio_rules = studio::Rules::from(&core.own_registry("studio.json"));
        core.mods_rules = mods::Rules::from(&core.own_registry("mods.json"));
        core.updates_rules = core.own_registry("updates.json");
        core.health.rules = health::Rules::from(&core.own_registry("health.json"));
        let gates = core.own_registry("gates.json");
        let rings = core.own_registry("rings.json");
        core.change_rules = changes::Rules::from(&gates, &rings);
        let nl_reg = core.own_registry("nl-actions.json");
        core.nl = nl::NlState::new(nl_reg);
        core.start_store();
        core
    }

    /// Adds a notice.
    pub fn notice(&mut self, text: impl Into<String>) {
        self.notices.push(Notice {
            at: now_ms(),
            text: text.into(),
        });
        if self.notices.len() > NOTICE_LIMIT {
            self.notices.remove(0);
        }
    }

    /// zenithd's own registry folder in the repo.
    pub fn registry_dir(&self) -> PathBuf {
        self.config
            .repo
            .join("crates")
            .join("zenithd")
            .join("registry")
    }

    fn own_registry(&mut self, name: &str) -> Value {
        let path = self.registry_dir().join(name);
        match fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| json::parse(&t).map_err(|e| e.to_string()))
        {
            Ok(v) => v,
            Err(e) => {
                self.notice(format!("Could not read {}: {e}.", path.display()));
                Value::Null
            }
        }
    }

    /// Opens the store (again), repairs it, brings the settings unit up to
    /// date with the repo and loads the values.
    pub fn start_store(&mut self) {
        self.store = None;
        self.settings = None;
        self.store_error = None;
        let root = self.config.home.join("store");
        let mut store = match Store::open(&root) {
            Ok(s) => s,
            Err(e) => {
                let why = e.to_string();
                self.notice(format!(
                    "The undo store at {} would not open: {why}. Settings cannot change until it does.",
                    root.display()
                ));
                self.store_error = Some(why);
                return;
            }
        };
        store.set_lock_wait(Some(LOCK_WAIT));
        match store.recover() {
            Ok(repairs) => {
                for r in repairs {
                    self.notice(describe_repair(&r));
                }
            }
            Err(e) => self.notice(format!("Repair after a stop did not finish: {e}.")),
        }
        self.store = Some(store);
        self.sync_settings_unit();
        self.load_settings();
    }

    fn sync_settings_unit(&mut self) {
        let Some(store) = self.store.as_ref() else {
            return;
        };
        let mut notes: Vec<String> = Vec::new();
        match settings::registry_files(&self.config.repo, &self.settings_sources) {
            Err(e) => notes.push(format!(
                "Could not read the settings registry from the repo ({e}); Zenith keeps the copy it has."
            )),
            Ok(files) => {
                let reg = settings::build_registry(&files, &self.settings_sources);
                let refs: Vec<(&str, &[u8])> =
                    files.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
                let installed = store
                    .units()
                    .map(|u| u.iter().any(|n| n == SETTINGS_UNIT))
                    .unwrap_or(false);
                if reg.entries.is_empty() {
                    notes.push("The settings registry in the repo has no usable settings; Zenith keeps the copy it has.".into());
                } else if !installed {
                    if let Err(e) = store.install(SETTINGS_UNIT, &refs) {
                        notes.push(format!("Could not install the settings registry: {e}."));
                    }
                } else {
                    match store.current(SETTINGS_UNIT) {
                        Ok(cur) if version_has(store, cur, &files) => {}
                        Ok(cur) => {
                            let earlier = store
                                .history(SETTINGS_UNIT)
                                .unwrap_or_default()
                                .into_iter()
                                .find(|v| version_has(store, v.version, &files));
                            match earlier {
                                Some(v) => notes.push(format!(
                                    "The settings registry in the repo matches settings version {}, not the current version {cur}, so Zenith stays on {cur}. The recovery page moves between them.",
                                    v.version
                                )),
                                None => match store.update(SETTINGS_UNIT, &refs) {
                                    Ok(n) => notes.push(format!(
                                        "The settings registry changed in the repo, so settings moved to version {n}. Your values were copied first: rolling back brings both back."
                                    )),
                                    Err(e) => notes.push(format!("Could not update the settings registry: {e}.")),
                                },
                            }
                        }
                        Err(e) => notes.push(format!("Could not read the settings version: {e}.")),
                    }
                }
            }
        }
        if let Ok(installed) = store.units() {
            if installed.iter().any(|n| n == SETTINGS_UNIT) {
                match store.start(SETTINGS_UNIT) {
                    Ok(started) => {
                        for f in started.fell_back {
                            notes.push(format!(
                                "Settings version {} did not start ({}), so Zenith went back to version {}.",
                                f.version, f.why, f.went_back_to
                            ));
                        }
                    }
                    Err(e) => notes.push(format!("Settings would not start: {e}.")),
                }
            }
        }
        for n in notes {
            self.notice(n);
        }
    }

    /// Reloads the registry from the settings unit's current version and
    /// the values from its data folder.
    pub fn load_settings(&mut self) {
        self.settings = None;
        let Some(store) = self.store.as_ref() else {
            return;
        };
        let found = store
            .current(SETTINGS_UNIT)
            .and_then(|v| store.version_files(SETTINGS_UNIT, v))
            .map_err(|e| e.to_string())
            .and_then(|dir| settings::registry_files(&dir, &self.settings_sources))
            .and_then(|files| {
                store
                    .data_dir(SETTINGS_UNIT)
                    .map(|d| (files, d))
                    .map_err(|e| e.to_string())
            });
        match found {
            Ok((files, data)) => {
                self.registry = settings::build_registry(&files, &self.settings_sources);
                let (s, notes) = Settings::load(&data);
                self.settings = Some(s);
                if !self.registry.problems.is_empty() {
                    let list = self.registry.problems.join("; ");
                    self.notice(format!(
                        "Some settings in the registry were left out: {list}."
                    ));
                }
                for n in notes {
                    self.notice(n);
                }
            }
            Err(e) => self.notice(format!("Settings could not load: {e}.")),
        }
    }

    /// Rolls a unit back one version (recovery page).
    pub fn rollback(&mut self, unit: &str) -> Result<String, String> {
        let store = self.store.as_ref().ok_or("the store is not open")?;
        let v = store.rollback(unit).map_err(|e| e.to_string())?;
        self.after_store_change(unit);
        Ok(format!("{unit} is back on version {v}."))
    }

    /// Undoes the latest rollback of a unit (recovery page).
    pub fn roll_forward(&mut self, unit: &str) -> Result<String, String> {
        let store = self.store.as_ref().ok_or("the store is not open")?;
        let v = store.roll_forward(unit).map_err(|e| e.to_string())?;
        self.after_store_change(unit);
        Ok(format!("{unit} is forward on version {v} again."))
    }

    /// Opens the store again and repairs it (recovery page).
    pub fn repair(&mut self) -> String {
        self.start_store();
        match (&self.store_error, &self.settings) {
            (Some(e), _) => format!("The store still will not open: {e}"),
            (None, None) => {
                "Zenith checked the store, but settings still cannot load; the notices say why."
                    .into()
            }
            (None, Some(_)) => "Zenith checked and repaired the store.".into(),
        }
    }

    fn after_store_change(&mut self, unit: &str) {
        if unit == SETTINGS_UNIT {
            self.load_settings();
        }
        if self.faces.iter().any(|f| f.unit == unit) {
            self.reconcile(unit);
        }
    }

    /// The settings as the faces see them.
    pub fn settings_json(&self) -> Result<Value, String> {
        let s = self
            .settings
            .as_ref()
            .ok_or("settings are not available: the recovery page says why")?;
        let (eff, ignored) = s.effective(&self.registry);
        let step = |c: Option<&settings::Change>| match c {
            Some(c) => json::obj([
                ("seq", Value::from(c.seq)),
                ("what", Value::from(settings::describe(c, &self.registry))),
                (
                    "ids",
                    Value::Arr(
                        c.set
                            .iter()
                            .map(|(id, _, _)| Value::from(id.as_str()))
                            .collect(),
                    ),
                ),
            ]),
            None => Value::Null,
        };
        Ok(json::obj([
            ("values", Value::Obj(eff)),
            (
                "ignored",
                Value::Arr(
                    ignored
                        .into_iter()
                        .map(|(id, why)| {
                            json::obj([("id", Value::from(id)), ("why", Value::from(why))])
                        })
                        .collect(),
                ),
            ),
            ("undo", step(s.undo_next())),
            ("redo", step(s.redo_next())),
            (
                "version",
                self.settings_version()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
            ),
        ]))
    }

    /// The registry of the settings unit's current version, as the faces
    /// draw it: every entry (options resolved) and what was left out.
    pub fn registry_json(&self) -> Result<Value, String> {
        if self.settings.is_none() {
            return Err("settings are not available: the recovery page says why".into());
        }
        Ok(json::obj([
            (
                "settings",
                Value::Arr(
                    self.registry
                        .entries
                        .iter()
                        .map(|e| e.raw.clone())
                        .collect(),
                ),
            ),
            (
                "problems",
                Value::Arr(
                    self.registry
                        .problems
                        .iter()
                        .map(|p| Value::from(p.as_str()))
                        .collect(),
                ),
            ),
            (
                "version",
                self.settings_version()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
            ),
        ]))
    }

    /// A setting's value in effect (its default when not set), if the
    /// settings are available and the registry has it.
    pub fn value_of(&self, id: &str) -> Option<Value> {
        let s = self.settings.as_ref()?;
        let (values, _) = s.effective(&self.registry);
        values.into_iter().find(|(k, _)| k == id).map(|(_, v)| v)
    }

    /// The look the lock screen draws in, and nothing else of the settings:
    /// the nine values the shell's `lookFrom` reads, each a switch, a number
    /// or a short plain word, never a path or free text. Named here in code,
    /// like the local-only settings, so no registry change can widen what
    /// shows while locked.
    pub fn lock_look(&self) -> Value {
        const LOOK: [&str; 9] = [
            "look.mode",
            "look.tint",
            "look.hueSource",
            "look.hue",
            "look.glass",
            "look.text",
            "look.motion",
            "look.style",
            "look.arrangement",
        ];
        let Some(s) = self.settings.as_ref() else {
            return Value::Obj(Vec::new());
        };
        let (values, _) = s.effective(&self.registry);
        let plain = |t: &str| {
            !t.is_empty()
                && t.len() <= 40
                && t.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        };
        Value::Obj(
            values
                .into_iter()
                .filter(|(k, v)| {
                    LOOK.contains(&k.as_str())
                        && match v {
                            Value::Bool(_) => true,
                            Value::Num(n) => n.is_finite(),
                            Value::Str(t) => plain(t),
                            _ => false,
                        }
                })
                .collect(),
        )
    }

    /// Whether search learns from picks (the `search.learn` setting; on
    /// unless it is set off).
    pub fn learning(&self) -> bool {
        self.value_of("search.learn") != Some(Value::Bool(false))
    }

    /// What search has learnt, in numbers, and whether it is learning.
    pub fn learned_json(&self) -> Value {
        let mut v = self.picks.summary();
        v.set("learning", Value::from(self.learning()));
        v
    }

    /// The sound level in effect; off when settings are not available.
    pub fn sound_level(&self) -> String {
        self.value_of("sound.level")
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| "off".into())
    }

    /// Lists the music folders again.
    pub fn list_music(&mut self) {
        let job = self.music_job();
        let listing = job.run();
        self.store_music(&job.folders, listing);
    }

    /// Lists the music folders unless the last listing is of these very
    /// folders (search and play use it; a changed setting lists again).
    pub fn music_fresh(&mut self) {
        if let Some(job) = self.music_job_if_stale() {
            let listing = job.run();
            self.store_music(&job.folders, listing);
        }
    }

    /// What listing the music folders needs, copied out so the server can
    /// read the disk without holding the core's lock.
    pub fn music_job(&self) -> MusicJob {
        MusicJob {
            folders: self.music_folders(),
            user_home: self.config.user_home.clone(),
            rules: self.music_rules.clone(),
        }
    }

    /// [`Core::music_job`], or `None` when the last listing is of the
    /// folders the setting names now.
    pub fn music_job_if_stale(&self) -> Option<MusicJob> {
        let job = self.music_job();
        (!self.music.listed || self.music.from != job.folders).then_some(job)
    }

    /// Keeps a listing of `folders`, unless the setting changed while it
    /// was being made: an older listing never replaces the folders named
    /// now. Says whether it was kept.
    pub fn store_music(&mut self, folders: &[String], listing: music::Library) -> bool {
        if self.music_folders() != folders {
            return false;
        }
        self.music = listing;
        true
    }

    /// What listing local videos, documents and images needs, copied out so
    /// the server scans the disk outside the core lock.
    pub fn media_job(&self) -> MediaJob {
        MediaJob {
            user_home: self.config.user_home.clone(),
            rules: self.media_rules.clone(),
        }
    }

    /// Stores a completed media scan.
    pub fn store_media(&mut self, listing: media::Library) {
        self.media = listing;
    }

    /// Consolidates `registry/app-groups.json` with live Forge manifest counts.
    pub fn app_groups_json(&self) -> Value {
        let installed: Vec<&str> = self.forge.apps.iter().map(|a| a.name.as_str()).collect();
        let mut mapped_names: Vec<&str> = Vec::new();
        let groups: Vec<Value> = self
            .app_groups
            .get("groups")
            .and_then(Value::as_array)
            .unwrap_or(&[])
            .iter()
            .map(|g| {
                let mut item = g.clone();
                let mut total = 0usize;
                let mut present = 0usize;
                if let Some(arr) = g.get("forgeApps").and_then(Value::as_array) {
                    total = arr.len();
                    for name in arr.iter().filter_map(Value::as_str) {
                        mapped_names.push(name);
                        if installed.contains(&name) {
                            present += 1;
                        }
                    }
                }
                item.set("forgeTotal", Value::from(total));
                item.set("installedCount", Value::from(present));
                item
            })
            .collect();
        let unmapped: Vec<Value> = installed
            .iter()
            .filter(|n| !mapped_names.contains(*n))
            .map(|n| Value::from(*n))
            .collect();
        json::obj([
            (
                "simplicityRules",
                self.app_groups
                    .get("simplicityRules")
                    .cloned()
                    .unwrap_or_else(|| Value::Arr(Vec::new())),
            ),
            ("groups", Value::Arr(groups)),
            ("forgeInstalledTotal", Value::from(installed.len())),
            ("unmappedForgeApps", Value::Arr(unmapped)),
        ])
    }

    /// The folders the `music.folders` setting names now.
    pub fn music_folders(&self) -> Vec<String> {
        self.value_of("music.folders")
            .and_then(|v| {
                v.as_array().map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
            })
            .unwrap_or_default()
    }

    /// The extra folders the `studio.folders` setting names now.
    pub fn studio_folders(&self) -> Vec<String> {
        self.value_of("studio.folders")
            .and_then(|v| {
                v.as_array().map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
            })
            .unwrap_or_default()
    }

    /// Configured SEED bridge URL (`ZENITH_SEED_URL` override or `registry/mods.json`).
    pub fn seed_url(&self) -> String {
        self.config
            .seed_url
            .clone()
            .unwrap_or_else(|| self.mods_rules.seed_url.clone())
    }

    /// Forge's apps, read again when the last reading is older than
    /// [`FORGE_FRESH`] (or `fresh` asks for it).
    pub fn forge_apps(&mut self, fresh: bool) -> &forge::Listing {
        if let Some(job) = self.forge_job(fresh) {
            let listing = job.run();
            self.store_forge(&job, listing);
        }
        &self.forge
    }

    /// What reading Forge's manifests needs, copied out so the server can
    /// read them without holding the core's lock; `None` while the last
    /// reading is still fresh and `fresh` does not ask for a new one.
    pub fn forge_job(&self, fresh: bool) -> Option<ForgeJob> {
        let stale = self.forge_at.is_none_or(|t| t.elapsed() > FORGE_FRESH);
        (fresh || stale).then(|| self.forge_job_now())
    }

    /// A new reading of Forge's manifests, fresh or not.
    pub fn forge_job_now(&self) -> ForgeJob {
        ForgeJob {
            config: self.config.clone(),
            registry: self.forge_registry.clone(),
            began: Instant::now(),
        }
    }

    /// Keeps a reading of Forge's apps unless a reading that began later
    /// was kept first. Says whether it was kept.
    pub fn store_forge(&mut self, job: &ForgeJob, listing: forge::Listing) -> bool {
        if self.forge_at.is_some_and(|t| t > job.began) {
            return false;
        }
        self.forge = listing;
        self.forge_at = Some(job.began);
        true
    }

    /// The settings unit's current version.
    pub fn settings_version(&self) -> Option<u64> {
        self.store.as_ref()?.current(SETTINGS_UNIT).ok()
    }

    /// Applies one change of several settings, yours.
    pub fn set_settings(&mut self, changes: &[(String, Value)]) -> Result<Value, String> {
        self.set_settings_by(changes, settings::BY[0])
    }

    /// Applies one change of several settings, made by `by` (`settings::BY`).
    pub fn set_settings_by(
        &mut self,
        changes: &[(String, Value)],
        by: &'static str,
    ) -> Result<Value, String> {
        let reg = &self.registry;
        let s = self.settings.as_mut().ok_or("settings are not available")?;
        s.apply_by(reg, changes, by)?;
        self.settings_json()
    }

    /// History: every kept change, newest first, in words (who, when, each
    /// setting from and to), which are undone and which one is now; and
    /// the settings that differ from their defaults (what Reset clears).
    pub fn history_json(&self) -> Result<Value, String> {
        let s = self
            .settings
            .as_ref()
            .ok_or("settings are not available: the recovery page says why")?;
        let reg = &self.registry;
        let words = |id: &str, v: &Value| match reg.entry(id) {
            Some(e) => (
                e.label.clone(),
                shown(
                    e,
                    if matches!(v, Value::Null) {
                        &e.default
                    } else {
                        v
                    },
                ),
            ),
            // A setting the registry no longer has: its raw value, or "the default".
            None => (
                id.to_string(),
                if matches!(v, Value::Null) {
                    "the default".into()
                } else {
                    crate::search::plain(v)
                },
            ),
        };
        let (log, cursor) = s.log_view();
        let changes = log
            .iter()
            .enumerate()
            .rev()
            .map(|(i, c)| {
                let parts = c
                    .set
                    .iter()
                    .map(|(id, b, a)| {
                        let (label, before) = words(id, b);
                        let (_, after) = words(id, a);
                        json::obj([
                            ("id", Value::from(id.as_str())),
                            ("label", Value::from(label)),
                            ("before", Value::from(before)),
                            ("after", Value::from(after)),
                        ])
                    })
                    .collect();
                json::obj([
                    ("seq", Value::from(c.seq)),
                    ("at", Value::from(c.at)),
                    ("by", Value::from(c.by)),
                    ("undone", Value::Bool(i >= cursor)),
                    ("now", Value::Bool(i + 1 == cursor)),
                    ("parts", Value::Arr(parts)),
                ])
            })
            .collect();
        let (eff, _) = s.effective(reg);
        let changed = s
            .reset_targets(reg)
            .into_iter()
            .filter_map(|(id, _)| {
                let e = reg.entry(&id)?;
                let v = eff.iter().find(|(k, _)| *k == id).map(|(_, v)| v)?;
                Some(json::obj([
                    ("id", Value::from(id.as_str())),
                    ("label", Value::from(e.label.as_str())),
                    ("value", Value::from(shown(e, v))),
                    ("default", Value::from(shown(e, &e.default))),
                ]))
            })
            .collect();
        Ok(json::obj([
            ("changes", Value::Arr(changes)),
            ("changed", Value::Arr(changed)),
            ("limit", Value::from(settings::LOG_LIMIT)),
        ]))
    }

    /// Restore to here (`Some(seq)`: settings back to how they stood right
    /// after that change) or Reset to defaults (`None`), as one new change
    /// that Undo takes back, made `by` (restore, reset, or phone from
    /// another device). Returns it in words (`None`: already so) and the
    /// settings.
    pub fn restore_settings(
        &mut self,
        seq: Option<u64>,
        by: &'static str,
    ) -> Result<(Option<String>, Value), String> {
        let reg = &self.registry;
        let s = self.settings.as_mut().ok_or("settings are not available")?;
        let targets = match seq {
            Some(seq) => s.values_after(seq)?,
            None => s.reset_targets(reg),
        };
        let what = s
            .apply_saved(reg, &targets, by)?
            .and_then(|_| s.undo_next())
            .map(|c| settings::describe(c, reg));
        Ok((what, self.settings_json()?))
    }

    /// The settings `restore_settings(seq)` would really change (the same
    /// list it applies), for the careful and phone checks made before it.
    pub fn would_restore(&self, seq: Option<u64>) -> Vec<String> {
        let Some(s) = self.settings.as_ref() else {
            return Vec::new();
        };
        let targets = match seq {
            Some(seq) => s.values_after(seq).unwrap_or_default(),
            None => s.reset_targets(&self.registry),
        };
        s.saved_steps(&self.registry, &targets)
            .into_iter()
            .map(|(id, _, _)| id)
            .collect()
    }

    /// Undoes (or with `redo`, redoes) one settings change.
    pub fn step_settings(&mut self, redo: bool) -> Result<(Option<String>, Value), String> {
        let reg = &self.registry;
        let s = self.settings.as_mut().ok_or("settings are not available")?;
        let change = if redo { s.redo()? } else { s.undo()? };
        let what = change.map(|c| settings::describe(&c, reg));
        Ok((what, self.settings_json()?))
    }

    /// Every unit in the store with its versions, for the faces and the
    /// recovery page.
    pub fn units_json(&self) -> Value {
        let Some(store) = self.store.as_ref() else {
            return Value::Arr(Vec::new());
        };
        let names = store.units().unwrap_or_default();
        Value::Arr(
            names
                .iter()
                .map(|name| {
                    let current = store.current(name).ok();
                    let versions = store
                        .history(name)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|v| {
                            json::obj([
                                ("version", Value::from(v.version)),
                                (
                                    "previous",
                                    v.previous.map(Value::from).unwrap_or(Value::Null),
                                ),
                                ("current", Value::from(v.current)),
                                ("intact", Value::from(v.intact)),
                                (
                                    "changes",
                                    Value::Arr(
                                        v.changes
                                            .iter()
                                            .map(|e| Value::from(describe_change(&e.change)))
                                            .collect(),
                                    ),
                                ),
                            ])
                        })
                        .collect();
                    json::obj([
                        ("name", Value::from(name.as_str())),
                        ("current", current.map(Value::from).unwrap_or(Value::Null)),
                        ("versions", Value::Arr(versions)),
                    ])
                })
                .collect(),
        )
    }

    /// The notices, newest first.
    pub fn notices_json(&self) -> Value {
        Value::Arr(
            self.notices
                .iter()
                .rev()
                .map(|n| {
                    json::obj([
                        ("at", Value::from(n.at)),
                        ("text", Value::from(n.text.as_str())),
                    ])
                })
                .collect(),
        )
    }

    /// The store folder's top entries, read-only, for when it will not open.
    pub fn store_listing(&self) -> Vec<String> {
        let root = self.config.home.join("store");
        let mut out: Vec<String> = fs::read_dir(&root)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| {
                        let kind = match e.file_type() {
                            Ok(t) if t.is_dir() => "folder",
                            Ok(_) => "file",
                            Err(_) => "unreadable",
                        };
                        format!("{} ({kind})", e.file_name().to_string_lossy())
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.sort();
        out
    }

    /// The store's folder.
    pub fn store_root(&self) -> PathBuf {
        self.config.home.join("store")
    }
}

/// A music listing to make outside the core's lock.
pub struct MusicJob {
    /// The folders the setting named when the job was made.
    pub folders: Vec<String>,
    user_home: PathBuf,
    rules: music::Rules,
}

impl MusicJob {
    /// Lists the folders (reads the disk).
    pub fn run(&self) -> music::Library {
        music::scan(&self.folders, &self.user_home, &self.rules)
    }
}

/// A media scan (videos, documents, images) to run outside the core's lock.
pub struct MediaJob {
    user_home: PathBuf,
    rules: media::Rules,
}

impl MediaJob {
    /// Lists the configured media folders (reads the disk).
    pub fn run(&self) -> media::Library {
        media::scan(&self.user_home, &self.rules)
    }
}

/// A reading of Forge's manifests to make outside the core's lock.
pub struct ForgeJob {
    /// Where Forge and zenithd live.
    pub config: Config,
    /// `registry/forge.json`.
    pub registry: Value,
    began: Instant,
}

impl ForgeJob {
    /// Reads Forge's manifests (reads the disk).
    pub fn run(&self) -> forge::Listing {
        forge::list(&self.config, &self.registry, self.config.port)
    }

    /// Forge's own status file, when Forge is open (reads the disk).
    pub fn status(&self) -> Option<Vec<(String, bool, bool)>> {
        forge::forge_status(&self.config, &self.registry)
    }
}

/// Whether version `v` of the settings unit holds exactly these bytes at
/// these paths.
fn version_has(store: &Store, v: u64, files: &[(String, Vec<u8>)]) -> bool {
    let Ok(dir) = store.version_files(SETTINGS_UNIT, v) else {
        return false;
    };
    files.iter().all(|(p, b)| {
        fs::read(dir.join(p))
            .map(|have| have == *b)
            .unwrap_or(false)
    }) && count_files(&dir) == files.len()
}

fn count_files(dir: &Path) -> usize {
    let Ok(rd) = fs::read_dir(dir) else { return 0 };
    rd.filter_map(|e| e.ok())
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => count_files(&e.path()),
            Ok(_) => 1,
            Err(_) => 0,
        })
        .sum()
}

/// A value as History and the quiet line say it: "Dark", "112%", "~/Music, ~/Songs".
pub(crate) fn shown(e: &settings::Entry, v: &Value) -> String {
    match (&e.kind, v) {
        (settings::Kind::Folders { .. }, Value::Arr(list)) if list.is_empty() => {
            "No folders".into()
        }
        (settings::Kind::Folders { .. }, Value::Arr(list)) => list
            .iter()
            .map(crate::search::plain)
            .collect::<Vec<_>>()
            .join(", "),
        _ => crate::search::value_label(e, v),
    }
}

/// A store change in plain words.
pub fn describe_change(c: &Change) -> String {
    match *c {
        Change::Installed { version } => format!("installed as version {version}"),
        Change::Updated { from, to } => format!("version {to} made while {from} was current"),
        Change::RolledBack { from, to, reason } => match reason {
            Reason::Asked => format!("rolled back from {from} to {to}, as asked"),
            Reason::FailedStart => {
                format!("rolled back from {from} to {to} by itself: {from} did not start")
            }
        },
        Change::RolledForward { from, to } => format!("rolled forward from {from} to {to}"),
    }
}

fn describe_repair(r: &Repair) -> String {
    match r {
        Repair::RemovedPartialInstall { unit } => {
            format!("{unit}: an install that stopped part way was cleared away.")
        }
        Repair::Finished { unit, change } => {
            format!(
                "{unit}: a change that stopped part way was finished ({}).",
                describe_change(change)
            )
        }
        Repair::Undone { unit, change } => {
            format!(
                "{unit}: a change that stopped part way was undone ({}).",
                describe_change(change)
            )
        }
        Repair::Repointed { unit, to, why } => {
            format!(
                "{unit}: {why}, so it now names version {to}, the last one in use that is intact."
            )
        }
        Repair::FellBack { unit, failed } => format!(
            "{unit}: version {} did not start ({}), so Zenith went back to version {}.",
            failed.version, failed.why, failed.went_back_to
        ),
    }
}
