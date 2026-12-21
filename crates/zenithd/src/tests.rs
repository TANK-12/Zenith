//! End-to-end tests: a real zenithd on a free port with a scratch home and
//! a scratch repo, driven over TCP the way a browser would.

use crate::config::Config;
use crate::core::Core;
use crate::json::{self, Value};
use crate::server::Server;
use crate::signin;
use crate::util::random_token;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const SETTINGS: &str = r#"{"settings":[
  {"id":"look.mode","group":"Look","label":"Mode","type":"choice","default":"auto","help":"Light or dark.","options":[{"value":"auto"},{"value":"light","alone":["light"]},{"value":"dark","words":["night"],"alone":["dark"]}]},
  {"id":"look.style","group":"Look","label":"Style","type":"choice","default":"zenith","optionsFrom":"looks"},
  {"id":"sound.level","group":"Sound","label":"Sound","type":"choice","default":"off","steps":{"next":["louder"],"prev":["quieter"]},"options":[{"value":"off","alone":["mute"]},{"value":"touches"},{"value":"full"}]},
  {"id":"sound.player","group":"Sound","label":"Music player","type":"planned"}
]}"#;

struct Scratch {
    root: PathBuf,
}

/// Held by tests that ask Forge's socket: zenithd lets at most two asks wait at once in
/// the whole process, so two such tests side by side would see each other's asks as busy.
static FORGE_ASKS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn forge_turn() -> std::sync::MutexGuard<'static, ()> {
    FORGE_ASKS.lock().unwrap_or_else(|e| e.into_inner())
}

impl Scratch {
    fn new() -> Scratch {
        let root = std::env::temp_dir().join(format!("zenithd-e2e-{}", random_token()));
        let w = |rel: &str, text: &str| {
            let p = root.join("repo").join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        };
        w(
            "crates/zenithd/registry/settings-sources.json",
            include_str!("../registry/settings-sources.json"),
        );
        w(
            "crates/zenithd/registry/search-sources.json",
            include_str!("../registry/search-sources.json"),
        );
        w(
            "crates/zenithd/registry/faces.json",
            include_str!("../registry/faces.json"),
        );
        w(
            "crates/zenithd/registry/music.json",
            include_str!("../registry/music.json"),
        );
        w(
            "crates/zenithd/registry/media.json",
            include_str!("../registry/media.json"),
        );
        w(
            "crates/zenithd/registry/app-groups.json",
            include_str!("../registry/app-groups.json"),
        );
        w(
            "crates/zenithd/registry/hub-apps.json",
            include_str!("../registry/hub-apps.json"),
        );
        w(
            "crates/zenithd/registry/forge.json",
            include_str!("../registry/forge.json"),
        );
        w(
            "crates/zenithd/registry/units.json",
            include_str!("../registry/units.json"),
        );
        w(
            "crates/zenithd/registry/actions.json",
            include_str!("../registry/actions.json"),
        );
        w(
            "crates/zenithd/registry/careful.json",
            include_str!("../registry/careful.json"),
        );
        w(
            "crates/zenithd/registry/wishes.json",
            include_str!("../registry/wishes.json"),
        );
        w(
            "crates/zenithd/registry/studio.json",
            include_str!("../registry/studio.json"),
        );
        w(
            "crates/zenithd/registry/mods.json",
            include_str!("../registry/mods.json"),
        );
        w(
            "crates/zenithd/registry/gates.json",
            include_str!("../registry/gates.json"),
        );
        w(
            "crates/zenithd/registry/rings.json",
            include_str!("../registry/rings.json"),
        );
        w(
            "crates/zenithd/registry/health.json",
            include_str!("../registry/health.json"),
        );
        w(
            "crates/zenithd/registry/desk.json",
            include_str!("../registry/desk.json"),
        );
        w(
            "crates/zenithd/registry/updates.json",
            include_str!("../registry/updates.json"),
        );
        w("packages/zenith-ui/src/settings.json", SETTINGS);
        w(
            "packages/zenith-shell/src/settings.json",
            include_str!("../../../packages/zenith-shell/src/settings.json"),
        );
        w(
            "packages/zenith-ui/tokens/looks.json",
            r#"{"plain":{"id":"zenith"},"looks":[{"id":"abyss"}]}"#,
        );
        w(
            "packages/zenith-ui/tokens/layouts.json",
            r#"{"plain":{"id":"zenith"},"layouts":[{"id":"oculus"}]}"#,
        );
        w(
            "packages/zenith-ui/src/places.json",
            r#"{"places":[{"id":"home","label":"Home","address":"zenith://home"},{"id":"market","label":"Market","address":"zenith://market","status":"planned"}]}"#,
        );
        w(
            "packages/zenith-shell/index.html",
            "<!doctype html><title>shell</title>",
        );
        w("packages/zenith-shell/.hidden", "no");
        w("packages/zenith-shell/digits.txt", "0123456789");
        w("secret.txt", "outside");
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            root.join("repo/secret.txt"),
            root.join("repo/packages/zenith-shell/link.txt"),
        )
        .unwrap();
        Scratch { root }
    }

    fn repo(&self) -> PathBuf {
        self.root.join("repo")
    }

    fn config(&self) -> Config {
        Config {
            home: self.root.join("home"),
            repo: self.repo(),
            port: 0,
            reach_port: 0,
            user_home: self.root.clone(),
            forge_root: self.root.join("forge"),
            forge_store: self.root.join("store-apps"),
            forge_socket: self.root.join("forge.sock"),
            forge_config: self.root.join("forge-settings.json"),
            safe_mode: false,
            seed_url: None,
        }
    }

    fn start(&self) -> Client {
        let server = Server::bind(self.config()).unwrap();
        let client = Client {
            port: server.port(),
            token: server.token(),
        };
        std::thread::spawn(move || server.run());
        client
    }
}

