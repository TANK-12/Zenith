//! The server: accepts connections on 127.0.0.1, checks every request and
//! routes it.
//!
//! Every request must name zenithd itself in its Host header (this stops
//! DNS rebinding). Every change also needs the per-start token, in the
//! `X-Zenith-Token` header or, for the recovery page's forms, a hidden
//! field; and when the browser says where a request comes from (`Origin`,
//! `Sec-Fetch-Site`), it must be zenithd's own page. Other local pages,
//! Forge apps shown in panes included, live on other ports: browsers treat
//! those as the same site but a different origin, so they can neither read
//! the token nor pass these checks.

use crate::config::Config;
use crate::core::Core;
use crate::forge::{self, Asked};
use crate::http::{self, Body, ReadError, Request, Response};
use crate::json::{self, Value};
use crate::recovery;
use crate::search;
use crate::util::{random_token, same_secret};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The most connections served at once; more get a 503 straight away.
pub const MAX_CONNECTIONS: usize = 64;

const CSP: &str = "default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; \
style-src 'self' 'unsafe-inline'; font-src 'self'; connect-src 'self'; \
frame-src http://127.0.0.1:* http://localhost:*; frame-ancestors 'self'; object-src 'none'; \
base-uri 'none'; form-action 'self'";

struct Shared {
    core: Mutex<Core>,
    token: String,
    port: u16,
    faces: Vec<(String, PathBuf)>,
    home_path: String,
    flash: Mutex<Option<String>>,
    active: AtomicUsize,
}

/// A bound zenithd, ready to run.
pub struct Server {
    listener: TcpListener,
    shared: Arc<Shared>,
}

impl Server {
    /// Binds 127.0.0.1 on the configured port and opens the core.
    pub fn bind(config: Config) -> io::Result<Server> {
        let listener = TcpListener::bind(("127.0.0.1", config.port))?;
        let port = listener.local_addr()?.port();
        let mut config = config;
        config.port = port;
        let mut core = Core::open(config);
        let (faces, home_path) = read_faces(&mut core);
        Ok(Server {
            listener,
            shared: Arc::new(Shared {
                core: Mutex::new(core),
                token: random_token(),
                port,
                faces,
                home_path,
                flash: Mutex::new(None),
                active: AtomicUsize::new(0),
            }),
        })
    }

    /// The port it listens on.
    pub fn port(&self) -> u16 {
        self.shared.port
    }

    /// This start's token (tests and the window host use it).
    pub fn token(&self) -> String {
        self.shared.token.clone()
    }

    /// Notices so far, newest first (for the start-up line).
    pub fn notices(&self) -> Vec<String> {
        lock(&self.shared.core)
            .notices
            .iter()
            .rev()
            .map(|n| n.text.clone())
            .collect()
    }

    /// Serves until the process ends: one thread per connection.
    pub fn run(self) {
        for conn in self.listener.incoming() {
            let Ok(stream) = conn else { continue };
            let shared = Arc::clone(&self.shared);
            if shared.active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                shared.active.fetch_sub(1, Ordering::SeqCst);
                let mut s = stream;
                let _ = http::write_response(
                    &mut s,
                    secure(Response::text(503, "zenithd is busy")),
                    false,
                );
                continue;
            }
            let spawned = std::thread::Builder::new()
                .name("zenithd-conn".into())
                .spawn(move || {
                    serve(&shared, stream);
                    shared.active.fetch_sub(1, Ordering::SeqCst);
                });
            if spawned.is_err() {
                self.shared.active.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn read_faces(core: &mut Core) -> (Vec<(String, PathBuf)>, String) {
    let path = core.registry_dir().join("faces.json");
    let doc = fs::read_to_string(&path)
        .ok()
        .and_then(|t| json::parse(&t).ok());
    let Some(doc) = doc else {
        core.notice(format!(
            "Could not read {}; no faces are served.",
            path.display()
        ));
        return (Vec::new(), "/recovery".into());
    };
    let mut faces = Vec::new();
    for f in doc.get("faces").and_then(Value::as_array).unwrap_or(&[]) {
        let (Some(mount), Some(dir)) = (f.str_of("mount"), f.str_of("dir")) else {
            continue;
        };
        let plain =
            |s: &str| !s.is_empty() && s.split('/').all(|p| !p.is_empty() && p != ".." && p != ".");
        if !plain(mount) || mount.contains('/') || !plain(dir) {
            core.notice(format!(
                "faces.json: {mount} or {dir} is not a plain name; skipped."
            ));
            continue;
        }
        faces.push((mount.to_string(), core.config.repo.join(dir)));
    }
    let home = doc.str_of("home").unwrap_or("/recovery").to_string();
    (faces, home)
}

/// Reads with one deadline for the whole request, so a peer sending a byte now
/// and then cannot hold a connection open.
struct Deadline<'a> {
    stream: &'a TcpStream,
    until: Instant,
}

impl Read for Deadline<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self
            .until
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "the request took too long"))?;
        self.stream.set_read_timeout(Some(left))?;
        let mut s = self.stream;
        s.read(buf)
    }
}

