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
//!
//! Phone and browser reach (ADR-010) is a second listener, on every address,
//! open only while the `reach.lan` setting is on. Requests there must name a
//! home-network, Tailscale or loopback address in Host, and every one but
//! the pair page and health needs a paired device's cookie. Recovery,
//! pairing, revoking, starting Forge apps and the local-only settings stay
//! on this machine.
//!
//! Sign-in (signin.rs) is this machine's own too. While Zenith is locked,
//! only what the lock screen needs is answered (the shell's files, health,
//! the token, the sign-in and a plain unlock page); every other request,
//! from here or another device, gets 423.

use crate::behaviour::{self, Behaviour};
use crate::changes::Proposal;
use crate::config::Config;
use crate::core::Core;
use crate::devices::{self, DeviceStore};
use crate::faces;
use crate::forge::{self, Asked};
use crate::http::{self, Body, ReadError, Request, Response};
use crate::json::{self, Value};
use crate::media;
use crate::mods;
use crate::music;
use crate::recovery;
use crate::search;
use crate::seed;
use crate::signin::{self, Gate, SignIn};
use crate::studio;
use crate::sysinfo;
use crate::updates;
use crate::util::{now_ms, random_token, same_secret};
use crate::wish;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The most connections served at once; more get a 503 straight away.
pub const MAX_CONNECTIONS: usize = 64;
/// The most connections served at once from the reach port, counted apart
/// so other devices can never take every slot from this machine's window.
pub const MAX_REMOTE_CONNECTIONS: usize = 16;

/// Settings only this machine may change: which folders are read, and
/// whether the reach port is open. Kept here rather than in the settings
/// registry, so rolling the registry back can never loosen it.
/// Settings only the main machine may change (search offers them nowhere else).
pub(crate) const LOCAL_ONLY_SETTINGS: [&str; 3] = ["reach.lan", "music.folders", "studio.folders"];

/// The largest sign-in body: far more than any passcode needs.
const SIGNIN_BODY: usize = 4096;

const CSP: &str = "default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; \
style-src 'self' 'unsafe-inline'; font-src 'self'; connect-src 'self'; \
frame-src 'self' http://127.0.0.1:* http://localhost:*; frame-ancestors 'self'; object-src 'none'; \
base-uri 'none'; form-action 'self'";

struct Shared {
    me: Weak<Shared>,
    core: Mutex<Core>,
    token: String,
    port: u16,
    faces: Vec<(String, PathBuf)>,
    home_path: String,
    flash: Mutex<Option<String>>,
    active: AtomicUsize,
    remote_active: AtomicUsize,
    devices: Mutex<DeviceStore>,
    /// The passcode and the lock (signin.rs).
    signin: Gate,
    /// Behaviour sign-in (behaviour/): may lock, never unlock.
    behaviour: Behaviour,
    /// The key `zenithd signin-reset` must show (written to this home's
    /// signin/reset-key.json at start); none when it could not be written.
    reset_secret: Option<String>,
    /// The key `zenith-host` must show to request a clean local shutdown when
    /// replacing a stale `zenithd` for this home (`runtime/service.json`).
    control_secret: Option<String>,
    /// Fast fingerprint of this running `zenithd` binary for `/api/health`.
    exe_id: Option<String>,
    /// Cleared to stop the main accept loop cleanly on handoff or shutdown.
    running: Arc<AtomicBool>,
    /// Host in-app updater, kept outside `Core`'s mutex.
    updater: Arc<updates::Updater>,
    /// Which home this zenithd runs for, as `signin::home_id` names it.
    home_id: String,
    /// The reach port asked for (0: any free port).
    reach_cfg: u16,
    reach: Mutex<Option<ReachHandle>>,
    /// This machine's addresses, found when reach opens or is asked about.
    reach_ips: Mutex<Vec<Ipv4Addr>>,
    /// Why the reach port could not open, while `reach.lan` is on.
    reach_error: Mutex<Option<String>>,
    /// Live machine pulse sampler, kept on its own lock so `df` never blocks Core.
    sys: Mutex<sysinfo::SysSampler>,
    /// Serialises per-app state mutations outside `shared.core` so one slow app never blocks others.
    app_locks: Mutex<std::collections::HashMap<String, Arc<Mutex<()>>>>,
}

/// The reach listener while it is open: its accept thread stops when
/// `active` is cleared and one connection wakes it.
struct ReachHandle {
    active: Arc<AtomicBool>,
    reach_port: u16,
    thread: Option<JoinHandle<()>>,
}

/// A bound zenithd, ready to run.
pub struct Server {
    listener: TcpListener,
    shared: Arc<Shared>,
}

impl Server {
    /// Binds 127.0.0.1 on the configured port and opens the core.
    pub fn bind(config: Config) -> io::Result<Server> {
        Self::bind_with_provenance(config, None)
    }

    /// Binds 127.0.0.1 with an optional explicit update provenance (used by tests).
    pub fn bind_with_provenance(
        config: Config,
        provenance: Option<updates::Provenance>,
    ) -> io::Result<Server> {
        let listener = TcpListener::bind(("127.0.0.1", config.port))?;
        let port = listener.local_addr()?.port();
        let mut config = config;
        config.port = port;
        let reach_cfg = config.reach_port;
        let mut core = Core::open(config);
        let (faces, home_path) = read_faces(&mut core);
        let (devices, note) = DeviceStore::load(&core.config.home);
        if let Some(note) = note {
            core.notice(note);
        }
        let home = core.config.home.clone();
        let home_id = signin::home_id(&home);
        let exe_id = std::env::current_exe()
            .ok()
            .and_then(|p| crate::config::exe_id(&p));
        let (signin, note) = SignIn::load(&core.config.home);
        if let Some(note) = note {
            core.notice(note);
        }
        let gate = Gate::new(signin);
        let (behaviour, note) = Behaviour::load(&core.config.home, gate.has_passcode());
        if let Some(note) = note {
            core.notice(note);
        }
        let reset_secret = match signin::write_reset_key(&core.config.home, port) {
            Ok(k) => Some(k),
            Err(e) => {
                core.notice(format!(
                    "Could not write the sign-in reset key ({e}), so zenithd signin-reset works only while zenithd is stopped."
                ));
                None
            }
        };
        let control_secret = updates::write_service_key(
            &core.config.home,
            port,
            &home_id,
            env!("CARGO_PKG_VERSION"),
            exe_id.as_deref(),
        )
        .ok();
        let updater = match provenance {
            Some(prov) => {
                let rules = updates::Rules::from(&core.updates_rules);
                updates::Updater::new_with(home.clone(), port, rules, prov)
            }
            None => updates::Updater::open(&core.config, &core.updates_rules),
        };
        let shared = Arc::new_cyclic(|me| Shared {
            me: me.clone(),
            core: Mutex::new(core),
            token: random_token(),
            port,
            faces,
            home_path,
            flash: Mutex::new(None),
            active: AtomicUsize::new(0),
            remote_active: AtomicUsize::new(0),
            devices: Mutex::new(devices),
            signin: gate,
            behaviour,
            reset_secret,
            control_secret,
            exe_id,
            running: Arc::new(AtomicBool::new(true)),
            updater,
            home_id,
            reach_cfg,
            reach: Mutex::new(None),
            reach_ips: Mutex::new(Vec::new()),
            reach_error: Mutex::new(None),
            sys: Mutex::new(sysinfo::SysSampler::new()),
            app_locks: Mutex::new(std::collections::HashMap::new()),
        });
        sync_reach(&shared);
        start_watch(&shared);
        Ok(Server { listener, shared })
    }

    /// The reach port while Phone and browser reach is open, else `None`.
    pub fn reach_port(&self) -> Option<u16> {
        reach_port(&self.shared)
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

    /// Serves until the process ends or a graceful shutdown is requested.
    pub fn run(&self) {
        accept(
            &self.shared,
            &self.listener,
            false,
            Some(&self.shared.running),
        );
        let home = lock(&self.shared.core).config.home.clone();
        updates::clear_service_key_if_ours(&home);
    }
}

fn counter(shared: &Shared, remote: bool) -> &AtomicUsize {
    if remote {
        &shared.remote_active
    } else {
        &shared.active
    }
}

/// Accepts connections, one thread each, until `active` (when given) is
/// cleared.
fn accept(shared: &Arc<Shared>, listener: &TcpListener, remote: bool, active: Option<&AtomicBool>) {
    let max = if remote {
        MAX_REMOTE_CONNECTIONS
    } else {
        MAX_CONNECTIONS
    };
    for conn in listener.incoming() {
        if active.is_some_and(|a| !a.load(Ordering::SeqCst)) {
            return;
        }
        let Ok(stream) = conn else { continue };
        // Another device must be on a home network or Tailscale; any other
        // peer is closed unanswered.
        if remote
            && !stream
                .peer_addr()
                .is_ok_and(|a| devices::is_allowed_peer(a.ip()))
        {
            continue;
        }
        if counter(shared, remote).fetch_add(1, Ordering::SeqCst) >= max {
            counter(shared, remote).fetch_sub(1, Ordering::SeqCst);
            let mut s = stream;
            let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
            let _ = http::write_response(
                &mut s,
                secure(Response::text(503, "zenithd is busy")),
                false,
            );
            continue;
        }
        let mine = Arc::clone(shared);
        let spawned = std::thread::Builder::new()
            .name("zenithd-conn".into())
            .spawn(move || {
                struct SlotGuard<'a>(&'a Shared, bool);
                impl Drop for SlotGuard<'_> {
                    fn drop(&mut self) {
                        counter(self.0, self.1).fetch_sub(1, Ordering::SeqCst);
                    }
                }
                let _slot = SlotGuard(&mine, remote);
                serve(&mine, stream, remote);
            });
        if spawned.is_err() {
            counter(shared, remote).fetch_sub(1, Ordering::SeqCst);
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn reach_port(shared: &Shared) -> Option<u16> {
    lock(&shared.reach).as_ref().map(|h| h.reach_port)
}

fn reach_wanted(shared: &Shared) -> bool {
    matches!(
        lock(&shared.core).value_of("reach.lan"),
        Some(Value::Bool(true))
    )
}

/// Records why reach could not open; a notice only when the reason is new,
/// so retrying on every change does not fill the notices.
fn reach_failed(shared: &Shared, why: String) {
    let fresh = lock(&shared.reach_error).replace(why.clone()) != Some(why.clone());
    if fresh {
        lock(&shared.core).notice(why);
    }
}

/// Opens or closes the reach listener to match the `reach.lan` setting.
/// Closing waits until the listener is gone, so its port refuses at once.
fn sync_reach(shared: &Shared) {
    let want = reach_wanted(shared);
    let mut reach = lock(&shared.reach);
    if want && reach.is_none() {
        let Some(me) = shared.me.upgrade() else {
            return;
        };
        let listener = match TcpListener::bind(("0.0.0.0", shared.reach_cfg)) {
            Ok(l) => l,
            Err(e) => {
                drop(reach);
                reach_failed(
                    shared,
                    format!(
                        "Phone and browser reach could not open port {}: {e}.",
                        shared.reach_cfg
                    ),
                );
                return;
            }
        };
        let port = listener
            .local_addr()
            .map(|a| a.port())
            .unwrap_or(shared.reach_cfg);
        *lock(&shared.reach_ips) = devices::discover_ips();
        let active = Arc::new(AtomicBool::new(true));
        let flag = Arc::clone(&active);
        let thread = std::thread::Builder::new()
            .name("zenithd-reach".into())
            .spawn(move || accept(&me, &listener, true, Some(&flag)));
        match thread {
            Ok(thread) => {
                *reach = Some(ReachHandle {
                    active,
                    reach_port: port,
                    thread: Some(thread),
                });
                *lock(&shared.reach_error) = None;
            }
            Err(e) => {
                drop(reach);
                reach_failed(
                    shared,
                    format!("Phone and browser reach could not start: {e}."),
                );
            }
        }
    } else if !want {
        *lock(&shared.reach_error) = None;
        if let Some(h) = reach.as_mut() {
            // Cleared first, so the woken accept loop returns instead of serving.
            h.active.store(false, Ordering::SeqCst);
            let wake = SocketAddr::from(([127, 0, 0, 1], h.reach_port));
            // When the wake cannot connect, the thread ends on its next connection.
            if TcpStream::connect_timeout(&wake, Duration::from_secs(1)).is_ok() {
                if let Some(t) = h.thread.take() {
                    let _ = t.join();
                }
            }
        }
        *reach = None;
    }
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
        let folder = core.config.repo.join(dir);
        if let Some(v) = faces::Versioned::from(f, mount, folder.clone()) {
            core.faces.push(v);
        }
        faces.push((mount.to_string(), folder));
    }
    core.sync_faces();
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

fn serve(shared: &Shared, mut stream: TcpStream, remote: bool) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let mut reader = Deadline {
        stream: &stream,
        until: Instant::now() + Duration::from_secs(10),
    };
    let (resp, head_only) = match http::read_request(&mut reader) {
        Ok(req) => {
            let head_only = req.method == "HEAD";
            let resp = route(shared, &req, remote);
            // A change may turn reach on or off; it is settled before the answer goes.
            if req.method == "POST" {
                sync_reach(shared);
            }
            (resp, head_only)
        }
        Err(ReadError::Closed) => return,
        Err(ReadError::Bad(status, why)) => (Response::text(status, why), false),
    };
    let resp = secure(resp);
    let _ = http::write_response(&mut stream, resp, head_only);
    let _ = stream.flush();
}

fn secure(mut resp: Response) -> Response {
    let has_csp = resp
        .headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("content-security-policy"));
    if !has_csp {
        resp = resp.with("Content-Security-Policy", CSP);
    }
    resp.with("X-Content-Type-Options", "nosniff")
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

/// The Host a reach request names, when it is this machine at the reach
/// port: a loopback name, a home-network or Tailscale address, or an
/// address this machine has. Any other name (DNS rebinding) is refused.
fn reach_host<'a>(shared: &Shared, req: &'a Request) -> Option<&'a str> {
    let port = reach_port(shared)?;
    let host = req.header("host")?;
    let (name, p) = host.rsplit_once(':')?;
    if p != port.to_string() {
        return None;
    }
    let ok = match name {
        "127.0.0.1" | "localhost" | "[::1]" => true,
        _ => name.parse::<Ipv4Addr>().is_ok_and(|ip| {
            devices::is_reachable_private(ip) || lock(&shared.reach_ips).contains(&ip)
        }),
    };
    ok.then_some(host)
}

