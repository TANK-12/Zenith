//! The kill-and-corrupt sweep against the real zenithd program (Phase 1, slice 5). Each run
//! starts the built `zenithd serve` on a free port with a scratch home, talks to it over
//! HTTP like a face does, and then either kills it with SIGKILL in the middle of changes or
//! damages its files between starts. The budgets these measure were set first, in
//! docs/STATUS.json. ZENITH_KILL_ROUNDS sets the number of kills (default 25) and
//! ZENITH_SWEEP_SEED the seed; `cargo test -q --test sweep -- --ignored --nocapture`
//! prints the measured budgets.

use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use zenithd::json::{self, Value};

const BIN: &str = env!("CARGO_BIN_EXE_zenithd");

/// A scratch folder for one run; removed when it ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Scratch {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let p =
            std::env::temp_dir().join(format!("zenithd-sweep-{tag}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(p.join("home")).unwrap();
        fs::create_dir_all(p.join("forge/apps")).unwrap();
        Scratch(p)
    }

    fn home(&self) -> PathBuf {
        self.0.join("home")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = make_readable(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn make_readable(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?;
    #[cfg(not(unix))]
    {
        let mut p = fs::metadata(dir)?.permissions();
        if p.readonly() {
            p.set_readonly(false);
            fs::set_permissions(dir, p)?;
        }
    }
    for e in fs::read_dir(dir)?.flatten() {
        if e.file_type()?.is_dir() {
            make_readable(&e.path())?;
        }
    }
    Ok(())
}

/// A small, seeded xorshift: the same seed gives the same sweep.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

fn seed() -> u64 {
    std::env::var("ZENITH_SWEEP_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0x5eed_2026_1125)
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// One HTTP exchange as a face makes it; Err when the connection fails (zenithd gone).
fn call(
    port: u16,
    method: &str,
    path: &str,
    body: &str,
    token: &str,
) -> Result<(u16, String), String> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut s =
        TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok();
    let host = format!("127.0.0.1:{port}");
    let auth = if token.is_empty() {
        String::new()
    } else {
        format!(
            "X-Zenith-Token: {token}\r\nOrigin: http://{host}\r\nSec-Fetch-Site: same-origin\r\n"
        )
    };
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{auth}\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&raw).into_owned();
    let status = text
        .get(9..12)
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| format!("no status line in {:?}", text.get(..60)))?;
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .unwrap_or_default();
    Ok((status, body))
}

fn get_json(port: u16, path: &str) -> Value {
    let (status, body) = call(port, "GET", path, "", "").unwrap();
    assert_eq!(status, 200, "GET {path}: {body}");
    json::parse(&body).unwrap_or_else(|e| panic!("GET {path} gave bad JSON ({e:?}): {body}"))
}

/// The real zenithd, started on a free port with a scratch home.
struct Zenithd {
    child: Child,
    port: u16,
    token: String,
    answered_in: Duration,
}

impl Zenithd {
    fn start(scratch: &Scratch) -> Zenithd {
        let port = free_port();
        let log = fs::File::create(scratch.0.join("zenithd.log")).unwrap();
        let t0 = Instant::now();
        let mut child = Command::new(BIN)
            .arg("serve")
            .env("ZENITH_HOME", scratch.home())
            .env("ZENITH_PORT", port.to_string())
            .env("HOME", &scratch.0)
            .env("FORGE_ROOT", scratch.0.join("forge"))
            .env("FORGE_CONFIG", scratch.0.join("forge/settings.json"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .unwrap();
        loop {
            if let Ok((200, _)) = call(port, "GET", "/api/health", "", "") {
                break;
            }
            if let Ok(Some(status)) = child.try_wait() {
                let said = fs::read_to_string(scratch.0.join("zenithd.log")).unwrap_or_default();
                panic!("zenithd stopped as it started ({status}): {said}");
            }
            assert!(
                t0.elapsed() < Duration::from_secs(5),
                "zenithd did not answer within 5 s"
            );
            thread::sleep(Duration::from_millis(2));
        }
        let answered_in = t0.elapsed();
        let token = get_json(port, "/api/session")
            .str_of("token")
            .unwrap()
            .to_string();
        Zenithd {
            child,
            port,
            token,
            answered_in,
        }
    }

    fn post(&self, path: &str, body: &str) -> Result<(u16, String), String> {
        call(self.port, "POST", path, body, &self.token)
    }

    fn kill(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn hue(&self) -> f64 {
        get_json(self.port, "/api/settings")
            .get("values")
            .and_then(|v| v.get("look.hue"))
            .and_then(Value::as_f64)
            .unwrap()
    }

    fn wishes(&self) -> Vec<String> {
        get_json(self.port, "/api/wishes")
            .get("items")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .filter_map(|w| w.str_of("text").map(str::to_string))
            .collect()
    }

    fn notices(&self) -> Vec<String> {
        let h = get_json(self.port, "/api/health");
        h.get("notices")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|n| {
                        n.str_of("text")
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("{n:?}"))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Drop for Zenithd {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Clone, Debug)]
enum Change {
    Hue(u32),
    Wish(String),
}

/// One change sent; `acked` once zenithd answered 200.
#[derive(Clone, Debug)]
struct Sent {
    change: Change,
    acked: bool,
}

/// Sends changes one after another until told to stop or zenithd goes away.
fn writer(
    z_port: u16,
    token: String,
    round: u32,
    stop: Arc<AtomicBool>,
    sent: Arc<Mutex<Vec<Sent>>>,
) {
    let mut i = 0u32;
    while !stop.load(Ordering::SeqCst) {
        let change = if i % 3 == 2 {
            Change::Wish(format!("sweep wish {round}-{i}"))
        } else {
            Change::Hue((round * 37 + i) % 360)
        };
        let (path, body) = match &change {
            Change::Hue(h) => (
                "/api/settings",
                format!("{{\"changes\":{{\"look.hue\":{h}}}}}"),
            ),
            Change::Wish(t) => (
                "/api/wishes",
                format!("{{\"text\":\"{t}\",\"screen\":\"Sweep\",\"place\":\"home\"}}"),
            ),
        };
        let at = {
            let mut s = sent.lock().unwrap();
            s.push(Sent {
                change,
                acked: false,
            });
            s.len() - 1
        };
        match call(z_port, "POST", path, &body, &token) {
            Ok((200, _)) => sent.lock().unwrap()[at].acked = true,
            Ok((status, body)) => panic!("a change was refused ({status}): {body}"),
            Err(_) => return,
        }
        i += 1;
    }
}

#[test]
fn a_kill_at_any_moment_loses_no_acknowledged_change() {
    let rounds: u32 = std::env::var("ZENITH_KILL_ROUNDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(25);
    let mut rng = Rng(seed());
    let scratch = Scratch::new("kill");
    let first = Zenithd::start(&scratch);
    let mut hue = first.hue();
    first.kill();
    let (mut acked_total, mut in_flight_landed, mut slowest) = (0usize, 0usize, Duration::ZERO);
    for round in 0..rounds {
        let mut z = Zenithd::start(&scratch);
        slowest = slowest.max(z.answered_in);
        let stop = Arc::new(AtomicBool::new(false));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let w = {
            let (port, token, stop, sent) = (z.port, z.token.clone(), stop.clone(), sent.clone());
            thread::spawn(move || writer(port, token, round, stop, sent))
        };
        thread::sleep(Duration::from_millis(1 + rng.below(60)));
        let _ = z.child.kill();
        let _ = z.child.wait();
        stop.store(true, Ordering::SeqCst);
        w.join().unwrap();
        let sent = sent.lock().unwrap().clone();

        let again = Zenithd::start(&scratch);
        slowest = slowest.max(again.answered_in);
        let health = get_json(again.port, "/api/health");
        assert_eq!(
            health.str_of("store"),
            Some("open"),
            "round {round}: {:?}",
            again.notices()
        );
        assert_eq!(
            health.str_of("settings"),
            Some("available"),
            "round {round}"
        );
        // The hue is the last acknowledged one, or the one in flight when the kill came.
        let hues: Vec<&Sent> = sent
            .iter()
            .filter(|s| matches!(s.change, Change::Hue(_)))
            .collect();
        let value = |s: &Sent| match s.change {
            Change::Hue(h) => f64::from(h),
            Change::Wish(_) => unreachable!(),
        };
        let mut allowed = vec![hues
            .iter()
            .rev()
            .find(|s| s.acked)
            .map(|s| value(s))
            .unwrap_or(hue)];
        if let Some(last) = hues.last().filter(|s| !s.acked) {
            allowed.push(value(last));
        }
        let now = again.hue();
        assert!(
            allowed.contains(&now),
            "round {round}: hue {now}, allowed {allowed:?}, sent {sent:?}"
        );
        if allowed.len() == 2 && now == allowed[1] {
            in_flight_landed += 1;
        }
        hue = now;
        // Every acknowledged wish is there, whole.
        let wishes = again.wishes();
        for s in sent.iter().filter(|s| s.acked) {
            acked_total += 1;
            if let Change::Wish(t) = &s.change {
                assert!(wishes.contains(t), "round {round}: lost {t:?}");
            }
        }
        let unreadable = get_json(again.port, "/api/wishes")
            .get("unreadable")
            .and_then(Value::as_f64);
        assert_eq!(
            unreadable,
            Some(0.0),
            "round {round}: a wish file was left half written"
        );
        again.kill();
    }
    println!(
        "sweep: {rounds} kills, {acked_total} acknowledged changes kept, {in_flight_landed} in-flight changes landed, slowest restart {} ms",
        slowest.as_millis()
    );
    assert!(
        slowest < Duration::from_secs(1),
        "a restart took {slowest:?} (budget 1 s)"
    );
}

/// A home with some history: settings changed (one registry version in use), undone and
/// redone, and a few wishes.
fn seasoned(scratch: &Scratch) {
    let z = Zenithd::start(scratch);
    for (i, h) in [10, 20, 30, 40].iter().enumerate() {
        let body = format!("{{\"changes\":{{\"look.hue\":{h}}}}}");
        assert_eq!(z.post("/api/settings", &body).unwrap().0, 200);
        let wish = format!("{{\"text\":\"wish {i}\",\"screen\":\"Sweep\",\"place\":\"home\"}}");
        assert_eq!(z.post("/api/wishes", &wish).unwrap().0, 200);
    }
    assert_eq!(z.post("/api/settings/undo", "{}").unwrap().0, 200);
    assert_eq!(z.post("/api/settings/redo", "{}").unwrap().0, 200);
    z.kill();
}

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            files_under(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_tree(&src, &dst);
        } else {
            fs::copy(&src, &dst).unwrap();
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Damage {
    Emptied,
    Halved,
    Junk,
    Removed,
}

fn damage(path: &Path, how: Damage, rng: &mut Rng) {
    match how {
        Damage::Emptied => fs::write(path, b"").unwrap(),
        Damage::Halved => {
            let b = fs::read(path).unwrap();
            fs::write(path, &b[..b.len() / 2]).unwrap();
        }
        Damage::Junk => {
            let len = fs::metadata(path).unwrap().len().max(16);
            let junk: Vec<u8> = (0..len).map(|_| rng.below(256) as u8).collect();
            fs::write(path, junk).unwrap();
        }
        Damage::Removed => fs::remove_file(path).unwrap(),
    }
}

#[test]
fn every_damaged_file_still_leaves_zenithd_answering() {
    let mut rng = Rng(seed() ^ 0xda4a6e);
    let base = Scratch::new("base");
    seasoned(&base);
    let mut files = Vec::new();
    files_under(&base.home(), &mut files);
    files.retain(|f| f.file_name().is_some_and(|n| n != "lock"));
    assert!(files.len() >= 10, "the seasoned home has only {files:?}");
    let (mut runs, mut settings_kept, mut with_notice, mut slowest) = (0, 0, 0, Duration::ZERO);
    let mut quiet = Vec::new();
    for file in &files {
        let rel = file.strip_prefix(base.home()).unwrap();
        for how in [
            Damage::Emptied,
            Damage::Halved,
            Damage::Junk,
            Damage::Removed,
        ] {
            let run = Scratch::new("damage");
            copy_tree(&base.home(), &run.home());
            damage(&run.home().join(rel), how, &mut rng);
            let mut z = Zenithd::start(&run);
            slowest = slowest.max(z.answered_in);
            let what = format!("{} {how:?}", rel.display());
            let (status, page) = call(z.port, "GET", "/recovery", "", "").unwrap();
            assert_eq!(status, 200, "{what}: the recovery page did not answer");
            assert!(page.contains("<html"), "{what}: {page}");
            let health = get_json(z.port, "/api/health");
            if health.str_of("settings") == Some("available") {
                settings_kept += 1;
                // Values a face can read, and a change still goes through.
                let _ = z.hue();
                let (s, b) = z
                    .post("/api/settings", "{\"changes\":{\"look.hue\":99}}")
                    .unwrap();
                assert_eq!(s, 200, "{what}: a change after the damage failed: {b}");
            }
            if z.notices().is_empty() {
                quiet.push(what.clone());
            } else {
                with_notice += 1;
            }
            // A damaged wish is counted as unreadable, so a face can say so; a removed one
            // is simply gone (nothing lists the wishes apart from their files).
            if rel.starts_with("records") && !matches!(how, Damage::Removed) {
                let unreadable = get_json(z.port, "/api/wishes")
                    .get("unreadable")
                    .and_then(Value::as_f64);
                assert_eq!(
                    unreadable,
                    Some(1.0),
                    "{what}: the damaged wish was not counted"
                );
            }
            assert!(z.alive(), "{what}: zenithd stopped");
            runs += 1;
        }
    }
    println!(
        "sweep: {runs} damaged starts over {} files, settings available in {settings_kept}, a notice in {with_notice}, slowest start {} ms",
        files.len(),
        slowest.as_millis()
    );
    println!("sweep: no notice after: {}", quiet.join(", "));
    assert!(
        slowest < Duration::from_secs(1),
        "a start took {slowest:?} (budget 1 s)"
    );
}

#[test]
fn both_settings_copies_damaged_fall_back_to_defaults_and_say_so() {
    let scratch = Scratch::new("both");
    seasoned(&scratch);
    let data = scratch.home().join("store/units/settings/data");
    let mut rng = Rng(seed());
    damage(&data.join("settings.json"), Damage::Junk, &mut rng);
    damage(&data.join("settings.prev.json"), Damage::Halved, &mut rng);
    let z = Zenithd::start(&scratch);
    let health = get_json(z.port, "/api/health");
    assert_eq!(health.str_of("settings"), Some("available"));
    assert_eq!(z.hue(), 250.0, "the registry's default hue");
    assert!(
        z.notices().iter().any(|n| n.contains("damaged")),
        "{:?}",
        z.notices()
    );
}

#[cfg(unix)]
#[test]
fn a_store_zenithd_cannot_read_is_said_plainly() {
    let scratch = Scratch::new("locked");
    seasoned(&scratch);
    let store = scratch.home().join("store");
    fs::set_permissions(&store, fs::Permissions::from_mode(0o000)).unwrap();
    let mut z = Zenithd::start(&scratch);
    let health = get_json(z.port, "/api/health");
    assert_eq!(health.str_of("store"), Some("not open"));
    assert!(
        z.notices().iter().any(|n| n.contains("would not open")),
        "{:?}",
        z.notices()
    );
    let (status, _) = call(z.port, "GET", "/recovery", "", "").unwrap();
    assert_eq!(status, 200);
    let (status, _) = z
        .post("/api/settings", "{\"changes\":{\"look.hue\":5}}")
        .unwrap();
    assert_ne!(status, 200, "a change was taken with no store to keep it");
    assert!(z.alive());
    fs::set_permissions(&store, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
fn pss_kib(pid: u32) -> u64 {
    fs::read_to_string(format!("/proc/{pid}/smaps_rollup"))
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("Pss:"))
        .and_then(|v| v.split_whitespace().next()?.parse().ok())
        .unwrap()
}

#[cfg(not(unix))]
fn pss_kib(_pid: u32) -> u64 {
    0
}

fn tree_bytes(dir: &Path) -> u64 {
    let mut files = Vec::new();
    files_under(dir, &mut files);
    files
        .iter()
        .filter_map(|f| fs::metadata(f).ok())
        .map(|m| m.len())
        .sum()
}

/// Measures budgets 1, 3 and 4 (docs/STATUS.json); run on purpose with --ignored.
#[test]
#[ignore]
fn budgets() {
    let scratch = Scratch::new("budget");
    let mut starts: Vec<u128> = (0..20)
        .map(|_| {
            let z = Zenithd::start(&scratch);
            let t = z.answered_in.as_millis();
            z.kill();
            t
        })
        .collect();
    starts.sort_unstable();
    let z = Zenithd::start(&scratch);
    for i in 0..1000u32 {
        let body = format!("{{\"changes\":{{\"look.hue\":{}}}}}", i % 360);
        assert_eq!(z.post("/api/settings", &body).unwrap().0, 200);
        if i % 5 == 0 {
            let wish =
                format!("{{\"text\":\"budget wish {i}\",\"screen\":\"Sweep\",\"place\":\"home\"}}");
            assert_eq!(z.post("/api/wishes", &wish).unwrap().0, 200);
        }
        if i == 199 {
            thread::sleep(Duration::from_secs(2));
            println!(
                "budget 3: zenithd at rest after 200 changes: {} KiB PSS",
                pss_kib(z.child.id())
            );
        }
    }
    println!(
        "budget 1: start to health, 20 starts: median {} ms, range {}-{} ms",
        starts[10], starts[0], starts[19]
    );
    println!(
        "budget 4: home after 1000 changes and 200 wishes: {} KiB",
        tree_bytes(&scratch.home()) / 1024
    );
    z.kill();
}