fn serve(shared: &Shared, mut stream: TcpStream) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let mut reader = Deadline {
        stream: &stream,
        until: Instant::now() + Duration::from_secs(10),
    };
    let (resp, head_only) = match http::read_request(&mut reader) {
        Ok(req) => {
            let head_only = req.method == "HEAD";
            (route(shared, &req), head_only)
        }
        Err(ReadError::Closed) => return,
        Err(ReadError::Bad(status, why)) => (Response::text(status, why), false),
    };
    let resp = secure(resp);
    let _ = http::write_response(&mut stream, resp, head_only);
    let _ = stream.flush();
}

fn secure(resp: Response) -> Response {
    resp.with("Content-Security-Policy", CSP)
        .with("X-Content-Type-Options", "nosniff")
        // same-origin, not no-referrer: under no-referrer Chrome sends Origin: null on
        // form posts, and the recovery page's forms would be refused.
        .with("Referrer-Policy", "same-origin")
        .with("Cross-Origin-Resource-Policy", "same-origin")
        .with("X-Frame-Options", "SAMEORIGIN")
}

fn own_origins(port: u16) -> [String; 2] {
    [
        format!("http://127.0.0.1:{port}"),
        format!("http://localhost:{port}"),
    ]
}

fn route(shared: &Shared, req: &Request) -> Response {
    let host_ok = req
        .header("host")
        .map(|h| {
            h == format!("127.0.0.1:{}", shared.port) || h == format!("localhost:{}", shared.port)
        })
        .unwrap_or(false);
    if !host_ok {
        return Response::text(421, "this is zenithd; ask for it by 127.0.0.1 and its port");
    }
    // HEAD is answered as GET; the writer leaves the body out.
    let m = if req.method == "HEAD" {
        "GET"
    } else {
        req.method.as_str()
    };
    let p = req.path.as_str();
    let get = m == "GET";
    // Other local pages (Forge apps included) are the same site on another
    // port: they may not read the API, even where a browser would let them
    // embed what it returns.
    if get && p.starts_with("/api/") {
        if let Some(site) = req.header("sec-fetch-site") {
            if site != "same-origin" && site != "none" {
                return Response::error(403, "zenithd answers only its own pages");
            }
        }
    }
    if get && p == "/" {
        // The query goes along, so /?place=music opens the shell at Music.
        let query: Vec<String> = req
            .query
            .iter()
            .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
            .collect();
        let to = if query.is_empty() {
            shared.home_path.clone()
        } else {
            format!("{}?{}", shared.home_path, query.join("&"))
        };
        return Response::new(302, "text/plain; charset=utf-8", "").with("Location", &to);
    }
    if get {
        if let Some(rest) = p.strip_prefix("/ui/") {
            return static_file(shared, rest, req);
        }
        if let Some(id) = p.strip_prefix("/api/music/play/") {
            return music_play(shared, id, req);
        }
    }
    match (m, p) {
        ("GET", "/api/health") => {
            let core = lock(&shared.core);
            Response::json(
                200,
                &json::obj([
                    ("name", Value::from(crate::NAME)),
                    ("version", Value::from(env!("CARGO_PKG_VERSION"))),
                    // The window asks so it can tell the zenithd it started from another.
                    ("pid", Value::from(u64::from(std::process::id()))),
                    (
                        "store",
                        Value::from(if core.store_error.is_none() {
                            "open"
                        } else {
                            "not open"
                        }),
                    ),
                    (
                        "settings",
                        Value::from(if core.settings.is_some() {
                            "available"
                        } else {
                            "not available"
                        }),
                    ),
                    ("notices", core.notices_json()),
                ]),
            )
        }
        ("GET", "/api/session") => Response::json(
            200,
            &json::obj([("token", Value::from(shared.token.as_str()))]),
        ),
        ("GET", "/api/settings") => match lock(&shared.core).settings_json() {
            Ok(v) => Response::json(200, &v),
            Err(e) => Response::error(503, &e),
        },
        ("GET", "/api/settings/registry") => match lock(&shared.core).registry_json() {
            Ok(v) => Response::json(200, &v),
            Err(e) => Response::error(503, &e),
        },
        ("GET", "/api/units") => Response::json(200, &lock(&shared.core).units_json()),
        ("GET", "/api/notices") => Response::json(200, &lock(&shared.core).notices_json()),
        ("GET", "/api/search") => {
            let q = req.query_value("q").unwrap_or("");
            let mut core = lock(&shared.core);
            core.forge_apps(false);
            core.music_fresh();
            Response::json(200, &search::search(&core, q))
        }
        ("GET", "/api/music") => {
            let mut core = lock(&shared.core);
            core.list_music();
            let level = core.sound_level();
            let plays = core.music_rules.plays_at(&level);
            Response::json(200, &core.music.to_json(&level, plays))
        }
        ("GET", "/api/forge/apps") => forge_apps(shared),
        ("GET", "/api/wishes") | ("GET", "/api/asks") => {
            let kind = &p["/api/".len()..];
            match lock(&shared.core).records.list(kind, 200) {
                Ok((list, unreadable)) => Response::json(
                    200,
                    &json::obj([
                        ("items", Value::Arr(list)),
                        ("unreadable", Value::from(unreadable)),
                    ]),
                ),
                Err(e) => Response::error(400, &e),
            }
        }
        ("GET", "/recovery") => {
            let flash = lock(&shared.flash).take();
            let core = lock(&shared.core);
            Response::new(
                200,
                "text/html; charset=utf-8",
                recovery::page(&core, &shared.token, flash.as_deref()),
            )
            .with("Cache-Control", "no-store")
        }
        ("POST", _) if p.starts_with("/recovery/") => recovery_action(shared, req),
        ("POST", _) => api_post(shared, req),
        (
            _,
            "/api/health"
            | "/api/session"
            | "/api/settings"
            | "/api/settings/registry"
            | "/api/units"
            | "/api/notices"
            | "/api/search"
            | "/api/music"
            | "/api/forge/apps",
        )
        | (_, "/api/wishes" | "/api/asks" | "/recovery") => {
            Response::text(405, "method not allowed")
        }
        _ => Response::text(404, "not found"),
    }
}