fn is_loopback_host(host: &str) -> bool {
    let name = host.rsplit_once(':').map_or(host, |(n, _)| n);
    matches!(name, "localhost" | "[::1]") || name.starts_with("127.")
}

/// Whether the browser, when it says, sends this from one of `origins`.
fn same_page(req: &Request, origins: &[String]) -> bool {
    req.header("origin")
        .is_none_or(|o| origins.iter().any(|x| x == o))
        && req
            .header("sec-fetch-site")
            .is_none_or(|s| s == "same-origin")
}

/// What another device may not do, and the pairing everything else needs.
fn remote_gate(shared: &Shared, req: &Request, m: &str, p: &str) -> Option<Response> {
    if p == "/recovery" || p.starts_with("/recovery/") {
        return Some(Response::text(
            403,
            "Recovery is only available on the main machine",
        ));
    }
    if m == "POST" && req.header("origin").is_none() {
        return Some(Response::error(
            403,
            "changes come only from Zenith's own pages",
        ));
    }
    if matches!((m, p), ("GET", "/api/health" | "/pair") | ("POST", "/pair")) {
        return None;
    }
    if !paired(shared, req) {
        if m == "GET" && !p.starts_with("/api/") {
            return Some(Response::see_other("/pair").with("Cache-Control", "no-store"));
        }
        return Some(Response::error(
            401,
            "This device is not paired with Zenith",
        ));
    }
    if m == "POST"
        && (matches!(
            p,
            "/api/devices/code"
                | "/api/devices/revoke"
                | "/api/forge/start"
                | "/api/system/shutdown"
        ) || p.starts_with("/api/seed/")
            || p == "/api/changes"
            || p.starts_with("/api/changes/")
            || p == "/api/updates"
            || p.starts_with("/api/updates/")
            || p.starts_with("/api/mods/")
            || p.starts_with("/api/studio/pdf/"))
    {
        return Some(Response::error(
            403,
            "That can only be done on the main machine",
        ));
    }
    None
}

/// Whether a reach request carries a paired device's cookie. Any matching
/// cookie will do: another Zenith (or an old pairing) on the same address
/// can leave a stale one in front of the good one.
fn paired(shared: &Shared, req: &Request) -> bool {
    let mut store = lock(&shared.devices);
    req.cookies(devices::COOKIE)
        .any(|t| store.verify(t).is_some())
}

/// While Zenith is locked, what the lock screen needs and nothing else: the
/// shell's own files (code, never data), health, the token, the sign-in and
/// the plain recovery page with its unlock form. Everything else is 423.
fn locked_gate(shared: &Shared, m: &str, p: &str) -> Option<Response> {
    if !shared.signin.locked() {
        return None;
    }
    let open = match m {
        "GET" => {
            p == "/"
                || p.starts_with("/ui/")
                || matches!(
                    p,
                    "/api/health"
                        | "/api/session"
                        | "/api/signin"
                        | "/recovery"
                        | "/pair"
                        | "/core/health.js"
                )
        }
        // A pairing try is answered as if unlocked, unless its code is right
        // (pair_post): only who holds the code learns that Zenith is locked.
        "POST" => matches!(
            p,
            "/api/signin/unlock"
                | "/api/health/report"
                | "/api/signin/lock"
                | "/api/signin/reset"
                | "/api/system/shutdown"
                | "/recovery/unlock"
                | "/pair"
        ),
        _ => false,
    };
    if open {
        return None;
    }
    Some(
        Response::json(
            423,
            &json::obj([
                ("error", Value::from("Zenith is locked")),
                ("locked", Value::Bool(true)),
            ]),
        )
        .with("Cache-Control", "no-store"),
    )
}

fn route(shared: &Shared, req: &Request, remote: bool) -> Response {
    let origins: Vec<String> = if remote {
        match reach_host(shared, req) {
            Some(host) => vec![format!("http://{host}")],
            None => {
                return Response::text(
                    400,
                    "this is Zenith's reach port; ask for it by this machine's network address",
                )
            }
        }
    } else {
        let host_ok = req
            .header("host")
            .map(|h| {
                h == format!("127.0.0.1:{}", shared.port)
                    || h == format!("localhost:{}", shared.port)
            })
            .unwrap_or(false);
        if !host_ok {
            return Response::text(421, "this is zenithd; ask for it by 127.0.0.1 and its port");
        }
        own_origins(shared.port).to_vec()
    };
    // HEAD is answered as GET; the writer leaves the body out.
    let m = if req.method == "HEAD" {
        "GET"
    } else {
        req.method.as_str()
    };
    let p = req.path.as_str();
    let get = m == "GET";
    if remote {
        if let Some(r) = remote_gate(shared, req, m, p) {
            return r;
        }
    }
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
    // Another device can neither see the sign-in nor unlock: it waits for this machine.
    if remote && (p == "/api/signin" || p.starts_with("/api/signin/")) {
        return Response::error(403, "Sign-in is only on the main machine");
    }
    if remote && (p == "/api/behaviour" || p.starts_with("/api/behaviour/")) {
        return Response::error(403, "Behaviour sign-in is only on the main machine");
    }
    if remote && (p == "/api/updates" || p.starts_with("/api/updates/")) {
        return Response::error(403, "Updates are managed on the main machine");
    }
    if remote && p == "/api/system/shutdown" {
        return Response::error(403, "Service control is only on the main machine");
    }
    if let Some(r) = locked_gate(shared, m, p) {
        return r;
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
    if get && p == "/core/health.js" {
        return health_script(shared, req, remote);
    }
    if get {
        if let Some(rest) = p.strip_prefix("/ui/") {
            return static_file(shared, rest, req, remote);
        }
        if let Some(rest) = p.strip_prefix("/mods/") {
            return mod_file(shared, rest);
        }
        if let Some(id) = p.strip_prefix("/api/music/play/") {
            return music_play(shared, id, req);
        }
        if let Some(rest) = p.strip_prefix("/api/media/stream/") {
            let mut parts = rest.split('/');
            let id = parts.next().unwrap_or("");
            let _name = parts.next();
            if id.is_empty() || parts.next().is_some() {
                return Response::error(404, "That file is not in the media folders");
            }
            return media_stream(shared, id, req);
        }
        if let Some(rest) = p.strip_prefix("/api/studio/file/") {
            let mut parts = rest.split('/');
            let id = parts.next().unwrap_or("");
            let _name = parts.next();
            if id.is_empty() || parts.next().is_some() {
                return Response::error(404, "That Studio file was not found");
            }
            return studio_file(shared, id, req);
        }
        if let Some(id) = p.strip_prefix("/api/studio/note/") {
            let mut core = lock(&shared.core);
            let extra = core.studio_folders();
            let user_home = core.config.user_home.clone();
            let rules = core.studio_rules.clone();
            if core.studio.notes.is_empty() {
                core.studio.refresh_notes(&extra, &user_home, &rules);
            }
            return match core.studio.read_note(id, &rules) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(404, &e),
            };
        }
        if let Some(id) = p.strip_prefix("/api/studio/sketch/") {
            let core = lock(&shared.core);
            let rules = core.studio_rules.clone();
            return match core.studio.read_sketch(id, &rules) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(404, &e),
            };
        }
        if let Some(id) = p.strip_prefix("/api/mods/export/") {
            let core = lock(&shared.core);
            return match core.mods.export_bundle(id) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(404, &e),
            };
        }
        if let Some(rest) = p.strip_prefix("/api/app/") {
            return app_get(shared, rest, req, remote);
        }
    }
    match (m, p) {
        ("GET", "/api/health") if remote => {
            // Whether Zenith is locked tells when someone is at the machine: paired devices only.
            let paired = paired(shared, req);
            let core = lock(&shared.core);
            let mut v = json::obj([
                ("name", Value::from(crate::NAME)),
                ("version", Value::from(env!("CARGO_PKG_VERSION"))),
                (
                    "settings",
                    Value::from(if core.settings.is_some() {
                        "available"
                    } else {
                        "not available"
                    }),
                ),
            ]);
            if paired {
                v.set("locked", Value::Bool(shared.signin.locked()));
            }
            Response::json(200, &v).with("Cache-Control", "no-store")
        }
        ("GET", "/api/health") => {
            let core = lock(&shared.core);
            let locked = shared.signin.locked();
            let mut v = json::obj([
                ("name", Value::from(crate::NAME)),
                ("version", Value::from(env!("CARGO_PKG_VERSION"))),
                // The window asks so it can tell the zenithd it started from another.
                ("pid", Value::from(u64::from(std::process::id()))),
                // The terminal reset asks which home this is (a hash, not the path).
                ("home", Value::from(shared.home_id.as_str())),
                // The window host compares this against its sibling zenithd binary.
                (
                    "exeId",
                    shared
                        .exe_id
                        .as_deref()
                        .map(Value::from)
                        .unwrap_or(Value::Null),
                ),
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
                ("locked", Value::Bool(locked)),
                ("passcode", Value::Bool(shared.signin.has_passcode())),
                ("safeMode", Value::Bool(core.mods.safe_mode)),
            ]);
            // Which version of each versioned face is in use: a page that failed
            // to start reloads when this moves on (faces/health.js).
            let mut served = Vec::new();
            for f in &core.faces {
                if let Some((unit, version, _)) = core.face_version(&f.mount) {
                    served.push((
                        f.mount.clone(),
                        json::obj([
                            ("unit", Value::from(unit.as_str())),
                            ("version", Value::from(version)),
                        ]),
                    ));
                }
            }
            v.set("faces", Value::Obj(served));
            // Notices name files and settings: none while Zenith is locked.
            if !locked {
                v.set("notices", core.notices_json());
            }
            Response::json(200, &v).with("Cache-Control", "no-store")
        }
        ("GET", "/api/session") => Response::json(
            200,
            &json::obj([
                ("token", Value::from(shared.token.as_str())),
                ("remote", Value::from(remote)),
            ]),
        )
        .with("Cache-Control", "no-store"),
        ("GET", "/api/signin") => {
            let mut v = shared.signin.status();
            // The look the lock screen draws in; the settings stay private while locked.
            v.set("look", lock(&shared.core).lock_look());
            Response::json(200, &v).with("Cache-Control", "no-store")
        }
        ("GET", "/api/behaviour") => {
            Response::json(200, &shared.behaviour.status(shared.signin.has_passcode()))
                .with("Cache-Control", "no-store")
        }
        ("GET", "/api/settings") => match lock(&shared.core).settings_json() {
            Ok(v) => Response::json(200, &v),
            Err(e) => Response::error(503, &e),
        },
        ("GET", "/api/settings/history") => match lock(&shared.core).history_json() {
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
            refresh_forge(shared, false);
            refresh_music(shared, false);
            refresh_media(shared, false);
            refresh_studio(shared, false);
            let mut core = lock(&shared.core);
            core.nl.ensure_files();
            Response::json(200, &search::search(&core, q, remote))
        }
        ("GET", "/api/nl/context") => {
            if remote {
                return Response::json(200, &json::obj([("active", Value::Bool(false))]))
                    .with("Cache-Control", "no-store");
            }
            let core = lock(&shared.core);
            Response::json(200, &core.nl.context_json()).with("Cache-Control", "no-store")
        }
        ("GET", "/api/search/learned") => {
            let mut v = lock(&shared.core).learned_json();
            if remote {
                // Where the file lives is this machine's business.
                v.set("file", Value::Null);
            }
            Response::json(200, &v)
        }
        ("GET", "/api/music") => {
            refresh_music(shared, true);
            let core = lock(&shared.core);
            let level = core.sound_level();
            let plays = core.music_rules.plays_at(&level);
            Response::json(200, &core.music.to_json(&level, plays))
        }
        ("GET", "/api/media") => {
            refresh_music(shared, true);
            refresh_media(shared, true);
            let core = lock(&shared.core);
            let level = core.sound_level();
            let plays = core.music_rules.plays_at(&level);
            let mut v = core.media.to_json();
            v.set("level", Value::from(level.as_str()));
            v.set("plays", Value::from(plays));
            v.set("music", core.music.to_json(&level, plays));
            v.set("state", core.media_state.to_json());
            Response::json(200, &v).with("Cache-Control", "no-store")
        }
        ("GET", "/api/apps/groups") => {
            refresh_forge(shared, false);
            let core = lock(&shared.core);
            Response::json(200, &core.app_groups_json()).with("Cache-Control", "no-store")
        }
        ("GET", "/api/hub") => hub_get(shared, remote),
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
            if shared.signin.locked() {
                return Response::new(
                    200,
                    "text/html; charset=utf-8",
                    recovery::locked_page(&shared.token, flash.as_deref(), &shared.signin.status()),
                )
                .with("Cache-Control", "no-store");
            }
            let careful = shared.behaviour.careful();
            let core = lock(&shared.core);
            Response::new(
                200,
                "text/html; charset=utf-8",
                recovery::page(&core, &shared.token, flash.as_deref(), careful),
            )
            .with("Cache-Control", "no-store")
        }
        ("GET", "/pair") => html_page(
            200,
            devices::pair_page(req.query_value("code").unwrap_or(""), None),
        ),
        ("GET", "/api/devices") => Response::json(200, &devices_json(shared, remote)),
        ("GET", "/api/scrimmage") => {
            let core = lock(&shared.core);
            Response::json(200, &core.scrimmage.snapshot(&core.scrimmage_registry))
                .with("Cache-Control", "no-store")
        }
        ("GET", "/api/desk") => {
            let core = lock(&shared.core);
            Response::json(200, &core.desk.snapshot_json(&core.desk_registry))
                .with("Cache-Control", "no-store")
        }
        ("GET", "/api/system/stats") if !remote => {
            let safe_mode = lock(&shared.core).mods.safe_mode;
            let stats = lock(&shared.sys).snapshot(safe_mode);
            Response::json(200, &stats).with("Cache-Control", "no-store")
        }
        ("GET", "/api/system/stats") => {
            Response::error(403, "Machine pulse is only shown on the main machine")
        }
        ("GET", "/api/studio") => {
            refresh_media(shared, false);
            refresh_studio(shared, true);
            let core = lock(&shared.core);
            Response::json(200, &core.studio.snapshot_json(&core.media))
                .with("Cache-Control", "no-store")
        }
        ("GET", "/api/studio/pdfs") => {
            refresh_media(shared, true);
            refresh_studio(shared, true);
            let core = lock(&shared.core);
            Response::json(200, &core.studio.pdf_list_json(&core.media))
                .with("Cache-Control", "no-store")
        }
        ("GET", "/api/mods") => {
            let core = lock(&shared.core);
            Response::json(200, &core.mods.list_json()).with("Cache-Control", "no-store")
        }
        ("GET", "/api/changes") if !remote => {
            let core = lock(&shared.core);
            let mut v = core.changes_json();
            v.set("saved", saved_versions(&core));
            Response::json(200, &v).with("Cache-Control", "no-store")
        }
        ("GET", "/api/updates") if !remote => {
            Response::json(200, &shared.updater.snapshot()).with("Cache-Control", "no-store")
        }
        ("GET", "/api/seed/status") => {
            let url = lock(&shared.core).seed_url();
            Response::json(200, &seed::status(&url)).with("Cache-Control", "no-store")
        }
        ("POST", "/pair") => pair_post(shared, req, remote, &origins),
        ("POST", _) if p.starts_with("/recovery/") => recovery_action(shared, req, &origins),
        ("POST", _) => api_post(shared, req, remote, &origins),
        (
            _,
            "/api/health"
            | "/api/session"
            | "/api/settings"
            | "/api/settings/history"
            | "/api/settings/registry"
            | "/api/units"
            | "/api/notices"
            | "/api/search"
            | "/api/search/learned"
            | "/api/nl/context"
            | "/api/music"
            | "/api/media"
            | "/api/apps/groups"
            | "/api/hub"
            | "/api/forge/apps"
            | "/api/devices"
            | "/api/scrimmage"
            | "/api/desk"
            | "/api/system/stats"
            | "/api/studio"
            | "/api/studio/pdfs"
            | "/api/mods"
            | "/api/changes"
            | "/api/updates"
            | "/api/seed/status"
            | "/api/signin"
            | "/api/behaviour",
        )
        | (_, "/api/wishes" | "/api/asks" | "/recovery" | "/pair") => {
            Response::text(405, "method not allowed")
        }
        _ => Response::text(404, "not found"),
    }
}

