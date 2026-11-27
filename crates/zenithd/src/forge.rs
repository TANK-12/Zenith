//! The Forge bridge: Forge's apps as Zenith sees them, read-only.
//!
//! Apps come from the manifests in the roots `registry/forge.json` names
//! (Forge's `apps/` and the Store's installed apps). An app is running when
//! its port answers. Zenith shows a running app in a pane; for a stopped
//! one it only asks Forge to open it, through Forge's own socket, the way
//! Forge's other callers do: zenithd never starts a program itself, so
//! there is one launcher, Forge's.

use crate::config::Config;
use crate::json::{self, Value};
use std::fs;
#[cfg(unix)]
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// One app.
#[derive(Clone, Debug)]
pub struct App {
    /// Its name (the manifest's `name`).
    pub name: String,
    /// What people call it.
    pub label: String,
    /// One line on what it does.
    pub tagline: String,
    /// Extra search words from the manifest's `tags` and `asks`.
    pub keywords: String,
    /// Its icon (an emoji in Forge).
    pub icon: String,
    /// Its accent colour, `#rrggbb`, when it has one.
    pub accent: Option<String>,
    /// The port its page is on, at 127.0.0.1.
    pub port: u16,
    /// Forge's section for it.
    pub section: String,
    /// Forge's order within the section.
    pub order: f64,
    /// Which root it came from (`forge`, `store`).
    pub source: String,
    /// Forge's frame for it: tabs, settings tab and mode, or null for a
    /// page that cannot sit under a strip.
    pub frame: Value,
    /// Whether Forge has put it away (archived), so it is not started.
    pub put_away: bool,
}

/// Every app found, and what could not be read.
#[derive(Clone, Debug, Default)]
pub struct Listing {
    /// The apps, by section order then label.
    pub apps: Vec<App>,
    /// Manifests left out and why.
    pub problems: Vec<String>,
}

fn name_ok(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit())
        && name.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

fn text(v: &Value, key: &str, max: usize) -> String {
    v.str_of(key)
        .map(|s| s.trim().chars().take(max).collect())
        .unwrap_or_default()
}

/// Forge's own rule for the manifest's `frame` (forge_core.frame): no line
/// is a strip marked `auto`; `true` a plain strip; an object its tabs,
/// settings tab and mode; anything else no strip (null).
pub fn frame_of(manifest: &Value) -> Value {
    let strip = |tabs: Vec<Value>, settings: String, mode: bool, auto: bool| {
        let mut o = vec![
            ("tabs".to_string(), Value::Arr(tabs)),
            ("settings".to_string(), Value::from(settings)),
            ("mode".to_string(), Value::from(mode)),
        ];
        if auto {
            o.push(("auto".to_string(), Value::from(true)));
        }
        Value::Obj(o)
    };
    match manifest.get("frame") {
        None => strip(Vec::new(), String::new(), false, true),
        Some(Value::Bool(true)) => strip(Vec::new(), String::new(), false, false),
        Some(raw @ Value::Obj(_)) => {
            let mut tabs: Vec<Value> = Vec::new();
            let mut ids: Vec<String> = Vec::new();
            for t in raw.get("tabs").and_then(Value::as_array).unwrap_or(&[]) {
                let (Some(id), Some(label)) = (t.str_of("id"), t.str_of("label")) else {
                    continue;
                };
                let id: String = id.trim().trim_start_matches('#').chars().take(80).collect();
                let label: String = label.trim().chars().take(40).collect();
                if id.is_empty() || label.is_empty() || ids.contains(&id) || tabs.len() >= 12 {
                    continue;
                }
                ids.push(id.clone());
                tabs.push(json::obj([
                    ("id", Value::from(id)),
                    ("label", Value::from(label)),
                    ("adv", Value::from(t.get("adv") == Some(&Value::Bool(true)))),
                ]));
            }
            let settings: String = raw
                .str_of("settings")
                .map(|s| s.trim().trim_start_matches('#').chars().take(80).collect())
                .unwrap_or_default();
            strip(
                tabs,
                settings,
                raw.get("mode") == Some(&Value::Bool(true)),
                false,
            )
        }
        Some(_) => Value::Null,
    }
}