/// Percent-encodes everything but letters, digits and `-._~`.
fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The checks every change must pass.
fn guard(shared: &Shared, req: &Request, form_token: Option<&str>) -> Result<(), Response> {
    let given = req.header("x-zenith-token").or(form_token);
    if !given
        .map(|t| same_secret(t, &shared.token))
        .unwrap_or(false)
    {
        return Err(Response::error(403, "this change needs zenithd's token"));
    }
    if let Some(origin) = req.header("origin") {
        if !own_origins(shared.port).iter().any(|o| o == origin) {
            return Err(Response::error(
                403,
                "changes come only from zenithd's own pages",
            ));
        }
    }
    if let Some(site) = req.header("sec-fetch-site") {
        if site != "same-origin" {
            return Err(Response::error(
                403,
                "changes come only from zenithd's own pages",
            ));
        }
    }
    Ok(())
}

fn json_body(req: &Request) -> Result<Value, Response> {
    let ct = req.header("content-type").unwrap_or("");
    if !ct.starts_with("application/json") {
        return Err(Response::error(415, "send JSON"));
    }
    let text = std::str::from_utf8(&req.body)
        .map_err(|_| Response::error(400, "the body is not UTF-8"))?;
    json::parse(text).map_err(|e| Response::error(400, &format!("the body is not JSON: {e}")))
}

fn api_post(shared: &Shared, req: &Request) -> Response {
    if let Err(r) = guard(shared, req, None) {
        return r;
    }
    let body = match json_body(req) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let p = req.path.as_str();
    if p == "/api/forge/start" {
        return forge_start(shared, &body);
    }
    let mut core = lock(&shared.core);
    match p {
        "/api/settings" => {
            let Some(changes) = body.get("changes").and_then(Value::as_object) else {
                return Response::error(400, "send {\"changes\": {\"id\": value}}");
            };
            match core.set_settings(changes) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/settings/undo" | "/api/settings/redo" => {
            match core.step_settings(p.ends_with("redo")) {
                Ok((what, v)) => Response::json(
                    200,
                    &json::obj([
                        ("what", what.map(Value::from).unwrap_or(Value::Null)),
                        ("settings", v),
                    ]),
                ),
                Err(e) => Response::error(409, &e),
            }
        }
        "/api/wishes" | "/api/asks" => {
            let kind = &p["/api/".len()..];
            let s = |k: &str| body.str_of(k).unwrap_or("");
            match core.records.add(kind, s("text"), s("screen"), s("place")) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/wishes/state" | "/api/asks/state" => {
            let kind = p.trim_start_matches("/api/").trim_end_matches("/state");
            let s = |k: &str| body.str_of(k).unwrap_or("");
            match core.records.set_state(kind, s("id"), s("state")) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e),
            }
        }
        _ => Response::text(404, "not found"),
    }
}