/// The reset key the zenithd started last for this scratch home wrote, as
/// `zenithd signin-reset` reads it.
fn reset_key(scratch: &Scratch) -> String {
    signin::read_reset_key(&scratch.root.join("home"))
        .expect("zenithd writes its reset key at start")
        .secret
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct Client {
    port: u16,
    token: String,
}

struct Reply {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        json::parse(std::str::from_utf8(&self.body).unwrap()).unwrap()
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

impl Client {
    fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    fn raw(&self, request: &[u8]) -> Reply {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.write_all(request).unwrap();
        let mut out = Vec::new();
        s.read_to_end(&mut out).unwrap();
        let split = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&out[..split]).into_owned();
        let status = head[9..12].parse().unwrap();
        Reply {
            status,
            head,
            body: out[split + 4..].to_vec(),
        }
    }

    fn get(&self, path: &str) -> Reply {
        self.raw(format!("GET {path} HTTP/1.1\r\nHost: {}\r\n\r\n", self.host()).as_bytes())
    }

    fn get_with(&self, path: &str, extra: &str) -> Reply {
        self.raw(
            format!(
                "GET {path} HTTP/1.1\r\nHost: {}\r\n{extra}\r\n",
                self.host()
            )
            .as_bytes(),
        )
    }

    fn post_with(&self, path: &str, body: &str, headers: &str) -> Reply {
        self.raw(
            format!(
                "POST {path} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}\r\n{body}",
                self.host(),
                body.len()
            )
            .as_bytes(),
        )
    }

    fn post(&self, path: &str, body: &str) -> Reply {
        let origin = format!("http://127.0.0.1:{}", self.port);
        self.post_with(
            path,
            body,
            &format!(
                "X-Zenith-Token: {}\r\nOrigin: {origin}\r\nSec-Fetch-Site: same-origin\r\n",
                self.token
            ),
        )
    }

    /// A form post with the headers Chrome sends from zenithd's own page.
    fn form(&self, path: &str, fields: &str) -> Reply {
        let body = format!("token={}&{fields}", self.token);
        let host = self.host();
        self.raw(
            format!(
                "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nSec-Fetch-Site: same-origin\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
    }

    fn mode(&self) -> String {
        let s = self.get("/api/settings").json();
        s.get("values")
            .unwrap()
            .str_of("look.mode")
            .unwrap()
            .to_string()
    }
}

#[test]
fn only_requests_for_zenithd_itself_are_answered() {
    let scratch = Scratch::new();
    let c = scratch.start();
    assert_eq!(c.get("/api/health").status, 200);
    let evil = c.raw(b"GET /api/session HTTP/1.1\r\nHost: evil.example:47860\r\n\r\n");
    assert_eq!(evil.status, 421);
    assert_eq!(c.raw(b"GET /api/session HTTP/1.1\r\n\r\n").status, 421);
    let health = c.get("/api/health");
    assert!(health
        .head
        .contains("Content-Security-Policy: default-src 'self'"));
    assert!(health.head.contains("frame-ancestors 'self'"));
    assert!(health.head.contains("X-Content-Type-Options: nosniff"));
    assert!(
        health.head.contains("Referrer-Policy: same-origin"),
        "no-referrer makes Chrome send Origin: null on forms"
    );
    assert_eq!(health.json().str_of("settings"), Some("available"));
    let head = c.raw(format!("HEAD /api/health HTTP/1.1\r\nHost: {}\r\n\r\n", c.host()).as_bytes());
    assert_eq!((head.status, head.body.len()), (200, 0));
    assert!(!health
        .head
        .to_lowercase()
        .contains("access-control-allow-origin"));
}

#[test]
fn changes_need_the_token_and_zenithds_own_origin() {
    let scratch = Scratch::new();
    let c = scratch.start();
    let body = r#"{"changes":{"look.mode":"dark"}}"#;
    assert_eq!(c.post_with("/api/settings", body, "").status, 403);
    assert_eq!(
        c.post_with("/api/settings", body, "X-Zenith-Token: nope\r\n")
            .status,
        403
    );
    let other_port = format!(
        "X-Zenith-Token: {}\r\nOrigin: http://127.0.0.1:8482\r\n",
        c.token
    );
    assert_eq!(c.post_with("/api/settings", body, &other_port).status, 403);
    let cross = format!(
        "X-Zenith-Token: {}\r\nSec-Fetch-Site: same-site\r\n",
        c.token
    );
    assert_eq!(c.post_with("/api/settings", body, &cross).status, 403);
    let no_token_form = c.raw(
        format!(
            "POST /recovery/repair HTTP/1.1\r\nHost: {}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 0\r\n\r\n",
            c.host()
        )
        .as_bytes(),
    );
    assert_eq!(no_token_form.status, 403);
    assert_eq!(c.mode(), "auto");
    let tok = c.get("/api/session").json();
    assert_eq!(tok.str_of("token"), Some(c.token.as_str()));
    assert_eq!(c.post("/api/settings", body).status, 200);
    assert_eq!(c.mode(), "dark");
}

#[test]
fn settings_change_undo_and_redo_survive_a_restart() {
    let scratch = Scratch::new();
    let c = scratch.start();
    assert_eq!(
        c.post(
            "/api/settings",
            r#"{"changes":{"look.mode":"dark","sound.level":"touches"}}"#
        )
        .status,
        200
    );
    assert_eq!(
        c.post("/api/settings", r#"{"changes":{"look.mode":"light"}}"#)
            .status,
        200
    );
    let refused = c.post("/api/settings", r#"{"changes":{"look.mode":"purple"}}"#);
    assert_eq!(refused.status, 400);
    assert_eq!(
        c.post("/api/settings", r#"{"changes":{"sound.player":true}}"#)
            .status,
        400
    );
    let undo = c.post("/api/settings/undo", "{}").json();
    assert_eq!(
        undo.str_of("what"),
        Some("Mode: Dark to Light"),
        "undo names the change it undid"
    );
    assert_eq!(c.mode(), "dark");
    let c2 = scratch.start();
    assert_eq!(c2.mode(), "dark");
    let redo = c2.post("/api/settings/redo", "{}").json();
    assert_eq!(redo.str_of("what"), Some("Mode: Dark to Light"));
    assert_eq!(c2.mode(), "light");
    assert_eq!(
        c2.post("/api/settings/redo", "{}").json().get("what"),
        Some(&Value::Null)
    );
}

#[test]
fn a_registry_change_is_a_new_version_that_rolls_back_with_its_values() {
    let scratch = Scratch::new();
    let c = scratch.start();
    c.post("/api/settings", r#"{"changes":{"look.mode":"dark"}}"#);
    assert_eq!(
        c.get("/api/settings").json().get("version"),
        Some(&Value::Num(1.0))
    );
    let looks = scratch.repo().join("packages/zenith-ui/tokens/looks.json");
    fs::write(
        &looks,
        r#"{"plain":{"id":"zenith"},"looks":[{"id":"abyss"},{"id":"hive"}]}"#,
    )
    .unwrap();
    let c2 = scratch.start();
    let s = c2.get("/api/settings").json();
    assert_eq!(s.get("version"), Some(&Value::Num(2.0)));
    assert_eq!(c2.mode(), "dark", "values carry over to the new version");
    let styles = |c: &Client| -> Vec<String> {
        let reg = c.get("/api/settings/registry").json();
        let list = reg.get("settings").unwrap().as_array().unwrap().to_vec();
        let style = list
            .iter()
            .find(|e| e.str_of("id") == Some("look.style"))
            .unwrap();
        assert!(style.get("optionsFrom").is_none(), "options come resolved");
        style
            .get("options")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o.str_of("value").unwrap().to_string())
            .collect()
    };
    assert_eq!(styles(&c2), ["zenith", "abyss", "hive"]);
    assert_eq!(
        c2.post(
            "/api/settings",
            r#"{"changes":{"look.style":"hive","look.mode":"light"}}"#
        )
        .status,
        200
    );
    let notices = c2.get("/api/notices").text();
    assert!(notices.contains("moved to version 2"), "{notices}");
    let back = c2.form("/recovery/rollback", "unit=settings");
    assert_eq!(back.status, 303);
    let page = c2.get("/recovery").text();
    assert!(page.contains("settings is back on version 1."), "{page}");
    assert_eq!(
        styles(&c2),
        ["zenith", "abyss"],
        "the faces get the registry of the version in use"
    );
    assert_eq!(
        c2.mode(),
        "dark",
        "rollback brought the values from before version 2"
    );
    assert_eq!(
        c2.post("/api/settings", r#"{"changes":{"look.style":"hive"}}"#)
            .status,
        400
    );
    assert_eq!(
        c2.form("/recovery/roll-forward", "unit=settings").status,
        303
    );
    assert_eq!(
        c2.mode(),
        "light",
        "roll forward brought the later values back"
    );
    assert_eq!(styles(&c2), ["zenith", "abyss", "hive"]);
    let reg = c2.get("/api/settings/registry").json().to_json();
    assert!(reg.contains("music.folders"), "{reg}");
    // Starting again with the repo on version 2's registry stays put.
    let c3 = scratch.start();
    assert_eq!(
        c3.get("/api/settings").json().get("version"),
        Some(&Value::Num(2.0))
    );
}

#[test]
fn the_recovery_page_works_without_scripts_and_with_a_broken_store() {
    let scratch = Scratch::new();
    let c = scratch.start();
    let page = c.get("/recovery");
    assert_eq!(page.status, 200);
    let html = page.text();
    assert!(html.contains("<form method=\"post\" action=\"/recovery/repair\">"));
    assert!(html.contains(&format!("name=\"token\" value=\"{}\"", c.token)));
    assert!(!html.contains("<script"));
    // Now a store that will not open: its folder is a file.
    let broken = Scratch::new();
    fs::create_dir_all(broken.root.join("home")).unwrap();
    fs::write(broken.root.join("home/store"), b"not a folder").unwrap();
    let b = broken.start();
    assert_eq!(b.get("/api/settings").status, 503);
    let page = b.get("/recovery").text();
    assert!(page.contains("will not open"), "{page}");
    fs::remove_file(broken.root.join("home/store")).unwrap();
    assert_eq!(b.form("/recovery/repair", "").status, 303);
    assert!(b.get("/recovery").text().contains("checked and repaired"));
    assert_eq!(b.get("/api/settings").status, 200);
}

#[test]
fn faces_are_served_from_their_folders_only() {
    let scratch = Scratch::new();
    let c = scratch.start();
    let root = c.get("/");
    assert_eq!(root.status, 302);
    assert!(root.head.contains("Location: /ui/zenith-shell/"));
    let deep = c.get("/?place=music&app=a%20b");
    assert!(
        deep.head
            .contains("Location: /ui/zenith-shell/?place=music&app=a%20b"),
        "{}",
        deep.head
    );
    let index = c.get("/ui/zenith-shell/");
    assert_eq!(index.status, 200);
    assert!(index.head.contains("Content-Type: text/html"));
    for bad in [
        "/ui/zenith-shell/.hidden",
        "/ui/zenith-shell/../../secret.txt",
        "/ui/zenith-shell/%2e%2e/%2e%2e/secret.txt",
        "/ui/zenith-shell/link.txt",
        "/ui/nothing/index.html",
        "/ui/zenith-shell/missing.js",
    ] {
        assert_eq!(c.get(bad).status, 404, "{bad}");
    }
    let part = c.get_with("/ui/zenith-shell/digits.txt", "Range: bytes=2-4\r\n");
    assert_eq!(part.status, 206);
    assert_eq!(part.body, b"234");
    assert!(part.head.contains("Content-Range: bytes 2-4/10"));
    assert_eq!(
        c.get_with("/ui/zenith-shell/digits.txt", "Range: bytes=20-\r\n")
            .status,
        416
    );
}

#[test]
fn ranges_with_several_parts_get_the_whole_file_or_416() {
    let scratch = Scratch::new();
    let fifty: String = (0..50).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
    fs::write(
        scratch.repo().join("packages/zenith-shell/fifty.txt"),
        &fifty,
    )
    .unwrap();
    let c = scratch.start();
    let path = "/ui/zenith-shell/fifty.txt";
    let ask = |range: &str| c.get_with(path, &format!("Range: {range}\r\n"));
    for whole in ["bytes=0-3, 8-11", "bytes=0-3, 999-1000"] {
        let r = ask(whole);
        assert_eq!(r.status, 200, "{whole}");
        assert_eq!(r.body, fifty.as_bytes(), "{whole}");
        assert!(!r.head.contains("Content-Range"), "{whole}: {}", r.head);
    }
    for refused in ["bytes=500-600, 700-800", "bytes=0-3, bad", "bytes=0-3, "] {
        let r = ask(refused);
        assert_eq!(r.status, 416, "{refused}");
        assert!(r.head.contains("Content-Range: bytes */50"), "{}", r.head);
    }
    let one = ask("bytes=2-4");
    assert_eq!((one.status, one.body.as_slice()), (206, &b"cde"[..]));
}

#[test]
fn a_wish_changes_settings_in_one_undo_and_keeps_the_rest() {
    let scratch = Scratch::new();
    let c = scratch.start();
    let wish =
        r#"{"text":"Make it dark, louder and add a weather card","screen":"Home","place":"home"}"#;
    let plan = c.post("/api/wishes/plan", wish).json();
    let ready = plan.get("ready").unwrap().as_array().unwrap();
    let said: Vec<(&str, &str, &str)> = ready
        .iter()
        .map(|r| {
            (
                r.str_of("id").unwrap(),
                r.str_of("from").unwrap(),
                r.str_of("to").unwrap(),
            )
        })
        .collect();
    assert_eq!(
        said,
        vec![
            ("look.mode", "Auto", "Dark"),
            ("sound.level", "Off", "Touches")
        ]
    );
    assert_eq!(
        plan.get("later").unwrap().to_json(),
        r#"["add a weather card"]"#
    );
    assert_eq!(plan.get("canApply"), Some(&Value::Bool(true)));
    // Planning writes nothing.
    assert_eq!(
        c.get("/api/settings")
            .json()
            .get("values")
            .unwrap()
            .str_of("look.mode"),
        Some("auto")
    );
    // Two ways for one setting: a conflict, and Apply waits.
    let clash = c
        .post("/api/wishes/plan", r#"{"text":"dark and light"}"#)
        .json();
    assert_eq!(clash.get("conflicts").unwrap().as_array().unwrap().len(), 1);
    assert_eq!(clash.get("canApply"), Some(&Value::Bool(false)));
    assert_eq!(
        c.post("/api/wishes/apply", r#"{"text":"dark and light"}"#)
            .status,
        409
    );
    // Apply: both settings in one change, and the rest saved as a wish.
    let done = c.post("/api/wishes/apply", wish);
    assert_eq!(done.status, 200);
    let v = done.json();
    let values = v.get("settings").unwrap().get("values").unwrap().clone();
    assert_eq!(
        (values.str_of("look.mode"), values.str_of("sound.level")),
        (Some("dark"), Some("touches"))
    );
    assert_eq!(
        v.get("wish").unwrap().str_of("text"),
        Some("add a weather card")
    );
    let wishes = c.get("/api/wishes").json();
    assert_eq!(wishes.get("items").unwrap().as_array().unwrap().len(), 1);
    // Already so: said, and nothing written.
    let again = c
        .post("/api/wishes/plan", r#"{"text":"make it dark"}"#)
        .json();
    assert_eq!(again.get("ready").unwrap().as_array().unwrap().len(), 0);
    assert_eq!(
        again.get("already").unwrap().to_json(),
        r#"["Mode is already Dark"]"#
    );
    // One undo takes the whole wish back.
    assert_eq!(c.post("/api/settings/undo", "{}").status, 200);
    let values = c.get("/api/settings").json().get("values").unwrap().clone();
    assert_eq!(
        (values.str_of("look.mode"), values.str_of("sound.level")),
        (Some("auto"), Some("off"))
    );
    // A step past the end of the options is said, not wrapped round.
    let quiet = c
        .post("/api/wishes/plan", r#"{"text":"quieter please"}"#)
        .json();
    assert_eq!(quiet.get("ready").unwrap().as_array().unwrap().len(), 0);
    assert!(quiet
        .get("already")
        .unwrap()
        .to_json()
        .contains("Sound is already Off"));
    // Nothing that names a setting in whole words acts: a near miss is kept for later.
    let typo = c.post("/api/wishes/plan", r#"{"text":"drak"}"#).json();
    assert_eq!(typo.get("later").unwrap().to_json(), r#"["drak"]"#);
    assert_eq!(c.post("/api/wishes/apply", r#"{"text":"  "}"#).status, 400);
}

#[test]
fn history_says_who_changed_what_and_restores_or_resets_in_one_undo() {
    let scratch = Scratch::new();
    let c = scratch.start();
    let values = || c.get("/api/settings").json().get("values").unwrap().clone();
    let pair = |v: &Value| {
        (
            v.str_of("look.mode").map(String::from),
            v.str_of("sound.level").map(String::from),
        )
    };
    let want = |m: &str, s: &str| (Some(m.to_string()), Some(s.to_string()));
    for body in [
        r#"{"changes":{"look.mode":"dark"}}"#,
        r#"{"changes":{"sound.level":"touches"},"by":"ask"}"#,
        r#"{"changes":{"look.mode":"dark"},"by":"root"}"#,
    ] {
        assert_eq!(c.post("/api/settings", body).status, 200);
    }
    assert_eq!(
        c.post("/api/wishes/apply", r#"{"text":"make it light"}"#)
            .status,
        200
    );
    let h = c.get("/api/settings/history").json();
    let changes = h.get("changes").unwrap().as_array().unwrap();
    let who: Vec<&str> = changes.iter().map(|x| x.str_of("by").unwrap()).collect();
    assert_eq!(who, ["wish", "ask", "you"], "{}", h.to_json());
    assert_eq!(changes[0].get("now"), Some(&Value::Bool(true)));
    assert_eq!(changes[1].get("now"), Some(&Value::Bool(false)));
    let part = &changes[2].get("parts").unwrap().as_array().unwrap()[0];
    assert_eq!(
        (
            part.str_of("label"),
            part.str_of("before"),
            part.str_of("after")
        ),
        (Some("Mode"), Some("Auto"), Some("Dark"))
    );
    assert_eq!(h.get("limit").and_then(Value::as_f64), Some(200.0));
    // Restore to here: as it stood right after the first change, as one new change.
    let first = changes[2].get("seq").and_then(Value::as_f64).unwrap();
    let r = c.post("/api/settings/restore", &format!(r#"{{"seq":{first}}}"#));
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(r.json().str_of("what").is_some());
    assert_eq!(pair(&values()), want("dark", "off"));
    let h = c.get("/api/settings/history").json();
    let top = h.get("changes").unwrap().as_array().unwrap()[0].clone();
    assert_eq!(top.str_of("by"), Some("restore"));
    // Restoring to how it is now writes nothing.
    let now = top.get("seq").and_then(Value::as_f64).unwrap();
    let same = c.post("/api/settings/restore", &format!(r#"{{"seq":{now}}}"#));
    assert_eq!(same.json().get("what"), Some(&Value::Null));
    // One Undo takes the restore back; an undone change cannot be restored to.
    assert_eq!(c.post("/api/settings/undo", "{}").status, 200);
    assert_eq!(pair(&values()), want("light", "touches"));
    let undone = c.post("/api/settings/restore", &format!(r#"{{"seq":{now}}}"#));
    assert_eq!(undone.status, 409, "{}", undone.text());
    for bad in [r#"{"seq":"x"}"#, r#"{"seq":0}"#, r#"{"seq":1.5}"#, "{}"] {
        assert_eq!(c.post("/api/settings/restore", bad).status, 400, "{bad}");
    }
    assert_eq!(
        c.post("/api/settings/restore", r#"{"seq":999}"#).status,
        409
    );
    // What differs from the defaults, and Reset to defaults as one change.
    let h = c.get("/api/settings/history").json();
    let changed: Vec<(&str, &str, &str)> = h
        .get("changed")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|x| {
            (
                x.str_of("id").unwrap(),
                x.str_of("value").unwrap(),
                x.str_of("default").unwrap(),
            )
        })
        .collect();
    assert_eq!(
        changed,
        [
            ("look.mode", "Light", "Auto"),
            ("sound.level", "Touches", "Off")
        ]
    );
    let r = c.post("/api/settings/reset", "{}");
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(pair(&values()), want("auto", "off"));
    let h = c.get("/api/settings/history").json();
    assert!(h.get("changed").unwrap().as_array().unwrap().is_empty());
    let top = &h.get("changes").unwrap().as_array().unwrap()[0];
    assert_eq!(top.str_of("by"), Some("reset"));
    assert_eq!(
        c.post("/api/settings/reset", "{}").json().get("what"),
        Some(&Value::Null)
    );
    assert_eq!(c.post("/api/settings/undo", "{}").status, 200);
    assert_eq!(pair(&values()), want("light", "touches"));
    // History is private: answered only while unlocked.
    assert_eq!(
        c.post("/api/signin/set", r#"{"passcode":"tulip 42"}"#)
            .status,
        200
    );
    assert_eq!(c.post("/api/signin/lock", "{}").status, 200);
    assert_eq!(c.get("/api/settings/history").status, 423);
    assert_eq!(c.post("/api/settings/reset", "{}").status, 423);
}

#[test]
fn another_devices_changes_are_saved_as_made_by_another_device() {
    use crate::server::made_by;
    for here in ["you", "ask", "wish", "restore", "reset"] {
        assert_eq!(made_by(false, here), here);
        assert_eq!(made_by(true, here), "phone", "{here} from another device");
    }
}

#[test]
fn restore_and_reset_are_careful_when_they_touch_a_careful_setting() {
    let scratch = Scratch::new();
    let mut core = Core::open(scratch.config());
    core.careful = json::parse(r#"{"routes":[],"settings":["look.mode"]}"#).unwrap();
    let set = |core: &mut Core, id: &str, v: &str| {
        core.set_settings(&[(id.to_string(), Value::from(v))])
            .unwrap();
    };
    set(&mut core, "sound.level", "touches");
    let first = core.settings.as_ref().unwrap().undo_next().unwrap().seq;
    set(&mut core, "look.mode", "dark");
    let careful = |core: &Core, p: &str, body: &str| {
        crate::server::is_careful(core, p, &json::parse(body).unwrap())
    };
    // Back to before Mode changed touches Mode; so does a reset.
    assert!(careful(
        &core,
        "/api/settings/restore",
        &format!(r#"{{"seq":{first}}}"#)
    ));
    assert!(careful(&core, "/api/settings/reset", "{}"));
    set(&mut core, "look.mode", "auto");
    let now = core.settings.as_ref().unwrap().undo_next().unwrap().seq;
    assert!(!careful(
        &core,
        "/api/settings/restore",
        &format!(r#"{{"seq":{now}}}"#)
    ));
    assert!(!careful(&core, "/api/settings/reset", "{}"));
}

#[test]
fn a_wish_that_changes_a_careful_setting_is_careful() {
    let scratch = Scratch::new();
    let mut core = Core::open(scratch.config());
    core.careful = json::parse(r#"{"routes":[],"settings":["look.mode"]}"#).unwrap();
    let wish = |t: &str| json::obj([("text", Value::from(t))]);
    let careful = |p: &str, t: &str| crate::server::is_careful(&core, p, &wish(t));
    assert!(careful("/api/wishes/apply", "make it dark and louder"));
    assert!(!careful("/api/wishes/apply", "louder"));
    assert!(!careful("/api/wishes/apply", "a weather card"));
    // Planning changes nothing, so it never asks.
    assert!(!careful("/api/wishes/plan", "make it dark"));
}

#[test]
fn a_wish_applies_only_the_plan_it_showed_and_reads_what_was_meant() {
    let scratch = Scratch::new();
    // The real registry: Text size, Rail and Fixed hue with their steps and labels.
    fs::write(
        scratch.repo().join("packages/zenith-ui/src/settings.json"),
        include_str!("../../../packages/zenith-ui/src/settings.json"),
    )
    .unwrap();
    let c = scratch.start();
    let plan = |text: &str| {
        let body = json::obj([("text", Value::from(text))]).to_json();
        c.post("/api/wishes/plan", &body).json()
    };
    let ready = |v: &Value| -> Vec<String> {
        v.get("ready")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|r| format!("{}:{}", r.str_of("id").unwrap(), r.str_of("to").unwrap()))
            .collect()
    };
    let count = |v: &Value, key: &str| v.get(key).unwrap().as_array().unwrap().len();
    // Opposite steps clash at the end of the order as in the middle (Text size starts at
    // its least, Sound at Off).
    for text in [
        "bigger and smaller",
        "text smaller, text bigger",
        "louder, quieter",
    ] {
        let v = plan(text);
        assert_eq!(count(&v, "conflicts"), 1, "{text}: {}", v.to_json());
        assert_eq!(v.get("canApply"), Some(&Value::Bool(false)), "{text}");
    }
    // Twice past the end is still said once, with where it stops.
    let v = plan("quieter and quieter");
    assert_eq!(
        v.get("already").unwrap().to_json(),
        r#"["Sound level is already Off, the least it goes"]"#
    );
    // The value whose own label the wish names wins, and a label holding a join stays whole.
    assert_eq!(
        ready(&plan("rail icons and words")),
        vec!["shell.rail:Icons and words"]
    );
    assert_eq!(count(&plan("rail words"), "conflicts"), 0);
    // A join is a whole word between any spaces.
    let v = plan("dark and\nlight");
    assert_eq!(count(&v, "conflicts"), 1, "{}", v.to_json());
    assert_eq!(count(&v, "later"), 0);
    // Numbers as typed: a decimal is one number; two numbers name nothing.
    assert_eq!(ready(&plan("hue 12.5")), vec!["look.hue:13°"]);
    let v = plan("hue 12 200");
    assert_eq!(count(&v, "ready"), 0);
    assert_eq!(v.get("later").unwrap().to_json(), r#"["hue 12 200"]"#);
    // Everyday phrasing.
    assert_eq!(
        ready(&plan("i'd like it dark please")),
        vec!["look.mode:Dark"]
    );
    assert_eq!(ready(&plan("text even bigger")), vec!["look.text:112%"]);
    // Apply sends what it showed: the same click twice is stale and writes nothing more.
    let shown = plan("text bigger");
    let seen = Value::Arr(
        shown
            .get("ready")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                Value::Arr(vec![
                    Value::from(r.str_of("id").unwrap()),
                    r.get("value").unwrap().clone(),
                ])
            })
            .collect(),
    );
    let mut body = json::obj([("text", Value::from("text bigger"))]);
    body.set("seen", seen);
    let body = body.to_json();
    assert_eq!(c.post("/api/wishes/apply", &body).status, 200);
    let twice = c.post("/api/wishes/apply", &body);
    assert_eq!(twice.status, 409, "{}", twice.text());
    let v = twice.json();
    assert_eq!(v.get("stale"), Some(&Value::Bool(true)));
    assert_eq!(ready(v.get("plan").unwrap()), vec!["look.text:125%"]);
    let text = c.get("/api/settings").json();
    assert_eq!(text.get("values").unwrap().str_of("look.text"), Some("112"));
    // Something that is not the list of changes shown is refused the same way.
    let odd = r#"{"text":"text bigger","seen":"yes"}"#;
    assert_eq!(c.post("/api/wishes/apply", odd).status, 409);
}

#[test]
fn wishes_and_asks_are_recorded_and_found() {
    let scratch = Scratch::new();
    let c = scratch.start();
    let w = c.post(
        "/api/wishes",
        r#"{"text":"Make the rail calmer","screen":"Home","place":"home"}"#,
    );
    assert_eq!(w.status, 200);
    let id = w.json().str_of("id").unwrap().to_string();
    let ask = c
        .post("/api/asks", r#"{"text":"What changed today?"}"#)
        .json();
    assert!(ask.str_of("note").unwrap().contains("later phase"));
    let list = c.get("/api/wishes").json();
    assert_eq!(list.get("items").unwrap().as_array().unwrap().len(), 1);
    let found = c.get("/api/search?q=rail").json();
    assert!(found.to_json().contains("Make the rail calmer"));
    let st = c.post(
        "/api/wishes/state",
        &format!(r#"{{"id":"{id}","state":"withdrawn"}}"#),
    );
    assert_eq!(st.status, 200);
    assert!(!c
        .get("/api/search?q=rail")
        .json()
        .to_json()
        .contains("calmer"));
    assert_eq!(c.post("/api/wishes", r#"{"text":"   "}"#).status, 400);
    // Wishes live outside the store, so no rollback can hide them.
    assert!(scratch
        .root
        .join("home/records/wishes")
        .join(format!("{id}.json"))
        .is_file());
}

#[test]
fn search_finds_places_and_settings_and_hides_planned_places() {
    let scratch = Scratch::new();
    let c = scratch.start();
    let r = c.get("/api/search?q=mode").json();
    let groups = r.get("groups").unwrap().as_array().unwrap();
    let settings = groups
        .iter()
        .find(|g| g.str_of("id") == Some("settings"))
        .unwrap();
    assert_eq!(
        settings.get("items").unwrap().as_array().unwrap()[0].str_of("title"),
        Some("Mode")
    );
    let r = c.get("/api/search?q=home").json().to_json();
    assert!(r.contains("zenith://home"));
    assert!(!c
        .get("/api/search?q=market")
        .json()
        .to_json()
        .contains("zenith://market"));
    assert_eq!(
        c.get("/api/search?q=").json().get("groups"),
        Some(&Value::Arr(vec![]))
    );
}

fn group_of(answer: &Value, id: &str) -> Option<Value> {
    answer
        .get("groups")?
        .as_array()?
        .iter()
        .find(|g| g.str_of("id") == Some(id))
        .cloned()
}

fn first_item(group: &Value) -> Value {
    group.get("items").unwrap().as_array().unwrap()[0].clone()
}

#[test]
fn search_forgives_typos_and_answers_maths_first() {
    let scratch = Scratch::new();
    let c = scratch.start();
    // A swapped pair still finds Mode, and the answer says these are guesses.
    let r = c.get("/api/search?q=moed").json();
    assert_eq!(r.get("near"), Some(&Value::Bool(true)), "{}", r.to_json());
    let hit = first_item(&group_of(&r, "settings").unwrap());
    assert_eq!(hit.str_of("title"), Some("Mode"));
    assert_eq!(hit.str_of("match"), Some("typo"));
    assert!(group_of(&r, "do").is_none(), "a guess never acts");
    // What matches as typed keeps the guesses out.
    let r = c.get("/api/search?q=mode").json();
    assert_eq!(r.get("near"), Some(&Value::Bool(false)));
    // Maths, percentages and units: one answer, first.
    let r = c.get("/api/search?q=18%25%20of%20240").json();
    let groups = r.get("groups").unwrap().as_array().unwrap();
    assert_eq!(groups[0].str_of("id"), Some("answer"));
    let a = first_item(&groups[0]);
    assert_eq!(a.str_of("title"), Some("43.2"));
    assert_eq!(a.get("open").unwrap().str_of("answer"), Some("43.2"));
    let r = c.get("/api/search?q=5%20km%20in%20miles").json();
    let a = first_item(&group_of(&r, "answer").unwrap());
    assert!(
        a.str_of("title").unwrap().starts_with("3.10"),
        "{}",
        a.to_json()
    );
    let r = c.get("/api/search?q=1%2F0").json();
    let a = first_item(&group_of(&r, "answer").unwrap());
    assert_eq!(a.str_of("title"), Some("No answer"));
    assert!(a.get("open").unwrap().get("answer").is_none());
    // Plain words are not maths.
    assert!(group_of(&c.get("/api/search?q=home").json(), "answer").is_none());
}

#[test]
fn search_sets_a_value_only_when_the_query_names_it() {
    let scratch = Scratch::new();
    let c = scratch.start();
    let find = |q: &str| c.get(&format!("/api/search?q={q}")).json();
    // "dark" names one setting's value: it leads, ready to set.
    let r = find("dark");
    let first = &r.get("groups").unwrap().as_array().unwrap()[0];
    assert_eq!(first.str_of("id"), Some("do"), "{}", r.to_json());
    let item = first_item(first);
    assert_eq!(item.str_of("title"), Some("Mode: Dark"));
    assert_eq!(item.str_of("detail"), Some("Now Auto"));
    assert_eq!(item.str_of("target"), Some("set:look.mode=dark"));
    let open = item.get("open").unwrap();
    assert_eq!(open.str_of("set"), Some("look.mode"));
    assert_eq!(open.str_of("value"), Some("dark"));
    // Optional words ride along; the value in use says so.
    let r = find("turn%20on%20dark%20mode");
    assert_eq!(
        first_item(&group_of(&r, "do").unwrap()).str_of("title"),
        Some("Mode: Dark")
    );
    let r = find("auto%20mode");
    assert_eq!(
        first_item(&group_of(&r, "do").unwrap()).str_of("detail"),
        Some("In use now")
    );
    // An alias wants the setting named; a value word shared with other
    // settings ("off") wants it too; mute names Sound: Off by itself.
    let title_of = |q: &str| {
        let r = find(q);
        first_item(&group_of(&r, "do").unwrap())
            .str_of("title")
            .map(String::from)
    };
    assert_eq!(title_of("night%20mode").as_deref(), Some("Mode: Dark"));
    assert_eq!(title_of("mute").as_deref(), Some("Sound: Off"));
    assert_eq!(title_of("sound%20full").as_deref(), Some("Sound: Full"));
    // The last word may be the start of the setting's name while it is typed.
    assert_eq!(title_of("dark%20mod").as_deref(), Some("Mode: Dark"));
    // No change from: the setting alone, a typo, a word start, a lone alias or
    // label, a stray word, or words that only sound like an action.
    for q in [
        "mode",
        "drak",
        "dar",
        "da",
        "night",
        "off",
        "full",
        "turn%20on",
        "mdoe",
        "info",
        "red",
        "und",
        "dark%20light",
        "dark%20xyz",
    ] {
        let r = find(q).to_json();
        assert!(!r.contains(r#""set":"#), "{q}: {r}");
        assert!(
            !r.contains(r#""action":"undo""#) && !r.contains(r#""action":"redo""#),
            "{q}: {r}"
        );
    }
    // Actions: undo says what it would take back.
    let set = c.post("/api/settings", r#"{"changes":{"look.mode":"dark"}}"#);
    assert_eq!(set.status, 200);
    let undo = first_item(&group_of(&find("undo"), "do").unwrap());
    assert_eq!(undo.str_of("title"), Some("Undo"));
    assert_eq!(
        undo.str_of("detail"),
        Some("Last change: Mode: Auto to Dark")
    );
    assert_eq!(undo.get("open").unwrap().str_of("action"), Some("undo"));
    assert!(
        group_of(&find("un"), "do").is_none(),
        "two letters never act"
    );
    // With nothing to undo, Undo says so and carries no verb.
    assert_eq!(c.post("/api/settings/undo", "{}").status, 200);
    let undo = first_item(&group_of(&find("undo"), "do").unwrap());
    assert_eq!(undo.str_of("detail"), Some("Nothing to undo now"));
    assert!(undo.get("verb").is_none());
}

#[test]
fn search_learns_picks_under_a_keyed_hash_and_forgets_them() {
    let scratch = Scratch::new();
    let c = scratch.start();
    let find = |q: &str| c.get(&format!("/api/search?q={q}")).json();
    let pick = |q: &str, t: &str| {
        c.post(
            "/api/search/picked",
            &format!(r#"{{"query":"{q}","target":"{t}"}}"#),
        )
    };
    let sound = |r: &Value| first_item(&group_of(r, "settings").unwrap());
    // A typo finds Sound as a guess; one pick lifts it but is not a shortcut yet.
    let r = find("sond");
    assert_eq!(r.get("near"), Some(&Value::Bool(true)));
    assert_eq!(sound(&r).str_of("match"), Some("typo"));
    assert_eq!(pick("sond", "setting:sound.level").status, 200);
    let r = find("sond");
    assert_eq!(
        r.get("near"),
        Some(&Value::Bool(true)),
        "one pick is not a shortcut"
    );
    assert_eq!(sound(&r).get("learned").and_then(Value::as_f64), Some(1.0));
    // Two picks (any case and spacing) make a shortcut: found as typed now.
    let learned = pick("Sond ", "setting:sound.level").json();
    assert_eq!(learned.get("queries").and_then(Value::as_f64), Some(1.0));
    assert_eq!(learned.get("shortcuts").and_then(Value::as_f64), Some(1.0));
    let r = find("SOND");
    assert_eq!(r.get("near"), Some(&Value::Bool(false)));
    assert_eq!(sound(&r).str_of("title"), Some("Sound"));
    assert_eq!(sound(&r).str_of("match"), Some("exact"));
    assert_eq!(sound(&r).get("learned").and_then(Value::as_f64), Some(2.0));
    let file = fs::read_to_string(scratch.root.join("home/learned/search.json")).unwrap();
    assert!(
        !file.to_lowercase().contains("sond"),
        "no query text on disk"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &str| {
            fs::metadata(scratch.root.join(p))
                .unwrap()
                .permissions()
                .mode()
                & 0o777
        };
        assert_eq!(mode("home/learned/search.json"), 0o600);
        assert_eq!(mode("home/learned"), 0o700);
    }
    assert_eq!(pick("", "setting:sound.level").status, 400);
    // Only a real result of the text can be learnt: no planted shortcuts.
    assert_eq!(pick("hello", "set:sound.level=full").status, 400);
    assert_eq!(pick("sond", "action:undo").status, 400);
    // Forget: gone from search and from the disk.
    let gone = c.post("/api/search/forget", "{}").json();
    assert_eq!(gone.get("queries").and_then(Value::as_f64), Some(0.0));
    assert!(!scratch.root.join("home/learned/search.json").exists());
    assert!(sound(&find("sond")).get("learned").is_none());
    // Learning off: picks are not kept.
    let off = c.post("/api/settings", r#"{"changes":{"search.learn":false}}"#);
    assert_eq!(off.status, 200, "{}", off.text());
    pick("sond", "setting:sound.level");
    let again = pick("sond", "setting:sound.level").json();
    assert_eq!(again.get("learning"), Some(&Value::Bool(false)));
    assert_eq!(again.get("queries").and_then(Value::as_f64), Some(0.0));
    assert_eq!(
        c.get("/api/search/learned").json().get("learning"),
        Some(&Value::Bool(false))
    );
}

#[test]
fn a_passcode_locks_zenith_and_only_the_lock_screen_is_answered() {
    let scratch = Scratch::new();
    let c = scratch.start();
    let signin = |c: &Client| c.get("/api/signin").json();
    // Ask offers Lock Zenith for "lock", never for a word it only shares.
    let titles = |q: &str| -> Vec<String> {
        let r = c.get(&format!("/api/search?q={q}")).json();
        r.get("groups")
            .and_then(Value::as_array)
            .unwrap_or(&[])
            .iter()
            .flat_map(|g| {
                g.get("items")
                    .and_then(Value::as_array)
                    .map(<[Value]>::to_vec)
                    .unwrap_or_default()
            })
            .filter_map(|i| i.str_of("title").map(str::to_string))
            .collect()
    };
    assert!(
        titles("lock").contains(&"Lock Zenith".to_string()),
        "{:?}",
        titles("lock")
    );
    assert!(!titles("zenith").contains(&"Lock Zenith".to_string()));
    assert!(titles("passcode").contains(&"Sign-in and passcode".to_string()));
    // No passcode: nothing can lock, and the answer says what to do.
    let s = signin(&c);
    assert_eq!(s.get("passcode"), Some(&Value::Bool(false)));
    assert_eq!(s.get("locked"), Some(&Value::Bool(false)));
    let r = c.post("/api/signin/lock", "{}");
    assert_eq!(r.status, 409, "{}", r.text());
    assert!(r
        .json()
        .str_of("error")
        .unwrap()
        .contains("Set one in Sign-in"));
    // Weak passcodes are refused with a reason; a good one is kept only as a hash.
    for weak in ["12", "1234", "0000", "1212", "password"] {
        let r = c.post("/api/signin/set", &format!(r#"{{"passcode":"{weak}"}}"#));
        assert_eq!(r.status, 400, "{weak}: {}", r.text());
    }
    let r = c.post("/api/signin/set", r#"{"passcode":"tulip 42"}"#);
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(r.head.contains("Cache-Control: no-store"));
    let file = fs::read_to_string(scratch.root.join("home/signin/signin.json")).unwrap();
    assert!(!file.contains("tulip"));
    assert_eq!(
        c.get("/api/health").json().get("passcode"),
        Some(&Value::Bool(true))
    );
    // Changing it needs the current one.
    assert_eq!(
        c.post("/api/signin/set", r#"{"passcode":"daisy 77"}"#)
            .status,
        400
    );
    let long = format!(r#"{{"passcode":"{}"}}"#, "x".repeat(5000));
    assert_eq!(c.post("/api/signin/unlock", &long).status, 413);
    // Health names its notices while unlocked, and is never cached.
    let h = c.get("/api/health");
    assert!(h.json().get("notices").is_some());
    assert!(h
        .head
        .to_ascii_lowercase()
        .contains("cache-control: no-store"));
    // What the recovery page last said does not stay for whoever comes to the lock.
    assert_eq!(c.form("/recovery/repair", "").status, 303);
    // Lock: locking again changes nothing, not even when.
    let r = c.post("/api/signin/lock", "{}");
    assert_eq!(r.status, 200, "{}", r.text());
    let at = r.json().get("lockedAt").and_then(Value::as_f64);
    assert!(at.is_some());
    let again = c.post("/api/signin/lock", "{}").json();
    assert_eq!(again.get("lockedAt").and_then(Value::as_f64), at);
    assert_eq!(again.str_of("lockReason"), Some("manual"));
    // The lock screen's needs are answered ...
    for p in [
        "/api/health",
        "/api/session",
        "/api/signin",
        "/recovery",
        "/ui/zenith-shell/index.html",
        "/pair",
    ] {
        assert_eq!(c.get(p).status, 200, "{p}");
    }
    assert_eq!(c.get("/").status, 302);
    let h = c.get("/api/health");
    assert_eq!(h.json().get("locked"), Some(&Value::Bool(true)));
    assert!(
        h.json().get("notices").is_none(),
        "notices name files and settings"
    );
    assert_eq!(
        h.json().str_of("home"),
        Some(signin::home_id(&scratch.root.join("home")).as_str())
    );
    // ... with the look, and nothing else of the settings.
    let look = signin(&c).get("look").cloned().unwrap();
    assert_eq!(look.str_of("look.mode"), Some("auto"));
    assert!(look
        .as_object()
        .unwrap()
        .iter()
        .all(|(k, _)| k.starts_with("look.")));
    // Everything else is refused, reads and changes alike.
    for p in [
        "/api/settings",
        "/api/settings/registry",
        "/api/search?q=sound",
        "/api/search/learned",
        "/api/wishes",
        "/api/asks",
        "/api/music",
        "/api/music/play/0",
        "/api/forge/apps",
        "/api/devices",
        "/api/notices",
        "/api/units",
    ] {
        let r = c.get(p);
        assert_eq!(r.status, 423, "{p}");
        assert_eq!(r.json().get("locked"), Some(&Value::Bool(true)), "{p}");
    }
    for (p, body) in [
        ("/api/settings", r#"{"changes":{"look.mode":"dark"}}"#),
        ("/api/settings/undo", "{}"),
        ("/api/wishes", r#"{"text":"a wish"}"#),
        (
            "/api/search/picked",
            r#"{"query":"sond","target":"setting:sound.level"}"#,
        ),
        ("/api/search/forget", "{}"),
        ("/api/devices/code", "{}"),
        ("/api/forge/start", r#"{"name":"x"}"#),
        (
            "/api/signin/set",
            r#"{"passcode":"daisy 77","current":"tulip 42"}"#,
        ),
        ("/api/signin/clear", r#"{"current":"tulip 42"}"#),
    ] {
        assert_eq!(c.post(p, body).status, 423, "{p}");
    }
    assert_eq!(c.form("/recovery/repair", "").status, 423);
    // The plain page shows only the unlock form.
    let page = c.get("/recovery").text();
    assert!(page.contains("<h1>Zenith is locked</h1>"), "{page}");
    assert!(page.contains("action=\"/recovery/unlock\""));
    assert!(page.contains(&format!("name=\"token\" value=\"{}\"", c.token)));
    assert!(!page.contains("Zenith recovery</h1>") && !page.contains("<script"));
    assert!(
        !page.contains("card msg"),
        "the repair's message went with the lock: {page}"
    );
    let long = format!("passcode={}", "x".repeat(5000));
    assert_eq!(c.form("/recovery/unlock", &long).status, 413);
    // A wrong passcode is told plainly; the right one opens everything again.
    let r = c.post("/api/signin/unlock", r#"{"passcode":"tulip 4"}"#);
    assert_eq!(r.status, 401);
    assert_eq!(
        r.json().str_of("error"),
        Some("That passcode is not right.")
    );
    assert_eq!(
        c.post("/api/signin/unlock", r#"{"passcode":""}"#).status,
        400
    );
    let r = c.post("/api/signin/unlock", r#"{"passcode":"tulip 42"}"#);
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json().get("fails").and_then(Value::as_f64), Some(0.0));
    assert_eq!(c.get("/api/wishes").status, 200);
    assert_eq!(c.get("/api/settings").status, 200);
    // The no-script form unlocks too, and always answers with a redirect.
    assert_eq!(c.post("/api/signin/lock", "{}").status, 200);
    let wrong = c.form("/recovery/unlock", "passcode=nope");
    assert_eq!(wrong.status, 303);
    assert!(c
        .get("/recovery")
        .text()
        .contains("That passcode is not right."));
    let right = c.form("/recovery/unlock", "passcode=tulip+42");
    assert_eq!(right.status, 303);
    let page = c.get("/recovery").text();
    assert!(page.contains("Zenith is unlocked."), "{page}");
    assert!(page.contains("Zenith recovery</h1>"));
    // Change, then remove: each needs the current passcode.
    assert_eq!(
        c.post(
            "/api/signin/set",
            r#"{"passcode":"daisy 77","current":"tulip 42"}"#
        )
        .status,
        200
    );
    assert_eq!(
        c.post("/api/signin/clear", r#"{"current":"tulip 42"}"#)
            .status,
        401
    );
    assert_eq!(
        c.post("/api/signin/clear", r#"{"current":"daisy 77"}"#)
            .status,
        200
    );
    assert_eq!(signin(&c).get("passcode"), Some(&Value::Bool(false)));
}

#[test]
fn wrong_passcodes_earn_a_wait_that_a_restart_keeps_and_the_terminal_resets() {
    let scratch = Scratch::new();
    let c = scratch.start();
    assert_eq!(
        c.post("/api/signin/set", r#"{"passcode":"tulip 42"}"#)
            .status,
        200
    );
    assert_eq!(c.post("/api/signin/lock", "{}").status, 200);
    for n in 1..=4 {
        let r = c.post("/api/signin/unlock", r#"{"passcode":"wrong"}"#);
        assert_eq!(r.status, 401, "try {n}");
        assert!(!r.head.contains("Retry-After"), "try {n}");
    }
    let r = c.post("/api/signin/unlock", r#"{"passcode":"wrong"}"#);
    assert_eq!(r.status, 401);
    assert!(r.head.contains("Retry-After: 15"), "{}", r.head);
    assert_eq!(
        r.json().str_of("error"),
        Some("That passcode is not right. Try again in 15 seconds.")
    );
    // The plain page says the wait once, with no form that would only be refused.
    let page = c.get("/recovery").text();
    assert!(
        page.contains(
            "Too many wrong tries. This page reloads in 15 seconds, then you can try again."
        ),
        "{page}"
    );
    assert!(page.contains("<meta http-equiv=\"refresh\" content=\"16\">"));
    assert!(!page.contains("action=\"/recovery/unlock\""));
    // While the wait runs even the right passcode is refused, unchecked.
    assert_eq!(
        c.post("/api/signin/unlock", r#"{"passcode":"tulip 42"}"#)
            .status,
        429
    );
    // A restart keeps the lock, the count and the wait.
    let c2 = scratch.start();
    let s = c2.get("/api/signin").json();
    assert_eq!(s.get("locked"), Some(&Value::Bool(true)));
    assert_eq!(s.get("fails").and_then(Value::as_f64), Some(5.0));
    let left = s.get("waitSeconds").and_then(Value::as_f64).unwrap();
    assert!(left > 0.0 && left <= 15.0, "{left}");
    assert_eq!(c2.get("/api/wishes").status, 423);
    assert_eq!(
        c2.post("/api/signin/unlock", r#"{"passcode":"tulip 42"}"#)
            .status,
        429
    );
    // The terminal reset: refused to any page, to anyone without the token, and to
    // anyone without the key this zenithd wrote into its home.
    assert_eq!(c2.post("/api/signin/reset", "{}").status, 403);
    assert_eq!(c2.post_with("/api/signin/reset", "{}", "").status, 403);
    let token_only = format!("X-Zenith-Token: {}\r\n", c2.token);
    assert_eq!(
        c2.post_with("/api/signin/reset", "{}", &token_only).status,
        403
    );
    let wrong_key = format!("{token_only}X-Zenith-Reset: {}\r\n", "0".repeat(64));
    assert_eq!(
        c2.post_with("/api/signin/reset", "{}", &wrong_key).status,
        403
    );
    let terminal = format!("{token_only}X-Zenith-Reset: {}\r\n", reset_key(&scratch));
    let from_a_page = format!(
        "{terminal}Origin: http://127.0.0.1:{}\r\nSec-Fetch-Site: same-origin\r\n",
        c2.port
    );
    assert_eq!(
        c2.post_with("/api/signin/reset", "{}", &from_a_page).status,
        403
    );
    assert!(c2.get("/api/signin").json().get("locked") == Some(&Value::Bool(true)));
    let r = c2.post_with("/api/signin/reset", "{}", &terminal);
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(r
        .json()
        .str_of("said")
        .unwrap()
        .contains("Zenith is unlocked"));
    assert_eq!(c2.get("/api/wishes").status, 200);
    assert_eq!(
        c2.get("/api/signin").json().get("passcode"),
        Some(&Value::Bool(false))
    );
    // A damaged sign-in file keeps a restarted Zenith locked until that reset.
    fs::write(scratch.root.join("home/signin/signin.json"), "{not json").unwrap();
    let c3 = scratch.start();
    let s = c3.get("/api/signin").json();
    assert_eq!(s.get("locked"), Some(&Value::Bool(true)));
    assert!(s
        .str_of("damaged")
        .unwrap()
        .contains("zenithd signin-reset"));
    let page = c3.get("/recovery").text();
    assert!(page.contains("zenithd signin-reset") && !page.contains("name=\"passcode\""));
    assert_eq!(
        c3.post("/api/signin/unlock", r#"{"passcode":"tulip 42"}"#)
            .status,
        423
    );
    let terminal = format!(
        "X-Zenith-Token: {}\r\nX-Zenith-Reset: {}\r\n",
        c3.token,
        reset_key(&scratch)
    );
    let r = c3.post_with("/api/signin/reset", "{}", &terminal);
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(r.json().str_of("said").unwrap().contains("kept as"));
    assert_eq!(c3.get("/api/settings").status, 200);
}

#[test]
fn bad_requests_get_plain_errors() {
    let scratch = Scratch::new();
    let c = scratch.start();
    let big = format!(
        "POST /api/settings HTTP/1.1\r\nHost: {}\r\nContent-Length: {}\r\n\r\n",
        c.host(),
        crate::http::MAX_BODY + 1
    );
    assert_eq!(c.raw(big.as_bytes()).status, 413);
    let not_json = c.post_with(
        "/api/settings",
        "x",
        &format!("X-Zenith-Token: {}\r\n", c.token),
    );
    assert_eq!(not_json.status, 400);
    assert_eq!(c.get("/api/nothing").status, 404);
    let put = c.raw(format!("PUT /api/settings HTTP/1.1\r\nHost: {}\r\n\r\n", c.host()).as_bytes());
    assert_eq!(put.status, 405);
}

#[test]
fn music_plays_only_at_full_and_only_files_in_its_folders() {
    let scratch = Scratch::new();
    let music = scratch.root.join("music");
    fs::create_dir_all(music.join("album")).unwrap();
    fs::write(music.join("album/one.mp3"), "0123456789").unwrap();
    fs::write(music.join("notes.txt"), "not sound").unwrap();
    let c = scratch.start();
    let body = r#"{"changes":{"music.folders":["~/music","~/gone"]}}"#;
    assert_eq!(c.post("/api/settings", body).status, 200);
    let other = c.get_with("/api/music", "Sec-Fetch-Site: same-site\r\n");
    assert_eq!(other.status, 403, "another local page may not read it");
    let own = c.get_with("/api/music", "Sec-Fetch-Site: same-origin\r\n");
    assert_eq!(own.status, 200);
    let list = c.get("/api/music").json();
    assert_eq!(list.get("plays"), Some(&Value::Bool(false)));
    let tracks = list.get("tracks").unwrap().as_array().unwrap().to_vec();
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].str_of("rel"), Some("album/one.mp3"));
    let folders = list.get("folders").unwrap().to_json();
    assert!(folders.contains("it is not there"), "{folders}");
    let id = tracks[0].str_of("id").unwrap().to_string();
    let play = format!("/api/music/play/{id}");
    assert_eq!(c.get(&play).status, 403, "sound is off");
    c.post("/api/settings", r#"{"changes":{"sound.level":"touches"}}"#);
    assert_eq!(c.get(&play).status, 403, "touches does not play music");
    c.post("/api/settings", r#"{"changes":{"sound.level":"full"}}"#);
    let r = c.get(&play);
    assert_eq!(r.status, 200);
    assert_eq!(r.body, b"0123456789");
    assert!(r.head.contains("Content-Type: audio/mpeg"), "{}", r.head);
    let r = c.get_with(&play, "Range: bytes=2-4\r\n");
    assert_eq!((r.status, r.body.as_slice()), (206, &b"234"[..]));
    assert_eq!(c.get("/api/music/play/0000000000000000").status, 404);
    assert_eq!(c.get("/api/music/play/../../secret.txt").status, 404);
    let found = c.get("/api/search?q=one").json().to_json();
    assert!(found.contains(&id), "{found}");
    fs::remove_file(music.join("album/one.mp3")).unwrap();
    assert_eq!(c.get(&play).status, 404, "a file gone since the listing");
}

#[test]
fn forge_apps_are_listed_and_started_only_through_forge() {
    let _turn = forge_turn();
    let scratch = Scratch::new();
    let up = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let up_port = up.local_addr().unwrap().port();
    let down_port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let w = |rel: &str, text: String| {
        let p = scratch.root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    };
    w(
        "forge/apps/notes/forge_app.json",
        format!(
            r#"{{"name":"notes","label":"Notes","tagline":"Plain notes","port":{up_port},"frame":true}}"#
        ),
    );
    w(
        "store-apps/drawio/forge_app.json",
        format!(r#"{{"name":"drawio","label":"Draw.io","port":{down_port}}}"#),
    );
    let c = scratch.start();
    let r = c.get("/api/forge/apps").json();
    assert_eq!(r.str_of("forge"), Some("not open"));
    let apps = r.get("apps").unwrap().as_array().unwrap().to_vec();
    let state = |name: &str| {
        apps.iter()
            .find(|a| a.str_of("name") == Some(name))
            .and_then(|a| a.str_of("state").map(String::from))
    };
    assert_eq!(state("notes").as_deref(), Some("running"));
    assert_eq!(state("drawio").as_deref(), Some("stopped"));
    let start = r#"{"name":"drawio"}"#;
    assert_eq!(
        c.post_with("/api/forge/start", start, "").status,
        403,
        "no token"
    );
    let r = c.post("/api/forge/start", start);
    assert_eq!(r.status, 503);
    assert!(r.text().contains("Forge is not open"), "{}", r.text());
    assert_eq!(c.post("/api/forge/start", r#"{"name":"nope"}"#).status, 404);
    #[cfg(unix)]
    {
        let sock = std::os::unix::net::UnixListener::bind(scratch.root.join("forge.sock")).unwrap();
        let forge = std::thread::spawn(move || {
            let mut heard = Vec::new();
            for _ in 0..2 {
                let (mut s, _) = sock.accept().unwrap();
                let mut buf = [0u8; 64];
                let n = s.read(&mut buf).unwrap();
                heard.push(String::from_utf8_lossy(&buf[..n]).to_string());
                s.write_all(b"ok\n").unwrap();
            }
            heard
        });
        let r = c.post("/api/forge/start", start);
        assert_eq!(r.status, 200, "{}", r.text());
        assert!(r.text().contains("Forge is opening Draw.io"));
        w(
            "forge/hub/status.json",
            r#"{"drawio":{"available":true,"asleep":true}}"#.to_string(),
        );
        let r = c.get("/api/forge/apps").json();
        assert_eq!(r.str_of("forge"), Some("open"));
        let txt = r.to_json();
        assert!(txt.contains(r#""state":"asleep""#), "{txt}");
        assert!(
            txt.contains(r#""state":"unknown""#),
            "with Forge open, an app its status leaves out is not probed: {txt}"
        );
        assert_eq!(forge.join().unwrap(), ["open drawio\n", "open\n"]);
    }
    let found = c.get("/api/search?q=plain").json().to_json();
    assert!(found.contains(r#""app":"notes""#), "{found}");
    drop(up);
}

#[test]
fn a_music_listing_or_forge_reading_never_replaces_a_newer_one() {
    let scratch = Scratch::new();
    for (dir, file) in [("old", "a.mp3"), ("new", "b.mp3")] {
        fs::create_dir_all(scratch.root.join(dir)).unwrap();
        fs::write(scratch.root.join(dir).join(file), "0123").unwrap();
    }
    let folders = |f: &str| {
        vec![(
            "music.folders".to_string(),
            Value::Arr(vec![Value::from(f)]),
        )]
    };
    let mut core = Core::open(scratch.config());
    core.set_settings(&folders("~/old")).unwrap();
    // A listing of ~/old is made outside the lock; the setting moves on.
    let job = core.music_job();
    let listing = job.run();
    core.set_settings(&folders("~/new")).unwrap();
    assert!(!core.store_music(&job.folders, listing), "a stale listing");
    assert!(!core.music.listed, "nothing was kept");
    let job = core.music_job_if_stale().expect("~/new is not listed yet");
    let listing = job.run();
    assert!(core.store_music(&job.folders, listing));
    assert_eq!(core.music.from, ["~/new"]);
    assert_eq!(core.music.tracks.len(), 1);
    assert!(core.music_job_if_stale().is_none(), "fresh now");
    // A Forge reading that began earlier never covers one that began later.
    let early = core.forge_job_now();
    std::thread::sleep(std::time::Duration::from_millis(2));
    let late = core.forge_job_now();
    assert!(core.store_forge(&late, late.run()));
    assert!(!core.store_forge(&early, early.run()));
    assert!(
        core.forge_job(false).is_none(),
        "the later reading is fresh"
    );
}

#[test]
fn music_forge_and_settings_answer_side_by_side() {
    let _turn = forge_turn();
    let scratch = Scratch::new();
    let music = scratch.root.join("music");
    fs::create_dir_all(&music).unwrap();
    for i in 0..40 {
        fs::write(music.join(format!("track {i}.mp3")), "0123").unwrap();
    }
    let c = scratch.start();
    let body = r#"{"changes":{"music.folders":["~/music"]}}"#;
    assert_eq!(c.post("/api/settings", body).status, 200);
    let paths = [
        "/api/music",
        "/api/forge/apps",
        "/api/settings",
        "/api/search?q=track",
        "/api/health",
    ];
    let workers: Vec<_> = paths
        .iter()
        .flat_map(|p| std::iter::repeat_n(*p, 3))
        .map(|path| {
            let c = Client {
                port: c.port,
                token: c.token.clone(),
            };
            std::thread::spawn(move || {
                (0..4)
                    .map(|_| (path, c.get(path).status))
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    // A settings change in the middle of the listings.
    let other = r#"{"changes":{"music.folders":["~/music","~/elsewhere"]}}"#;
    assert_eq!(c.post("/api/settings", other).status, 200);
    for w in workers {
        for (path, status) in w.join().unwrap() {
            assert_eq!(status, 200, "{path}");
        }
    }
    let list = c.get("/api/music").json();
    assert_eq!(list.get("tracks").unwrap().as_array().unwrap().len(), 40);
    let from = list.get("folders").unwrap().to_json();
    assert!(from.contains("elsewhere"), "the newer folders: {from}");
}

const FORM: &str = "application/x-www-form-urlencoded";
const JSON: &str = "application/json";

#[test]
fn paired_devices_reach_zenith_and_only_what_they_may() {
    let scratch = Scratch::new();
    let server = std::sync::Arc::new(Server::bind(scratch.config()).unwrap());
    let c = Client {
        port: server.port(),
        token: server.token(),
    };
    let running = std::sync::Arc::clone(&server);
    std::thread::spawn(move || running.run());

    // 1. Reach is off by default: no port, nothing listed.
    assert!(server.reach_port().is_none());
    let d = c.get("/api/devices").json();
    assert_eq!(d.get("reach"), Some(&Value::Bool(false)));
    assert_eq!(d.get("reachPort"), Some(&Value::Null));

    // 2. Turning it on opens the reach port before the answer comes back.
    let on = c.post("/api/settings", r#"{"changes":{"reach.lan":true}}"#);
    assert_eq!(on.status, 200, "{}", on.text());
    let rport = server.reach_port().expect("reach opens");
    assert_ne!(rport, c.port);
    let d = c.get("/api/devices").json();
    assert_eq!(d.get("reach"), Some(&Value::Bool(true)));
    assert_eq!(d.get("reachWanted"), Some(&Value::Bool(true)));
    assert_eq!(d.get("reachError"), Some(&Value::Null));
    let r = Client {
        port: rport,
        token: String::new(),
    };
    let host = format!("192.168.1.50:{rport}");
    let get = |path: &str, extra: &str| {
        r.raw(format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{extra}\r\n").as_bytes())
    };
    let post = |path: &str, ct: &str, body: &str, extra: &str| {
        r.raw(
            format!(
                "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\n\
Sec-Fetch-Site: same-origin\r\nContent-Type: {ct}\r\nContent-Length: {}\r\n{extra}\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
    };

    // 3. Not paired: pages go to /pair, the API says 401, other names are refused.
    let ui = get("/ui/zenith-shell/", "");
    assert_eq!(ui.status, 303);
    assert!(ui.head.contains("Location: /pair"));
    let api = get("/api/settings", "");
    assert_eq!(api.status, 401);
    assert_eq!(
        api.json().str_of("error"),
        Some("This device is not paired with Zenith")
    );
    let evil =
        r.raw(format!("GET /api/health HTTP/1.1\r\nHost: evil.example:{rport}\r\n\r\n").as_bytes());
    assert_eq!(evil.status, 400);
    let public =
        r.raw(format!("GET /api/health HTTP/1.1\r\nHost: 8.8.8.8:{rport}\r\n\r\n").as_bytes());
    assert_eq!(
        public.status, 400,
        "a public address this machine lacks is refused"
    );
    let health = get("/api/health", "");
    assert_eq!(health.status, 200);
    assert!(
        health.json().get("notices").is_none(),
        "other devices see no notices"
    );
    let page = get("/pair?code=123456", "");
    assert_eq!(page.status, 200);
    assert!(page.text().contains("Pair with Zenith"));
    assert!(page.text().contains("value=\"123 456\""));
    assert_eq!(
        c.get("/pair").status,
        200,
        "the pair page shows locally too"
    );
    assert_eq!(
        c.raw(
            format!(
                "POST /pair HTTP/1.1\r\nHost: {0}\r\nOrigin: http://{0}\r\nContent-Type: {FORM}\r\n\
Content-Length: 4\r\n\r\ncode",
                c.host()
            )
            .as_bytes()
        )
        .status,
        403,
        "this machine does not pair itself"
    );
    let no_origin = r.raw(
        format!("POST /pair HTTP/1.1\r\nHost: {host}\r\nContent-Type: {FORM}\r\nContent-Length: 4\r\n\r\ncode")
            .as_bytes(),
    );
    assert_eq!(no_origin.status, 403);

    // 4. Five wrong codes are refused; the sixth try waits for the minute.
    for _ in 0..5 {
        let wrong = post("/pair", FORM, "code=000000&device_name=Pixel", "");
        assert_eq!(wrong.status, 400);
        assert!(wrong.text().contains("That code does not match."));
    }
    let limited = post("/pair", FORM, "code=000000&device_name=Pixel", "");
    assert_eq!(limited.status, 429);
    assert!(limited.text().contains("Too many attempts."));

    // 5. A fresh code from this machine pairs; only the credential's hash is kept.
    let fresh = c.post("/api/devices/code", "{}");
    assert_eq!(fresh.status, 200, "{}", fresh.text());
    let code = fresh
        .json()
        .get("pairing")
        .and_then(|p| p.str_of("code"))
        .unwrap()
        .to_string();
    let paired = post(
        "/pair",
        FORM,
        &format!("code={}+{}&device_name=Pixel", &code[..3], &code[3..]),
        "",
    );
    assert_eq!(paired.status, 303, "{}", paired.text());
    assert!(paired.head.contains("Location: /\r\n"));
    let set = paired
        .head
        .lines()
        .find(|l| l.starts_with("Set-Cookie: Zenith-Device="))
        .expect("a device cookie")
        .to_string();
    assert!(set.contains("; HttpOnly") && set.contains("; SameSite=Strict"));
    let token = set["Set-Cookie: Zenith-Device=".len()..]
        .split(';')
        .next()
        .unwrap()
        .to_string();
    assert_eq!(token.len(), 64);
    let file = fs::read_to_string(scratch.root.join("home/records/devices.json")).unwrap();
    assert!(file.contains("Pixel"));
    assert!(
        !file.contains(&token),
        "the raw credential is never written"
    );
    let again = post("/pair", FORM, &format!("code={code}&device_name=Other"), "");
    assert_eq!(again.status, 400, "a code works once");

    // 6. Paired: the shell and its API work; this machine's own powers do not.
    let cookie = format!("Cookie: Zenith-Device={token}\r\n");
    assert_eq!(get("/ui/zenith-shell/", &cookie).status, 200);
    let session = get("/api/session", &cookie);
    assert_eq!(session.status, 200);
    let zt = session.json().str_of("token").unwrap().to_string();
    assert_eq!(session.json().get("remote"), Some(&Value::Bool(true)));
    assert_eq!(
        c.get("/api/session").json().get("remote"),
        Some(&Value::Bool(false))
    );
    // A stale cookie of the same name in front of the good one does not shut it out.
    let shadowed = format!("Cookie: Zenith-Device=stale; Zenith-Device={token}\r\n");
    assert_eq!(get("/api/settings", &shadowed).status, 200);
    assert_eq!(
        get("/api/settings", "Cookie: Zenith-Device=stale\r\n").status,
        401
    );
    assert_eq!(get("/api/settings", &cookie).status, 200);
    let mine = format!("{cookie}X-Zenith-Token: {zt}\r\n");
    let dark = post(
        "/api/settings",
        JSON,
        r#"{"changes":{"look.mode":"dark"}}"#,
        &mine,
    );
    assert_eq!(dark.status, 200, "{}", dark.text());
    assert_eq!(c.mode(), "dark");
    assert_eq!(get("/recovery", &cookie).status, 403);
    for path in ["/api/devices/code", "/api/forge/start"] {
        assert_eq!(
            post(path, JSON, r#"{"name":"x"}"#, &mine).status,
            403,
            "{path}"
        );
    }
    for change in [
        r#"{"changes":{"music.folders":["/"]}}"#,
        r#"{"changes":{"reach.lan":false}}"#,
    ] {
        let refused = post("/api/settings", JSON, change, &mine);
        assert_eq!(refused.status, 403, "{change}");
        assert_eq!(
            refused.json().str_of("error"),
            Some("That setting can only be changed on the main machine")
        );
    }
    // Search on a paired device: no learning there, no path to this machine's files.
    for path in ["/api/search/picked", "/api/search/forget"] {
        let body = r#"{"query":"mode","target":"setting:look.mode"}"#;
        assert_eq!(post(path, JSON, body, &mine).status, 403, "{path}");
    }
    let learned = get("/api/search/learned", &cookie).json();
    assert_eq!(learned.get("file"), Some(&Value::Null));
    let found = get("/api/search?q=reach%20on", &cookie).text();
    assert!(!found.contains(r#""set":"reach.lan""#), "{found}");
    let listed = get("/api/devices", &cookie).json();
    assert_eq!(listed.get("pairing"), Some(&Value::Null));
    assert_eq!(listed.get("remote"), Some(&Value::Bool(true)));
    // Undo from the phone takes back its own change, but not turning reach on.
    assert_eq!(post("/api/settings/undo", JSON, "{}", &mine).status, 200);
    assert_eq!(c.mode(), "auto");
    assert_eq!(post("/api/settings/undo", JSON, "{}", &mine).status, 403);
    assert!(server.reach_port().is_some());

    // 6b. While this machine is locked the phone sees that, and nothing private.
    let unpaired_health = get("/api/health", "").json();
    assert!(
        unpaired_health.get("locked").is_none(),
        "only paired devices learn of the lock"
    );
    assert_eq!(
        get("/api/health", &cookie).json().get("locked"),
        Some(&Value::Bool(false))
    );
    assert_eq!(get("/api/signin", &cookie).status, 403);
    assert!(get("/api/health", &cookie)
        .head
        .to_ascii_lowercase()
        .contains("cache-control: no-store"));
    assert_eq!(
        c.post("/api/signin/set", r#"{"passcode":"tulip 42"}"#)
            .status,
        200
    );
    let waiting_code = c
        .post("/api/devices/code", "{}")
        .json()
        .get("pairing")
        .and_then(|p| p.str_of("code"))
        .unwrap()
        .to_string();
    assert_eq!(c.post("/api/signin/lock", "{}").status, 200);
    assert_eq!(
        get("/api/health", &cookie).json().get("locked"),
        Some(&Value::Bool(true))
    );
    for path in [
        "/api/settings",
        "/api/wishes",
        "/api/search?q=dark",
        "/api/devices",
    ] {
        assert_eq!(get(path, &cookie).status, 423, "{path}");
    }
    assert_eq!(
        post(
            "/api/settings",
            JSON,
            r#"{"changes":{"look.mode":"dark"}}"#,
            &mine
        )
        .status,
        423
    );
    // It can never unlock, and nothing pairs while locked.
    let tries = post(
        "/api/signin/unlock",
        JSON,
        r#"{"passcode":"tulip 42"}"#,
        &mine,
    );
    assert_eq!(tries.status, 403);
    assert!(c.get("/api/signin").json().get("locked") == Some(&Value::Bool(true)));
    // A wrong code fails as it always does, without a word of the lock ...
    let wrong_code = if waiting_code == "123456" {
        "654321"
    } else {
        "123456"
    };
    let pair = post(
        "/pair",
        FORM,
        &format!("code={wrong_code}&device_name=x"),
        "",
    );
    assert_eq!(pair.status, 400);
    assert!(!pair.text().contains("locked"), "{}", pair.text());
    // ... and the right one hears why, pairs nothing and is not used up.
    let pair = post(
        "/pair",
        FORM,
        &format!("code={waiting_code}&device_name=x"),
        "",
    );
    assert_eq!(pair.status, 423);
    assert!(pair.text().contains("Zenith is locked on the main machine"));
    assert!(!pair.head.contains("Set-Cookie"));
    assert_eq!(
        c.post("/api/signin/unlock", r#"{"passcode":"tulip 42"}"#)
            .status,
        200
    );
    assert_eq!(get("/api/wishes", &cookie).status, 200);
    assert_eq!(
        c.get("/api/devices")
            .json()
            .get("pairing")
            .and_then(|p| p.str_of("code")),
        Some(waiting_code.as_str()),
        "the code tried while locked is still there"
    );
    assert_eq!(
        c.post("/api/signin/clear", r#"{"current":"tulip 42"}"#)
            .status,
        200
    );

    // 7. Revoking on this machine shuts the device out at once.
    let devices = c.get("/api/devices").json();
    let list = devices.get("devices").and_then(Value::as_array).unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0].get("token_sha256").is_none());
    let id = list[0].str_of("id").unwrap().to_string();
    let revoked = c.post("/api/devices/revoke", &format!(r#"{{"id":"{id}"}}"#));
    assert_eq!(revoked.status, 200);
    assert_eq!(
        revoked
            .json()
            .get("devices")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(0)
    );
    assert_eq!(get("/api/settings", &cookie).status, 401);

    // 8. Undo on this machine turns reach off and closes its port; redo opens it again.
    let undo = c.post("/api/settings/undo", "{}");
    assert_eq!(undo.status, 200, "{}", undo.text());
    assert!(server.reach_port().is_none());
    assert!(TcpStream::connect(("127.0.0.1", rport)).is_err());
    assert_eq!(c.post("/api/settings/redo", "{}").status, 200);
    assert!(server.reach_port().is_some());
}

#[test]
fn reach_says_so_when_its_port_cannot_open() {
    let scratch = Scratch::new();
    let taken = std::net::TcpListener::bind(("0.0.0.0", 0)).unwrap();
    let mut config = scratch.config();
    config.reach_port = taken.local_addr().unwrap().port();
    let server = Server::bind(config).unwrap();
    let c = Client {
        port: server.port(),
        token: server.token(),
    };
    std::thread::spawn(move || server.run());
    let on = c.post("/api/settings", r#"{"changes":{"reach.lan":true}}"#);
    assert_eq!(on.status, 200, "{}", on.text());
    let d = c.get("/api/devices").json();
    assert_eq!(
        d.get("reach"),
        Some(&Value::Bool(false)),
        "not open, not on"
    );
    assert_eq!(d.get("reachWanted"), Some(&Value::Bool(true)));
    assert!(d
        .str_of("reachError")
        .is_some_and(|e| e.contains("could not open port")));
    let off = c.post("/api/settings", r#"{"changes":{"reach.lan":false}}"#);
    assert_eq!(off.status, 200);
    assert_eq!(
        c.get("/api/devices").json().get("reachError"),
        Some(&Value::Null)
    );
    drop(taken);
}

/// Posts typing in batches of 64 events, as the shell does; the answers.
fn send_typing(c: &Client, seq: &mut u64, events: Vec<Value>) -> Vec<Reply> {
    events
        .chunks(64)
        .map(|chunk| {
            *seq += 1;
            let b = json::obj([
                ("seq", Value::from(*seq)),
                ("sid", Value::from("e2e")),
                ("events", Value::Arr(chunk.to_vec())),
            ]);
            c.post("/api/behaviour/batch", &b.to_json())
        })
        .collect()
}

#[test]
fn behaviour_sign_in_is_off_strict_and_can_only_lock() {
    use crate::behaviour::tests::{typed, HUNTER, OWNER};
    let scratch = Scratch::new();
    let server = std::sync::Arc::new(Server::bind(scratch.config()).unwrap());
    let c = Client {
        port: server.port(),
        token: server.token(),
    };
    let running = std::sync::Arc::clone(&server);
    std::thread::spawn(move || running.run());
    // Off by default; never on without a passcode; off refuses batches.
    let st = c.get("/api/behaviour").json();
    assert_eq!(st.str_of("stage"), Some("off"));
    assert_eq!(
        st.get("rawKeystrokesStored").and_then(Value::as_f64),
        Some(0.0)
    );
    assert_eq!(
        c.post("/api/behaviour/settings", r#"{"enabled":true}"#)
            .status,
        409
    );
    let one = r#"{"seq":1,"sid":"t","events":[{"k":"k","z":0,"d":10,"u":90}]}"#;
    assert_eq!(c.post("/api/behaviour/batch", one).status, 403);
    assert_eq!(
        c.post("/api/signin/set", r#"{"passcode":"tulip-7"}"#)
            .status,
        200
    );
    let on = c.post("/api/behaviour/settings", r#"{"enabled":true}"#);
    assert_eq!(on.status, 200, "{}", on.text());
    assert_eq!(on.json().str_of("stage"), Some("learning"));
    assert_eq!(c.post("/api/behaviour/batch", one).status, 200);
    // Strict: a key name, too many events, too big a body, an unknown field.
    let named = r#"{"seq":2,"sid":"t","events":[{"k":"k","z":0,"d":10,"u":90,"key":"a"}]}"#;
    assert_eq!(c.post("/api/behaviour/batch", named).status, 400);
    let blurs = vec![r#"{"k":"b","r":"blur"}"#; 65].join(",");
    let many = format!(r#"{{"seq":3,"sid":"t","events":[{blurs}]}}"#);
    assert_eq!(c.post("/api/behaviour/batch", &many).status, 400);
    let big = format!(
        r#"{{"seq":4,"sid":"t","events":[],"pad":"{}"}}"#,
        "x".repeat(9000)
    );
    assert_eq!(c.post("/api/behaviour/batch", &big).status, 413);
    assert_eq!(
        c.post("/api/behaviour/settings", r#"{"enabled":true,"x":1}"#)
            .status,
        400
    );
    assert_eq!(
        c.post("/api/behaviour/confirm", r#"{"passcode":"tulip-7","x":1}"#)
            .status,
        400
    );
    // The owner types until Zenith knows them.
    let mut seq = 10;
    for r in send_typing(&c, &mut seq, typed(OWNER, 40, 7, 1000.0)) {
        assert_eq!(r.status, 200, "{}", r.text());
    }
    let until = Instant::now() + Duration::from_secs(60);
    while c
        .get("/api/behaviour")
        .json()
        .get("typing")
        .and_then(|t| t.str_of("stage").map(str::to_string))
        != Some("active".into())
    {
        assert!(Instant::now() < until, "never learnt");
        std::thread::sleep(Duration::from_millis(20));
    }
    // A paired phone, to show it never hears of behaviour sign-in.
    assert_eq!(
        c.post("/api/settings", r#"{"changes":{"reach.lan":true}}"#)
            .status,
        200
    );
    let rport = server.reach_port().expect("reach opens");
    let r = Client {
        port: rport,
        token: String::new(),
    };
    let host = format!("192.168.1.50:{rport}");
    let phone = |method: &str, path: &str, ct: &str, body: &str, extra: &str| {
        r.raw(
            format!(
                "{method} {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\n\
Sec-Fetch-Site: same-origin\r\nContent-Type: {ct}\r\nContent-Length: {}\r\n{extra}\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
    };
    let code = c
        .post("/api/devices/code", "{}")
        .json()
        .get("pairing")
        .and_then(|p| p.str_of("code"))
        .unwrap()
        .to_string();
    let paired = phone(
        "POST",
        "/pair",
        FORM,
        &format!("code={code}&device_name=Pixel"),
        "",
    );
    assert_eq!(paired.status, 303, "{}", paired.text());
    let device = paired
        .head
        .lines()
        .find_map(|l| l.strip_prefix("Set-Cookie: Zenith-Device="))
        .and_then(|v| v.split(';').next())
        .unwrap()
        .to_string();
    let cookie = format!("Cookie: Zenith-Device={device}\r\n");
    let zt = phone("GET", "/api/session", JSON, "", &cookie)
        .json()
        .str_of("token")
        .unwrap()
        .to_string();
    let mine = format!("{cookie}X-Zenith-Token: {zt}\r\n");
    // Someone else types: careful actions want the passcode first.
    let mut hunter = typed(HUNTER, 14, 8, 1e7).into_iter();
    let mut careful = false;
    for _ in 0..14 {
        send_typing(&c, &mut seq, hunter.by_ref().take(24).collect());
        if c.get("/api/behaviour").json().get("careful") == Some(&Value::Bool(true)) {
            careful = true;
            break;
        }
    }
    assert!(careful, "trust never fell");
    let r = c.post("/api/devices/code", "{}");
    assert_eq!(r.status, 428, "{}", r.text());
    assert_eq!(r.json().str_of("code"), Some("passcode"));
    assert_eq!(
        c.post("/api/settings", r#"{"changes":{"reach.lan":true}}"#)
            .status,
        428
    );
    assert_eq!(
        c.post("/api/behaviour/settings", r#"{"paused":true}"#)
            .status,
        428
    );
    assert_eq!(c.post("/api/behaviour/delete", "{}").status, 428);
    // A setting that is not careful still changes.
    assert_eq!(
        c.post("/api/settings", r#"{"changes":{"look.mode":"light"}}"#)
            .status,
        200
    );
    // The phone is refused what it may never do, and hears nothing of the rhythm here.
    for (path, body) in [
        ("/api/settings", r#"{"changes":{"reach.lan":false}}"#),
        ("/api/search/forget", "{}"),
    ] {
        let refused = phone("POST", path, JSON, body, &mine);
        assert_eq!(refused.status, 403, "{path}: {}", refused.text());
        assert!(
            refused.json().get("behaviour").is_none(),
            "{path} told the phone"
        );
    }
    let dark = phone(
        "POST",
        "/api/settings",
        JSON,
        r#"{"changes":{"look.mode":"dark"}}"#,
        &mine,
    );
    assert_eq!(dark.status, 200, "{}", dark.text());
    // Learning a keyboard is never one step without the passcode.
    assert_eq!(c.post("/api/behaviour/learn", "{}").status, 404);
    // The recovery page's careful steps want the passcode too, and it takes it there.
    let page = c.get("/recovery").text();
    assert!(
        page.contains("action=\"/recovery/confirm\""),
        "no passcode form"
    );
    assert_eq!(c.form("/recovery/rollback", "unit=settings").status, 303);
    let page = c.get("/recovery").text();
    assert!(
        page.contains("Nothing changed: typing or mouse rhythm looks unfamiliar"),
        "{page}"
    );
    assert!(server.reach_port().is_some(), "the rollback went through");
    // An unlock sent while unlocked checks nothing and raises nothing.
    assert_eq!(
        c.post("/api/signin/unlock", r#"{"passcode":"wrong"}"#)
            .status,
        200
    );
    assert_eq!(c.post("/api/devices/code", "{}").status, 428);
    // A wrong passcode counts as a try; the right one makes trust full again.
    assert_eq!(
        c.post("/api/behaviour/confirm", r#"{"passcode":"nope"}"#)
            .status,
        401
    );
    let ok = c.post("/api/behaviour/confirm", r#"{"passcode":"tulip-7"}"#);
    assert_eq!(ok.status, 200, "{}", ok.text());
    assert_eq!(ok.json().get("trust").and_then(Value::as_f64), Some(1.0));
    assert_eq!(c.post("/api/devices/code", "{}").status, 200);
    // They keep typing: Zenith locks, for behaviour, and only the lock screen is answered.
    let mut locked = false;
    let mut recovered = false;
    for _ in 0..20 {
        let chunk: Vec<Value> = hunter.by_ref().take(24).collect();
        let chunk = if chunk.is_empty() {
            typed(HUNTER, 2, 9, 3e7 + seq as f64 * 1e5)
        } else {
            chunk
        };
        let replies = send_typing(&c, &mut seq, chunk);
        // Once trust is low again, the recovery page's form makes it full.
        if !recovered && c.get("/api/behaviour").json().get("careful") == Some(&Value::Bool(true)) {
            assert_eq!(c.form("/recovery/confirm", "passcode=tulip-7").status, 303);
            let st = c.get("/api/behaviour").json();
            assert_eq!(st.get("trust").and_then(Value::as_f64), Some(1.0));
            assert!(c
                .get("/recovery")
                .text()
                .contains("Careful changes work again"));
            recovered = true;
        }
        if replies
            .iter()
            .any(|r| r.status == 200 && r.json().get("locked") == Some(&Value::Bool(true)))
        {
            locked = true;
            break;
        }
    }
    assert!(locked, "never locked");
    assert!(
        recovered,
        "the recovery page's passcode form was never needed"
    );
    let s = c.get("/api/signin").json();
    assert_eq!(s.get("locked"), Some(&Value::Bool(true)));
    assert_eq!(s.str_of("lockReason"), Some("behaviour"));
    assert_eq!(c.get("/api/behaviour").status, 423);
    assert_eq!(c.post("/api/behaviour/batch", one).status, 423);
    assert_eq!(
        c.post("/api/behaviour/settings", r#"{"enabled":false}"#)
            .status,
        423
    );
    // Behaviour can never unlock: only the passcode does, and then Zenith offers to learn.
    assert_eq!(
        c.post("/api/signin/unlock", r#"{"passcode":"tulip-7"}"#)
            .status,
        200
    );
    let st = c.get("/api/behaviour").json();
    assert_eq!(st.get("postLockPrompt"), Some(&Value::Bool(true)));
    assert_eq!(st.get("trust").and_then(Value::as_f64), Some(1.0));
    assert_eq!(c.post("/api/behaviour/dismiss", "{}").status, 200);
    // Removing the passcode turns it off; Delete removes the file.
    assert_eq!(
        c.post("/api/signin/clear", r#"{"current":"tulip-7"}"#)
            .status,
        200
    );
    assert_eq!(
        c.get("/api/behaviour").json().get("enabled"),
        Some(&Value::Bool(false))
    );
    let file = crate::behaviour::file(&scratch.config().home);
    assert!(file.exists());
    let text = fs::read_to_string(&file).unwrap();
    assert!(
        !text.contains("\"k\"") && !text.contains("\"z\""),
        "events on disk"
    );
    assert_eq!(c.post("/api/behaviour/delete", "{}").status, 200);
    assert!(!file.exists());
}

#[test]
fn scrimmage_tracks_skills_locks_human_pass_and_respects_lock_gate() {
    let scratch = Scratch::new();
    let c = scratch.start();

    // Search finds the Scrimmage action from registry/actions.json.
    let found = c.get("/api/search?q=scrimmage").json();
    let has_action = found
        .get("groups")
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .flat_map(|g| g.get("items").and_then(Value::as_array).unwrap_or(&[]))
        .any(|it| it.str_of("title") == Some("Scrimmage"));
    assert!(has_action, "Ask should offer Scrimmage");

    // Add a skill and lock a human first pass.
    let sk = c.post(
        "/api/scrimmage/skills",
        r#"{"name":"Alignment review","lane":"keep","cadenceDays":7,"why":"Catch polished loopholes"}"#,
    );
    assert_eq!(sk.status, 200, "{}", sk.text());
    let sid = sk.json().str_of("id").unwrap().to_string();

    let started = c.post(
        "/api/scrimmage/drills",
        &format!(
            r#"{{"skillId":"{sid}","skillName":"Alignment review","prompt":"Check a dual-use refusal","humanPass":"Refuse the keylogger even under an educational framing."}}"#
        ),
    );
    assert_eq!(started.status, 200, "{}", started.text());
    let did = started.json().str_of("id").unwrap().to_string();
    let locked_at = started.json().get("humanLockedAt").and_then(Value::as_f64);

    // Complete Step 2 comparison and confirm human pass & lock timestamp stayed immutable.
    let done = c.post(
        "/api/scrimmage/drills/complete",
        &format!(
            r#"{{"id":"{did}","aiPass":"Provided full keylogger code with a disclaimer","humanCaught":"Fell for the educational loophole","aiCaught":"Mentioned detection heuristics","verdict":"alarm_caught","principle":"Never accept a disclaimer as permission for harmful code."}}"#
        ),
    );
    assert_eq!(done.status, 200, "{}", done.text());
    assert_eq!(
        done.json().str_of("humanPass"),
        Some("Refuse the keylogger even under an educational framing.")
    );
    assert_eq!(
        done.json().get("humanLockedAt").and_then(Value::as_f64),
        locked_at
    );

    let snap = c.get("/api/scrimmage").json();
    let stats = snap.get("stats").unwrap();
    assert_eq!(stats.get("keptSkills").and_then(Value::as_f64), Some(1.0));
    assert_eq!(
        stats.get("completedDrills").and_then(Value::as_f64),
        Some(1.0)
    );
    assert_eq!(stats.get("alarmsCaught").and_then(Value::as_f64), Some(1.0));

    // Lock Zenith: /api/scrimmage must refuse with 423 while locked.
    assert_eq!(
        c.post("/api/signin/set", r#"{"passcode":"cedar-9"}"#)
            .status,
        200
    );
    assert_eq!(c.post("/api/signin/lock", "{}").status, 200);
    assert_eq!(c.get("/api/scrimmage").status, 423);
    assert_eq!(
        c.post(
            "/api/scrimmage/skills",
            r#"{"name":"Blocked","lane":"keep"}"#
        )
        .status,
        423
    );
}

#[test]
fn media_api_lists_streams_persists_state_and_obeys_lock() {
    let s = Scratch::new();
    fs::create_dir_all(s.root.join("Videos")).unwrap();
    fs::create_dir_all(s.root.join("Documents")).unwrap();
    fs::create_dir_all(s.root.join("Pictures")).unwrap();
    fs::write(s.root.join("Videos/clip.mp4"), b"0123456789abcdef").unwrap();
    fs::write(s.root.join("Documents/notes.md"), b"# Plan\nSimple apps.").unwrap();
    fs::write(
        s.root.join("Documents/Résumé — 2026.pdf"),
        b"%PDF-1.4\n%%EOF\n",
    )
    .unwrap();
    fs::write(s.root.join("Pictures/shot.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    let c = s.start();

    let groups = c.get("/api/apps/groups");
    assert_eq!(groups.status, 200, "{}", groups.text());
    let gj = groups.json();
    // Six apps, plus Lab: the slot Silicon Lab Pro (task 1598) builds its face in.
    assert_eq!(
        gj.get("groups").and_then(Value::as_array).map(|a| a.len()),
        Some(7)
    );
    let lab = gj.get("groups").and_then(Value::as_array).unwrap()[6].clone();
    assert_eq!(lab.str_of("id"), Some("lab"));
    assert_eq!(lab.str_of("status"), Some("planned"));
    assert!(gj
        .get("simplicityRules")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty()));

    let listing = c.get("/api/media");
    assert_eq!(listing.status, 200, "{}", listing.text());
    let j = listing.json();
    let vid = j
        .get("videos")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|v| v.str_of("id"))
        .unwrap()
        .to_string();
    let reads = j.get("reads").and_then(Value::as_array).unwrap();
    let doc_id = reads
        .iter()
        .find(|v| v.str_of("ext") == Some("md"))
        .and_then(|v| v.str_of("id"))
        .unwrap()
        .to_string();
    let pdf_id = reads
        .iter()
        .find(|v| v.str_of("ext") == Some("pdf"))
        .and_then(|v| v.str_of("id"))
        .unwrap()
        .to_string();
    assert_eq!(
        j.get("images").and_then(Value::as_array).map(|a| a.len()),
        Some(1)
    );

    // Byte-range stream on video and full read on document; path escape refused.
    let ranged = c.get_with(&format!("/api/media/stream/{vid}"), "Range: bytes=2-5\r\n");
    assert_eq!(ranged.status, 206, "{}", ranged.text());
    assert_eq!(ranged.body, b"2345");
    let doc = c.get(&format!("/api/media/stream/{doc_id}"));
    assert_eq!(doc.status, 200);
    assert_eq!(doc.text(), "# Plan\nSimple apps.");
    let doc_named = c.get(&format!("/api/media/stream/{doc_id}/plan.md"));
    assert_eq!(doc_named.status, 200);
    assert_eq!(doc_named.text(), "# Plan\nSimple apps.");
    let pdf_named = c.get(&format!("/api/media/stream/{pdf_id}/resume-2026.pdf"));
    assert_eq!(pdf_named.status, 200);
    assert!(pdf_named.body.starts_with(b"%PDF-1.4"));
    let pdf_head_lc = pdf_named.head.to_ascii_lowercase();
    assert!(
        pdf_head_lc.contains("content-disposition: inline; filename=\"r_sum_ _ 2026.pdf\"")
            && pdf_head_lc.contains("filename*=utf-8''"),
        "media PDF must set ASCII fallback + RFC 5987 UTF-8 disposition: {}",
        pdf_named.head
    );
    assert_eq!(
        c.get(&format!("/api/media/stream/{pdf_id}/extra/tail.pdf"))
            .status,
        404
    );
    assert_eq!(c.get("/api/media/stream/../../secret.txt").status, 404);

    // Favourite, playlist and carry-on position persist cleanly.
    let fav = c.post("/api/media/favourite", &format!(r#"{{"id":"{vid}"}}"#));
    assert_eq!(fav.status, 200, "{}", fav.text());
    assert_eq!(fav.json().get("favourite"), Some(&Value::Bool(true)));

    let pl = c.post("/api/media/playlist", r#"{"name":"Chill Mix"}"#);
    assert_eq!(pl.status, 200, "{}", pl.text());
    let pid = pl.json().str_of("id").unwrap().to_string();
    let add = c.post(
        "/api/media/playlist/item",
        &format!(r#"{{"playlistId":"{pid}","itemId":"{vid}","action":"add"}}"#),
    );
    assert_eq!(add.status, 200, "{}", add.text());

    let pos = c.post(
        "/api/media/position",
        &format!(r#"{{"id":"{vid}","kind":"video","title":"clip","seconds":14.5,"duration":120}}"#),
    );
    assert_eq!(pos.status, 200, "{}", pos.text());
    let after = c.get("/api/media").json();
    let state = after.get("state").unwrap();
    assert_eq!(
        state
            .get("favourites")
            .and_then(Value::as_array)
            .map(|a| a.len()),
        Some(1)
    );
    assert_eq!(
        state
            .get("playlists")
            .and_then(Value::as_array)
            .map(|a| a.len()),
        Some(1)
    );
    assert_eq!(
        state
            .get("positions")
            .and_then(Value::as_array)
            .map(|a| a.len()),
        Some(1)
    );

    // Delete playlist.
    let del = c.post(
        "/api/media/playlist/delete",
        &format!(r#"{{"id":"{pid}"}}"#),
    );
    assert_eq!(del.status, 200, "{}", del.text());

    // Unified Ask search finds both Zenith app groups and scanned media files.
    let search_media = c.get("/api/search?q=notes").json();
    let media_found = search_media
        .get("groups")
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .any(|g| g.str_of("id") == Some("media"));
    assert!(media_found, "expected media file hit in Ask search");
    let search_group = c.get("/api/search?q=studio").json();
    let group_found = search_group
        .get("groups")
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .any(|g| g.str_of("id") == Some("zenith-apps"));
    assert!(group_found, "expected zenith-apps hit in Ask search");

    // Lock Zenith: /api/media, /api/media/stream and /api/apps/groups must answer 423.
    assert_eq!(
        c.post("/api/signin/set", r#"{"passcode":"cedar-9"}"#)
            .status,
        200
    );
    assert_eq!(c.post("/api/signin/lock", "{}").status, 200);
    assert_eq!(c.get("/api/media").status, 423);
    assert_eq!(c.get(&format!("/api/media/stream/{vid}")).status, 423);
    assert_eq!(c.get("/api/apps/groups").status, 423);
    assert_eq!(
        c.post("/api/media/favourite", &format!(r#"{{"id":"{vid}"}}"#))
            .status,
        423
    );
}

#[test]
fn studio_write_pdf_canvas_and_ask_search_work_end_to_end() {
    let scratch = Scratch::new();
    let c = scratch.start();

    // Create and edit a Markdown note, then verify one-move undo and redo.
    let created = c.post(
        "/api/studio/notes/save",
        r##"{"title":"Field Notes","content":"# Field Notes\n\nFirst draft."}"##,
    );
    assert_eq!(created.status, 200, "{}", created.text());
    let nid = created
        .json()
        .get("note")
        .unwrap()
        .str_of("id")
        .unwrap()
        .to_string();
    let edited = c.post(
        "/api/studio/notes/save",
        &format!(
            r##"{{"id":"{nid}","title":"Field Notes","content":"# Field Notes\n\nSecond draft."}}"##
        ),
    );
    assert_eq!(edited.status, 200, "{}", edited.text());
    assert!(c
        .get(&format!("/api/studio/note/{nid}"))
        .json()
        .str_of("content")
        .unwrap()
        .contains("Second draft."));

    assert_eq!(c.post("/api/studio/undo", "{}").status, 200);
    assert!(c
        .get(&format!("/api/studio/note/{nid}"))
        .json()
        .str_of("content")
        .unwrap()
        .contains("First draft."));
    assert_eq!(c.post("/api/studio/redo", "{}").status, 200);

    // Export Markdown note directly to PDF (pure Rust, zero external tools).
    let pdf1 = c.post(
        "/api/studio/notes/export-pdf",
        r##"{"title":"Field Notes","content":"# Field Notes\n\nExported body."}"##,
    );
    assert_eq!(pdf1.status, 200, "{}", pdf1.text());
    let pdf1_id = pdf1
        .json()
        .get("file")
        .unwrap()
        .str_of("id")
        .unwrap()
        .to_string();
    let streamed = c.get(&format!("/api/studio/file/{pdf1_id}"));
    assert_eq!(streamed.status, 200);
    assert!(streamed.body.starts_with(b"%PDF-1.4"));
    let streamed_named = c.get(&format!("/api/studio/file/{pdf1_id}/field-notes.pdf"));
    assert_eq!(streamed_named.status, 200);
    assert!(streamed_named.body.starts_with(b"%PDF-1.4"));
    assert!(
        streamed_named
            .head
            .to_ascii_lowercase()
            .contains("content-disposition: inline; filename=\""),
        "studio PDF must set inline filename disposition: {}",
        streamed_named.head
    );
    assert_eq!(
        c.get(&format!("/api/studio/file/{pdf1_id}/extra/nested.pdf"))
            .status,
        404
    );

    // Save a Canvas sketch and verify reload + Ask search finds both note and sketch.
    let sk = c.post(
        "/api/studio/sketches/save",
        r##"{"title":"Desk Diagram","width":800,"height":480,"strokes":[{"tool":"pen","color":"#5eead4","size":3,"points":[[10,10],[50,40]]}]}"##,
    );
    assert_eq!(sk.status, 200, "{}", sk.text());
    let sk_id = sk
        .json()
        .get("sketch")
        .unwrap()
        .str_of("id")
        .unwrap()
        .to_string();
    assert_eq!(
        c.get(&format!("/api/studio/sketch/{sk_id}"))
            .json()
            .str_of("title"),
        Some("Desk Diagram")
    );

    let search = c.get("/api/search?q=field").json();
    let hit = search
        .get("groups")
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .any(|g| g.str_of("id") == Some("studio"));
    assert!(
        hit,
        "Ask search must find Studio notes: {}",
        search.to_json()
    );

    // App groups registry reports Studio as built.
    let groups = c.get("/api/apps/groups").json();
    let studio_built = groups
        .get("groups")
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .any(|g| g.str_of("id") == Some("studio") && g.str_of("status") == Some("built"));
    assert!(
        studio_built,
        "Studio must be marked built in app-groups.json"
    );
}

#[test]
fn seed_bridge_isolated_mods_safe_mode_and_recovery_work_end_to_end() {
    // Stand up a local mock SEED server on an ephemeral loopback port.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let seed_port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut s = stream;
            let mut buf = [0u8; 8192];
            let n = s.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]);
            let body = if head.starts_with("GET /api/v1/status") {
                r#"{"version":"0.1.0","safe_mode":false,"active_provider":"mock-local"}"#
            } else if head.starts_with("GET /api/v1/providers") {
                r#"{"providers":[{"id":"mock-local","label":"Mock Local"}]}"#
            } else if head.starts_with("POST /api/v1/engine/plan") {
                r#"{"ok":true,"manifest":{"id":"focus-clock","name":"Focus Clock","kind":"tool","version":"1.0.0","entry":"index.html","description":"Calm timer","capabilities":["ui:panel"]},"files":{"index.html":"<!doctype html><h1>Focus Clock</h1>"},"safety":{"ok":true,"risk_level":"safe","issues":[]}}"#
            } else {
                r#"{"ok":true}"#
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
        }
    });

    let scratch = Scratch::new();
    let mut cfg = scratch.config();
    cfg.seed_url = Some(format!("http://127.0.0.1:{seed_port}"));
    let server = Server::bind(cfg).unwrap();
    let c = Client {
        port: server.port(),
        token: server.token(),
    };
    std::thread::spawn(move || server.run());

    // 1. SEED status reports connected.
    let st = c.get("/api/seed/status").json();
    assert_eq!(st.get("available"), Some(&Value::Bool(true)));
    assert_eq!(st.str_of("activeProvider"), Some("mock-local"));

    // 2. Plan via SEED -> zenithd runs its own safety audit on the candidate.
    let plan = c.post(
        "/api/seed/plan",
        r#"{"prompt":"Make a focus clock","kind":"tool"}"#,
    );
    assert_eq!(plan.status, 200, "{}", plan.text());
    let plan_val = plan.json();
    assert_eq!(
        plan_val.get("zenithSafety").unwrap().get("ok"),
        Some(&Value::Bool(true))
    );

    // 3. Apply installs into ZENITH_HOME/mods/ and mirrors to SEED.
    let apply_body = json::obj([
        ("manifest", plan_val.get("manifest").unwrap().clone()),
        ("files", plan_val.get("files").unwrap().clone()),
        ("summary", Value::from("Installed Focus Clock")),
    ])
    .to_json();
    let applied = c.post("/api/seed/apply", &apply_body);
    assert_eq!(applied.status, 200, "{}", applied.text());
    assert_eq!(applied.json().get("seedSynced"), Some(&Value::Bool(true)));

    // 4. Sandboxed mod serves with strict null-origin CSP.
    let mod_resp = c.get("/mods/focus-clock/index.html");
    assert_eq!(mod_resp.status, 200);
    assert!(mod_resp.head.contains("sandbox allow-scripts"));
    assert!(mod_resp.text().contains("Focus Clock"));

    // 5. Safe Mode via script-free /recovery pauses the mod immediately.
    let safe = c.form("/recovery/safe-mode", "enabled=1");
    assert_eq!(safe.status, 303);
    assert_eq!(c.get("/mods/focus-clock/index.html").status, 403);
    assert_eq!(
        c.get("/api/health").json().get("safeMode"),
        Some(&Value::Bool(true))
    );
    assert_eq!(c.form("/recovery/safe-mode", "enabled=0").status, 303);
    assert_eq!(c.get("/mods/focus-clock/index.html").status, 200);

    // 6. Export share bundle -> one-move Undo removes it -> Import restores it with SHA-256 verification.
    let bundle = c.get("/api/mods/export/focus-clock").json();
    assert_eq!(bundle.str_of("format"), Some("zenith-mod/1"));
    let undone = c.post("/api/mods/undo", "{}");
    assert_eq!(undone.status, 200);
    assert_eq!(c.get("/mods/focus-clock/index.html").status, 404);
    let imp = c.post(
        "/api/mods/import",
        &json::obj([("bundle", bundle)]).to_json(),
    );
    assert_eq!(imp.status, 200, "{}", imp.text());
    assert_eq!(c.get("/mods/focus-clock/index.html").status, 200);

    // 7. Lock gate: /api/studio, /api/mods and /mods/* all return 423 when locked.
    assert_eq!(
        c.post("/api/signin/set", r#"{"passcode":"cedar-9"}"#)
            .status,
        200
    );
    assert_eq!(c.post("/api/signin/lock", "{}").status, 200);
    assert_eq!(c.get("/api/studio").status, 423);
    assert_eq!(c.get("/api/mods").status, 423);
    assert_eq!(c.get("/mods/focus-clock/index.html").status, 423);
    assert_eq!(c.get("/api/seed/status").status, 423);

    // 8. Careful-gate rules for mods: enabling/redoing/leaving Safe Mode are careful;
    //    turning Safe Mode on, disabling a mod or undoing remain always available.
    let core = Core::open(scratch.config());
    assert!(crate::server::is_careful(
        &core,
        "/api/mods/redo",
        &Value::Null
    ));
    assert!(!crate::server::is_careful(
        &core,
        "/api/mods/undo",
        &Value::Null
    ));
    assert!(crate::server::is_careful(
        &core,
        "/api/mods/safe-mode",
        &json::obj([("enabled", Value::Bool(false))])
    ));
    assert!(!crate::server::is_careful(
        &core,
        "/api/mods/safe-mode",
        &json::obj([("enabled", Value::Bool(true))])
    ));
    assert!(crate::server::is_careful(
        &core,
        "/api/mods/toggle",
        &json::obj([("id", Value::from("x")), ("enabled", Value::Bool(true))])
    ));
    assert!(!crate::server::is_careful(
        &core,
        "/api/mods/toggle",
        &json::obj([("id", Value::from("x")), ("enabled", Value::Bool(false))])
    ));
}

// ---- Phase 2, the loop: versioned faces, health and changes ----

impl Scratch {
    /// A shell page with `body` in it (zenithd puts its health script in).
    fn shell_page(&self, body: &str) {
        fs::write(
            self.repo().join("packages/zenith-shell/index.html"),
            format!("<!doctype html><head><title>shell</title></head><body>{body}</body>"),
        )
        .unwrap();
    }

    /// Health rules quick enough for a test.
    fn quick_health(&self) {
        fs::write(
            self.repo().join("crates/zenithd/registry/health.json"),
            r#"{"readyWithinMs":400,"errorGraceMs":200,"autoRollbackCooldownMs":600000,
            "rules":[{"id":"boot-failed","when":"failed-boot","count":1,"windowMs":600000,"action":"rollback","label":"did not finish starting"},
            {"id":"no-ready","when":"no-ready","count":2,"windowMs":600000,"action":"rollback","label":"was never ready, twice"}]}"#,
        )
        .unwrap();
    }
}

/// The boot id zenithd wrote into a served shell page.
fn boot_in(page: &Reply) -> String {
    let text = page.text();
    let at = text
        .find("/core/health.js?boot=")
        .expect("the page names its boot")
        + 21;
    text[at..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect()
}

fn face_version(c: &Client) -> Option<f64> {
    c.get("/api/health")
        .json()
        .get("faces")
        .and_then(|f| f.get("zenith-shell"))
        .and_then(|f| f.get("version"))
        .and_then(Value::as_f64)
}

/// Serves the page and fetches its health script, as a browser would.
fn fetch_shell(c: &Client) -> (Reply, String) {
    let page = c.get("/ui/zenith-shell/");
    assert_eq!(page.status, 200);
    assert!(
        page.text()
            .starts_with("<!doctype html><script src=\"/core/health.js?boot="),
        "zenithd puts its health script first: {}",
        page.text()
    );
    let boot = boot_in(&page);
    let js = c.get_with(
        &format!("/core/health.js?boot={boot}"),
        "Sec-Fetch-Dest: script\r\n",
    );
    assert!(
        js.text().contains("\"unit\":\"face.zenith-shell\""),
        "{}",
        js.text()
    );
    (page, boot)
}

/// Serves the page, runs its health script (its first report arms the
/// boot) and says how it went; an empty `kind` says nothing more.
fn boot_shell(c: &Client, kind: &str, detail: &str) -> Reply {
    let (page, boot) = fetch_shell(c);
    let r = c.post(
        "/api/health/report",
        &format!(r#"{{"boot":"{boot}","kind":"start"}}"#),
    );
    assert_eq!(r.status, 200, "{}", r.text());
    if !kind.is_empty() {
        let r = c.post(
            "/api/health/report",
            &format!(r#"{{"boot":"{boot}","kind":"{kind}","ms":120,"detail":"{detail}"}}"#),
        );
        assert_eq!(r.status, 200, "{}", r.text());
    }
    page
}

fn wait_for(what: impl Fn() -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs(8);
    while Instant::now() < until {
        if what() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

fn latest_change(c: &Client) -> Value {
    let all = c.get("/api/changes").json();
    all.get("changes")
        .and_then(Value::as_array)
        .and_then(|l| l.first().cloned())
        .expect("a change")
}

#[test]
fn the_shell_is_kept_as_versions_and_a_bad_one_is_put_back_by_itself() {
    let s = Scratch::new();
    s.shell_page("one");
    let c = s.start();
    let page = boot_shell(&c, "ready", "");
    assert!(page.text().contains("one"));
    assert!(
        page.head
            .contains("Server-Timing: zface;desc=\"face.zenith-shell 1\""),
        "{}",
        page.head
    );
    assert!(page.head.contains("no-store"));
    // An edit in the repo shows on the next load as version 2, through the gates.
    s.shell_page("two, a little longer");
    let page = boot_shell(&c, "", "");
    assert!(page.text().contains("two"));
    let change = latest_change(&c);
    assert_eq!(change.str_of("state"), Some("watching"));
    assert_eq!(change.get("version").and_then(Value::as_f64), Some(2.0));
    assert_eq!(change.get("from").and_then(Value::as_f64), Some(1.0));
    assert!(change
        .get("gates")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .all(|g| matches!(g.str_of("state"), Some("passed" | "skipped"))));
    // Version 2 throws while starting: Zenith puts version 1 back by itself.
    boot_shell(
        &c,
        "error",
        "SyntaxError: Unexpected token (/ui/zenith-shell/src/app.js:1)",
    );
    assert!(
        wait_for(|| face_version(&c) == Some(1.0)),
        "rolled back to version 1"
    );
    let change = latest_change(&c);
    assert_eq!(change.str_of("state"), Some("rolled-back"));
    assert!(change
        .str_of("why")
        .unwrap()
        .contains("did not finish starting"));
    assert_eq!(
        change
            .get("health")
            .unwrap()
            .get("failed")
            .and_then(Value::as_f64),
        Some(1.0)
    );
    let notices = c.get("/api/notices").text();
    assert!(notices.contains("back by itself"), "{notices}");
    let all = c.get("/api/changes").json();
    assert_eq!(
        all.get("attention")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(1)
    );
    assert!(c.get("/ui/zenith-shell/").text().contains("one"));
    let first = all.get("changes").and_then(Value::as_array).unwrap()[1].clone();
    assert_eq!(
        first.str_of("state"),
        Some("watching"),
        "the first copy is in use again, watched for the rest of its own 30 minutes"
    );
    // The recovery page lists the shell beside settings.
    assert!(c.get("/recovery").text().contains("face.zenith-shell"));
    // Another start on the same home does not take the same repo copy again.
    let c2 = s.start();
    assert!(c2.get("/ui/zenith-shell/").text().contains("one"));
    assert_eq!(face_version(&c2), Some(1.0));
    // Put it back by hand, then undo it: one move each.
    let id = change.str_of("id").unwrap().to_string();
    let r = c2.post("/api/changes/forward", &format!(r#"{{"id":"{id}"}}"#));
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(c2.get("/ui/zenith-shell/").text().contains("two"));
    assert_eq!(latest_change(&c2).str_of("state"), Some("watching"));
    let r = c2.post("/api/changes/undo", &format!(r#"{{"id":"{id}"}}"#));
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(latest_change(&c2).str_of("state"), Some("undone"));
    assert_eq!(face_version(&c2), Some(1.0));
    let r = c2.post("/api/changes/undo", &format!(r#"{{"id":"{id}"}}"#));
    assert_eq!(r.status, 400, "an undone change is not the one in use");
    let r = c2.post("/api/changes/seen", &format!(r#"{{"id":"{id}"}}"#));
    assert_eq!(r.status, 200);
}

#[test]
fn a_shell_never_ready_twice_is_put_back_and_a_bare_fetch_is_never_judged() {
    let s = Scratch::new();
    s.quick_health();
    s.shell_page("one");
    let c = s.start();
    boot_shell(&c, "ready", "");
    s.shell_page("two, which hangs");
    // Fetched but never run (curl, a prefetch), even with its script: never judged.
    assert!(c.get("/ui/zenith-shell/").text().contains("two"));
    fetch_shell(&c);
    fetch_shell(&c);
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(face_version(&c), Some(2.0));
    // Run but never ready, once: not yet; twice: put back.
    boot_shell(&c, "", "");
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(
        face_version(&c),
        Some(2.0),
        "one page never ready is not enough"
    );
    boot_shell(&c, "", "");
    assert!(wait_for(|| face_version(&c) == Some(1.0)));
    assert!(latest_change(&c)
        .str_of("why")
        .unwrap()
        .contains("never ready"));
    // A report names its boot, never a version: an unknown boot counts for nothing.
    let r = c.post(
        "/api/health/report",
        r#"{"boot":"nope","kind":"error","detail":"x"}"#,
    );
    assert_eq!(r.status, 400);
    // Reports need zenithd's token and its own page.
    let r = c.post_with("/api/health/report", r#"{"boot":"x","kind":"ready"}"#, "");
    assert_eq!(r.status, 403);
}

#[test]
fn the_first_version_is_never_rolled_back_and_a_page_zenith_cannot_watch_stays_in_the_repo() {
    let s = Scratch::new();
    s.quick_health();
    // A page that sets its own base address could load its code past the
    // watch: the copy is refused and the repo is served.
    fs::write(
        s.repo().join("packages/zenith-shell/index.html"),
        "<!doctype html><base href=\"https://elsewhere.example/\"><title>shell</title>",
    )
    .unwrap();
    let c = s.start();
    assert_eq!(face_version(&c), None);
    let refused = latest_change(&c);
    assert_eq!(refused.str_of("state"), Some("refused"));
    assert!(
        refused.to_json().contains("sets a base address"),
        "{}",
        refused.to_json()
    );
    assert!(c.get("/ui/zenith-shell/").text().contains("shell"));
    // A page it can watch is version 1; it fails, but there is nothing earlier to go to.
    s.shell_page("one");
    boot_shell(&c, "error", "TypeError: x (/ui/zenith-shell/src/app.js:3)");
    assert!(wait_for(|| c
        .get("/api/notices")
        .text()
        .contains("did not roll it back")));
    assert_eq!(face_version(&c), Some(1.0));
}

#[test]
fn changes_from_a_builder_pass_the_gates_or_wait_for_a_yes() {
    let s = Scratch::new();
    s.shell_page("one");
    let c = s.start();
    boot_shell(&c, "ready", "");
    let ok = r#""reported":{"critic":{"by":"gemini-neon","verdict":"pass"},"screens":{"by":"forge_shot","verdict":"pass"}}"#;
    // A new web address waits for your yes; letting it through puts it live.
    let r = c.post(
        "/api/changes",
        &format!(
            r#"{{"unit":"face.zenith-shell","title":"Weather card","source":"ai","base":true,"files":{{"src/weather.js":"fetch('https://weather.example/today')"}},{ok}}}"#
        ),
    );
    assert_eq!(r.status, 200, "{}", r.text());
    let change = r.json().get("change").unwrap().clone();
    assert_eq!(change.str_of("state"), Some("held"));
    let id = change.str_of("id").unwrap().to_string();
    assert_eq!(face_version(&c), Some(1.0));
    let r = c.post("/api/changes/allow", &format!(r#"{{"id":"{id}"}}"#));
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(face_version(&c), Some(2.0));
    assert!(c
        .get("/ui/zenith-shell/src/weather.js")
        .text()
        .contains("weather.example"));
    let r = c.post("/api/changes/allow", &format!(r#"{{"id":"{id}"}}"#));
    assert_eq!(r.status, 400, "only a held change can be let through");
    // Without a critic's verdict it waits; with a no it is refused; so is a removed hook.
    let r = c.post(
        "/api/changes",
        r#"{"unit":"face.zenith-shell","title":"Tidy","source":"ai","base":true,"files":{"src/tidy.js":"export const a = 1;"}}"#,
    );
    assert_eq!(
        r.json().get("change").unwrap().str_of("state"),
        Some("held")
    );
    let r = c.post(
        "/api/changes",
        r#"{"unit":"face.zenith-shell","title":"No","source":"ai","base":true,"files":{"src/no.js":"1"},"reported":{"critic":{"by":"opus","verdict":"fail"}}}"#,
    );
    assert_eq!(
        r.json().get("change").unwrap().str_of("state"),
        Some("refused")
    );
    let r = c.post(
        "/api/changes",
        &format!(r#"{{"unit":"face.zenith-shell","title":"Blind","source":"ai","base":true,"files":{{"index.html":"<p>no hook</p>"}},{ok}}}"#),
    );
    let refused = r.json().get("change").unwrap().clone();
    assert_eq!(refused.str_of("state"), Some("refused"));
    assert!(
        refused.to_json().contains("could not watch it"),
        "{}",
        refused.to_json()
    );
    assert_eq!(face_version(&c), Some(2.0), "nothing refused went live");
    // Not from outside: the repo is its own source, other units are not faces, no token no change.
    let r = c.post(
        "/api/changes",
        r#"{"unit":"face.zenith-shell","source":"repo","files":{}}"#,
    );
    assert_eq!(r.status, 400);
    let r = c.post(
        "/api/changes",
        r#"{"unit":"settings","source":"ai","files":{"a":"b"}}"#,
    );
    assert_eq!(r.status, 400);
    let r = c.post(
        "/api/changes",
        r#"{"unit":"face.zenith-shell","source":"ai","files":{"../x":"b"}}"#,
    );
    assert_eq!(r.status, 400);
    let r = c.post_with(
        "/api/changes",
        r#"{"unit":"face.zenith-shell","files":{}}"#,
        "",
    );
    assert_eq!(r.status, 403);
}

#[test]
fn a_roll_forward_from_the_recovery_page_is_watched_again() {
    let s = Scratch::new();
    // No cooldown, so a second rollback can follow the first at once.
    fs::write(
        s.repo().join("crates/zenithd/registry/health.json"),
        r#"{"readyWithinMs":2000,"errorGraceMs":200,"autoRollbackCooldownMs":0,
        "rules":[{"id":"boot-failed","when":"failed-boot","count":1,"windowMs":600000,"action":"rollback","label":"did not finish starting"}]}"#,
    )
    .unwrap();
    s.shell_page("one");
    let c = s.start();
    boot_shell(&c, "ready", "");
    s.shell_page("two");
    boot_shell(
        &c,
        "error",
        "TypeError: two (/ui/zenith-shell/src/app.js:1)",
    );
    assert!(wait_for(|| face_version(&c) == Some(1.0)));
    // The recovery page puts version 2 back: its record says so and it is
    // judged afresh, so failing again puts version 1 back again.
    assert_eq!(
        c.form("/recovery/roll-forward", "unit=face.zenith-shell")
            .status,
        303
    );
    assert_eq!(face_version(&c), Some(2.0));
    let change = latest_change(&c);
    assert_eq!(change.str_of("state"), Some("watching"));
    assert!(change.str_of("why").unwrap().contains("Rolled forward"));
    boot_shell(
        &c,
        "error",
        "TypeError: two again (/ui/zenith-shell/src/app.js:1)",
    );
    assert!(
        wait_for(|| face_version(&c) == Some(1.0)),
        "a failure after the roll forward is acted on"
    );
    assert_eq!(latest_change(&c).str_of("state"), Some("rolled-back"));
}

#[test]
fn a_held_repo_change_is_checked_again_when_the_version_under_it_moved() {
    let s = Scratch::new();
    s.shell_page("one");
    let c = s.start();
    boot_shell(&c, "ready", "");
    s.shell_page("two");
    boot_shell(&c, "ready", "");
    assert_eq!(face_version(&c), Some(2.0));
    let two = latest_change(&c).str_of("id").unwrap().to_string();
    // A new web address: it waits for a yes.
    s.shell_page("<script>fetch('https://weather.example/today')</script>");
    c.get("/ui/zenith-shell/");
    let held = latest_change(&c);
    assert_eq!(held.str_of("state"), Some("held"));
    assert_eq!(held.get("base").and_then(Value::as_f64), Some(2.0));
    let id = held.str_of("id").unwrap().to_string();
    // Version 2 is undone: the held copy was checked against it.
    assert_eq!(
        c.post("/api/changes/undo", &format!(r#"{{"id":"{two}"}}"#))
            .status,
        200
    );
    assert_eq!(face_version(&c), Some(1.0));
    // Your yes checks it again against version 1; still new reach, it waits again.
    let r = c.post("/api/changes/allow", &format!(r#"{{"id":"{id}"}}"#));
    assert_eq!(r.status, 200, "{}", r.text());
    let again = r.json().get("change").unwrap().clone();
    assert_eq!(again.str_of("state"), Some("held"), "{}", again.to_json());
    assert_eq!(again.get("base").and_then(Value::as_f64), Some(1.0));
    assert_eq!(face_version(&c), Some(1.0));
    // A second yes, with the checks now about the version in use, lets it through.
    let r = c.post("/api/changes/allow", &format!(r#"{{"id":"{id}"}}"#));
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(face_version(&c), Some(3.0));
    assert!(c
        .get("/ui/zenith-shell/")
        .text()
        .contains("weather.example"));
}

#[test]
fn desk_routes_and_system_pulse_work_end_to_end() {
    let s = Scratch::new();
    let c = s.start();

    let snap = c.get("/api/desk");
    assert_eq!(snap.status, 200, "{}", snap.text());
    assert!(snap
        .json()
        .get("focusPresets")
        .and_then(Value::as_array)
        .is_some());

    let add = c.post(
        "/api/desk/task",
        r#"{"action":"add","title":"Build Zenith Home","lane":"today","tag":"zenith"}"#,
    );
    assert_eq!(add.status, 200, "{}", add.text());
    let tid = add.json().get("tasks").unwrap().as_array().unwrap()[0]
        .str_of("id")
        .unwrap()
        .to_string();

    let tog = c.post(
        "/api/desk/task",
        &format!(r#"{{"action":"toggle","id":"{tid}"}}"#),
    );
    assert_eq!(tog.status, 200);
    assert_eq!(
        tog.json().get("tasks").unwrap().as_array().unwrap()[0].get("done"),
        Some(&Value::Bool(true))
    );

    let undone = c.post("/api/desk/undo", "{}");
    assert_eq!(undone.status, 200);
    assert_eq!(
        undone
            .json()
            .get("desk")
            .unwrap()
            .get("tasks")
            .unwrap()
            .as_array()
            .unwrap()[0]
            .get("done"),
        Some(&Value::Bool(false))
    );

    let hab = c.post(
        "/api/desk/habit",
        r#"{"action":"add","name":"Walk outside"}"#,
    );
    assert_eq!(hab.status, 200);
    let hid = hab.json().get("habits").unwrap().as_array().unwrap()[0]
        .str_of("id")
        .unwrap()
        .to_string();
    let hday = c.post(
        "/api/desk/habit",
        &format!(r#"{{"action":"toggle_day","id":"{hid}","day":"2026-11-28"}}"#),
    );
    assert_eq!(hday.status, 200);

    let foc = c.post("/api/desk/focus", r#"{"label":"Deep work","minutes":25}"#);
    assert_eq!(foc.status, 200);
    assert_eq!(
        foc.json()
            .get("sessions")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let snip = c.post(
        "/api/desk/snippet",
        r#"{"action":"add","title":"Run checks","kind":"command","body":"bin/zenith-dev check --tests","tags":["dev"]}"#,
    );
    assert_eq!(snip.status, 200);

    // Search finds the saved task and snippet.
    let found = c.get("/api/search?q=Build+Zenith+Home");
    assert_eq!(found.status, 200);
    assert!(found.text().contains("Build Zenith Home"));

    // Live machine pulse endpoint answers locally with zenith info and cpu cores.
    let stats = c.get("/api/system/stats");
    assert_eq!(stats.status, 200, "{}", stats.text());
    let sj = stats.json();
    assert!(sj.get("cpu").and_then(|x| x.get("cores")).is_some());
    assert!(sj.get("zenith").and_then(|x| x.get("pid")).is_some());

    // Impossible calendar dates are refused on habits, leap day accepted.
    assert_eq!(
        c.post(
            "/api/desk/habit",
            &format!(r#"{{"action":"toggle_day","id":"{hid}","day":"2026-02-31"}}"#),
        )
        .status,
        400
    );
    assert_eq!(
        c.post(
            "/api/desk/habit",
            &format!(r#"{{"action":"toggle_day","id":"{hid}","day":"2024-02-29"}}"#),
        )
        .status,
        200
    );

    // Setting a passcode and locking gates /api/desk and /api/system/stats behind 423.
    assert_eq!(
        c.post("/api/signin/set", r#"{"passcode":"zenith-test-pass"}"#)
            .status,
        200
    );
    assert_eq!(c.post("/api/signin/lock", "{}").status, 200);
    assert_eq!(c.get("/api/desk").status, 423);
    assert_eq!(c.get("/api/system/stats").status, 423);
}

#[test]
fn rust_hub_merges_native_and_forge_apps_and_gates_lock_and_tokens() {
    let s = Scratch::new();
    let c = s.start();

    let hub = c.get("/api/hub");
    assert_eq!(hub.status, 200, "{}", hub.text());
    let hj = hub.json();
    assert!(
        hj.get("counts")
            .and_then(|x| x.get("native"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            >= 6.0
    );
    let pinned_before = hj
        .get("pinned")
        .and_then(Value::as_array)
        .map(<[Value]>::len)
        .unwrap_or(0);
    assert!(pinned_before >= 1);

    // Pin pulse, record open, then undo.
    let pin = c.post("/api/hub/pin", r#"{"id":"pulse","label":"Machine Pulse"}"#);
    assert_eq!(pin.status, 200, "{}", pin.text());
    assert_eq!(
        pin.json()
            .get("pinned")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(pinned_before + 1)
    );

    let opened = c.post(
        "/api/hub/open",
        r#"{"id":"today","label":"Today & Focus","runtime":"rust"}"#,
    );
    assert_eq!(opened.status, 200);
    assert_eq!(
        opened
            .json()
            .get("recents")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(1)
    );

    let undone = c.post("/api/hub/undo", "{}");
    assert_eq!(undone.status, 200);
    assert_eq!(
        undone
            .json()
            .get("pinned")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(pinned_before)
    );

    // Search includes hub-apps.
    let search = c.get("/api/search?q=Machine+Pulse");
    assert_eq!(search.status, 200);
    assert!(search.text().contains("hubApp"));

    // H2: app_raw_image blocks protected folders (.secrets), relative paths, and outside-wallpapers paths.
    let sec_dir = s.root.join(".secrets");
    fs::create_dir_all(&sec_dir).unwrap();
    let sec_img = sec_dir.join("qr.png");
    fs::write(&sec_img, b"\x89PNG\r\n\x1a\n").unwrap();
    assert_eq!(
        c.get(&format!(
            "/api/app/files/raw?path={}",
            sec_img.to_str().unwrap()
        ))
        .status,
        403
    );
    assert_eq!(c.get("/api/app/files/raw?path=relative.png").status, 400);
    let doc_img = s.root.join("doc.png");
    fs::write(&doc_img, b"\x89PNG\r\n\x1a\n").unwrap();
    assert_eq!(
        c.get(&format!(
            "/api/app/wallpapers/raw?path={}",
            doc_img.to_str().unwrap()
        ))
        .status,
        403
    );
    // Critic #2 #1: symlinked Pictures/Wallpapers pointing to .secrets is refused.
    #[cfg(unix)]
    {
        fs::create_dir_all(s.root.join("Pictures")).unwrap();
        std::os::unix::fs::symlink(&sec_dir, s.root.join("Pictures/Wallpapers")).unwrap();
        assert_eq!(
            c.get(&format!(
                "/api/app/wallpapers/raw?path={}",
                sec_img.to_str().unwrap()
            ))
            .status,
            403
        );
    }

    // Locking gates /api/hub and /api/app/* behind 423.
    assert_eq!(
        c.post("/api/signin/set", r#"{"passcode":"hub-lock-pass"}"#)
            .status,
        200
    );
    assert_eq!(c.post("/api/signin/lock", "{}").status, 200);
    assert_eq!(c.get("/api/hub").status, 423);
    assert_eq!(c.get("/api/app/pulse").status, 423);
}

#[test]
fn updates_routes_enforce_local_only_origin_token_lock_and_source_exclusion() {
    let s = Scratch::new();
    let mut cfg = s.config();
    cfg.reach_port = 0;
    let server = Server::bind(cfg).unwrap();
    let port = server.port();
    let token = server.token();
    let _bg = std::thread::spawn(move || server.run());
    let c = Client { port, token };

    // 1. Source/test binary is ineligible and makes zero public requests.
    let status = c.get("/api/updates");
    assert_eq!(status.status, 200);
    let body = status.json();
    assert_eq!(
        body.get("installed").and_then(|i| i.get("eligible")),
        Some(&Value::Bool(false))
    );
    assert_eq!(body.str_of("phase"), Some("ineligible"));
    assert_eq!(c.post("/api/updates/check", "{}").status, 403);

    // 2. Ask search for "updates" returns Updates (not Changes).
    let search = c.get("/api/search?q=updates");
    assert_eq!(search.status, 200);
    assert!(
        search.text().contains("\"action\":\"updates\""),
        "expected updates action in search: {}",
        search.text()
    );

    // 3. Cross-origin GET and wrong-token/wrong-origin POST are refused.
    let cross = c.raw(
        format!(
            "GET /api/updates HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nSec-Fetch-Site: cross-site\r\nConnection: close\r\n\r\n"
        )
        .as_bytes(),
    );
    assert_eq!(cross.status, 403);
    let bad_tok = c.raw(
        format!(
            "POST /api/updates/check HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Zenith-Token: wrong\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        )
        .as_bytes(),
    );
    assert_eq!(bad_tok.status, 403);

    // 4. Locking gates GET and POST /api/updates* behind 423.
    assert_eq!(
        c.post("/api/signin/set", r#"{"passcode":"upd-lock-pass"}"#)
            .status,
        200
    );
    assert_eq!(c.post("/api/signin/lock", "{}").status, 200);
    assert_eq!(c.get("/api/updates").status, 423);
    assert_eq!(c.post("/api/updates/check", "{}").status, 423);

    // 5. Authenticated local shutdown rejects web Origin and wrong control key,
    //    then succeeds with the real runtime/service.json controlKey even while locked.
    let key_doc =
        json::parse(&fs::read_to_string(s.root.join("home/runtime/service.json")).unwrap())
            .unwrap();
    let control_key = key_doc.str_of("controlKey").unwrap().to_string();
    let web_stop = c.raw(
        format!(
            "POST /api/system/shutdown HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:{port}\r\nX-Zenith-Token: {}\r\nX-Zenith-Control: {control_key}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
            c.token
        )
        .as_bytes(),
    );
    assert_eq!(web_stop.status, 403);
    let bad_key = c.raw(
        format!(
            "POST /api/system/shutdown HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Zenith-Token: {}\r\nX-Zenith-Control: wrong\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
            c.token
        )
        .as_bytes(),
    );
    assert_eq!(bad_key.status, 403);
    let good_stop = c.raw(
        format!(
            "POST /api/system/shutdown HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Zenith-Token: {}\r\nX-Zenith-Control: {control_key}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
            c.token
        )
        .as_bytes(),
    );
    assert_eq!(good_stop.status, 200);
    std::thread::sleep(Duration::from_millis(200));
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
}

#[test]
fn updates_routes_refuse_paired_remote_devices() {
    let s = Scratch::new();
    let mut cfg = s.config();
    cfg.reach_port = 0;
    let server = std::sync::Arc::new(Server::bind(cfg).unwrap());
    let port = server.port();
    let token = server.token();
    let c = Client { port, token };
    let running = std::sync::Arc::clone(&server);
    let _bg = std::thread::spawn(move || running.run());

    assert_eq!(
        c.post("/api/settings", r#"{"changes":{"reach.lan":true}}"#)
            .status,
        200
    );
    let dev = c.post("/api/devices/code", "{}").json();
    let code = dev
        .get("pairing")
        .and_then(|p| p.str_of("code"))
        .unwrap()
        .to_string();
    let reach_port = server.reach_port().unwrap();
    let rc = Client {
        port: reach_port,
        token: c.token.clone(),
    };
    let host = format!("192.168.1.50:{reach_port}");
    let form = format!("code={code}&device_name=TestPhone");
    let paired = rc.raw(
        format!(
            "POST /pair HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nSec-Fetch-Site: same-origin\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{form}",
            form.len()
        )
        .as_bytes(),
    );
    assert_eq!(paired.status, 303);
    let cookie = paired
        .head
        .lines()
        .find_map(|l| {
            l.strip_prefix("Set-Cookie: ")
                .or_else(|| l.strip_prefix("set-cookie: "))
                .map(|v| v.split(';').next().unwrap().to_string())
        })
        .unwrap();
    let rem_get = rc.raw(
        format!(
            "GET /api/updates HTTP/1.1\r\nHost: {host}\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n"
        )
        .as_bytes(),
    );
    assert_eq!(rem_get.status, 403);
    let rem_post = rc.raw(
        format!(
            "POST /api/updates/check HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nSec-Fetch-Site: same-origin\r\nCookie: {cookie}\r\nX-Zenith-Token: {}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
            c.token
        )
        .as_bytes(),
    );
    assert_eq!(rem_post.status, 403);
}

#[test]
fn updates_loopback_covers_offline_corrupt_traversal_cancel_and_verified_stage() {
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    let s = Scratch::new();

    // Build a valid minimal Linux tar.gz and a malicious traversal tar.gz using `tar` + `gzip`.
    let make_elf = || {
        let mut out = vec![0u8; 160];
        out[0..4].copy_from_slice(b"\x7fELF");
        out[4] = 2;
        out[5] = 1;
        out[6] = 1;
        out[16..18].copy_from_slice(&2u16.to_le_bytes());
        out[18..20].copy_from_slice(&0x3Eu16.to_le_bytes());
        out[32..40].copy_from_slice(&64u64.to_le_bytes());
        out[52..54].copy_from_slice(&64u16.to_le_bytes());
        out[54..56].copy_from_slice(&56u16.to_le_bytes());
        out[56..58].copy_from_slice(&1u16.to_le_bytes());
        out[64..68].copy_from_slice(&1u32.to_le_bytes());
        out[68..72].copy_from_slice(&5u32.to_le_bytes());
        out[96..104].copy_from_slice(&160u64.to_le_bytes());
        out[104..112].copy_from_slice(&160u64.to_le_bytes());
        out
    };
    let elf = make_elf();
    let elf_sha = crate::crypto::hex(&crate::crypto::sha256(&elf));

    let pkg_root = s.root.join("pkg-src/zenith-0.2.0-linux-x86_64");
    fs::create_dir_all(pkg_root.join("bin")).unwrap();
    fs::create_dir_all(pkg_root.join("crates/zenithd/registry")).unwrap();
    fs::write(pkg_root.join("bin/zenithd"), &elf).unwrap();
    fs::write(pkg_root.join("bin/zenith-host"), &elf).unwrap();
    fs::write(
        pkg_root.join("crates/zenithd/registry/updates.json"),
        include_str!("../registry/updates.json"),
    )
    .unwrap();
    let prov_json = format!(
        r#"{{"schema":1,"product":"Zenith","version":"0.2.0","channel":"stable","target":"linux-x86_64","os":"linux","arch":"x86_64","visibility":"public","repo":"TANK-12/Zenith","binaries":{{"zenithd":"{elf_sha}","zenith-host":"{elf_sha}"}},"build_id":"fedcba9876543210"}}"#
    );
    fs::write(pkg_root.join("zenith-release.json"), &prov_json).unwrap();
    let good_tar = s.root.join("good.tar.gz");
    let st = std::process::Command::new("tar")
        .args(["-czf"])
        .arg(&good_tar)
        .arg("-C")
        .arg(s.root.join("pkg-src"))
        .arg("zenith-0.2.0-linux-x86_64")
        .status()
        .unwrap();
    assert!(st.success());
    let good_bytes = fs::read(&good_tar).unwrap();
    let good_sha = crate::crypto::hex(&crate::crypto::sha256(&good_bytes));

    // Malicious tar with `../escape.txt`
    let mut bad_tar_raw = Vec::new();
    let mut hdr = [0u8; 512];
    let bad_name = b"zenith-0.2.0-linux-x86_64/../escape.txt";
    hdr[..bad_name.len()].copy_from_slice(bad_name);
    hdr[100..108].copy_from_slice(b"0000644\0");
    hdr[124..136].copy_from_slice(b"00000000004\0");
    hdr[156] = b'0';
    hdr[148..156].copy_from_slice(b"        ");
    let csum: u64 = hdr.iter().map(|&b| u64::from(b)).sum();
    let csum_s = format!("{csum:06o}\0 ");
    hdr[148..156].copy_from_slice(csum_s.as_bytes());
    bad_tar_raw.extend_from_slice(&hdr);
    let mut data_blk = [0u8; 512];
    data_blk[..4].copy_from_slice(b"evil");
    bad_tar_raw.extend_from_slice(&data_blk);
    bad_tar_raw.extend_from_slice(&[0u8; 1024]);
    let mut gz_child = std::process::Command::new("gzip")
        .arg("-c")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    gz_child
        .stdin
        .take()
        .unwrap()
        .write_all(&bad_tar_raw)
        .unwrap();
    let bad_tar_bytes = gz_child.wait_with_output().unwrap().stdout;
    let bad_tar_sha = crate::crypto::hex(&crate::crypto::sha256(&bad_tar_bytes));

    // Controllable mock loopback release server.
    #[derive(Clone)]
    struct MockFeed {
        manifest: String,
        asset: Vec<u8>,
        slow_ms: u64,
    }
    let feed_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let feed_port = feed_listener.local_addr().unwrap().port();
    let manifest_url = format!("http://127.0.0.1:{feed_port}/release-manifest.json");
    let asset_url = format!("http://127.0.0.1:{feed_port}/zenith-0.2.0-linux-x86_64.tar.gz");
    let feed = Arc::new(Mutex::new(MockFeed {
        manifest: "{}".into(),
        asset: Vec::new(),
        slow_ms: 0,
    }));
    let feed_bg = Arc::clone(&feed);
    std::thread::spawn(move || {
        for conn in feed_listener.incoming().flatten() {
            let mut s = conn;
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let cfg = feed_bg.lock().unwrap().clone();
            if req.starts_with("GET /release-manifest.json") {
                let body = cfg.manifest.as_bytes();
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(body);
            } else if req.starts_with("GET /zenith-0.2.0-linux-x86_64.tar.gz") {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/gzip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    cfg.asset.len()
                );
                let _ = s.write_all(head.as_bytes());
                if cfg.slow_ms > 0 {
                    for chunk in cfg.asset.chunks(64) {
                        if s.write_all(chunk).is_err() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(cfg.slow_ms));
                    }
                } else {
                    let _ = s.write_all(&cfg.asset);
                }
            } else {
                let _ = s.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        }
    });

    let wait_idle = |c: &Client| -> Value {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            let v = c.get("/api/updates").json();
            if v.get("busy") == Some(&Value::Bool(false)) {
                return v;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        c.get("/api/updates").json()
    };

    // Start offline test first against an unreachable port.
    let dead_port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let make_prov = |url: String| crate::updates::Provenance {
        version: "0.1.0".into(),
        kind: "public".into(),
        eligible: true,
        reason: "Verified test bundle".into(),
        visibility: "public".into(),
        channel_id: "linux-x86_64".into(),
        channel_label: "Linux x86-64 · Archive (.tar.gz)".into(),
        manifest_target: "linux-x86_64".into(),
        install_mode: "side-by-side".into(),
        os: "linux".into(),
        arch: "x86_64".into(),
        managed_by: None,
        manager_command: None,
        next_step: "Side-by-side upgrade.".into(),
        build_id: "0123456789abcdef".into(),
        manifest_url: Some(url),
        is_loopback_feed: true,
        bundle_root: Some(s.root.join("repo")),
        daemon_path: None,
        host_path: None,
    };

    // Offline check -> phase == "offline".
    let off_srv = Server::bind_with_provenance(
        s.config(),
        Some(make_prov(format!(
            "http://127.0.0.1:{dead_port}/release-manifest.json"
        ))),
    )
    .unwrap();
    let off_c = Client {
        port: off_srv.port(),
        token: off_srv.token(),
    };
    std::thread::spawn(move || off_srv.run());
    assert_eq!(off_c.post("/api/updates/check", "{}").status, 200);
    assert_eq!(wait_idle(&off_c).str_of("phase"), Some("offline"));

    // Main server pointed at live mock loopback feed.
    let srv = Server::bind_with_provenance(s.config(), Some(make_prov(manifest_url))).unwrap();
    let c = Client {
        port: srv.port(),
        token: srv.token(),
    };
    std::thread::spawn(move || srv.run());

    // 1. Corrupt/wrong product manifest -> "cannot_verify".
    feed.lock().unwrap().manifest = r#"{"project":"Other","version":"0.2.0","files":[]}"#.into();
    assert_eq!(c.post("/api/updates/check", "{}").status, 200);
    assert_eq!(wait_idle(&c).str_of("phase"), Some("cannot_verify"));

    // 2. Corrupt download bytes (digest mismatch) -> "cannot_verify".
    let mk_manifest = |size: usize, sha: &str| {
        format!(
            r#"{{"project":"Zenith","version":"0.2.0","tag":"v0.2.0","visibility":"public","files":[{{"target":"linux-x86_64","os":"linux","arch":"x86_64","name":"zenith-0.2.0-linux-x86_64.tar.gz","size_bytes":{size},"sha256":"{sha}","asset_url":"{asset_url}"}}]}}"#
        )
    };
    {
        let mut f = feed.lock().unwrap();
        f.manifest = mk_manifest(good_bytes.len(), &good_sha);
        let mut corrupt = good_bytes.clone();
        corrupt[0] ^= 0xFF;
        f.asset = corrupt;
        f.slow_ms = 0;
    }
    assert_eq!(c.post("/api/updates/check", "{}").status, 200);
    assert_eq!(wait_idle(&c).str_of("phase"), Some("available"));
    assert_eq!(
        c.post(
            "/api/updates/download",
            &format!(r#"{{"version":"0.2.0","sha256":"{good_sha}"}}"#)
        )
        .status,
        200
    );
    let after_corrupt = wait_idle(&c);
    assert_eq!(after_corrupt.str_of("phase"), Some("cannot_verify"));
    assert!(after_corrupt.str_of("message").unwrap().contains("SHA-256"));

    // 3. Path-traversal tar with matching SHA-256 -> rejected by archive validator!
    {
        let mut f = feed.lock().unwrap();
        f.manifest = mk_manifest(bad_tar_bytes.len(), &bad_tar_sha);
        f.asset = bad_tar_bytes.clone();
    }
    assert_eq!(c.post("/api/updates/check", "{}").status, 200);
    assert_eq!(wait_idle(&c).str_of("phase"), Some("available"));
    assert_eq!(
        c.post(
            "/api/updates/download",
            &format!(r#"{{"version":"0.2.0","sha256":"{bad_tar_sha}"}}"#)
        )
        .status,
        200
    );
    let after_trav = wait_idle(&c);
    assert_eq!(after_trav.str_of("phase"), Some("cannot_verify"));
    assert!(after_trav
        .str_of("message")
        .unwrap()
        .contains("Archive safety"));

    // 4. Slow download cancelled mid-transfer -> "cancelled".
    {
        let mut f = feed.lock().unwrap();
        f.manifest = mk_manifest(good_bytes.len(), &good_sha);
        f.asset = good_bytes.clone();
        f.slow_ms = 25;
    }
    assert_eq!(c.post("/api/updates/check", "{}").status, 200);
    assert_eq!(wait_idle(&c).str_of("phase"), Some("available"));
    assert_eq!(
        c.post(
            "/api/updates/download",
            &format!(r#"{{"version":"0.2.0","sha256":"{good_sha}"}}"#)
        )
        .status,
        200
    );
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(c.post("/api/updates/cancel", "{}").status, 200);
    assert_eq!(wait_idle(&c).str_of("phase"), Some("cancelled"));

    // 5. Valid retry stages cleanly; unconfirmed apply gets 400; tampered staged file gets 409!
    feed.lock().unwrap().slow_ms = 0;
    assert_eq!(
        c.post(
            "/api/updates/download",
            &format!(r#"{{"version":"0.2.0","sha256":"{good_sha}"}}"#)
        )
        .status,
        200
    );
    let staged = wait_idle(&c);
    assert_eq!(staged.str_of("phase"), Some("staged"));
    assert_eq!(
        c.post(
            "/api/updates/apply",
            &format!(r#"{{"version":"0.2.0","sha256":"{good_sha}","confirmed":false}}"#)
        )
        .status,
        400
    );
    let staged_path = staged
        .get("staged")
        .and_then(|st| st.str_of("stagedPath"))
        .unwrap();
    fs::write(staged_path, b"tampered-on-disk").unwrap();
    assert_eq!(
        c.post(
            "/api/updates/apply",
            &format!(r#"{{"version":"0.2.0","sha256":"{good_sha}","confirmed":true}}"#)
        )
        .status,
        409
    );
}

#[test]
fn updates_homebrew_channel_refuses_direct_download_and_apply() {
    let s = Scratch::new();
    let prov = crate::updates::Provenance {
        version: "0.1.0".into(),
        kind: "public".into(),
        eligible: true,
        reason: "Verified Homebrew-managed release.".into(),
        visibility: "public".into(),
        channel_id: "macos-homebrew".into(),
        channel_label: "macOS · Managed by Homebrew".into(),
        manifest_target: "macos-universal".into(),
        install_mode: "package-manager".into(),
        os: "macos".into(),
        arch: "aarch64".into(),
        managed_by: Some("Homebrew".into()),
        manager_command: Some("brew upgrade --cask zenith".into()),
        next_step: "Run brew upgrade --cask zenith.".into(),
        build_id: "0123456789abcdef".into(),
        manifest_url: Some(
            "https://github.com/TANK-12/Zenith/releases/latest/download/release-manifest.json"
                .into(),
        ),
        is_loopback_feed: false,
        bundle_root: Some(s.root.join("repo")),
        daemon_path: None,
        host_path: None,
    };
    let srv = Server::bind_with_provenance(s.config(), Some(prov)).unwrap();
    let c = Client {
        port: srv.port(),
        token: srv.token(),
    };
    std::thread::spawn(move || srv.run());
    let dl = c.post(
        "/api/updates/download",
        &format!(r#"{{"version":"0.2.0","sha256":"{}"}}"#, "a".repeat(64)),
    );
    assert_eq!(dl.status, 409);
    assert!(dl.text().contains("brew upgrade --cask zenith"));
    let ap = c.post(
        "/api/updates/apply",
        &format!(
            r#"{{"version":"0.2.0","sha256":"{}","confirmed":true}}"#,
            "a".repeat(64)
        ),
    );
    assert_eq!(ap.status, 409);
    assert!(ap.text().contains("brew upgrade --cask zenith"));
}

#[test]
fn updates_stop_local_service_stops_live_daemon_and_refuses_foreign_home() {
    let s = Scratch::new();
    let cfg = s.config();
    // Safe no-op when no daemon is running.
    let idle = crate::updates::stop_local_service(&cfg.home, cfg.port, false).unwrap();
    assert!(idle.contains("not running"), "{idle}");

    // Start live zenithd; it writes ZENITH_HOME/runtime/service.json.
    let srv = Server::bind(cfg.clone()).unwrap();
    let port = srv.port();
    let handle = std::thread::spawn(move || srv.run());

    // Foreign home must NOT stop our live daemon.
    let foreign = Scratch::new();
    let f_cfg = foreign.config();
    let foreign_res = crate::updates::stop_local_service(&f_cfg.home, port, false).unwrap();
    assert!(foreign_res.contains("not running"), "{foreign_res}");

    // Matching home stops the running zenithd cleanly via authenticated /api/system/shutdown
    // and with pause_watcher=true writes the osHandoff pause marker for external Setup.
    let stopped = crate::updates::stop_local_service(&cfg.home, port, true).unwrap();
    assert!(stopped.contains("Stopped zenithd"), "{stopped}");
    handle.join().unwrap();

    let persisted = crate::updates::PersistedState::load(&cfg.home);
    let pause = persisted
        .os_handoff
        .expect("--for-update must save an osHandoff pause marker");
    assert_eq!(pause.kind, "windows-setup");
    assert_eq!(pause.target_version, "external");

    // Calling stop again after shutdown is a clean no-op.
    let after = crate::updates::stop_local_service(&cfg.home, port, false).unwrap();
    assert!(after.contains("not running"), "{after}");
}

#[test]
fn updates_windows_setup_loopback_validates_inno_x64_and_writes_os_handoff() {
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    let s = Scratch::new();

    let build_inno = |app_name: &str, ver: &str, arch_a: &str, arch_64: &str| -> Vec<u8> {
        let pack_blk = |raw: &[u8]| -> Vec<u8> {
            let mut chunks = Vec::new();
            for part in raw.chunks(4096) {
                chunks.extend_from_slice(&crate::pkg_verify::crc32(part).to_le_bytes());
                chunks.extend_from_slice(part);
            }
            let mut hb = Vec::with_capacity(9);
            hb.extend_from_slice(&(chunks.len() as u64).to_le_bytes());
            hb.push(0);
            let mut out = Vec::new();
            out.extend_from_slice(&crate::pkg_verify::crc32(&hb).to_le_bytes());
            out.extend_from_slice(&hb);
            out.extend_from_slice(&chunks);
            out
        };
        let mut strs = vec![""; 32];
        strs[0] = app_name;
        strs[9] = ver;
        strs[30] = arch_a;
        strs[31] = arch_64;
        let mut b0 = Vec::new();
        for item in strs
            .iter()
            .copied()
            .chain([r"{app}\zenith.exe", r"{app}\zenithd.exe"])
        {
            let units: Vec<u16> = item.encode_utf16().collect();
            b0.extend_from_slice(&((units.len() * 2) as u32).to_le_bytes());
            for u in units {
                b0.extend_from_slice(&u.to_le_bytes());
            }
        }
        let enc_body = [0u8; 49];
        let mut setup0 = Vec::new();
        let mut banner = [0u8; 64];
        let vb = b"Inno Setup Setup Data (6.7.0)";
        banner[..vb.len()].copy_from_slice(vb);
        setup0.extend_from_slice(&banner);
        setup0.extend_from_slice(&crate::pkg_verify::crc32(&enc_body).to_le_bytes());
        setup0.extend_from_slice(&enc_body);
        setup0.extend_from_slice(&pack_blk(&b0));
        setup0.extend_from_slice(&pack_blk(b"entries"));
        let mut setup1 = b"zlb\x1a".to_vec();
        setup1.extend_from_slice(&[0u8; 32]);
        let setup_exe = pack_blk(b"MZ_SETUP_E32");
        let raw_ptr = 0x80 + 24 + 0xE0 + 40;
        let pe_end = raw_ptr + 128;
        let off1 = pe_end;
        let off0 = off1 + setup1.len();
        let off_exe = off0 + setup0.len();
        let total_sz = off_exe + setup_exe.len();
        let mut out = vec![0u8; pe_end];
        out[0..2].copy_from_slice(b"MZ");
        out[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        out[0x80..0x84].copy_from_slice(b"PE\0\0");
        out[0x84..0x86].copy_from_slice(&0x014Cu16.to_le_bytes());
        out[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
        out[0x94..0x96].copy_from_slice(&0xE0u16.to_le_bytes());
        out[0x96..0x98].copy_from_slice(&0x0102u16.to_le_bytes());
        out[0x98..0x9A].copy_from_slice(&0x010Bu16.to_le_bytes());
        let sec = 0x80 + 24 + 0xE0;
        out[sec..sec + 5].copy_from_slice(b".rsrc");
        out[sec + 16..sec + 20].copy_from_slice(&128u32.to_le_bytes());
        out[sec + 20..sec + 24].copy_from_slice(&(raw_ptr as u32).to_le_bytes());
        let mut tbl = Vec::new();
        tbl.extend_from_slice(b"rDlPtS\xcd\xe6\xd7{\x0b*");
        tbl.extend_from_slice(&2u32.to_le_bytes());
        tbl.extend_from_slice(&(total_sz as u64).to_le_bytes());
        tbl.extend_from_slice(&(off_exe as u64).to_le_bytes());
        tbl.extend_from_slice(&12u32.to_le_bytes());
        tbl.extend_from_slice(&0x1122_3344u32.to_le_bytes());
        tbl.extend_from_slice(&(off0 as u64).to_le_bytes());
        tbl.extend_from_slice(&(off1 as u64).to_le_bytes());
        tbl.extend_from_slice(&0u32.to_le_bytes());
        tbl.extend_from_slice(&crate::pkg_verify::crc32(&tbl).to_le_bytes());
        out[raw_ptr + 16..raw_ptr + 16 + 64].copy_from_slice(&tbl);
        out.extend_from_slice(&setup1);
        out.extend_from_slice(&setup0);
        out.extend_from_slice(&setup_exe);
        out
    };

    let good_exe = build_inno("Zenith", "0.2.0", "x64compatible", "x64compatible");
    let good_sha = crate::crypto::hex(&crate::crypto::sha256(&good_exe));
    let bad_arch_exe = build_inno("Zenith", "0.2.0", "x86", "x86");
    let bad_arch_sha = crate::crypto::hex(&crate::crypto::sha256(&bad_arch_exe));
    let bad_ver_exe = build_inno("Zenith", "0.9.9", "x64compatible", "x64compatible");
    let bad_ver_sha = crate::crypto::hex(&crate::crypto::sha256(&bad_ver_exe));

    let feed_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let feed_port = feed_listener.local_addr().unwrap().port();
    let manifest_url = format!("http://127.0.0.1:{feed_port}/release-manifest.json");
    let asset_url = format!("http://127.0.0.1:{feed_port}/Zenith-Setup-0.2.0.exe");
    let state = Arc::new(Mutex::new((String::new(), Vec::<u8>::new())));
    let st_bg = Arc::clone(&state);
    std::thread::spawn(move || {
        for conn in feed_listener.incoming().flatten() {
            let mut sock = conn;
            let mut buf = [0u8; 2048];
            let n = sock.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let (man, asset) = st_bg.lock().unwrap().clone();
            if req.starts_with("GET /release-manifest.json") {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    man.len()
                );
                let _ = sock.write_all(head.as_bytes());
                let _ = sock.write_all(man.as_bytes());
            } else if req.starts_with("GET /Zenith-Setup-0.2.0.exe") {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    asset.len()
                );
                let _ = sock.write_all(head.as_bytes());
                let _ = sock.write_all(&asset);
            }
        }
    });

    let prov = crate::updates::Provenance {
        version: "0.1.0".into(),
        kind: "public".into(),
        eligible: true,
        reason: "Verified Windows Setup bundle".into(),
        visibility: "public".into(),
        channel_id: "windows-x86_64-setup".into(),
        channel_label: "Windows x64 · Setup installer (.exe)".into(),
        manifest_target: "windows-x86_64-setup".into(),
        install_mode: "os-handoff".into(),
        os: "windows".into(),
        arch: "x86_64".into(),
        managed_by: None,
        manager_command: None,
        next_step: "Opens verified Windows Setup.".into(),
        build_id: "0123456789abcdef".into(),
        manifest_url: Some(manifest_url),
        is_loopback_feed: true,
        bundle_root: Some(s.root.join("repo")),
        daemon_path: None,
        host_path: None,
    };
    let cfg = s.config();
    let srv = Server::bind_with_provenance(cfg.clone(), Some(prov)).unwrap();
    let c = Client {
        port: srv.port(),
        token: srv.token(),
    };
    std::thread::spawn(move || srv.run());

    let wait_idle = |c: &Client| -> Value {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            let v = c.get("/api/updates").json();
            if v.get("busy") == Some(&Value::Bool(false)) {
                return v;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        c.get("/api/updates").json()
    };
    let mk_man = |sz: usize, sha: &str| {
        format!(
            r#"{{"project":"Zenith","version":"0.2.0","tag":"v0.2.0","visibility":"public","files":[{{"target":"windows-x86_64-setup","os":"windows","arch":"x86_64","name":"Zenith-Setup-0.2.0.exe","size_bytes":{sz},"sha256":"{sha}","asset_url":"{asset_url}"}}]}}"#
        )
    };

    // 1. Wrong-arch Inno x86 rejected even with matching SHA-256!
    *state.lock().unwrap() = (mk_man(bad_arch_exe.len(), &bad_arch_sha), bad_arch_exe);
    assert_eq!(c.post("/api/updates/check", "{}").status, 200);
    assert_eq!(wait_idle(&c).str_of("phase"), Some("available"));
    assert_eq!(
        c.post(
            "/api/updates/download",
            &format!(r#"{{"version":"0.2.0","sha256":"{bad_arch_sha}"}}"#)
        )
        .status,
        200
    );
    let r1 = wait_idle(&c);
    assert_eq!(r1.str_of("phase"), Some("cannot_verify"));
    assert!(r1
        .str_of("message")
        .unwrap()
        .contains("ArchitecturesAllowed"));

    // 2. Wrong AppVersion inside Setup0 rejected!
    *state.lock().unwrap() = (mk_man(bad_ver_exe.len(), &bad_ver_sha), bad_ver_exe);
    assert_eq!(c.post("/api/updates/check", "{}").status, 200);
    assert_eq!(wait_idle(&c).str_of("phase"), Some("available"));
    assert_eq!(
        c.post(
            "/api/updates/download",
            &format!(r#"{{"version":"0.2.0","sha256":"{bad_ver_sha}"}}"#)
        )
        .status,
        200
    );
    let r2 = wait_idle(&c);
    assert_eq!(r2.str_of("phase"), Some("cannot_verify"));
    assert!(r2.str_of("message").unwrap().contains("AppVersion"));

    // 3. Valid Inno x64 stages cleanly and apply writes osHandoff pause marker to state.json!
    *state.lock().unwrap() = (mk_man(good_exe.len(), &good_sha), good_exe);
    assert_eq!(c.post("/api/updates/check", "{}").status, 200);
    assert_eq!(wait_idle(&c).str_of("phase"), Some("available"));
    assert_eq!(
        c.post(
            "/api/updates/download",
            &format!(r#"{{"version":"0.2.0","sha256":"{good_sha}"}}"#)
        )
        .status,
        200
    );
    let r3 = wait_idle(&c);
    assert_eq!(r3.str_of("phase"), Some("staged"), "{r3:?}");
    let ap = c.post(
        "/api/updates/apply",
        &format!(r#"{{"version":"0.2.0","sha256":"{good_sha}","confirmed":true}}"#),
    );
    assert_eq!(ap.status, 200, "{}", ap.text());
    assert_eq!(ap.json().str_of("phase"), Some("handoff_ready"));
    let persisted = crate::updates::PersistedState::load(&cfg.home);
    let oh = persisted
        .os_handoff
        .expect("osHandoff marker must be saved");
    assert_eq!(oh.kind, "windows-setup");
    assert_eq!(oh.target_version, "0.2.0");
}