fn app_from(m: &Value, source: &str, own_port: u16) -> Result<App, String> {
    let name = m.str_of("name").ok_or("it has no name")?;
    if !name_ok(name) {
        return Err(format!("its name {name:?} is not a plain app name"));
    }
    let port = m
        .get("port")
        .and_then(Value::as_f64)
        .filter(|p| p.fract() == 0.0 && (1024.0..=65535.0).contains(p))
        .ok_or_else(|| format!("{name}: its port is not a number from 1024 to 65535"))?
        as u16;
    if port == own_port {
        return Err(format!("{name}: its port is zenithd's own"));
    }
    let accent = m
        .str_of("accent")
        .filter(|a| {
            a.len() == 7 && a.starts_with('#') && a[1..].chars().all(|c| c.is_ascii_hexdigit())
        })
        .map(str::to_lowercase);
    let label = text(m, "label", 80);
    let mut kw_parts: Vec<String> = Vec::new();
    match m.get("tags") {
        Some(Value::Str(s)) if !s.trim().is_empty() => kw_parts.push(s.trim().to_string()),
        Some(Value::Arr(arr)) => {
            for item in arr {
                if let Some(s) = item.as_str() {
                    if !s.trim().is_empty() {
                        kw_parts.push(s.trim().to_string());
                    }
                }
            }
        }
        _ => {}
    }
    if let Some(Value::Arr(asks)) = m.get("asks") {
        for item in asks {
            if let Some(s) = item.as_str() {
                if !s.trim().is_empty() {
                    kw_parts.push(s.trim().to_string());
                }
            }
        }
    }
    let keywords: String = kw_parts.join(" ").chars().take(600).collect();
    Ok(App {
        name: name.to_string(),
        label: if label.is_empty() {
            name.to_string()
        } else {
            label
        },
        tagline: text(m, "tagline", 160),
        keywords,
        icon: text(m, "icon", 8),
        accent,
        port,
        section: text(m, "section", 40),
        order: m.get("order").and_then(Value::as_f64).unwrap_or(999.0),
        source: source.to_string(),
        frame: frame_of(m),
        put_away: false,
    })
}

fn root_dir(template: &str, config: &Config) -> PathBuf {
    let forge = config.forge_root.to_string_lossy();
    let store = config.forge_store.to_string_lossy();
    PathBuf::from(
        template
            .replace("{forge}", &forge)
            .replace("{store}", &store),
    )
}