fn recovery_action(shared: &Shared, req: &Request) -> Response {
    let ct = req.header("content-type").unwrap_or("");
    if !ct.starts_with("application/x-www-form-urlencoded") {
        return Response::text(415, "send a form");
    }
    let form = std::str::from_utf8(&req.body)
        .ok()
        .and_then(http::parse_pairs)
        .unwrap_or_default();
    let field = |k: &str| form.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    if let Err(r) = guard(shared, req, field("token")) {
        return r;
    }
    let unit = field("unit").unwrap_or("");
    let message = {
        let mut core = lock(&shared.core);
        match req.path.as_str() {
            "/recovery/rollback" => core
                .rollback(unit)
                .unwrap_or_else(|e| format!("Nothing changed: {e}.")),
            "/recovery/roll-forward" => core
                .roll_forward(unit)
                .unwrap_or_else(|e| format!("Nothing changed: {e}.")),
            "/recovery/repair" => core.repair(),
            "/recovery/settings-undo" | "/recovery/settings-redo" => {
                match core.step_settings(req.path.ends_with("redo")) {
                    Ok((Some(what), _)) => format!("Done: {what}."),
                    Ok((None, _)) => "There was nothing to do.".into(),
                    Err(e) => format!("Nothing changed: {e}."),
                }
            }
            _ => return Response::text(404, "not found"),
        }
    };
    *lock(&shared.flash) = Some(message);
    Response::see_other("/recovery")
}

/// Forge's apps with their state: running when the port answers.
fn forge_apps(shared: &Shared) -> Response {
    let (listing, socket, wait) = {
        let mut core = lock(&shared.core);
        let wait = core
            .forge_registry
            .get("probeMs")
            .and_then(Value::as_f64)
            .map_or(150, |n| n.clamp(10.0, 2000.0) as u64);
        let listing = core.forge_apps(true).clone();
        (listing, core.config.forge_socket.clone(), wait)
    };
    let wait = Duration::from_millis(wait);
    // While Forge is open its own status says which apps run and which
    // sleep; a probe would wake a sleeping app, so only apps it does not
    // list (or all, with Forge closed) are probed.
    let asked = forge::ask_forge_within(&socket, "", Duration::from_secs(2));
    let forge_open = asked != Asked::NotOpen;
    let status = if forge_open {
        let core = lock(&shared.core);
        forge::forge_status(&core.config, &core.forge_registry).unwrap_or_default()
    } else {
        Vec::new()
    };
    let apps: Vec<Value> = listing
        .apps
        .iter()
        .map(|a| match status.iter().find(|(n, _, _)| *n == a.name) {
            Some((_, up, asleep)) => a.to_json(*up, *asleep),
            // Forge is open but its status says nothing of this app: a probe
            // could wake it, so its state stays unknown.
            None if forge_open => a.to_json(false, true),
            None => a.to_json(forge::answers(a.port, wait), false),
        })
        .collect();
    Response::json(
        200,
        &json::obj([
            (
                "forge",
                Value::from(match asked {
                    Asked::NotOpen => "not open",
                    Asked::Busy => "busy",
                    _ => "open",
                }),
            ),
            ("apps", Value::Arr(apps)),
            (
                "problems",
                Value::Arr(
                    listing
                        .problems
                        .iter()
                        .map(|p| Value::from(p.as_str()))
                        .collect(),
                ),
            ),
        ]),
    )
}

