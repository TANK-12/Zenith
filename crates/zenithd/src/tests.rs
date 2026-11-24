//! End-to-end tests: a real zenithd on a free port with a scratch home and
//! a scratch repo, driven over TCP the way a browser would.

use crate::config::Config;
use crate::json::{self, Value};
use crate::server::Server;
use crate::util::random_token;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;

const SETTINGS: &str = r#"{"settings":[
  {"id":"look.mode","group":"Look","label":"Mode","type":"choice","default":"auto","help":"Light or dark.","options":[{"value":"auto"},{"value":"light"},{"value":"dark"}]},
  {"id":"look.style","group":"Look","label":"Style","type":"choice","default":"zenith","optionsFrom":"looks"},
  {"id":"sound.level","group":"Sound","label":"Sound","type":"choice","default":"off","options":[{"value":"off"},{"value":"touches"},{"value":"full"}]},
  {"id":"sound.player","group":"Sound","label":"Music player","type":"planned"}
]}"#;

struct Scratch {
    root: PathBuf,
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
            "crates/zenithd/registry/forge.json",
            include_str!("../registry/forge.json"),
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

    fn start(&self) -> Client {
        let config = Config {
            home: self.root.join("home"),
            repo: self.repo(),
            port: 0,
            user_home: self.root.clone(),
            forge_root: self.root.join("forge"),
            forge_store: self.root.join("store-apps"),
            forge_socket: self.root.join("forge.sock"),
            forge_config: self.root.join("forge-settings.json"),
        };
        let server = Server::bind(config).unwrap();
        let client = Client {
            port: server.port(),
            token: server.token(),
        };
        std::thread::spawn(move || server.run());
        client
    }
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
        Some("Mode: dark to light"),
        "undo names the change it undid"
    );
    assert_eq!(c.mode(), "dark");
    let c2 = scratch.start();
    assert_eq!(c2.mode(), "dark");
    let redo = c2.post("/api/settings/redo", "{}").json();
    assert_eq!(redo.str_of("what"), Some("Mode: dark to light"));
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
    assert_eq!(groups[0].str_of("id"), Some("settings"));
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