/// The apps Forge has put away (its `archived_apps`).
fn put_away(config: &Config) -> Vec<String> {
    small_file(&config.forge_config, 4 * 1024 * 1024)
        .and_then(|_| fs::read_to_string(&config.forge_config).ok())
        .and_then(|t| json::parse(&t).ok())
        .and_then(|v| {
            v.get("archived_apps").and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// Reads every manifest the registry's roots hold.
pub fn list(config: &Config, reg: &Value, own_port: u16) -> Listing {
    let mut out = Listing::default();
    let mut own: Vec<bool> = Vec::new();
    let file = reg.str_of("manifest").unwrap_or("forge_app.json");
    let max_bytes = reg
        .get("manifestMax")
        .and_then(Value::as_f64)
        .map_or(262_144, |n| n as u64);
    let max_apps = reg
        .get("maxApps")
        .and_then(Value::as_f64)
        .map_or(400, |n| n as usize);
    for root in reg.get("roots").and_then(Value::as_array).unwrap_or(&[]) {
        let (Some(id), Some(dir)) = (root.str_of("id"), root.str_of("dir")) else {
            out.problems.push("a root lacks id or dir".into());
            continue;
        };
        let dir = root_dir(dir, config);
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut folders: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        folders.sort();
        for folder in folders {
            let path = folder.join(file);
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if out.apps.len() >= max_apps {
                out.problems
                    .push(format!("more than {max_apps} apps; the rest are left out"));
                break;
            }
            let shown = path.display();
            if !meta.is_file() || meta.len() > max_bytes {
                out.problems
                    .push(format!("{shown} is not a manifest of a usable size"));
                continue;
            }
            let parsed = fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| json::parse(&t).map_err(|e| e.to_string()))
                .and_then(|m| app_from(&m, id, own_port));
            // Within a root, the folder named like its app wins over a stray
            // copy, whatever their order; across roots the first root wins.
            let own_folder = |app: &App| folder.file_name().is_some_and(|f| *f == *app.name);
            match parsed {
                Ok(app) => match out.apps.iter().position(|a| a.name == app.name) {
                    Some(i) if out.apps[i].source == app.source && own_folder(&app) && !own[i] => {
                        out.problems.push(format!(
                            "{}: {} is listed from its own folder instead",
                            out.apps[i].label, app.name
                        ));
                        out.apps[i] = app;
                        own[i] = true;
                    }
                    Some(_) => out
                        .problems
                        .push(format!("{shown}: {} is already listed", app.name)),
                    None => {
                        own.push(own_folder(&app));
                        out.apps.push(app);
                    }
                },
                Err(e) => out.problems.push(format!("{shown}: {e}")),
            }
        }
    }
    let away = put_away(config);
    for a in &mut out.apps {
        a.put_away = away.contains(&a.name);
    }
    out.apps.sort_by(|a, b| {
        a.order
            .total_cmp(&b.order)
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
    });
    out
}

/// Forge's own status file, read only while Forge is open: for each app
/// Forge knows, whether it is available and whether it is asleep.
pub fn forge_status(config: &Config, reg: &Value) -> Option<Vec<(String, bool, bool)>> {
    let path = root_dir(reg.str_of("status")?, config);
    small_file(&path, 8 * 1024 * 1024)?;
    let v = json::parse(&fs::read_to_string(&path).ok()?).ok()?;
    let yes = |x: &Value, k: &str| x.get(k) == Some(&Value::Bool(true));
    Some(
        v.as_object()?
            .iter()
            .filter(|(_, x)| x.as_object().is_some())
            .map(|(name, x)| (name.clone(), yes(x, "available"), yes(x, "asleep")))
            .collect(),
    )
}

/// `Some` when `path` is a regular file of at most `max` bytes: never a
/// pipe or device, which could block a read for good.
pub fn small_file(path: &Path, max: u64) -> Option<()> {
    let meta = fs::metadata(path).ok()?;
    (meta.is_file() && meta.len() <= max).then_some(())
}

/// Whether something answers on 127.0.0.1:`port` within `wait`.
pub fn answers(port: u16, wait: Duration) -> bool {
    TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), wait).is_ok()
}

/// What Forge said when asked to open an app.
#[derive(Debug, PartialEq)]
pub enum Asked {
    /// Forge knows it and is opening it.
    Opening,
    /// Forge does not know that app.
    Unknown,
    /// Nothing answered on Forge's socket: Forge is not open.
    NotOpen,
    /// Forge's socket did not answer in time (or another ask still waits):
    /// Forge may be busy, so it is treated as open and nothing is probed.
    Busy,
}