/// Asks Forge to open an app; never starts anything itself.
fn forge_start(shared: &Shared, body: &Value) -> Response {
    let name = body.str_of("name").unwrap_or("");
    let (app, socket) = {
        let mut core = lock(&shared.core);
        let app = core
            .forge_apps(true)
            .apps
            .iter()
            .find(|a| a.name == name)
            .cloned();
        (app, core.config.forge_socket.clone())
    };
    let Some(app) = app else {
        return Response::error(404, &format!("There is no Forge app called {name:?}"));
    };
    if app.put_away {
        return Response::error(
            409,
            &format!(
                "{} is put away in Forge; bring it back in Forge's Settings first",
                app.label
            ),
        );
    }
    match forge::ask_forge_within(&socket, &app.name, Duration::from_secs(3)) {
        Asked::Opening => Response::json(
            200,
            &json::obj([
                ("asked", Value::from(true)),
                (
                    "said",
                    Value::from(format!("Forge is opening {}", app.label)),
                ),
            ]),
        ),
        Asked::Unknown => Response::error(404, &format!("Forge does not know {}", app.label)),
        Asked::Busy => Response::error(
            503,
            &format!(
                "Forge did not answer in time, so {} may not open. Try again",
                app.label
            ),
        ),
        Asked::NotOpen => Response::error(
            503,
            &format!(
                "Forge is not open, so it cannot start {}. Open Forge, then try again",
                app.label
            ),
        ),
    }
}

/// Plays a track: only at a sound level that lets music play, and only a
/// file still inside its folder.
fn music_play(shared: &Shared, id: &str, req: &Request) -> Response {
    let track = {
        let mut core = lock(&shared.core);
        let level = core.sound_level();
        if !core.music_rules.plays_at(&level) {
            return Response::error(
                403,
                "Sound is set so music does not play. Set Sound to Full to play it",
            );
        }
        core.music_fresh();
        if core.music.find(id).is_none() {
            core.list_music();
        }
        core.music.find(id).cloned()
    };
    let Some(track) = track else {
        return Response::error(404, "That track is not in the music folders");
    };
    let Some((file, size)) = track.open() else {
        return Response::error(404, "That track is no longer in its music folder");
    };
    let mut resp = file_response(file, size, &track.rel, req.header("range"), "no-store");
    if resp.status == 200 || resp.status == 206 {
        for (k, v) in &mut resp.headers {
            if k == "Content-Type" {
                v.clone_from(&track.kind);
            }
        }
    }
    resp
}

fn static_file(shared: &Shared, rest: &str, req: &Request) -> Response {
    let (mount, inner) = rest.split_once('/').unwrap_or((rest, ""));
    let Some((_, dir)) = shared.faces.iter().find(|(m, _)| m == mount) else {
        return Response::text(404, "not found");
    };
    if inner.is_empty() && !rest.ends_with('/') {
        return Response::new(302, "text/plain; charset=utf-8", "")
            .with("Location", &format!("/ui/{mount}/"));
    }
    let mut rel = inner.to_string();
    if rel.is_empty() || rel.ends_with('/') {
        rel.push_str("index.html");
    }
    let safe = rel
        .split('/')
        .all(|seg| !seg.is_empty() && !seg.starts_with('.') && !seg.contains('\\'));
    if !safe {
        return Response::text(404, "not found");
    }
    match open_inside(dir, &rel) {
        Some((file, size, name)) => {
            file_response(file, size, &name, req.header("range"), "no-cache")
        }
        None => Response::text(404, "not found"),
    }
}

/// Opens `rel` under `dir` only if, with every link followed, it is a file
/// still inside `dir`.
pub fn open_inside(dir: &Path, rel: &str) -> Option<(File, u64, String)> {
    let base = dir.canonicalize().ok()?;
    let full = base.join(rel).canonicalize().ok()?;
    if !full.starts_with(&base) {
        return None;
    }
    let file = File::open(&full).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    let name = full.file_name()?.to_string_lossy().into_owned();
    Some((file, meta.len(), name))
}

/// A file as a response, honouring a single byte range.
pub fn file_response(
    file: File,
    size: u64,
    name: &str,
    range: Option<&str>,
    cache: &str,
) -> Response {
    let ct = http::content_type(name);
    match http::byte_range(range, size) {
        Err(()) => Response::text(416, "range not satisfiable")
            .with("Content-Range", &format!("bytes */{size}")),
        Ok(None) => Response {
            status: 200,
            headers: vec![
                ("Content-Type".into(), ct.into()),
                ("Accept-Ranges".into(), "bytes".into()),
                ("Cache-Control".into(), cache.into()),
            ],
            body: Body::File {
                file,
                start: 0,
                len: size,
            },
        },
        Ok(Some((start, len))) => Response {
            status: 206,
            headers: vec![
                ("Content-Type".into(), ct.into()),
                ("Accept-Ranges".into(), "bytes".into()),
                ("Cache-Control".into(), cache.into()),
                (
                    "Content-Range".into(),
                    format!("bytes {start}-{}/{size}", start + len - 1),
                ),
            ],
            body: Body::File { file, start, len },
        },
    }
}