/// Who made a settings change, for History: anything from another device
/// (the reach port) is "phone", whatever the page says; here, the step's own
/// name (you, ask, wish, restore, reset).
pub(crate) fn made_by(remote: bool, here: &'static str) -> &'static str {
    if remote {
        "phone"
    } else {
        here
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

fn html_page(status: u16, page: String) -> Response {
    Response::new(status, "text/html; charset=utf-8", page).with("Cache-Control", "no-store")
}

/// Pairs the device sending the /pair form: on the reach port only, from
/// the pair page itself, and never by a loopback name (cookies ignore
/// ports, so one set for 127.0.0.1 would go to every local app).
fn pair_post(shared: &Shared, req: &Request, remote: bool, origins: &[String]) -> Response {
    if !remote || is_loopback_host(req.header("host").unwrap_or("")) {
        return Response::text(
            403,
            "Pairing is for other devices: open Zenith there at this machine's network address",
        );
    }
    if !same_page(req, origins) {
        return Response::text(403, "pairing comes only from Zenith's own pair page");
    }
    let Some(form) = req.form() else {
        return Response::text(415, "send the pair form");
    };
    let field = |k: &str| {
        form.iter()
            .find(|(n, _)| n == k)
            .map_or("", |(_, v)| v.as_str())
    };
    let code = field("code");
    if shared.signin.locked() {
        // Nothing pairs while locked. A wrong code fails as it always does; only
        // the right one hears why, and it is not used up.
        let e = lock(&shared.devices).try_code(code, field("device_name"));
        let keep = if matches!(e, devices::PairError::NoName | devices::PairError::Locked) {
            code
        } else {
            ""
        };
        return html_page(e.status(), devices::pair_page(keep, Some(e)));
    }
    match lock(&shared.devices).pair(code, field("device_name")) {
        Ok((token, _)) => Response::see_other("/")
            .with(
                "Set-Cookie",
                &format!(
                    "{}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={}",
                    devices::COOKIE,
                    devices::COOKIE_MAX_AGE
                ),
            )
            .with("Cache-Control", "no-store"),
        Err(e) => {
            let keep = if e == devices::PairError::NoName {
                code
            } else {
                ""
            };
            html_page(e.status(), devices::pair_page(keep, Some(e)))
        }
    }
}

/// Reach, its addresses, the pairing code (never to another device) and
/// the paired devices.
fn devices_json(shared: &Shared, remote: bool) -> Value {
    let wanted = reach_wanted(shared);
    let port = reach_port(shared);
    let error = lock(&shared.reach_error).clone().filter(|_| wanted);
    let urls = match port {
        Some(p) => {
            let ips = devices::discover_ips();
            let urls = devices::urls_for(&ips, p);
            *lock(&shared.reach_ips) = ips;
            urls
        }
        None => Vec::new(),
    };
    let store = lock(&shared.devices);
    let pairing = if remote { None } else { store.pairing() };
    json::obj([
        // On only while the port is really open (Creed 5: never claim it works).
        ("reach", Value::from(port.is_some())),
        ("reachWanted", Value::from(wanted)),
        ("reachError", error.map_or(Value::Null, Value::from)),
        (
            "reachPort",
            port.map_or(Value::Null, |p| Value::from(u64::from(p))),
        ),
        (
            "urls",
            Value::Arr(urls.into_iter().map(Value::from).collect()),
        ),
        (
            "pairing",
            pairing.map_or(Value::Null, |(code, left)| {
                json::obj([
                    ("code", Value::from(code)),
                    ("expiresIn", Value::from(left)),
                ])
            }),
        ),
        (
            "devices",
            Value::Arr(
                store
                    .devices()
                    .iter()
                    .map(devices::Device::to_json)
                    .collect(),
            ),
        ),
        ("remote", Value::from(remote)),
    ])
}

/// Whether a settings change, or the undo or redo step next in line,
/// touches a setting only this machine may change.
fn touches_local_only<'a>(mut ids: impl Iterator<Item = &'a str>) -> bool {
    ids.any(|id| LOCAL_ONLY_SETTINGS.contains(&id))
}

/// The checks every change must pass.
fn guard(
    shared: &Shared,
    req: &Request,
    form_token: Option<&str>,
    origins: &[String],
) -> Result<(), Response> {
    let given = req.header("x-zenith-token").or(form_token);
    if !given
        .map(|t| same_secret(t, &shared.token))
        .unwrap_or(false)
    {
        return Err(Response::error(403, "this change needs zenithd's token"));
    }
    if let Some(origin) = req.header("origin") {
        if !origins.iter().any(|o| o == origin) {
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

fn api_post(shared: &Shared, req: &Request, remote: bool, origins: &[String]) -> Response {
    if let Err(r) = guard(shared, req, None, origins) {
        return r;
    }
    if req.path.starts_with("/api/signin/") && req.body.len() > SIGNIN_BODY {
        return Response::error(413, "That is far longer than any passcode");
    }
    if let Some(step) = req.path.strip_prefix("/api/behaviour/") {
        let most = if step == "batch" {
            behaviour::MAX_BODY
        } else {
            SIGNIN_BODY
        };
        if req.body.len() > most {
            return Response::error(413, "That is more than behaviour sign-in takes at once");
        }
    }
    let body = match json_body(req) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let p = req.path.as_str();
    if let Some(step) = p.strip_prefix("/api/signin/") {
        return signin_post(shared, req, step, &body);
    }
    if let Some(step) = p.strip_prefix("/api/behaviour/") {
        return behaviour_post(shared, step, &body);
    }
    if p == "/api/health/report" {
        return health_report(shared, &body);
    }
    if p == "/api/system/shutdown" {
        return system_shutdown_post(shared, req, remote);
    }
    // The careful gate is for this machine's keyboard and pointer: a paired
    // device is let in by its own pairing, and what is careful here is
    // local-only for it anyway (it learns nothing of behaviour sign-in).
    if !remote && shared.behaviour.careful() && is_careful(&lock(&shared.core), p, &body) {
        return careful_refused(shared);
    }
    if p.starts_with("/api/updates/") {
        if remote {
            return Response::error(403, "Updates are managed on the main machine");
        }
        return updates_post(shared, p, &body);
    }
    if p == "/api/forge/start" {
        return forge_start(shared, &body);
    }
    if p == "/api/changes" || p.starts_with("/api/changes/") {
        if remote {
            return Response::error(403, "Changes are made on the main machine only");
        }
        return changes_post(shared, p, &body);
    }
    if p == "/api/seed/plan" || p == "/api/seed/apply" {
        if remote {
            return Response::error(403, "SEED builds run on the main machine only");
        }
        return seed_post(shared, p, &body);
    }
    if p.starts_with("/api/studio/pdf/") {
        return studio_pdf_post(shared, p, &body);
    }
    if let Some(act) = p.strip_prefix("/api/hub/") {
        if remote {
            return Response::error(403, "Hub pins and recents are changed on the main machine");
        }
        return hub_post(shared, act, &body, remote);
    }
    if let Some(rest) = p.strip_prefix("/api/app/") {
        return app_post(shared, rest, req, &body, remote);
    }
    if p == "/api/devices/code" || p == "/api/devices/revoke" {
        // Another device never gets here (remote_gate); checked again all the same.
        if remote {
            return Response::error(403, "That can only be done on the main machine");
        }
        if p.ends_with("code") {
            if let Err(e) = lock(&shared.devices).new_code() {
                return Response::error(
                    500,
                    &format!("Could not make a code: the random source failed ({e})"),
                );
            }
        } else {
            let id = body.str_of("id").unwrap_or("");
            match lock(&shared.devices).revoke(id) {
                Ok(true) => {}
                Ok(false) => return Response::error(404, "There is no paired device with that id"),
                Err(e) => {
                    return Response::error(500, &format!("Could not save the devices file: {e}"))
                }
            }
        }
        return Response::json(200, &devices_json(shared, false));
    }
    let local_only =
        || Response::error(403, "That setting can only be changed on the main machine");
    // Asked before the core's lock is taken (the same order as above).
    let careful_now = !remote && shared.behaviour.careful();
    let mut core = lock(&shared.core);
    match p {
        "/api/settings" => {
            let Some(changes) = body.get("changes").and_then(Value::as_object) else {
                return Response::error(400, "send {\"changes\": {\"id\": value}}");
            };
            if remote && touches_local_only(changes.iter().map(|(k, _)| k.as_str())) {
                return local_only();
            }
            // Who made it, for History: another device, Ask's Do group (the shell says
            // so), or you.
            let here = if body.str_of("by") == Some("ask") {
                "ask"
            } else {
                "you"
            };
            let by = made_by(remote, here);
            match core.set_settings_by(changes, by) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/settings/restore" | "/api/settings/reset" => {
            let seq = if p.ends_with("restore") {
                match body.get("seq").and_then(Value::as_f64) {
                    Some(n) if n >= 1.0 && n.fract() == 0.0 => Some(n as u64),
                    _ => return Response::error(400, "send {\"seq\": the change's number}"),
                }
            } else {
                None
            };
            // Checked under the same hold of the lock as the step, as for undo.
            if remote && touches_local_only(core.would_restore(seq).iter().map(String::as_str)) {
                return local_only();
            }
            if careful_now && is_careful(&core, p, &body) {
                drop(core);
                return careful_refused(shared);
            }
            let by = made_by(remote, if seq.is_some() { "restore" } else { "reset" });
            match core.restore_settings(seq, by) {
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
        "/api/settings/undo" | "/api/settings/redo" => {
            let redo = p.ends_with("redo");
            if remote {
                // Checked under the same lock as the step, so nothing slips in between.
                let next = core.settings.as_ref().and_then(|s| {
                    if redo {
                        s.redo_next()
                    } else {
                        s.undo_next()
                    }
                });
                if next
                    .is_some_and(|c| touches_local_only(c.set.iter().map(|(id, _, _)| id.as_str())))
                {
                    return local_only();
                }
            }
            // The careful check once more, under the same hold of the lock as
            // the step: two undos sent together must not slip a careful change
            // past the check made above on the change before it.
            if careful_now && is_careful(&core, p, &body) {
                drop(core);
                return careful_refused(shared);
            }
            match core.step_settings(redo) {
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
        "/api/search/picked" | "/api/search/forget" if remote => Response::error(
            403,
            "What search learns is kept and forgotten on the main machine only",
        ),
        "/api/search/picked" => {
            let s = |k: &str| body.str_of(k).unwrap_or("");
            if !core.learning() {
                return Response::json(200, &core.learned_json());
            }
            // Only a result this text really finds can be learnt for it.
            if !search::finds(&core, s("query"), s("target")) {
                return Response::error(400, "That is not a result of that search");
            }
            match core.picks.add(s("query"), s("target")) {
                Ok(()) => Response::json(200, &core.learned_json()),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/search/forget" => match core.picks.forget() {
            Ok(()) => Response::json(200, &core.learned_json()),
            Err(e) => Response::error(500, &e),
        },
        "/api/nl/run" | "/api/nl/undo" | "/api/nl/context/clear" if remote => Response::error(
            403,
            "Direct natural-language actions run on the main machine only",
        ),
        "/api/nl/run" => {
            let q = body
                .str_of("query")
                .or_else(|| body.str_of("q"))
                .unwrap_or("");
            if let Some(s) = &core.settings {
                let (vals, _) = s.effective(&core.registry);
                core.nl.sync_from_settings(&vals);
            }
            let apps = core.forge.apps.clone();
            let mut res = core.nl.run_query(q, &apps);
            if let Some(eff) = res.get("ui_effect") {
                if let (Some(sid), Some(val)) = (eff.str_of("setting"), eff.get("value")) {
                    let sid = sid.to_string();
                    let val = val.clone();
                    match core.set_settings_by(&[(sid, val)], "ask") {
                        Ok(settings_v) => res.set("settings", settings_v),
                        Err(e) => {
                            res.set("ok", Value::Bool(false));
                            res.set("error", Value::from(e.as_str()));
                            res.set(
                                "summary",
                                Value::from(format!("Could not save setting: {e}")),
                            );
                        }
                    }
                }
            }
            Response::json(200, &res)
        }
        "/api/nl/undo" => {
            let mut res = core.nl.undo_last();
            if let Some(eff) = res.get("ui_effect") {
                if let (Some(sid), Some(val)) = (eff.str_of("setting"), eff.get("value")) {
                    let sid = sid.to_string();
                    let val = val.clone();
                    match core.set_settings_by(&[(sid, val)], "ask") {
                        Ok(settings_v) => res.set("settings", settings_v),
                        Err(e) => {
                            res.set("ok", Value::Bool(false));
                            res.set("error", Value::from(e.as_str()));
                            res.set(
                                "summary",
                                Value::from(format!("Could not undo setting: {e}")),
                            );
                        }
                    }
                }
            }
            Response::json(200, &res)
        }
        "/api/nl/context/clear" => {
            let ctx = core.nl.clear_context();
            Response::json(200, &ctx)
        }
        "/api/wishes/plan" | "/api/wishes/apply" => {
            // The careful check once more, under the same hold of the lock as
            // the write, as for undo: nothing changes between check and write.
            if careful_now && is_careful(&core, p, &body) {
                drop(core);
                return careful_refused(shared);
            }
            wish_post(&mut core, p, &body, remote)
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
        "/api/scrimmage/skills" => {
            let s = |k: &str| body.str_of(k).unwrap_or("");
            let cadence = body
                .get("cadenceDays")
                .and_then(Value::as_f64)
                .map(|n| n.max(1.0) as u64)
                .unwrap_or(7);
            match core.scrimmage.save_skill(
                body.str_of("id"),
                s("name"),
                s("lane"),
                cadence,
                s("why"),
            ) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/scrimmage/skills/remove" => {
            match core.scrimmage.remove_skill(body.str_of("id").unwrap_or("")) {
                Ok(()) => Response::json(200, &json::obj([("ok", Value::Bool(true))])),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/scrimmage/drills" => {
            let s = |k: &str| body.str_of(k).unwrap_or("");
            match core.scrimmage.start_drill(
                s("skillId"),
                s("skillName"),
                s("prompt"),
                s("humanPass"),
            ) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/scrimmage/drills/complete" => {
            let s = |k: &str| body.str_of(k).unwrap_or("");
            match core.scrimmage.complete_drill(
                s("id"),
                s("aiPass"),
                s("humanCaught"),
                s("aiCaught"),
                s("verdict"),
                s("principle"),
            ) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/scrimmage/drills/withdraw" => {
            match core
                .scrimmage
                .withdraw_drill(body.str_of("id").unwrap_or(""))
            {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/media/favourite" => {
            let id = body.str_of("id").unwrap_or("");
            match core.media_state.toggle_favourite(id) {
                Ok(favourite) => Response::json(
                    200,
                    &json::obj([
                        ("favourite", Value::Bool(favourite)),
                        ("state", core.media_state.to_json()),
                    ]),
                ),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/media/playlist" => {
            let name = body.str_of("name").unwrap_or("");
            let items = body.get("items").and_then(Value::as_array).map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            });
            match core
                .media_state
                .save_playlist(body.str_of("id"), name, items)
            {
                Ok(pl) => Response::json(
                    200,
                    &json::obj([
                        ("id", Value::from(pl.id.as_str())),
                        ("name", Value::from(pl.name.as_str())),
                        ("state", core.media_state.to_json()),
                    ]),
                ),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/media/playlist/item" => {
            let pid = body.str_of("playlistId").unwrap_or("");
            let iid = body.str_of("itemId").unwrap_or("");
            let remove = body.str_of("action") == Some("remove");
            match core.media_state.edit_playlist_item(pid, iid, remove) {
                Ok(()) => Response::json(200, &json::obj([("state", core.media_state.to_json())])),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/media/playlist/delete" => {
            let id = body.str_of("id").unwrap_or("");
            match core.media_state.delete_playlist(id) {
                Ok(true) => Response::json(
                    200,
                    &json::obj([
                        ("deleted", Value::Bool(true)),
                        ("state", core.media_state.to_json()),
                    ]),
                ),
                Ok(false) => Response::error(404, "there is no playlist with that id"),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/media/position" => {
            let id = body.str_of("id").unwrap_or("");
            let kind = body.str_of("kind").unwrap_or("audio");
            let title = body.str_of("title").unwrap_or("");
            let seconds = body.get("seconds").and_then(Value::as_f64).unwrap_or(0.0);
            let duration = body.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
            let clear = matches!(body.get("clear"), Some(Value::Bool(true)));
            match core
                .media_state
                .set_position(id, kind, title, seconds, duration, clear)
            {
                Ok(()) => Response::json(200, &json::obj([("state", core.media_state.to_json())])),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/studio/notes/save" => {
            let extra = core.studio_folders();
            let user_home = core.config.user_home.clone();
            let rules = core.studio_rules.clone();
            if core.studio.notes.is_empty() {
                core.studio.refresh_notes(&extra, &user_home, &rules);
            }
            let title = body.str_of("title").unwrap_or("");
            let content = body.str_of("content").unwrap_or("");
            match core.studio.save_note(
                body.str_of("id"),
                title,
                content,
                &extra,
                &user_home,
                &rules,
            ) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/studio/notes/delete" => {
            let extra = core.studio_folders();
            let user_home = core.config.user_home.clone();
            let rules = core.studio_rules.clone();
            if core.studio.notes.is_empty() {
                core.studio.refresh_notes(&extra, &user_home, &rules);
            }
            let id = body.str_of("id").unwrap_or("");
            match core.studio.delete_note(id, &extra, &user_home, &rules) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/studio/notes/export-pdf" => {
            let title = body.str_of("title").unwrap_or("");
            let content = body.str_of("content").unwrap_or("");
            match core.studio.export_note_pdf(title, content) {
                Ok(file) => {
                    let mut out = file.to_json();
                    out.set(
                        "streamUrl",
                        Value::from(format!("/api/studio/file/{}", file.id)),
                    );
                    Response::json(200, &json::obj([("file", out)]))
                }
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/studio/sketches/save" => {
            let rules = core.studio_rules.clone();
            let title = body.str_of("title").unwrap_or("");
            let width = body.get("width").and_then(Value::as_f64).unwrap_or(960.0) as u32;
            let height = body.get("height").and_then(Value::as_f64).unwrap_or(560.0) as u32;
            let bg = body.str_of("background").unwrap_or("transparent");
            let strokes = body
                .get("strokes")
                .cloned()
                .unwrap_or_else(|| Value::Arr(Vec::new()));
            let png = body.str_of("pngDataUrl");
            match core.studio.save_sketch(
                &crate::studio::SketchSave {
                    id: body.str_of("id"),
                    title,
                    width,
                    height,
                    background: bg,
                    strokes: &strokes,
                    png_data_url: png,
                },
                &rules,
            ) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/studio/sketches/delete" => {
            let rules = core.studio_rules.clone();
            let id = body.str_of("id").unwrap_or("");
            match core.studio.delete_sketch(id, &rules) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/studio/undo" | "/api/studio/redo" => {
            let redo = p.ends_with("redo");
            let extra = core.studio_folders();
            let user_home = core.config.user_home.clone();
            let rules = core.studio_rules.clone();
            match core.studio.step_undo(redo, &extra, &user_home, &rules) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/mods/toggle" => {
            let id = body.str_of("id").unwrap_or("");
            let enabled = !matches!(body.get("enabled"), Some(Value::Bool(false)));
            let rules = core.mods_rules.clone();
            match core.mods.toggle(id, enabled, &rules) {
                Ok(said) => Response::json(
                    200,
                    &json::obj([("said", Value::from(said)), ("mods", core.mods.list_json())]),
                ),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/mods/remove" => {
            let id = body.str_of("id").unwrap_or("");
            let rules = core.mods_rules.clone();
            match core.mods.remove(id, &rules) {
                Ok(said) => Response::json(
                    200,
                    &json::obj([("said", Value::from(said)), ("mods", core.mods.list_json())]),
                ),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/mods/undo" | "/api/mods/redo" => {
            let redo = p.ends_with("redo");
            match core.mods.step(redo) {
                Ok(what) => Response::json(
                    200,
                    &json::obj([
                        ("what", what.map(Value::from).unwrap_or(Value::Null)),
                        ("mods", core.mods.list_json()),
                    ]),
                ),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/mods/inspect" => {
            let bundle = body.get("bundle").unwrap_or(&body);
            let allow_restricted = matches!(body.get("allowRestricted"), Some(Value::Bool(true)));
            let rules = core.mods_rules.clone();
            match core.mods.inspect_bundle(bundle, allow_restricted, &rules) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/mods/import" => {
            let bundle = body.get("bundle").unwrap_or(&body);
            let allow_restricted = matches!(body.get("allowRestricted"), Some(Value::Bool(true)));
            let rules = core.mods_rules.clone();
            match core.mods.import_bundle(bundle, allow_restricted, &rules) {
                Ok((m, rep)) => Response::json(
                    200,
                    &json::obj([
                        ("ok", Value::Bool(true)),
                        ("installed", m.summary_json(core.mods.safe_mode)),
                        ("safety", rep.to_json()),
                        ("mods", core.mods.list_json()),
                    ]),
                ),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/mods/safe-mode" => {
            let on = !matches!(body.get("enabled"), Some(Value::Bool(false)));
            core.mods.safe_mode = on;
            Response::json(200, &core.mods.list_json())
        }
        "/api/desk/task" => {
            let rules = core.desk_rules.clone();
            let action = body.str_of("action").unwrap_or("add");
            let res = match action {
                "add" => core
                    .desk
                    .add_task(
                        body.str_of("title").unwrap_or(""),
                        body.str_of("lane").unwrap_or("today"),
                        body.str_of("tag").unwrap_or(""),
                        &rules,
                    )
                    .map(|_| ()),
                "toggle" => core
                    .desk
                    .toggle_task(body.str_of("id").unwrap_or(""), &rules)
                    .map(|_| ()),
                "update" => core
                    .desk
                    .update_task(
                        body.str_of("id").unwrap_or(""),
                        body.str_of("title"),
                        body.str_of("lane"),
                        body.str_of("tag"),
                        &rules,
                    )
                    .map(|_| ()),
                "delete" => core
                    .desk
                    .delete_task(body.str_of("id").unwrap_or(""), &rules),
                "clear_done" => core.desk.clear_done_tasks(&rules).map(|_| ()),
                _ => Err("unknown task action".into()),
            };
            match res {
                Ok(()) => Response::json(200, &core.desk.snapshot_json(&core.desk_registry)),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/desk/habit" => {
            let rules = core.desk_rules.clone();
            let action = body.str_of("action").unwrap_or("add");
            let res = match action {
                "add" => core
                    .desk
                    .add_habit(body.str_of("name").unwrap_or(""), &rules)
                    .map(|_| ()),
                "toggle_day" => core
                    .desk
                    .toggle_habit_day(
                        body.str_of("id").unwrap_or(""),
                        body.str_of("day").unwrap_or(""),
                        &rules,
                    )
                    .map(|_| ()),
                "delete" => core
                    .desk
                    .delete_habit(body.str_of("id").unwrap_or(""), &rules),
                _ => Err("unknown habit action".into()),
            };
            match res {
                Ok(()) => Response::json(200, &core.desk.snapshot_json(&core.desk_registry)),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/desk/focus" => {
            let rules = core.desk_rules.clone();
            let mins = body
                .get("minutes")
                .and_then(Value::as_f64)
                .map(|n| n.clamp(1.0, 240.0) as u32)
                .unwrap_or(25);
            let label = body.str_of("label").unwrap_or("Focus session");
            match core.desk.log_focus(label, mins, &rules) {
                Ok(_) => Response::json(200, &core.desk.snapshot_json(&core.desk_registry)),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/desk/snippet" => {
            let rules = core.desk_rules.clone();
            let action = body.str_of("action").unwrap_or("add");
            let tags = body.get("tags").and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            });
            let res = match action {
                "add" => core
                    .desk
                    .add_snippet(
                        body.str_of("title").unwrap_or(""),
                        body.str_of("kind").unwrap_or("note"),
                        body.str_of("body").unwrap_or(""),
                        tags.unwrap_or_default(),
                        &rules,
                    )
                    .map(|_| ()),
                "update" => core
                    .desk
                    .update_snippet(
                        body.str_of("id").unwrap_or(""),
                        crate::desk::SnippetPatch {
                            title: body.str_of("title"),
                            kind: body.str_of("kind"),
                            body: body.str_of("body"),
                            tags,
                            pinned: body.get("pinned").and_then(|v| match v {
                                Value::Bool(b) => Some(*b),
                                _ => None,
                            }),
                        },
                        &rules,
                    )
                    .map(|_| ()),
                "delete" => core
                    .desk
                    .delete_snippet(body.str_of("id").unwrap_or(""), &rules),
                _ => Err("unknown snippet action".into()),
            };
            match res {
                Ok(()) => Response::json(200, &core.desk.snapshot_json(&core.desk_registry)),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/desk/undo" | "/api/desk/redo" => {
            let res = if p.ends_with("redo") {
                core.desk.redo()
            } else {
                core.desk.undo()
            };
            match res {
                Ok(what) => Response::json(
                    200,
                    &json::obj([
                        ("what", what.map(Value::from).unwrap_or(Value::Null)),
                        ("desk", core.desk.snapshot_json(&core.desk_registry)),
                    ]),
                ),
                Err(e) => Response::error(400, &e),
            }
        }
        _ => Response::text(404, "not found"),
    }
}

/// Whether a change is a careful action (registry/careful.json): a listed
/// route, or a change, undo or redo that touches a listed setting.
pub(crate) fn is_careful(core: &Core, p: &str, body: &Value) -> bool {
    let listed = |key: &str, what: &str| {
        core.careful
            .get(key)
            .and_then(Value::as_array)
            .is_some_and(|l| l.iter().any(|x| x.as_str() == Some(what)))
    };
    if listed("routes", p) {
        return true;
    }
    match p {
        "/api/settings" => body
            .get("changes")
            .and_then(Value::as_object)
            .is_some_and(|c| c.iter().any(|(id, _)| listed("settings", id))),
        // A wish's changes are careful as the same settings changed by hand.
        "/api/wishes/apply" => wish::plan(core, body.str_of("text").unwrap_or(""), false)
            .changes()
            .iter()
            .any(|(id, _)| listed("settings", id)),
        // Restore to here and Reset to defaults: careful when they would touch a careful setting.
        "/api/settings/restore" => body.get("seq").and_then(Value::as_f64).is_some_and(|n| {
            core.would_restore(Some(n as u64))
                .iter()
                .any(|id| listed("settings", id))
        }),
        "/api/settings/reset" => core
            .would_restore(None)
            .iter()
            .any(|id| listed("settings", id)),
        "/api/settings/undo" | "/api/settings/redo" => core
            .settings
            .as_ref()
            .and_then(|s| {
                if p.ends_with("redo") {
                    s.redo_next()
                } else {
                    s.undo_next()
                }
            })
            .is_some_and(|c| c.set.iter().any(|(id, _, _)| listed("settings", id))),
        // Enabling mods, redoing a mod revision, or leaving Safe Mode are careful;
        // turning Safe Mode on, disabling a mod or undoing remain always available.
        "/api/mods/redo" => true,
        "/api/mods/safe-mode" => matches!(body.get("enabled"), Some(Value::Bool(false))),
        "/api/mods/toggle" => !matches!(body.get("enabled"), Some(Value::Bool(false))),
        _ => false,
    }
}

/// Runs Studio PDF tool subprocesses (`qpdf`, `pdftotext`, `pdfinfo`) outside
/// the `shared.core` mutex so other API requests never stall on a large PDF.
fn studio_pdf_post(shared: &Shared, p: &str, body: &Value) -> Response {
    match p {
        "/api/studio/pdf/info" => {
            let id = body.str_of("id").unwrap_or("");
            let resolved = {
                let core = lock(&shared.core);
                core.studio.resolve_pdf(id, &core.media)
            };
            match resolved {
                Ok((path, title)) => Response::json(200, &studio::run_pdf_info(id, &path, &title)),
                Err(e) => Response::error(400, &e),
            }
        }
        "/api/studio/pdf/merge" => {
            let ids: Vec<String> = body
                .get("ids")
                .and_then(Value::as_array)
                .unwrap_or(&[])
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();
            if ids.len() < 2 {
                return Response::error(400, "Pick at least two PDFs to merge");
            }
            if ids.len() > 24 {
                return Response::error(400, "Merge up to 24 PDFs at once");
            }
            let prep: Result<(Vec<PathBuf>, PathBuf), String> = {
                let core = lock(&shared.core);
                let mut paths = Vec::with_capacity(ids.len());
                let mut err = None;
                for id in &ids {
                    match core.studio.resolve_pdf(id, &core.media) {
                        Ok((path, _)) => paths.push(path),
                        Err(e) => {
                            err = Some(e);
                            break;
                        }
                    }
                }
                match err {
                    Some(e) => Err(e),
                    None => Ok((paths, core.studio.outputs_dir())),
                }
            };
            let (paths, outputs_dir) = match prep {
                Ok(x) => x,
                Err(e) => return Response::error(400, &e),
            };
            let name = match studio::run_pdf_merge(&paths, body.str_of("name"), &outputs_dir) {
                Ok(n) => n,
                Err(e) => return Response::error(400, &e),
            };
            let file = {
                let mut core = lock(&shared.core);
                core.studio.refresh_outputs();
                core.studio.find_output_by_name(&name)
            };
            match file {
                Some(file) => {
                    let mut out = file.to_json();
                    out.set(
                        "streamUrl",
                        Value::from(format!("/api/studio/file/{}", file.id)),
                    );
                    Response::json(200, &json::obj([("file", out)]))
                }
                None => Response::error(500, "Merged PDF could not be indexed"),
            }
        }
        "/api/studio/pdf/split" => {
            let id = body.str_of("id").unwrap_or("");
            let pages = body.str_of("pages").unwrap_or("");
            let prep = {
                let core = lock(&shared.core);
                core.studio
                    .resolve_pdf(id, &core.media)
                    .map(|(src, title)| (src, title, core.studio.outputs_dir()))
            };
            let (src, title, outputs_dir) = match prep {
                Ok(x) => x,
                Err(e) => return Response::error(400, &e),
            };
            let name = match studio::run_pdf_split(&src, &title, pages, &outputs_dir) {
                Ok(n) => n,
                Err(e) => return Response::error(400, &e),
            };
            let file = {
                let mut core = lock(&shared.core);
                core.studio.refresh_outputs();
                core.studio.find_output_by_name(&name)
            };
            match file {
                Some(file) => {
                    let mut out = file.to_json();
                    out.set(
                        "streamUrl",
                        Value::from(format!("/api/studio/file/{}", file.id)),
                    );
                    Response::json(200, &json::obj([("file", out)]))
                }
                None => Response::error(500, "Split PDF could not be indexed"),
            }
        }
        "/api/studio/pdf/rotate" => {
            let id = body.str_of("id").unwrap_or("");
            let degrees = body.get("degrees").and_then(Value::as_f64).unwrap_or(90.0) as u32;
            let pages = body.str_of("pages");
            let prep = {
                let core = lock(&shared.core);
                core.studio
                    .resolve_pdf(id, &core.media)
                    .map(|(src, title)| (src, title, core.studio.outputs_dir()))
            };
            let (src, title, outputs_dir) = match prep {
                Ok(x) => x,
                Err(e) => return Response::error(400, &e),
            };
            let name = match studio::run_pdf_rotate(&src, &title, degrees, pages, &outputs_dir) {
                Ok(n) => n,
                Err(e) => return Response::error(400, &e),
            };
            let file = {
                let mut core = lock(&shared.core);
                core.studio.refresh_outputs();
                core.studio.find_output_by_name(&name)
            };
            match file {
                Some(file) => {
                    let mut out = file.to_json();
                    out.set(
                        "streamUrl",
                        Value::from(format!("/api/studio/file/{}", file.id)),
                    );
                    Response::json(200, &json::obj([("file", out)]))
                }
                None => Response::error(500, "Rotated PDF could not be indexed"),
            }
        }
        "/api/studio/pdf/compress" => {
            let id = body.str_of("id").unwrap_or("");
            let prep = {
                let core = lock(&shared.core);
                core.studio
                    .resolve_pdf(id, &core.media)
                    .map(|(src, title)| (src, title, core.studio.outputs_dir()))
            };
            let (src, title, outputs_dir) = match prep {
                Ok(x) => x,
                Err(e) => return Response::error(400, &e),
            };
            let (name, before_size) = match studio::run_pdf_compress(&src, &title, &outputs_dir) {
                Ok(x) => x,
                Err(e) => return Response::error(400, &e),
            };
            let file = {
                let mut core = lock(&shared.core);
                core.studio.refresh_outputs();
                core.studio.find_output_by_name(&name)
            };
            match file {
                Some(file) => {
                    let mut out = file.to_json();
                    out.set(
                        "streamUrl",
                        Value::from(format!("/api/studio/file/{}", file.id)),
                    );
                    Response::json(
                        200,
                        &json::obj([
                            ("file", out),
                            ("beforeSize", Value::from(before_size)),
                            ("afterSize", Value::from(file.size)),
                        ]),
                    )
                }
                None => Response::error(500, "Compressed PDF could not be indexed"),
            }
        }
        "/api/studio/pdf/extract" => {
            let id = body.str_of("id").unwrap_or("");
            let save_as_note = matches!(body.get("saveAsNote"), Some(Value::Bool(true)));
            let prep = {
                let core = lock(&shared.core);
                core.studio
                    .resolve_pdf(id, &core.media)
                    .map(|(src, title)| (src, title, core.studio_rules.max_note_bytes))
            };
            let (src, title, max_note_bytes) = match prep {
                Ok(x) => x,
                Err(e) => return Response::error(400, &e),
            };
            let raw = match studio::run_pdf_extract(&src) {
                Ok(t) => t,
                Err(e) => return Response::error(400, &e),
            };
            let header = format!("# {title}\n\n");
            let max_body = if save_as_note {
                max_note_bytes.saturating_sub(header.len() + 1)
            } else {
                max_note_bytes
            };
            let text = studio::truncate_utf8(&raw, max_body);
            let mut out = json::obj([
                ("title", Value::from(title.as_str())),
                ("text", Value::from(text.as_str())),
            ]);
            if save_as_note {
                let md = format!("{header}{text}\n");
                let mut core = lock(&shared.core);
                let extra = core.studio_folders();
                let user_home = core.config.user_home.clone();
                let rules = core.studio_rules.clone();
                match core
                    .studio
                    .save_note(None, &title, &md, &extra, &user_home, &rules)
                {
                    Ok(saved) => {
                        if let Some(note) = saved.get("note") {
                            out.set("note", note.clone());
                        }
                        if let Some(undo) = saved.get("undo") {
                            out.set("undo", undo.clone());
                        }
                    }
                    Err(e) => return Response::error(400, &e),
                }
            }
            Response::json(200, &out)
        }
        _ => Response::text(404, "not found"),
    }
}

/// A wish planned (what it would change, nothing written) or applied: every
/// ready change as one settings change (one undo), the rest saved as a wish.
fn wish_post(core: &mut Core, p: &str, body: &Value, remote: bool) -> Response {
    let text = body.str_of("text").unwrap_or("").trim();
    if text.chars().count() > wish::LONGEST {
        return Response::error(413, "That wish is too long to read at once");
    }
    let plan = wish::plan(core, text, remote);
    if p.ends_with("plan") {
        return Response::json(200, &plan.to_json());
    }
    if text.is_empty() {
        return Response::error(400, "send {\"text\": \"...\"}");
    }
    if plan.conflicted() {
        let mut v = json::obj([(
            "error",
            Value::from("Two parts of the wish set one setting two ways"),
        )]);
        v.set("plan", plan.to_json());
        return Response::json(409, &v);
    }
    // Apply sends the changes it showed: a plan that reads otherwise now (a
    // setting changed meanwhile, or the same click twice) writes nothing and
    // is answered with the new plan to show.
    if let Some(seen) = body.get("seen") {
        let shown: Option<Vec<(String, Value)>> = seen.as_array().and_then(|list| {
            list.iter()
                .map(|x| match x.as_array() {
                    Some([Value::Str(id), v]) => Some((id.clone(), v.clone())),
                    _ => None,
                })
                .collect()
        });
        if shown.as_deref() != Some(plan.changes().as_slice()) {
            let mut v = json::obj([
                (
                    "error",
                    Value::from(
                        "Settings changed since this plan was shown, so nothing was applied",
                    ),
                ),
                ("stale", Value::Bool(true)),
            ]);
            v.set("plan", plan.to_json());
            return Response::json(409, &v);
        }
    }
    let mut out = json::obj([("plan", plan.to_json())]);
    if !plan.ready.is_empty() {
        match core.set_settings_by(&plan.changes(), made_by(remote, "wish")) {
            Ok(v) => out.set("settings", v),
            Err(e) => return Response::error(400, &e),
        }
    }
    if !plan.later.is_empty() {
        let s = |k: &str| body.str_of(k).unwrap_or("");
        match core
            .records
            .add("wishes", &plan.later.join("; "), s("screen"), s("place"))
        {
            Ok(v) => out.set("wish", v),
            Err(e) => out.set(
                "warning",
                Value::from(format!("The rest was not saved: {e}")),
            ),
        }
    }
    Response::json(200, &out)
}

/// A careful action while trust is low: the passcode first.
fn careful_refused(shared: &Shared) -> Response {
    Response::json(
        428,
        &json::obj([
            (
                "error",
                Value::from(
                    "Typing or mouse rhythm looks unfamiliar. Confirm your passcode to continue.",
                ),
            ),
            ("code", Value::from("passcode")),
            (
                "behaviour",
                shared.behaviour.status(shared.signin.has_passcode()),
            ),
        ]),
    )
    .with("Cache-Control", "no-store")
}

/// A sign-in refusal as a face reads it: the message, the sign-in as it
/// stands, and how long to wait when there is a wait.
fn signin_refused(gate: &Gate, r: signin::Refusal) -> Response {
    let resp = Response::json(
        r.status(),
        &json::obj([
            ("error", Value::from(r.message())),
            ("signin", gate.status()),
        ]),
    );
    match r.retry_after() {
        Some(secs) => resp.with("Retry-After", &secs.to_string()),
        None => resp,
    }
}

/// Behaviour sign-in's steps (only this machine, only while unlocked: the
/// gates before this one see to both). It can lock Zenith, never unlock it.
fn behaviour_post(shared: &Shared, step: &str, body: &Value) -> Response {
    let b = &shared.behaviour;
    let gate = &shared.signin;
    let has = gate.has_passcode();
    let done = match step {
        "batch" => b.batch(body, has).map(|out| {
            let mut v = out.value;
            if out.lock {
                if gate.lock("behaviour").is_ok() {
                    b.on_lock();
                    *lock(&shared.flash) = None;
                } else {
                    v.set("locked", Value::Bool(false));
                }
            }
            v
        }),
        "confirm" => {
            let known = body
                .as_object()
                .is_some_and(|o| o.iter().all(|(k, _)| k == "passcode" || k == "learn"));
            if !known {
                return Response::error(400, "send {\"passcode\": \"...\", \"learn\": false}");
            }
            let learn = matches!(body.get("learn"), Some(Value::Bool(true)));
            match gate.confirm(body.str_of("passcode").unwrap_or("")) {
                Ok(()) => Ok(b.confirmed(learn, has)),
                Err(r) => return signin_refused(gate, r).with("Cache-Control", "no-store"),
            }
        }
        "settings" => b.settings(body, has),
        "dismiss" => Ok(b.dismiss(has)),
        "remove" => b.remove(body, has),
        "reset" => b.reset(has),
        "delete" => b.delete(has),
        _ => return Response::text(404, "not found"),
    };
    let resp = match done {
        Ok(v) => Response::json(200, &v),
        Err((status, message)) => {
            let mut v = json::obj([
                ("error", Value::from(message)),
                ("behaviour", b.status(has)),
            ]);
            if status == 428 {
                v.set("code", Value::from("passcode"));
            }
            Response::json(status, &v)
        }
    };
    resp.with("Cache-Control", "no-store")
}

/// The sign-in's steps (only this machine gets here). The terminal reset is
/// refused to every web page: a browser always says where a change comes
/// from, and `zenithd signin-reset` never does.
fn signin_post(shared: &Shared, req: &Request, step: &str, body: &Value) -> Response {
    let s = |k: &str| body.str_of(k).unwrap_or("");
    let gate = &shared.signin;
    // An unlock counts for behaviour sign-in only when Zenith was locked: an
    // unlock sent while unlocked checks nothing and must not raise trust.
    let was_locked = gate.locked();
    let was_behaviour = gate.status().str_of("lockReason") == Some("behaviour");
    let done = match step {
        "lock" => gate.lock("manual"),
        "unlock" => gate.unlock(s("passcode")),
        "set" => gate.set(s("passcode"), body.str_of("current")),
        "clear" => gate.clear(s("current")),
        "reset" => {
            let from_a_page = ["origin", "sec-fetch-site", "sec-fetch-mode"]
                .iter()
                .any(|h| req.header(h).is_some());
            // ... and only with the key this zenithd wrote into its own home,
            // which nothing that cannot read this account's files can show.
            let key_ok = match (&shared.reset_secret, req.header("x-zenith-reset")) {
                (Some(k), Some(given)) => same_secret(given, k),
                _ => false,
            };
            if from_a_page || !key_ok {
                return Response::error(
                    403,
                    "A forgotten passcode is reset in a terminal on this machine: zenithd signin-reset",
                );
            }
            gate.reset()
                .map(|said| {
                    let mut v = gate.status();
                    v.set("said", Value::from(said));
                    v
                })
                .map_err(signin::Refusal::Unsaved)
        }
        _ => return Response::text(404, "not found"),
    };
    // What the recovery page last said is not for whoever comes next: a lock,
    // an unlock or a reset that went through clears it.
    if done.is_ok() && matches!(step, "lock" | "unlock" | "reset") {
        *lock(&shared.flash) = None;
    }
    if done.is_ok() {
        match step {
            "lock" => shared.behaviour.on_lock(),
            "unlock" if was_locked && !gate.locked() => shared.behaviour.on_unlock(was_behaviour),
            "clear" | "reset" if !gate.has_passcode() => shared.behaviour.passcode_removed(),
            _ => {}
        }
    }
    let resp = match done {
        Ok(v) => Response::json(200, &v),
        Err(r) => signin_refused(gate, r),
    };
    resp.with("Cache-Control", "no-store")
}

/// Whether a recovery step changes a careful setting or re-enables mods:
/// undoing/redoing a careful setting, rolling the settings unit, redoing mods,
/// turning Safe Mode off, or enabling a mod.
fn recovery_careful(core: &Core, path: &str, unit: &str, enabled: Option<&str>) -> bool {
    match path {
        "/recovery/settings-undo" => is_careful(core, "/api/settings/undo", &Value::Null),
        "/recovery/settings-redo" => is_careful(core, "/api/settings/redo", &Value::Null),
        "/recovery/rollback" | "/recovery/roll-forward" => {
            unit == crate::core::SETTINGS_UNIT
                && core
                    .careful
                    .get("settings")
                    .and_then(Value::as_array)
                    .is_some_and(|l| !l.is_empty())
        }
        "/recovery/mods-redo" => true,
        "/recovery/safe-mode" => enabled == Some("0"),
        "/recovery/mod-toggle" => enabled != Some("0"),
        _ => false,
    }
}

fn recovery_action(shared: &Shared, req: &Request, origins: &[String]) -> Response {
    if matches!(req.path.as_str(), "/recovery/unlock" | "/recovery/confirm")
        && req.body.len() > SIGNIN_BODY
    {
        return Response::text(413, "That is far longer than any passcode");
    }
    let ct = req.header("content-type").unwrap_or("");
    if !ct.starts_with("application/x-www-form-urlencoded") {
        return Response::text(415, "send a form");
    }
    let form = std::str::from_utf8(&req.body)
        .ok()
        .and_then(http::parse_pairs)
        .unwrap_or_default();
    let field = |k: &str| form.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    if let Err(r) = guard(shared, req, field("token"), origins) {
        return r;
    }
    // The plain unlock form: the same gate, waits and count as the shell's,
    // and always a redirect, so reloading the page never sends a try again.
    if req.path == "/recovery/unlock" {
        let was_locked = shared.signin.locked();
        let was_behaviour = shared.signin.status().str_of("lockReason") == Some("behaviour");
        let said = match shared.signin.unlock(field("passcode").unwrap_or("")) {
            Ok(_) => {
                if was_locked && !shared.signin.locked() {
                    shared.behaviour.on_unlock(was_behaviour);
                }
                "Zenith is unlocked.".to_string()
            }
            Err(r) => r.message(),
        };
        *lock(&shared.flash) = Some(said);
        return Response::see_other("/recovery").with("Cache-Control", "no-store");
    }
    // While behaviour sign-in's trust is low: the passcode, with the same
    // count and waits as the shell's check, makes trust full again.
    if req.path == "/recovery/confirm" {
        let said = match shared.signin.confirm(field("passcode").unwrap_or("")) {
            Ok(()) => {
                shared
                    .behaviour
                    .confirmed(false, shared.signin.has_passcode());
                "Thanks. Careful changes work again.".to_string()
            }
            Err(r) => r.message(),
        };
        *lock(&shared.flash) = Some(said);
        return Response::see_other("/recovery").with("Cache-Control", "no-store");
    }
    let unit = field("unit").unwrap_or("");
    let enabled_field = field("enabled");
    let careful = shared.behaviour.careful();
    let message = {
        let mut core = lock(&shared.core);
        if careful && recovery_careful(&core, req.path.as_str(), unit, enabled_field) {
            *lock(&shared.flash) = Some(
                "Nothing changed: typing or mouse rhythm looks unfamiliar, and this changes a careful setting. Confirm your passcode first.".into(),
            );
            return Response::see_other("/recovery").with("Cache-Control", "no-store");
        }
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
            "/recovery/safe-mode" => {
                let on = field("enabled") != Some("0");
                core.mods.safe_mode = on;
                if on {
                    "Safe Mode is now on. All Zenith mods and visual tweaks are paused.".into()
                } else {
                    "Safe Mode is now off.".into()
                }
            }
            "/recovery/mod-toggle" => {
                let id = field("id").unwrap_or("");
                let on = field("enabled") != Some("0");
                let rules = core.mods_rules.clone();
                core.mods
                    .toggle(id, on, &rules)
                    .unwrap_or_else(|e| format!("Nothing changed: {e}."))
            }
            "/recovery/mods-undo" | "/recovery/mods-redo" => {
                match core.mods.step(req.path.ends_with("redo")) {
                    Ok(Some(what)) => format!("Done: {what}."),
                    Ok(None) => "There was nothing to undo or redo for mods.".into(),
                    Err(e) => format!("Nothing changed: {e}."),
                }
            }
            _ => return Response::text(404, "not found"),
        }
    };
    *lock(&shared.flash) = Some(message);
    Response::see_other("/recovery")
}

/// Lists the music folders again (always, or only when the last listing
/// is not of the folders named now), reading the disk without holding the
/// core's lock. When the folders setting changes during a listing, that
/// listing is dropped and the new folders are listed, at most three times.
fn refresh_music(shared: &Shared, always: bool) {
    let mut job = {
        let core = lock(&shared.core);
        if always {
            Some(core.music_job())
        } else {
            core.music_job_if_stale()
        }
    };
    for _ in 0..3 {
        let Some(j) = job else { return };
        let listing = j.run();
        let mut core = lock(&shared.core);
        if core.store_music(&j.folders, listing) {
            return;
        }
        job = Some(core.music_job());
    }
}

/// Scans local videos, readable documents and images outside the core's lock.
fn refresh_media(shared: &Shared, always: bool) {
    let job = {
        let core = lock(&shared.core);
        if always || !core.media.listed {
            Some(core.media_job())
        } else {
            None
        }
    };
    if let Some(j) = job {
        let listing = j.run();
        lock(&shared.core).store_media(listing);
    }
}

/// Refreshes Studio notes, sketches and outputs (throttled to 5 s when not forced).
fn refresh_studio(shared: &Shared, always: bool) {
    let mut core = lock(&shared.core);
    if !always
        && core
            .studio_at
            .is_some_and(|t| t.elapsed() < crate::core::FORGE_FRESH)
    {
        return;
    }
    let extra = core.studio_folders();
    let user_home = core.config.user_home.clone();
    let rules = core.studio_rules.clone();
    core.studio.refresh(&extra, &user_home, &rules);
    core.studio_at = Some(Instant::now());
}

/// Streams a Studio output file (exported/processed PDF or Canvas PNG) by id.
fn studio_file(shared: &Shared, id: &str, req: &Request) -> Response {
    let opened = {
        let mut core = lock(&shared.core);
        core.studio.open_output(id).or_else(|| {
            core.studio.refresh_outputs();
            core.studio.open_output(id)
        })
    };
    let Some((file, size, name, mime)) = opened else {
        return Response::error(404, "That Studio file was not found");
    };
    let mut resp = file_response(file, size, &name, req.header("range"), "no-store");
    if resp.status == 200 || resp.status == 206 {
        for (k, v) in &mut resp.headers {
            if k == "Content-Type" {
                v.clone_from(&mime);
            }
        }
        resp = resp.with("Content-Disposition", &inline_disposition(&name));
    }
    resp
}

/// Builds a safe RFC 6266 / RFC 5987 `Content-Disposition: inline` header value,
/// stripping ASCII control bytes and adding `filename*=UTF-8''...` when needed.
fn inline_disposition(filename: &str) -> String {
    let cleaned: String = filename.chars().filter(|&c| !c.is_control()).collect();
    let trimmed = cleaned.trim();
    let base = if trimmed.is_empty() {
        "document"
    } else {
        trimmed
    };
    let mut ascii = String::with_capacity(base.len());
    let mut needs_ext = false;
    for ch in base.chars() {
        if ch.is_ascii() && (0x20..=0x7E).contains(&(ch as u32)) && ch != '"' && ch != '\\' {
            ascii.push(ch);
        } else {
            ascii.push('_');
            needs_ext = true;
        }
    }
    if !needs_ext {
        return format!("inline; filename=\"{ascii}\"");
    }
    let mut encoded = String::with_capacity(base.len() * 3);
    for &b in base.as_bytes() {
        let attr_char = b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'!' | b'#' | b'$' | b'&' | b'+' | b'-' | b'.' | b'^' | b'_' | b'`' | b'|' | b'~'
            );
        if attr_char {
            encoded.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut encoded, "%{b:02X}");
        }
    }
    format!("inline; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

/// Serves an isolated mod file under a strict null-origin CSP sandbox.
fn mod_file(shared: &Shared, rest: &str) -> Response {
    let trimmed = rest.trim_matches('/');
    let (id, rel) = trimmed.split_once('/').unwrap_or((trimmed, ""));
    let core = lock(&shared.core);
    match core.mods.serve_file(id, rel) {
        Ok((body, ctype, csp)) => Response::new(200, &ctype, body)
            .with("Content-Security-Policy", &csp)
            .with("Cache-Control", "no-store"),
        Err((status, msg)) => Response::new(
            status,
            "text/html; charset=utf-8",
            format!(
                "<!doctype html><meta charset=\"utf-8\"><title>Zenith Mod</title><h1>{}</h1>",
                crate::util::html(&msg)
            ),
        )
        .with("Content-Security-Policy", &mods::sandbox_csp(&[]))
        .with("Cache-Control", "no-store"),
    }
}

/// Bridges Zenith's `Change this` to SEED (`/api/v1/engine/plan` and `/api/v1/engine/apply`),
/// running TCP calls outside the core lock and independently auditing every candidate mod.
fn seed_post(shared: &Shared, path: &str, body: &Value) -> Response {
    let (seed_url, rules) = {
        let core = lock(&shared.core);
        (core.seed_url(), core.mods_rules.clone())
    };
    if path == "/api/seed/plan" {
        let prompt = body.str_of("prompt").unwrap_or("").trim();
        if prompt.is_empty() {
            return Response::error(400, "Describe what you want SEED to build");
        }
        let kind = body.str_of("kind").unwrap_or("tool");
        let mut req_payload =
            json::obj([("prompt", Value::from(prompt)), ("kind", Value::from(kind))]);
        if let Some(pid) = body.str_of("providerId").filter(|s| !s.is_empty()) {
            req_payload.set("provider_id", Value::from(pid));
        }
        if let Some(model) = body.str_of("model").filter(|s| !s.is_empty()) {
            req_payload.set("model", Value::from(model));
        }
        return match seed::engine_plan(&seed_url, &req_payload) {
            Ok(mut res) => {
                if let (Some(manifest), Some(files)) = (res.get("manifest"), res.get("files")) {
                    let zenith_audit = mods::audit_mod(manifest, files, false, &rules);
                    res.set("zenithSafety", zenith_audit.to_json());
                }
                Response::json(200, &res)
            }
            Err((code, msg)) => Response::error(code, &msg),
        };
    }

    // /api/seed/apply: accept an already-planned (manifest, files), or plan via SEED first.
    let allow_restricted = matches!(body.get("allowRestricted"), Some(Value::Bool(true)));
    let summary = body.str_of("summary").map(String::from);
    let (manifest, files) = match (body.get("manifest"), body.get("files")) {
        (Some(m), Some(f)) if m.as_object().is_some() && f.as_object().is_some() => {
            (m.clone(), f.clone())
        }
        _ => {
            let prompt = body.str_of("prompt").unwrap_or("").trim();
            if prompt.is_empty() {
                return Response::error(400, "Send a planned mod (manifest + files) or a prompt");
            }
            let req_payload = json::obj([
                ("prompt", Value::from(prompt)),
                ("kind", Value::from(body.str_of("kind").unwrap_or("tool"))),
            ]);
            match seed::engine_plan(&seed_url, &req_payload) {
                Ok(res) => match (res.get("manifest"), res.get("files")) {
                    (Some(m), Some(f)) => (m.clone(), f.clone()),
                    _ => {
                        return Response::error(502, "SEED did not return a mod manifest and files")
                    }
                },
                Err((code, msg)) => return Response::error(code, &msg),
            }
        }
    };

    // Install into Zenith's isolated mods/ store (one-move undoable) under our own audit.
    let installed_res = {
        let mut core = lock(&shared.core);
        core.mods
            .install(
                &manifest,
                &files,
                allow_restricted,
                summary.as_deref(),
                &rules,
            )
            .map(|(m, rep)| {
                (
                    m.summary_json(core.mods.safe_mode),
                    rep,
                    core.mods.list_json(),
                )
            })
    };
    let (installed_summary, report, mods_state) = match installed_res {
        Ok(ok) => ok,
        Err(e) => return Response::error(400, &e),
    };

    // Best-effort mirror to SEED's /api/v1/engine/apply so SEED's store stays aligned too.
    let mirror_payload = json::obj([
        ("manifest", manifest),
        ("files", files),
        ("allow_restricted", Value::Bool(allow_restricted)),
        (
            "summary",
            Value::from(
                summary
                    .as_deref()
                    .unwrap_or("Applied from Zenith Change this"),
            ),
        ),
    ]);
    let seed_synced = seed::engine_apply(&seed_url, &mirror_payload).is_ok();
    Response::json(
        200,
        &json::obj([
            ("ok", Value::Bool(true)),
            ("installed", installed_summary),
            ("safety", report.to_json()),
            ("mods", mods_state),
            ("seedSynced", Value::Bool(seed_synced)),
        ]),
    )
}

/// Streams a scanned video, document or image by id with byte-range support.
fn media_stream(shared: &Shared, id: &str, req: &Request) -> Response {
    let find = || -> (Option<media::Item>, u64) {
        let core = lock(&shared.core);
        (
            core.media.find(id).cloned(),
            core.media_rules.max_read_bytes,
        )
    };
    refresh_media(shared, false);
    let (found, max_read_bytes) = find();
    let item = match found {
        Some(it) => Some(it),
        None => {
            refresh_media(shared, true);
            find().0
        }
    };
    let Some(item) = item else {
        return Response::error(404, "That file is not in the media folders");
    };
    let Some((file, size)) = item.open() else {
        return Response::error(404, "That file is no longer in its media folder");
    };
    if item.kind == "read" && item.ext != "pdf" && size > max_read_bytes {
        return Response::error(413, "That text file is larger than Zenith opens inline");
    }
    let mut resp = file_response(file, size, &item.rel, req.header("range"), "no-store");
    if resp.status == 200 || resp.status == 206 {
        for (k, v) in &mut resp.headers {
            if k == "Content-Type" {
                v.clone_from(&item.mime);
            }
        }
        if item.ext == "pdf" {
            let base = item.rel.rsplit('/').next().unwrap_or(&item.rel);
            resp = resp.with("Content-Disposition", &inline_disposition(base));
        }
    }
    resp
}

/// Reads Forge's manifests again when the last reading is stale (or
/// `fresh` asks), without holding the core's lock.
fn refresh_forge(shared: &Shared, fresh: bool) {
    let Some(job) = lock(&shared.core).forge_job(fresh) else {
        return;
    };
    let listing = job.run();
    lock(&shared.core).store_forge(&job, listing);
}

/// Forge's apps with their state: running when the port answers.
fn forge_apps_value(shared: &Shared) -> Value {
    // Forge's manifests and status file are read outside the core's lock.
    let job = lock(&shared.core).forge_job_now();
    let listing = job.run();
    let (listing, socket, wait) = {
        let mut core = lock(&shared.core);
        core.store_forge(&job, listing);
        let wait = core
            .forge_registry
            .get("probeMs")
            .and_then(Value::as_f64)
            .map_or(150, |n| n.clamp(10.0, 2000.0) as u64);
        (core.forge.clone(), core.config.forge_socket.clone(), wait)
    };
    let wait = Duration::from_millis(wait);
    // While Forge is open its own status says which apps run and which
    // sleep; a probe would wake a sleeping app, so only apps it does not
    // list (or all, with Forge closed) are probed.
    let asked = forge::ask_forge_within(&socket, "", Duration::from_secs(2));
    let forge_open = asked != Asked::NotOpen;
    let status = if forge_open {
        job.status().unwrap_or_default()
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
    json::obj([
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
    ])
}

fn forge_apps(shared: &Shared) -> Response {
    Response::json(200, &forge_apps_value(shared))
}

fn hub_get(shared: &Shared, remote: bool) -> Response {
    let forge_val = forge_apps_value(shared);
    let forge_text = forge_val.to_json();
    let mut core = lock(&shared.core);
    let reg_text = core.hub_registry_text.clone();
    let (status, out) =
        zenith_hub::dispatch_hub(&mut core.hub, &reg_text, &forge_text, remote, "GET", "", "");
    Response::new(status, "application/json; charset=utf-8", out).with("Cache-Control", "no-store")
}

fn hub_post(shared: &Shared, action: &str, body: &Value, remote: bool) -> Response {
    let forge_val = forge_apps_value(shared);
    let forge_text = forge_val.to_json();
    let body_text = body.to_json();
    let mut core = lock(&shared.core);
    let reg_text = core.hub_registry_text.clone();
    let (status, out) = zenith_hub::dispatch_hub(
        &mut core.hub,
        &reg_text,
        &forge_text,
        remote,
        "POST",
        action,
        &body_text,
    );
    Response::new(status, "application/json; charset=utf-8", out).with("Cache-Control", "no-store")
}

fn query_string(req: &Request) -> String {
    req.query
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

struct AppSnap {
    home: PathBuf,
    user_home: PathBuf,
    forge_root: PathBuf,
    repo_root: PathBuf,
    reg_text: String,
    activity: Vec<zenith_hub::hub::ActivityEvent>,
    notices: Vec<(u64, String)>,
}

fn app_snapshot(shared: &Shared) -> AppSnap {
    let core = lock(&shared.core);
    let notices = core
        .notices
        .iter()
        .map(|n| (n.at, n.text.clone()))
        .collect();
    AppSnap {
        home: core.config.home.clone(),
        user_home: core.config.user_home.clone(),
        forge_root: core.config.forge_root.clone(),
        repo_root: core.config.repo.clone(),
        reg_text: core.hub_registry_text.clone(),
        activity: core.hub.activity().to_vec(),
        notices,
    }
}

fn app_raw_image(app_id: &str, user_home: &Path, repo_root: &Path, req: &Request) -> Response {
    let Some(raw_path) = req.query_value("path") else {
        return Response::error(400, "missing path query parameter");
    };
    let lower = raw_path.to_ascii_lowercase();
    let raster = [".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".ico"]
        .iter()
        .any(|ext| lower.ends_with(ext));
    if !raster {
        return Response::error(415, "only raster image previews may be streamed");
    }
    let candidate = PathBuf::from(raw_path);
    if !candidate.is_absolute() {
        return Response::error(400, "image path must be absolute");
    }
    if fs::symlink_metadata(&candidate).is_ok_and(|m| m.file_type().is_symlink()) {
        return Response::error(403, "refusing symbolic link preview");
    }
    let canon_home = user_home.canonicalize().ok();
    let canon_repo = repo_root.canonicalize().ok();
    let rebased = if let Some(ch) = &canon_home {
        if let Ok(rel) = candidate.strip_prefix(user_home) {
            ch.join(rel)
        } else {
            candidate
        }
    } else {
        candidate
    };
    let allowed: Vec<PathBuf> = if app_id == "wallpapers" {
        let mut roots = Vec::new();
        if let Some(ch) = &canon_home {
            let pics_walls = ch.join("Pictures/Wallpapers");
            if zenith_hub::util::verify_no_symlink_chain(ch, &pics_walls).is_ok() {
                if let Ok(c) = pics_walls.canonicalize() {
                    if !zenith_hub::util::has_protected_segment(ch, &c) {
                        roots.push(c);
                    }
                }
            }
        }
        if let Some(cr) = &canon_repo {
            let studio_walls = cr.join("packages/zenith-ui/showcase/walls");
            if zenith_hub::util::verify_no_symlink_chain(cr, &studio_walls).is_ok() {
                if let Ok(c) = studio_walls.canonicalize() {
                    roots.push(c);
                }
            }
        }
        roots
    } else {
        canon_home.clone().into_iter().collect()
    };
    let Some(matched_root) = allowed
        .iter()
        .find(|root| rebased.starts_with(root.as_path()))
    else {
        return Response::error(403, "path is outside allowed preview roots");
    };
    if zenith_hub::util::verify_no_symlink_chain(matched_root, &rebased).is_err() {
        return Response::error(403, "refusing symbolic link preview");
    }
    let Ok(full) = rebased.canonicalize() else {
        return Response::error(404, "image not found");
    };
    if !allowed.iter().any(|root| full.starts_with(root)) {
        return Response::error(403, "path is outside allowed preview roots");
    }
    if zenith_hub::util::has_protected_segment(matched_root, &full)
        || canon_home
            .as_ref()
            .is_some_and(|ch| zenith_hub::util::has_protected_segment(ch, &full))
    {
        return Response::error(403, "protected folder may not be previewed");
    }
    let Ok(pre_meta) = fs::symlink_metadata(&full) else {
        return Response::error(404, "image not found");
    };
    if pre_meta.file_type().is_symlink() || !pre_meta.is_file() {
        return Response::error(403, "not a regular file");
    }
    let Ok(file) = File::open(&full) else {
        return Response::error(404, "could not open image");
    };
    let Ok(meta) = file.metadata() else {
        return Response::error(404, "could not inspect image");
    };
    if !meta.is_file() {
        return Response::error(404, "not a regular file");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.dev() != pre_meta.dev() || meta.ino() != pre_meta.ino() {
            return Response::error(403, "image changed while opening");
        }
    }
    let name = full
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image.png".into());
    file_response(
        file,
        meta.len(),
        &name,
        req.header("range"),
        "private, max-age=60",
    )
    .with("Content-Security-Policy", "sandbox; default-src 'none'")
    .with("X-Content-Type-Options", "nosniff")
}

fn app_mutex(shared: &Shared, app_id: &str) -> Arc<Mutex<()>> {
    let mut map = lock(&shared.app_locks);
    if let Some(m) = map.get(app_id) {
        return Arc::clone(m);
    }
    let m = Arc::new(Mutex::new(()));
    if map.len() < 64 {
        map.insert(app_id.to_string(), Arc::clone(&m));
    }
    m
}

fn app_get(shared: &Shared, rest: &str, req: &Request, remote: bool) -> Response {
    let (app_id, subpath) = match rest.split_once('/') {
        Some((id, sub)) => (id, sub),
        None => (rest, ""),
    };
    let snap = app_snapshot(shared);
    if remote && zenith_hub::is_local_only(&snap.reg_text, app_id) {
        return Response::error(403, "this app runs only on the main machine");
    }
    if subpath == "raw" && matches!(app_id, "files" | "wallpapers") {
        if remote {
            return Response::error(403, "local file previews run only on the main machine");
        }
        return app_raw_image(app_id, &snap.user_home, &snap.repo_root, req);
    }
    let qs = query_string(req);
    let per_app = app_mutex(shared, app_id);
    let _guard = lock(&per_app);
    let ctx = zenith_hub::AppContext {
        home: &snap.home,
        user_home: &snap.user_home,
        forge_root: &snap.forge_root,
        repo_root: &snap.repo_root,
        remote,
        activity: &snap.activity,
        notices: &snap.notices,
    };
    let (status, out) =
        zenith_hub::dispatch_app(&ctx, &snap.reg_text, app_id, "GET", subpath, &qs, "");
    Response::new(status, "application/json; charset=utf-8", out).with("Cache-Control", "no-store")
}

fn app_post(shared: &Shared, rest: &str, req: &Request, body: &Value, remote: bool) -> Response {
    let (app_id, subpath) = match rest.split_once('/') {
        Some((id, sub)) => (id, sub),
        None => (rest, ""),
    };
    let snap = app_snapshot(shared);
    if remote && zenith_hub::is_local_only(&snap.reg_text, app_id) {
        return Response::error(403, "this app runs only on the main machine");
    }
    let qs = query_string(req);
    let body_text = body.to_json();
    let per_app = app_mutex(shared, app_id);
    let _guard = lock(&per_app);
    let ctx = zenith_hub::AppContext {
        home: &snap.home,
        user_home: &snap.user_home,
        forge_root: &snap.forge_root,
        repo_root: &snap.repo_root,
        remote,
        activity: &snap.activity,
        notices: &snap.notices,
    };
    let (status, out) = zenith_hub::dispatch_app(
        &ctx,
        &snap.reg_text,
        app_id,
        "POST",
        subpath,
        &qs,
        &body_text,
    );
    Response::new(status, "application/json; charset=utf-8", out).with("Cache-Control", "no-store")
}

/// Asks Forge to open an app; never starts anything itself.
fn forge_start(shared: &Shared, body: &Value) -> Response {
    let name = body.str_of("name").unwrap_or("");
    refresh_forge(shared, true);
    let (app, socket) = {
        let core = lock(&shared.core);
        let app = core.forge.apps.iter().find(|a| a.name == name).cloned();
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
    // The sound level is asked before and after listing, both under the
    // lock; the listing itself reads the disk outside it.
    let find = || -> Result<Option<music::Track>, Response> {
        let core = lock(&shared.core);
        let level = core.sound_level();
        if !core.music_rules.plays_at(&level) {
            return Err(Response::error(
                403,
                "Sound is set so music does not play. Set Sound to Full to play it",
            ));
        }
        Ok(core.music.find(id).cloned())
    };
    if let Err(resp) = find() {
        return resp;
    }
    refresh_music(shared, false);
    let track = match find() {
        Ok(Some(t)) => Some(t),
        Ok(None) => {
            refresh_music(shared, true);
            match find() {
                Ok(t) => t,
                Err(resp) => return resp,
            }
        }
        Err(resp) => return resp,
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

fn static_file(shared: &Shared, rest: &str, req: &Request, remote: bool) -> Response {
    let (mount, inner) = rest.split_once('/').unwrap_or((rest, ""));
    let Some((_, repo_dir)) = shared.faces.iter().find(|(m, _)| m == mount) else {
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
    // A versioned face is served from the store's current version; the page
    // itself first takes a changed repo copy (a reload shows an edit) and
    // gets a boot id for its health script. Only this machine's pages are
    // judged: a phone on a slow link says nothing about this computer.
    let page = rel == "index.html" && req.method == "GET" && !remote;
    let (dir, boot) = {
        let mut core = lock(&shared.core);
        if page {
            core.sync_face(mount);
        }
        match core.face_version(mount) {
            Some((unit, version, dir)) => {
                let boot = page.then(|| core.health.issue(&unit, version, now_ms()));
                (dir, boot.map(|b| (b, unit, version)))
            }
            None => (repo_dir.clone(), None),
        }
    };
    if let Some((boot, unit, version)) = boot {
        let Ok(html) = fs::read_to_string(dir.join("index.html")) else {
            return Response::text(404, "not found");
        };
        // zenithd's own health script goes first, whatever the page says.
        let at = crate::changes::inject_at(&html);
        let html = format!(
            "{}<script src=\"/core/health.js?boot={boot}\"></script>{}",
            &html[..at],
            &html[at..]
        );
        return Response::new(200, "text/html; charset=utf-8", html)
            .with("Cache-Control", "no-store")
            .with("Server-Timing", &format!("zface;desc=\"{unit} {version}\""));
    }
    match open_inside(&dir, &rel) {
        Some((file, size, name)) => {
            file_response(file, size, &name, req.header("range"), "no-cache")
        }
        None => Response::text(404, "not found"),
    }
}

/// The page's health script (crates/zenithd/faces/health.js), told its boot:
/// fetching it arms the boot, so only a page that really runs is judged.
fn health_script(shared: &Shared, req: &Request, remote: bool) -> Response {
    let id = req
        .query
        .iter()
        .find(|(k, _)| k == "boot")
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    // Only zenithd's own page, loading it as a script, is told its boot (and
    // so the token): never another site, which could include it too.
    let ours = req.header("sec-fetch-dest").is_none_or(|d| d == "script")
        && req
            .header("sec-fetch-site")
            .is_none_or(|s| s == "same-origin");
    let told = if id.is_empty() || !ours || remote {
        None
    } else {
        let mut core = lock(&shared.core);
        core.health.told(id).map(|(unit, version)| {
            let face = core
                .faces
                .iter()
                .find(|f| f.unit == unit)
                .map(|f| f.mount.clone())
                .unwrap_or_default();
            let wait = core.health.rules.ready_within_ms;
            (unit, version, face, wait)
        })
    };
    let Some((unit, version, face, wait)) = told else {
        return Response::new(
            200,
            "text/javascript; charset=utf-8",
            "// Zenith's health script: nothing to watch on this page.\n",
        )
        .with("Cache-Control", "no-store");
    };
    let boot = json::obj([
        ("id", Value::from(id)),
        ("unit", Value::from(unit.as_str())),
        ("version", Value::from(version)),
        ("face", Value::from(face.as_str())),
        ("token", Value::from(shared.token.as_str())),
        ("readyWithinMs", Value::from(wait)),
    ]);
    let body = format!(
        "const ZENITH_BOOT = {};\n{}",
        boot.to_json(),
        include_str!("../faces/health.js")
    );
    Response::new(200, "text/javascript; charset=utf-8", body)
        .with("Cache-Control", "no-store")
        .with("Cross-Origin-Resource-Policy", "same-origin")
}

/// A report from a page's health script.
fn health_report(shared: &Shared, body: &Value) -> Response {
    let id = body.str_of("boot").unwrap_or("");
    let kind = body.str_of("kind").unwrap_or("");
    let ms = body
        .get("ms")
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0)
        .map(|n| n as u64);
    let detail = body.str_of("detail").unwrap_or("");
    let mut core = lock(&shared.core);
    match core.health.report(id, kind, ms, detail, now_ms()) {
        Ok((unit, version)) => {
            if kind == "ready" {
                // Something may settle now.
                core.settle_at = 0;
            }
            let current = core
                .store
                .as_ref()
                .and_then(|s| s.current(&unit).ok())
                .map(Value::from)
                .unwrap_or(Value::Null);
            Response::json(
                200,
                &json::obj([
                    ("unit", Value::from(unit.as_str())),
                    ("version", Value::from(version)),
                    ("current", current),
                ]),
            )
        }
        Err(e) => Response::error(400, &e),
    }
}

/// How many face versions the store keeps, and their size.
fn saved_versions(core: &Core) -> Value {
    let mut count = 0u64;
    let mut bytes = 0u64;
    if let Some(store) = core.store.as_ref() {
        for f in &core.faces {
            for v in store.history(&f.unit).unwrap_or_default() {
                count += 1;
                if let Ok(dir) = store.version_files(&f.unit, v.version) {
                    bytes += faces::collect(&dir, &[])
                        .map(|files| files.iter().map(|(_, b)| b.len() as u64).sum::<u64>())
                        .unwrap_or(0);
                }
            }
        }
    }
    json::obj([
        ("versions", Value::from(count)),
        ("bytes", Value::from(bytes)),
    ])
}

/// The files of a proposed change: each path to its text, to
/// {"base64": "..."} for other bytes, or (with "base": true, which starts
/// from the version in use) to null to leave a file out.
fn proposed_files(core: &Core, unit: &str, body: &Value) -> Result<Vec<(String, Vec<u8>)>, String> {
    let given = body
        .get("files")
        .and_then(Value::as_object)
        .ok_or("send {\"unit\": ..., \"title\": ..., \"files\": {\"path\": \"text\"}}")?;
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    if body.get("base") == Some(&Value::Bool(true)) {
        let store = core.store.as_ref().ok_or("the store is not open")?;
        let v = store.current(unit).map_err(|e| e.to_string())?;
        let dir = store.version_files(unit, v).map_err(|e| e.to_string())?;
        files = faces::collect(&dir, &[])?;
    }
    if given.len() > faces::MAX_FILES {
        return Err(format!("at most {} files", faces::MAX_FILES));
    }
    for (path, v) in given {
        let ok = !path.is_empty()
            && path.len() <= 200
            && !path.chars().any(char::is_control)
            && path
                .split('/')
                .all(|seg| !seg.is_empty() && !seg.starts_with('.') && !seg.contains('\\'));
        if !ok {
            return Err(format!("{path} is not a plain relative path"));
        }
        files.retain(|(p, _)| p != path);
        let bytes = match v {
            Value::Null => continue,
            Value::Str(text) => text.as_bytes().to_vec(),
            other => {
                let b64 = other
                    .str_of("base64")
                    .ok_or_else(|| format!("{path}: send text, {{\"base64\": ...}} or null"))?;
                crate::studio::base64_decode(b64)
                    .ok_or_else(|| format!("{path}: the base64 does not decode"))?
            }
        };
        files.push((path.clone(), bytes));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    if files.len() > faces::MAX_FILES
        || files.iter().map(|(_, b)| b.len() as u64).sum::<u64>() > faces::MAX_BYTES
    {
        return Err("that is more than one face version may hold".into());
    }
    Ok(files)
}

/// The Changes routes: propose (an AI builder or a wish), and the
/// dialog's buttons.
fn changes_post(shared: &Shared, p: &str, body: &Value) -> Response {
    let mut core = lock(&shared.core);
    let done = match p {
        "/api/changes" => {
            let unit = body.str_of("unit").unwrap_or("");
            let source = body.str_of("source").unwrap_or("ai");
            if source == "repo" {
                return Response::error(400, "repo changes are taken from the repo itself");
            }
            match proposed_files(&core, unit, body) {
                Err(e) => Err(e),
                Ok(files) => {
                    let proposal = Proposal {
                        title: body.str_of("title").unwrap_or(""),
                        source,
                        wish: body.str_of("wish"),
                        reported: body.get("reported").cloned().unwrap_or(Value::Null),
                    };
                    core.propose(unit, files, &proposal)
                }
            }
        }
        "/api/changes/allow" => core.allow_change(body.str_of("id").unwrap_or("")),
        "/api/changes/refuse" => core.refuse_change(body.str_of("id").unwrap_or("")),
        "/api/changes/undo" => core.undo_change(body.str_of("id").unwrap_or("")),
        "/api/changes/forward" => core.forward_change(body.str_of("id").unwrap_or("")),
        "/api/changes/seen" => core.change_seen(body.str_of("id").unwrap_or("")),
        _ => return Response::text(404, "not found"),
    };
    match done {
        Ok(change) => {
            core.settle_at = 0;
            Response::json(
                200,
                &json::obj([("change", change), ("all", core.changes_json())]),
            )
        }
        Err(e) => Response::error(400, &e),
    }
}

/// zenithd's watch: about twice a second, health judges the pages waiting
/// to start and acts on its alarms. Ends when zenithd does.
fn start_watch(shared: &Arc<Shared>) {
    let me = Arc::downgrade(shared);
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(500));
        let Some(shared) = me.upgrade() else {
            return;
        };
        let locked = shared.signin.locked();
        lock(&shared.core).health_tick(now_ms(), locked);
    });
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

/// Stops the reach listener (if active) and wakes the main accept loop so
/// `Server::run` exits cleanly after the current response has flushed.
fn schedule_shutdown(shared: &Shared, delay_ms: u64) {
    let Some(me) = shared.me.upgrade() else {
        return;
    };
    let _ = std::thread::Builder::new()
        .name("zenithd-stop".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_millis(delay_ms));
            {
                let mut reach = lock(&me.reach);
                if let Some(h) = reach.as_mut() {
                    h.active.store(false, Ordering::SeqCst);
                    let wake = SocketAddr::from(([127, 0, 0, 1], h.reach_port));
                    let _ = TcpStream::connect_timeout(&wake, Duration::from_millis(300));
                    if let Some(t) = h.thread.take() {
                        let _ = t.join();
                    }
                }
                *reach = None;
            }
            me.running.store(false, Ordering::SeqCst);
            let wake = SocketAddr::from(([127, 0, 0, 1], me.port));
            let _ = TcpStream::connect_timeout(&wake, Duration::from_millis(300));
        });
}

/// Authenticated local-only service shutdown used by `zenith-host` when
/// replacing a stale `zenithd` running for the same `ZENITH_HOME`. Web pages
/// can never call it (any Origin or Sec-Fetch header is refused).
fn system_shutdown_post(shared: &Shared, req: &Request, remote: bool) -> Response {
    if remote {
        return Response::error(403, "Service control is only on the main machine");
    }
    if req.header("origin").is_some() || req.header("sec-fetch-site").is_some() {
        return Response::error(403, "Service shutdown cannot be requested from a web page");
    }
    let Some(want) = shared.control_secret.as_deref() else {
        return Response::error(503, "Service control key is unavailable");
    };
    let ok = req
        .header("x-zenith-control")
        .is_some_and(|got| same_secret(got, want));
    if !ok {
        return Response::error(403, "Invalid service control key");
    }
    schedule_shutdown(shared, 80);
    Response::json(
        200,
        &json::obj([("ok", Value::Bool(true)), ("stopping", Value::Bool(true))]),
    )
    .with("Cache-Control", "no-store")
}

/// Host updater POST endpoints: check, download, cancel, discard, apply, rollback.
fn updates_post(shared: &Shared, path: &str, body: &Value) -> Response {
    let answer = match path {
        "/api/updates/check" => shared.updater.start_check().map(|v| (v, false)),
        "/api/updates/download" => {
            let ver = body.str_of("version").unwrap_or("");
            let sha = body.str_of("sha256").unwrap_or("");
            if ver.is_empty() || sha.is_empty() {
                Err((400, "Send the offered version and SHA-256 digest.".into()))
            } else {
                shared.updater.start_download(ver, sha).map(|v| (v, false))
            }
        }
        "/api/updates/cancel" => Ok((shared.updater.cancel(), false)),
        "/api/updates/discard" => shared.updater.discard_staged().map(|v| (v, false)),
        "/api/updates/apply" => {
            let ver = body.str_of("version").unwrap_or("");
            let sha = body.str_of("sha256").unwrap_or("");
            let confirmed = matches!(body.get("confirmed"), Some(Value::Bool(true)));
            if ver.is_empty() || sha.is_empty() {
                Err((
                    400,
                    "Send the verified version, SHA-256 and confirmation.".into(),
                ))
            } else {
                shared.updater.apply(ver, sha, confirmed)
            }
        }
        "/api/updates/rollback" => {
            let ver = body.str_of("version").unwrap_or("");
            let confirmed = matches!(body.get("confirmed"), Some(Value::Bool(true)));
            if ver.is_empty() {
                Err((400, "Send the previous version to restore.".into()))
            } else {
                shared.updater.rollback(ver, confirmed)
            }
        }
        _ => return Response::text(404, "not found"),
    };
    match answer {
        Ok((val, shutdown)) => {
            if shutdown {
                schedule_shutdown(shared, 200);
            }
            Response::json(200, &val).with("Cache-Control", "no-store")
        }
        Err((code, msg)) => Response::error(code, &msg),
    }
}