/// How many asks are waiting on Forge's socket right now.
static WAITING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// [`ask_forge`] with a deadline: a socket that accepts but never answers,
/// or a full backlog that blocks the connect, gives [`Asked::Busy`] after
/// `wait` instead of holding the request. At most two asks wait at once.
pub fn ask_forge_within(socket: &Path, name: &str, wait: Duration) -> Asked {
    use std::sync::atomic::Ordering;
    if WAITING.fetch_add(1, Ordering::SeqCst) >= 2 {
        WAITING.fetch_sub(1, Ordering::SeqCst);
        return Asked::Busy;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let (socket, name) = (socket.to_path_buf(), name.to_string());
    let spawned = std::thread::Builder::new()
        .name("zenithd-forge-ask".into())
        .spawn(move || {
            let _ = tx.send(ask_forge(&socket, &name));
            WAITING.fetch_sub(1, Ordering::SeqCst);
        });
    if spawned.is_err() {
        WAITING.fetch_sub(1, Ordering::SeqCst);
        return Asked::Busy;
    }
    rx.recv_timeout(wait).unwrap_or(Asked::Busy)
}

/// Sends `open NAME` (or, with no name, the ping `open`) to Forge's socket
/// and reads its one-line answer, as shared/forge_open.py's callers do.
#[cfg(unix)]
pub fn ask_forge(socket: &Path, name: &str) -> Asked {
    use std::os::unix::net::UnixStream;
    let Ok(mut s) = UnixStream::connect(socket) else {
        return Asked::NotOpen;
    };
    let wait = Some(Duration::from_secs(2));
    let _ = s.set_read_timeout(wait);
    let _ = s.set_write_timeout(wait);
    let line = if name.is_empty() {
        "open\n".to_string()
    } else {
        format!("open {name}\n")
    };
    if s.write_all(line.as_bytes()).is_err() {
        return Asked::NotOpen;
    }
    let mut reply = [0u8; 64];
    let n = s.read(&mut reply).unwrap_or(0);
    match std::str::from_utf8(&reply[..n]).unwrap_or("").trim() {
        "ok" => Asked::Opening,
        "unknown" => Asked::Unknown,
        _ => Asked::NotOpen,
    }
}

/// Forge's socket is a Unix socket; elsewhere Forge cannot be asked.
#[cfg(not(unix))]
pub fn ask_forge(_socket: &Path, _name: &str) -> Asked {
    Asked::NotOpen
}

impl App {
    /// The app as the faces get it, with its state.
    pub fn to_json(&self, running: bool, asleep: bool) -> Value {
        let state = if asleep && !running {
            "unknown"
        } else if running && asleep {
            "asleep"
        } else if running {
            "running"
        } else if self.put_away {
            "put away"
        } else {
            "stopped"
        };
        json::obj([
            ("name", Value::from(self.name.as_str())),
            ("label", Value::from(self.label.as_str())),
            ("tagline", Value::from(self.tagline.as_str())),
            ("icon", Value::from(self.icon.as_str())),
            (
                "accent",
                self.accent
                    .as_deref()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
            ),
            ("port", Value::from(u64::from(self.port))),
            (
                "url",
                Value::from(format!("http://127.0.0.1:{}/", self.port)),
            ),
            ("section", Value::from(self.section.as_str())),
            ("source", Value::from(self.source.as_str())),
            ("frame", self.frame.clone()),
            ("state", Value::from(state)),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::random_token;

    fn config(root: &Path) -> Config {
        Config {
            home: root.join("home"),
            repo: root.join("repo"),
            port: 47999,
            reach_port: 0,
            user_home: root.to_path_buf(),
            forge_root: root.join("forge"),
            forge_store: root.join("store"),
            forge_socket: root.join("forge.sock"),
            forge_config: root.join("forge-settings.json"),
            safe_mode: false,
            seed_url: None,
        }
    }

    fn reg() -> Value {
        json::parse(include_str!("../registry/forge.json")).unwrap()
    }

    fn app(root: &Path, dir: &str, body: &str) {
        let d = root.join(dir);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("forge_app.json"), body).unwrap();
    }

    #[test]
    fn lists_both_roots_checks_each_manifest_and_marks_put_away() {
        let root = std::env::temp_dir().join(format!("zenithd-forge-{}", random_token()));
        app(
            &root,
            "forge/apps/notes",
            r##"{"name":"notes","label":"Notes","port":8401,"order":2,"accent":"#AABBCC","frame":true}"##,
        );
        app(
            &root,
            "forge/apps/atlas",
            r##"{"name":"atlas","label":"Atlas","port":8402,"order":1,"frame":{"tabs":[{"id":"#maps","label":"Maps"},{"id":"maps","label":"Again"},{"label":"no id"}],"mode":true}}"##,
        );
        app(
            &root,
            "forge/apps/bad-port",
            r#"{"name":"badport","port":80}"#,
        );
        app(&root, "forge/apps/own", r#"{"name":"own","port":47999}"#);
        app(&root, "forge/apps/weird", r#"{"name":"../x","port":8403}"#);
        app(&root, "forge/apps/broken", "{not json");
        app(
            &root,
            "store/excalidraw",
            r#"{"name":"excalidraw","port":8404,"frame":false}"#,
        );
        app(&root, "store/notes", r#"{"name":"notes","port":8405}"#);
        app(
            &root,
            "forge/apps/a-copy",
            r#"{"name":"notes","label":"Stray","port":8406}"#,
        );
        fs::write(
            root.join("forge-settings.json"),
            r#"{"archived_apps":["atlas"]}"#,
        )
        .unwrap();
        let l = list(&config(&root), &reg(), 47999);
        let names: Vec<&str> = l.apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["atlas", "notes", "excalidraw"]);
        assert_eq!(l.problems.len(), 6, "{:?}", l.problems);
        assert_eq!(
            l.apps[1].port, 8401,
            "the app's own folder wins over a stray copy"
        );
        let atlas = &l.apps[0];
        assert!(atlas.put_away);
        assert_eq!(
            atlas.frame.to_json(),
            r#"{"tabs":[{"id":"maps","label":"Maps","adv":false}],"settings":"","mode":true}"#
        );
        assert_eq!(l.apps[1].accent.as_deref(), Some("#aabbcc"));
        assert_eq!(l.apps[1].source, "forge", "the first root wins");
        assert_eq!(l.apps[2].frame, Value::Null);
        let j = l.apps[1].to_json(false, false).to_json();
        assert!(
            j.contains(r#""state":"stopped""#) && j.contains("http://127.0.0.1:8401/"),
            "{j}"
        );
        assert!(l.apps[0]
            .to_json(false, false)
            .to_json()
            .contains(r#""state":"put away""#));
        assert!(l.apps[1]
            .to_json(true, true)
            .to_json()
            .contains(r#""state":"asleep""#));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_frame_line_is_an_auto_strip() {
        let m = json::parse(r#"{"name":"x","port":9000}"#).unwrap();
        assert_eq!(
            frame_of(&m).to_json(),
            r#"{"tabs":[],"settings":"","mode":false,"auto":true}"#
        );
    }

    #[cfg(unix)]
    #[test]
    fn asks_forge_through_its_socket_and_says_when_it_is_not_open() {
        use std::os::unix::net::UnixListener;
        let root = std::env::temp_dir().join(format!("zenithd-sock-{}", random_token()));
        fs::create_dir_all(&root).unwrap();
        let sock = root.join("forge.sock");
        assert_eq!(ask_forge(&sock, "notes"), Asked::NotOpen);
        let listener = UnixListener::bind(&sock).unwrap();
        let server = std::thread::spawn(move || {
            let mut heard = Vec::new();
            for _ in 0..2 {
                let (mut c, _) = listener.accept().unwrap();
                let mut buf = [0u8; 64];
                let n = c.read(&mut buf).unwrap();
                let line = String::from_utf8_lossy(&buf[..n]).to_string();
                let known = line == "open notes\n";
                c.write_all(if known { b"ok\n" } else { b"unknown\n" })
                    .unwrap();
                heard.push(line);
            }
            heard
        });
        assert_eq!(ask_forge(&sock, "notes"), Asked::Opening);
        assert_eq!(ask_forge(&sock, "nope"), Asked::Unknown);
        assert_eq!(server.join().unwrap(), ["open notes\n", "open nope\n"]);
        let _ = fs::remove_dir_all(&root);
    }
}
