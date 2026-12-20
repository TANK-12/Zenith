//! zenith-host's logic, run without a display: fake servers on free ports and small
//! scripts standing in for zenithd.

use super::*;
use std::net::TcpListener;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::Instant;

const HEALTH: &str = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 34\r\n\
                      Connection: close\r\n\r\n{\"name\":\"zenithd\",\"store\":\"open\"}";

/// The answer a zenithd gives with no process id (as older builds do).
fn zenithd() -> Answer {
    Answer::Zenithd(Health::default())
}

/// A folder for one test, removed when it ends.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!("zenith-host-{tag}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A server on a free port that answers every request with `answer` (None: never answers).
fn serve(answer: Option<&'static str>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf);
            match answer {
                Some(a) => {
                    let _ = s.write_all(a.as_bytes());
                }
                None => thread::sleep(Duration::from_secs(3)),
            }
        }
    });
    port
}

/// A port nothing listens on (bound, then let go).
/// A port nothing listens on. The listener is dropped before the port is used, so the
/// ports handed out are remembered: two tests running side by side never get the same one.
fn free_port() -> u16 {
    static GIVEN: std::sync::Mutex<Option<std::collections::HashSet<u16>>> =
        std::sync::Mutex::new(None);
    let mut given = GIVEN.lock().unwrap_or_else(|e| e.into_inner());
    let given = given.get_or_insert_with(std::collections::HashSet::new);
    loop {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        if given.insert(port) {
            return port;
        }
    }
}

/// An executable script standing in for zenithd.
#[cfg(unix)]
fn script(dir: &TempDir, body: &str) -> PathBuf {
    let p = dir.0.join("zenithd");
    fs::write(&p, body).unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    p
}

#[test]
fn port_comes_from_zenith_port_or_the_default() {
    assert_eq!(port_from(None), Ok(47860));
    assert_eq!(port_from(Some("47871".into())), Ok(47871));
    assert_eq!(port_from(Some(" 8080 ".into())), Ok(8080));
    for bad in ["0", "x", "70000", "", "-1"] {
        let e = port_from(Some(bad.into())).unwrap_err();
        assert!(e.contains("not a port"), "{bad}: {e}");
    }
    assert_eq!(home_url(47871), "http://127.0.0.1:47871/");
}

#[test]
fn only_zenithd_health_counts_as_zenithd() {
    assert_eq!(read_health(HEALTH), Some(Health::default()));
    let with_pid = "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\n\r\n\
                    {\"name\":\"zenithd\",\"version\":\"0.0.0\",\"pid\":4242,\"store\":\"open\"}";
    assert_eq!(
        read_health(with_pid),
        Some(Health {
            pid: Some(4242),
            version: Some("0.0.0".into()),
            ..Health::default()
        })
    );
    let json = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n";
    let not = [
        "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\n\r\n{\"name\":\"zenithd\"}"
            .to_string(),
        format!("{json}{{\"name\":\"forge\"}}"),
        // Another service that only mentions zenithd somewhere in its answer.
        format!("{json}{{\"apps\":[{{\"name\":\"zenithd\"}}]}}"),
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n{\"name\":\"zenithd\"}".to_string(),
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{\"name\":\"zenithd\"}".to_string(),
        String::new(),
    ];
    for raw in &not {
        assert_eq!(read_health(raw), None, "{raw:?}");
    }
}

#[test]
fn probe_tells_zenithd_another_program_and_nothing_apart() {
    let wait = Duration::from_millis(300);
    assert_eq!(probe(serve(Some(HEALTH)), wait), zenithd());
    let other = "HTTP/1.1 200 OK\r\n\r\n{\"name\":\"forge\"}";
    assert_eq!(probe(serve(Some(other)), wait), Answer::Other);
    // A program that takes the connection and never answers is still another program.
    assert_eq!(probe(serve(None), wait), Answer::Other);
    assert_eq!(probe(free_port(), wait), Answer::Nothing);
    // One that answers a byte at a time cannot hold the probe past its deadline.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            for b in HEALTH.bytes() {
                if s.write_all(&[b]).is_err() {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
    });
    let t0 = Instant::now();
    assert_eq!(probe(port, wait), Answer::Other);
    assert!(
        t0.elapsed() < Duration::from_millis(600),
        "{:?}",
        t0.elapsed()
    );
}

#[cfg(unix)]
#[test]
fn a_running_zenithd_is_used_and_another_program_refused() {
    let dir = TempDir::new("use");
    let never = script(&dir, "#!/bin/sh\nexit 9\n");
    let wait = Duration::from_secs(2);
    assert_eq!(
        ensure(serve(Some(HEALTH)), &never, None, wait),
        Ok(Ready::Running)
    );
    let other = "HTTP/1.1 200 OK\r\n\r\n{\"name\":\"forge\"}";
    let e = ensure(serve(Some(other)), &never, None, wait).unwrap_err();
    assert!(e.contains("did not answer as zenithd does"), "{e}");
}

#[cfg(unix)]
#[test]
fn nothing_answering_starts_zenithd_which_then_answers() {
    let dir = TempDir::new("start");
    // A stand-in zenithd: answers health on ZENITH_PORT for a few seconds, only when it was
    // asked to serve.
    let fake = script(
        &dir,
        "#!/usr/bin/env python3\n\
         import os, socket, sys\n\
         assert sys.argv[1:] == ['serve'], sys.argv\n\
         s = socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)\n\
         s.bind(('127.0.0.1', int(os.environ['ZENITH_PORT']))); s.listen(); s.settimeout(15)\n\
         print('fake zenithd up', flush=True)\n\
         try:\n    while True:\n        c, _ = s.accept(); c.recv(1024)\n\
         \x20       c.sendall(b'HTTP/1.1 200 OK\\r\\nContent-Type: application/json\\r\\n\\r\\n{\"name\":\"zenithd\"}'); c.close()\n\
         except OSError:\n    pass\n",
    );
    let log = dir.0.join("state/zenith/zenithd.log");
    let port = free_port();
    let got = ensure(port, &fake, Some(&log), Duration::from_secs(15)).unwrap();
    let Ready::Started(pid) = got else {
        panic!("not started: {got:?}")
    };
    assert!(pid > 0);
    assert_eq!(probe(port, Duration::from_millis(300)), zenithd());
    // Its output went to the log the window names.
    let mut said = String::new();
    for _ in 0..100 {
        said = fs::read_to_string(&log).unwrap_or_default();
        if !said.is_empty() {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(said.contains("fake zenithd up"), "{said:?}");
    // A second window finds it running and starts nothing.
    let never = script(&TempDir::new("second"), "#!/bin/sh\nexit 9\n");
    assert_eq!(
        ensure(port, &never, None, Duration::from_secs(2)),
        Ok(Ready::Running)
    );
    let _ = Command::new("kill").arg(pid.to_string()).status();
}

#[cfg(unix)]
#[test]
fn a_zenithd_that_fails_says_why_and_one_that_hangs_is_stopped() {
    let dir = TempDir::new("fail");
    let log = dir.0.join("zenithd.log");
    let failing = script(
        &dir,
        "#!/bin/sh\necho 'zenithd: the store could not open: disk full' >&2\nexit 3\n",
    );
    let e = ensure(free_port(), &failing, Some(&log), Duration::from_secs(5)).unwrap_err();
    assert!(e.contains("stopped as it started"), "{e}");
    assert!(e.contains("disk full"), "{e}");
    // An old reason in the log is never shown as this start's reason, and the log was
    // added to, not emptied.
    fs::write(&log, "zenithd: yesterday's failure, long since fixed\n").unwrap();
    let e = ensure(free_port(), &failing, Some(&log), Duration::from_secs(5)).unwrap_err();
    assert!(e.contains("disk full") && !e.contains("yesterday"), "{e}");
    assert!(fs::read_to_string(&log).unwrap().contains("yesterday"));

    let dir2 = TempDir::new("hang");
    let marker = dir2.0.join("still-here");
    let hanging = script(
        &dir2,
        // A wrapper whose own child hangs: the whole group is stopped, the child too.
        &format!(
            "#!/bin/sh\n(sleep 2; touch '{}') &\nwait\n",
            marker.display()
        ),
    );
    let e = ensure(free_port(), &hanging, None, Duration::from_millis(400)).unwrap_err();
    assert!(e.contains("did not answer"), "{e}");
    thread::sleep(Duration::from_millis(2300));
    assert!(
        !marker.exists(),
        "part of the hung zenithd's group kept running"
    );

    let e = ensure(
        free_port(),
        Path::new("/nonexistent/zenithd"),
        None,
        Duration::from_secs(1),
    )
    .unwrap_err();
    assert!(e.contains("could not start"), "{e}");
}

#[test]
fn zenithd_is_found_by_variable_then_beside_the_window_then_on_path() {
    let dir = TempDir::new("path");
    assert_eq!(
        zenithd_path(Some("/opt/z/zenithd".into()), None),
        PathBuf::from("/opt/z/zenithd")
    );
    let bin = format!("zenithd{}", std::env::consts::EXE_SUFFIX);
    let me = dir
        .0
        .join(format!("zenith-host{}", std::env::consts::EXE_SUFFIX));
    assert_eq!(zenithd_path(None, Some(me.clone())), PathBuf::from(&bin));
    let beside = dir.0.join(&bin);
    fs::write(&beside, b"x").unwrap();
    assert_eq!(zenithd_path(Some(String::new()), Some(me)), beside);
}

#[cfg(unix)]
#[test]
fn the_log_lives_in_the_state_folder() {
    assert_eq!(
        log_path_in(
            Some("/s".into()),
            Some("/z".into()),
            None,
            Some("/home/e".into())
        ),
        Some(PathBuf::from("/s/zenith/zenithd.log"))
    );
    assert_eq!(
        log_path_in(
            None,
            Some("/z".into()),
            Some("/local".into()),
            Some("/home/e".into())
        ),
        Some(PathBuf::from("/z/logs/zenithd.log"))
    );
    assert_eq!(
        log_path_in(None, None, Some("/local".into()), Some("/home/e".into())),
        Some(PathBuf::from("/local/Zenith/logs/zenithd.log"))
    );
    assert_eq!(
        log_path_in(None, None, None, Some("/home/e".into())),
        Some(PathBuf::from("/home/e/.local/state/zenith/zenithd.log"))
    );
    assert_eq!(
        log_path_in(Some("relative".into()), None, None, Some("/h".into())),
        Some(PathBuf::from("/h/.local/state/zenith/zenithd.log"))
    );
    assert_eq!(log_path_in(None, None, None, None), None);
    assert_eq!(
        webview_data_dir(Some("/z".into()), Some("/local".into())),
        Some(PathBuf::from("/z/webview"))
    );
    assert_eq!(
        webview_data_dir(None, Some("/local".into())),
        Some(PathBuf::from("/local/Zenith/webview"))
    );
    assert_eq!(webview_data_dir(Some("rel".into()), None), None);
}

#[test]
fn cli_arguments_reject_unknown_flags_before_opening_a_window() {
    assert_eq!(
        parse_args::<_, &str>([]),
        Ok(CliAction::Run { safe_mode: false })
    );
    assert_eq!(
        parse_args(["--safe-mode"]),
        Ok(CliAction::Run { safe_mode: true })
    );
    assert_eq!(parse_args(["--version"]), Ok(CliAction::Version));
    assert_eq!(parse_args(["-V"]), Ok(CliAction::Version));
    assert_eq!(parse_args(["--help"]), Ok(CliAction::Help));
    assert_eq!(
        parse_args(["--install-desktop"]),
        Ok(CliAction::InstallDesktop)
    );
    assert!(parse_args(["--exit-after", "500"]).is_err());
    assert!(parse_args(["--unknown"]).is_err());
    assert!(parse_args(["--version", "--extra"]).is_err());
}

#[test]
fn only_web_links_leave_for_the_browser() {
    for ok in [
        "https://example.org/a?b=c",
        "http://127.0.0.1:8453/",
        "HTTPS://X.org",
        "http://x",
    ] {
        assert!(may_open_outside(ok), "{ok}");
    }
    for bad in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "steam://run/1",
        "--help",
        "https://",
        "https:///etc/passwd",
        "http:////",
        "https://-x",
        "https://a.org/ --x",
        "https://a.org/\n",
        "https://a.org/\"quote",
        "https://a.org/\\back",
        "https://a.org/<tag>",
        "",
    ] {
        assert!(!may_open_outside(bad), "{bad:?}");
    }
}

#[test]
fn the_trouble_page_escapes_what_it_shows() {
    let page = trouble_page("Port <b>1</b> & \"x\" in /home/<e>/zenithd.log");
    assert!(page.contains("Port &lt;b&gt;1&lt;/b&gt; &amp; &quot;x&quot;"));
    assert!(page.contains("/home/&lt;e&gt;/zenithd.log"));
    assert!(!page.contains("<b>"));
    assert!(page.contains("Zenith could not open"));
}

#[cfg(unix)]
#[test]
fn two_windows_at_once_share_one_zenithd() {
    let dir = TempDir::new("race");
    // A stand-in zenithd that, like the real one, fails when the port is taken and gives
    // its process id on /api/health.
    let fake = script(
        &dir,
        "#!/usr/bin/env python3\n\
         import os, socket, sys, time\n\
         s = socket.socket()\n\
         try:\n    s.bind(('127.0.0.1', int(os.environ['ZENITH_PORT'])))\n\
         except OSError as e:\n    print('zenithd: port taken:', e, file=sys.stderr); sys.exit(1)\n\
         s.listen(); s.settimeout(6)\n\
         body = '{\"name\":\"zenithd\",\"pid\":%d}' % os.getpid()\n\
         try:\n    while True:\n        c, _ = s.accept(); c.recv(1024)\n\
         \x20       c.sendall(('HTTP/1.1 200 OK\\r\\nContent-Type: application/json\\r\\n'\n\
         \x20                  'Content-Length: %d\\r\\n\\r\\n%s' % (len(body), body)).encode()); c.close()\n\
         except OSError:\n    pass\n",
    );
    let port = free_port();
    let log = dir.0.join("zenithd.log");
    let a = {
        let (fake, log) = (fake.clone(), log.clone());
        thread::spawn(move || ensure(port, &fake, Some(&log), Duration::from_secs(5)))
    };
    let b = ensure(port, &fake, Some(&log), Duration::from_secs(5));
    let a = a.join().unwrap();
    let started: Vec<u32> = [&a, &b]
        .iter()
        .filter_map(|r| match r {
            Ok(Ready::Started(pid)) => Some(*pid),
            _ => None,
        })
        .collect();
    assert!(a.is_ok() && b.is_ok(), "{a:?} {b:?}");
    assert!(
        started.len() <= 1,
        "both said they started zenithd: {a:?} {b:?}"
    );
    // Exactly one zenithd answers, and it is the one a window said it started (if any).
    match probe(port, Duration::from_millis(500)) {
        Answer::Zenithd(Health { pid: Some(pid), .. }) => {
            if let Some(s) = started.first() {
                assert_eq!(*s, pid);
            }
            let _ = Command::new("kill").arg(pid.to_string()).status();
        }
        other => panic!("no zenithd answers: {other:?}"),
    }
}

#[test]
fn restarts_stop_after_five_within_thirty_seconds_and_resume_after_quiet() {
    let t0 = Instant::now();
    let at = |s: u64| t0 + Duration::from_secs(s);
    let mut sup = Supervisor::default();
    for s in 0..5 {
        assert_eq!(sup.record_attempt(at(s)), Ok(()), "start {}", s + 1);
    }
    let why = sup.record_attempt(at(6)).unwrap_err();
    assert!(why.contains("5 restarts within 30 seconds"), "{why}");
    assert!(sup.record_attempt(at(29)).is_err(), "still inside the 30 s");
    // 30 s after the first start that one no longer counts, so one more may go.
    assert_eq!(sup.record_attempt(at(30)), Ok(()));
    assert!(
        sup.record_attempt(at(30)).is_err(),
        "five in the last 30 s again"
    );
    // After a quiet stretch every earlier start has aged out.
    for s in 0..5 {
        assert_eq!(sup.record_attempt(at(100 + s)), Ok(()));
    }
    let mut tight = Supervisor::new(1, Duration::from_secs(2));
    assert_eq!(tight.record_attempt(at(0)), Ok(()));
    assert!(tight.record_attempt(at(1)).is_err());
    assert_eq!(tight.record_attempt(at(2)), Ok(()));
}

#[test]
fn the_desktop_entry_and_icon_install_under_the_data_folder() {
    let dir = TempDir::new("desktop");
    let data = dir.0.join("data");
    let exec = Path::new("/home/someone/Zenith/bin/zenith");
    let (icon, entry) = install_desktop(&data, exec).unwrap();
    assert_eq!(icon, data.join("icons/hicolor/scalable/apps/zenith.svg"));
    assert_eq!(entry, data.join("applications/zenith.desktop"));
    assert_eq!(fs::read_to_string(&icon).unwrap(), ICON_SVG);
    assert!(ICON_SVG.contains(r#"viewBox="0 0 64 64""#));
    let text = fs::read_to_string(&entry).unwrap();
    for line in [
        "[Desktop Entry]",
        "Type=Application",
        "Name=Zenith",
        "Comment=Personal workspace and living core",
        "Exec=/home/someone/Zenith/bin/zenith",
        "Icon=zenith",
        "Terminal=false",
        "Categories=Utility;",
        "StartupWMClass=zenith",
    ] {
        assert!(text.lines().any(|l| l == line), "{line} in {text}");
    }
    // Again: both are replaced whole, and no temporary file is left.
    install_desktop(&data, Path::new("/opt/z/zenith")).unwrap();
    assert!(fs::read_to_string(&entry)
        .unwrap()
        .contains("Exec=/opt/z/zenith\n"));
    let left: Vec<_> = fs::read_dir(data.join("applications")).unwrap().collect();
    assert_eq!(left.len(), 1);
    // A path with spaces or reserved characters is quoted and escaped.
    let odd = desktop_entry(Path::new("/home/a b/50%/$x/zenith"));
    assert!(
        odd.contains("Exec=\"/home/a b/50%%/\\\\$x/zenith\"\n"),
        "{odd}"
    );
    // Where the files go: XDG_DATA_HOME when absolute, else ~/.local/share.
    assert_eq!(
        data_home(Some("/d".into()), Some("/h".into())),
        Some(PathBuf::from("/d"))
    );
    assert_eq!(
        data_home(Some("rel".into()), Some("/h".into())),
        Some(PathBuf::from("/h/.local/share"))
    );
    assert_eq!(data_home(None, None), None);
}

#[test]
fn close_guard_pauses_its_timeout_only_while_an_unsaved_dialog_shows() {
    let mut g = CloseGuard::default();
    assert!(
        !g.on_ipc("close:allow"),
        "idle or untokened IPC from an iframe cannot close the window"
    );
    let (s1, _t1) = g.request().expect("first ask");
    assert_eq!(
        g.request(),
        None,
        "a second click while asking does not double-ask"
    );
    assert!(
        g.on_timeout(s1),
        "no prompt within the wait closes the window"
    );

    let (s2, t2) = g.request().expect("ask again after reset");
    assert!(
        !g.on_ipc("close:allow:wrong"),
        "wrong token cannot close or advance state"
    );
    assert!(
        !g.on_ipc(&format!("close:prompt:{t2}")),
        "dialog opened: do not close yet"
    );
    assert_eq!(
        g.request(),
        None,
        "second click while dialog shows keeps it open"
    );
    assert!(
        !g.on_timeout(s2),
        "fallback timer stands down once dialog is open"
    );
    assert!(
        !g.on_ipc(&format!("close:stay:{t2}")),
        "Stay cancels the close"
    );

    let (_s3, t3) = g.request().expect("a fresh close asks again");
    assert!(!g.on_ipc(&format!("close:prompt:{t3}")));
    g.reset();
    let (s4, t4) = g
        .request()
        .expect("page reload or trouble resets a wedged prompt");
    assert!(!g.on_timeout(s2), "stale timer ignored");
    assert!(
        g.on_ipc(&format!("close:allow:{t4}")),
        "Discard or clean page closes at once"
    );
    assert!(!g.on_timeout(s4), "already closed");
}

#[test]
fn enable_safe_mode_sends_session_token_to_running_zenithd() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let mut saw_safe_post = false;
        for _ in 0..3 {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let resp = if req.starts_with("GET /api/health") {
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 18\r\nConnection: close\r\n\r\n{\"safeMode\":false}"
            } else if req.starts_with("GET /api/session") {
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 19\r\nConnection: close\r\n\r\n{\"token\":\"tok1234\"}"
            } else {
                saw_safe_post = req.starts_with("POST /api/mods/safe-mode")
                    && req.contains("X-Zenith-Token: tok1234")
                    && req.contains("\"enabled\":true");
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 17\r\nConnection: close\r\n\r\n{\"safeMode\":true}"
            };
            let _ = s.write_all(resp.as_bytes());
        }
        saw_safe_post
    });

    assert!(enable_safe_mode(port, Duration::from_secs(2)).is_ok());
    assert!(handle.join().unwrap());
}

#[test]
fn read_health_and_service_matching_detect_stale_and_other_homes() {
    let raw = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n\
               {\"name\":\"zenithd\",\"version\":\"0.1.0\",\"pid\":99,\"home\":\"aaaa1111bbbb2222\",\"exeId\":\"cccc3333dddd4444\"}";
    let h = read_health(raw).unwrap();
    assert_eq!(h.pid, Some(99));
    assert_eq!(h.version.as_deref(), Some("0.1.0"));
    assert_eq!(h.home.as_deref(), Some("aaaa1111bbbb2222"));
    assert_eq!(h.exe_id.as_deref(), Some("cccc3333dddd4444"));

    let expected = ExpectedService {
        version: "0.1.0".into(),
        home: PathBuf::from("/tmp/zenith-a"),
        home_id: "aaaa1111bbbb2222".into(),
        exe_id: Some("cccc3333dddd4444".into()),
    };
    assert_eq!(health_matches(&h, &expected), ServiceMatch::Matches);

    let other_home = ExpectedService {
        home_id: "ffff9999eeee8888".into(),
        ..expected.clone()
    };
    assert_eq!(health_matches(&h, &other_home), ServiceMatch::DifferentHome);

    let newer_host = ExpectedService {
        version: "0.2.0".into(),
        ..expected.clone()
    };
    assert!(matches!(
        health_matches(&h, &newer_host),
        ServiceMatch::StaleBuild { .. }
    ));

    let same_ver_new_bin = ExpectedService {
        exe_id: Some("1111222233334444".into()),
        ..expected
    };
    assert!(matches!(
        health_matches(&h, &same_ver_new_bin),
        ServiceMatch::StaleBuild { .. }
    ));
}

#[test]
fn ensure_matching_refuses_different_home_and_unverified_stale_daemon() {
    let dir = TempDir::new("refuse-stale");
    let hid = home_id(&dir.0);
    // 1. Different home on port is refused without stopping anything.
    let other_body =
        r#"{"name":"zenithd","version":"0.1.0","pid":999999,"home":"deadbeef00001111"}"#;
    let other_resp: &'static str = Box::leak(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            other_body.len(),
            other_body
        )
        .into_boxed_str(),
    );
    let port1 = serve(Some(other_resp));
    let expected = ExpectedService {
        version: "0.2.0".into(),
        home: dir.0.clone(),
        home_id: hid.clone(),
        exe_id: Some("1111222233334444".into()),
    };
    let err1 = ensure_matching(
        port1,
        Path::new("/nonexistent/zenithd"),
        None,
        Duration::from_secs(1),
        Some(&expected),
    )
    .unwrap_err();
    assert!(err1.contains("different Zenith data folder"), "{err1}");

    // 2. Spoofed stale health with our home hash but NO runtime/service.json and NO real
    //    owned zenithd PID must be refused — never killed on health JSON alone.
    let spoof_body = format!(r#"{{"name":"zenithd","version":"0.0.0","pid":1,"home":"{hid}"}}"#);
    let spoof_resp: &'static str = Box::leak(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            spoof_body.len(),
            spoof_body
        )
        .into_boxed_str(),
    );
    let port2 = serve(Some(spoof_resp));
    let err2 = ensure_matching(
        port2,
        Path::new("/nonexistent/zenithd"),
        None,
        Duration::from_secs(1),
        Some(&expected),
    )
    .unwrap_err();
    assert!(err2.contains("could not be verified"), "{err2}");
}

#[test]
fn authenticated_shutdown_stops_stale_zenithd_with_matching_service_key() {
    let dir = TempDir::new("auth-stop");
    let hid = home_id(&dir.0);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let key = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    fs::create_dir_all(dir.0.join("runtime")).unwrap();
    fs::write(
        dir.0.join("runtime/service.json"),
        format!(
            r#"{{"pid":4242,"port":{port},"home":"{hid}","version":"0.1.0","controlKey":"{key}"}}"#
        ),
    )
    .unwrap();

    let h = thread::spawn(move || {
        let mut saw_shutdown = false;
        for _ in 0..2 {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let resp = if req.starts_with("GET /api/session") {
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 19\r\nConnection: close\r\n\r\n{\"token\":\"tok9999\"}"
                    .to_string()
            } else {
                saw_shutdown = req.starts_with("POST /api/system/shutdown")
                    && req.contains("X-Zenith-Token: tok9999")
                    && req.contains(&format!("X-Zenith-Control: {key}"))
                    && !req.contains("Origin:");
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 27\r\nConnection: close\r\n\r\n{\"ok\":true,\"stopping\":true}"
                    .to_string()
            };
            let _ = s.write_all(resp.as_bytes());
        }
        // Listener drops here, releasing the port.
        saw_shutdown
    });

    let expected = ExpectedService {
        version: "0.2.0".into(),
        home: dir.0.clone(),
        home_id: home_id(&dir.0),
        exe_id: Some("aaaa1111bbbb2222".into()),
    };
    let health = Health {
        pid: Some(4242),
        version: Some("0.1.0".into()),
        home: Some(expected.home_id.clone()),
        exe_id: None,
    };
    assert!(stop_verified_stale(port, &health, &expected, "running 0.1.0").is_ok());
    assert!(h.join().unwrap());
}

#[test]
fn verified_handoff_host_checks_pretty_json_escapes_product_and_sha256() {
    let dir = TempDir::new("handoff-verify");
    let bundle = dir.0.join("bundle");
    fs::create_dir_all(bundle.join("bin")).unwrap();
    fs::create_dir_all(dir.0.join("updates")).unwrap();
    let host_bin = bundle.join("bin/zenith-host");
    fs::write(&host_bin, b"REAL_HOST_BINARY").unwrap();
    let digest = sha256_hex(b"REAL_HOST_BINARY");
    // Pretty-printed JSON matching Python's json.dumps(..., indent=2) output.
    fs::write(
        bundle.join("zenith-release.json"),
        format!(
            "{{\n  \"schema\": 1,\n  \"product\": \"Zenith\",\n  \"version\": \"0.2.0\",\n  \"binaries\": {{\n    \"zenith-host\": \"{digest}\"\n  }}\n}}\n"
        ),
    )
    .unwrap();
    let esc = |p: &Path| p.to_string_lossy().replace('\\', "\\\\");
    fs::write(
        dir.0.join("updates/handoff.json"),
        format!(
            "{{\n  \"version\": \"0.2.0\",\n  \"port\": 47860,\n  \"bundlePath\": \"{}\",\n  \"hostPath\": \"{}\"\n}}\n",
            esc(&bundle),
            esc(&host_bin)
        ),
    )
    .unwrap();

    assert_eq!(
        verified_handoff_host(&dir.0, "0.2.0", 47860),
        Some(fs::canonicalize(&host_bin).unwrap())
    );

    // Wrong product must be refused.
    fs::write(
        bundle.join("zenith-release.json"),
        format!(
            "{{\n  \"schema\": 1,\n  \"product\": \"OtherApp\",\n  \"version\": \"0.2.0\",\n  \"binaries\": {{\n    \"zenith-host\": \"{digest}\"\n  }}\n}}\n"
        ),
    )
    .unwrap();
    assert_eq!(verified_handoff_host(&dir.0, "0.2.0", 47860), None);

    // Top-level zenith-host outside binaries must be refused.
    fs::write(
        bundle.join("zenith-release.json"),
        format!(
            "{{\n  \"schema\": 1,\n  \"product\": \"Zenith\",\n  \"version\": \"0.2.0\",\n  \"zenith-host\": \"{digest}\"\n}}\n"
        ),
    )
    .unwrap();
    assert_eq!(verified_handoff_host(&dir.0, "0.2.0", 47860), None);

    // Restore valid provenance and tamper binary -> refused.
    fs::write(
        bundle.join("zenith-release.json"),
        format!(
            "{{\n  \"schema\": 1,\n  \"product\": \"Zenith\",\n  \"version\": \"0.2.0\",\n  \"binaries\": {{\n    \"zenith-host\": \"{digest}\"\n  }}\n}}\n"
        ),
    )
    .unwrap();
    fs::write(&host_bin, b"TAMPERED_HOST").unwrap();
    assert_eq!(verified_handoff_host(&dir.0, "0.2.0", 47860), None);
}

#[test]
fn active_delegation_and_pending_handoff_ttl_work_safely() {
    let dir = TempDir::new("active-delegate");
    let old_bundle = dir.0.join("old-0.1.0");
    let new_bundle = dir.0.join("new-0.2.0");
    let src_bundle = dir.0.join("src-checkout");
    fs::create_dir_all(old_bundle.join("bin")).unwrap();
    fs::create_dir_all(new_bundle.join("bin")).unwrap();
    fs::create_dir_all(src_bundle.join("bin")).unwrap();
    fs::create_dir_all(src_bundle.join(".git")).unwrap();
    fs::create_dir_all(dir.0.join("updates")).unwrap();

    let old_host = old_bundle.join("bin/zenith-host");
    let new_host = new_bundle.join("bin/zenith-host");
    let src_host = src_bundle.join("bin/zenith-host");
    fs::write(&old_host, b"HOST_010").unwrap();
    fs::write(&new_host, b"HOST_020").unwrap();
    fs::write(&src_host, b"HOST_SRC").unwrap();

    let d1 = sha256_hex(b"HOST_010");
    let d2 = sha256_hex(b"HOST_020");
    fs::write(
        old_bundle.join("zenith-release.json"),
        format!(
            "{{\n  \"schema\": 1,\n  \"product\": \"Zenith\",\n  \"version\": \"0.1.0\",\n  \"binaries\": {{\n    \"zenith-host\": \"{d1}\"\n  }}\n}}\n"
        ),
    )
    .unwrap();
    fs::write(
        new_bundle.join("zenith-release.json"),
        format!(
            "{{\n  \"schema\": 1,\n  \"product\": \"Zenith\",\n  \"version\": \"0.2.0\",\n  \"binaries\": {{\n    \"zenith-host\": \"{d2}\"\n  }}\n}}\n"
        ),
    )
    .unwrap();

    let esc = |p: &Path| p.to_string_lossy().replace('\\', "\\\\");
    fs::write(
        dir.0.join("updates/state.json"),
        format!(
            "{{\n  \"active\": {{\n    \"version\": \"0.2.0\",\n    \"bundlePath\": \"{}\",\n    \"hostPath\": \"{}\"\n  }},\n  \"pending\": {{\n    \"action\": \"upgrade\",\n    \"startedAt\": 100000\n  }}\n}}\n",
            esc(&new_bundle),
            esc(&new_host)
        ),
    )
    .unwrap();

    // Packaged 0.1.0 delegates to verified active 0.2.0.
    let canon_new = fs::canonicalize(&new_host).unwrap();
    assert_eq!(
        should_delegate_active(Some(&old_host), &dir.0, false, false),
        Some(canon_new.clone())
    );
    // Already running 0.2.0 does not re-delegate.
    assert_eq!(
        should_delegate_active(Some(&new_host), &dir.0, false, false),
        None
    );
    // Loop guard and explicit ZENITHD override prevent delegation.
    assert_eq!(
        should_delegate_active(Some(&old_host), &dir.0, true, false),
        None
    );
    assert_eq!(
        should_delegate_active(Some(&old_host), &dir.0, false, true),
        None
    );
    // Source checkout never delegates to an installed package.
    assert_eq!(
        should_delegate_active(Some(&src_host), &dir.0, false, false),
        None
    );

    // Manually installed newer 0.3.0 or private 0.1.0 build must NEVER downgrade back to 0.2.0.
    let newer_bundle = dir.0.join("manual-0.3.0");
    fs::create_dir_all(newer_bundle.join("bin")).unwrap();
    let newer_host = newer_bundle.join("bin/zenith-host");
    fs::write(&newer_host, b"HOST_030").unwrap();
    let d3 = sha256_hex(b"HOST_030");
    fs::write(
        newer_bundle.join("zenith-release.json"),
        format!(
            "{{\n  \"schema\": 1,\n  \"product\": \"Zenith\",\n  \"version\": \"0.3.0\",\n  \"visibility\": \"public\",\n  \"binaries\": {{\n    \"zenith-host\": \"{d3}\"\n  }}\n}}\n"
        ),
    )
    .unwrap();
    assert_eq!(
        should_delegate_active(Some(&newer_host), &dir.0, false, false),
        None
    );

    let priv_bundle = dir.0.join("private-0.1.0");
    fs::create_dir_all(priv_bundle.join("bin")).unwrap();
    let priv_host = priv_bundle.join("bin/zenith-host");
    fs::write(&priv_host, b"HOST_PRIV").unwrap();
    let dp = sha256_hex(b"HOST_PRIV");
    fs::write(
        priv_bundle.join("zenith-release.json"),
        format!(
            "{{\n  \"schema\": 1,\n  \"product\": \"Zenith\",\n  \"version\": \"0.1.0\",\n  \"visibility\": \"private\",\n  \"binaries\": {{\n    \"zenith-host\": \"{dp}\"\n  }}\n}}\n"
        ),
    )
    .unwrap();
    assert_eq!(
        should_delegate_active(Some(&priv_host), &dir.0, false, false),
        None
    );

    // Rollback case: active is 0.1.0 and previous is 0.2.0 -> launching 0.2.0 delegates back to 0.1.0.
    fs::write(
        dir.0.join("updates/state.json"),
        format!(
            "{{\n  \"active\": {{\n    \"version\": \"0.1.0\",\n    \"bundlePath\": \"{}\",\n    \"hostPath\": \"{}\"\n  }},\n  \"previous\": {{\n    \"version\": \"0.2.0\",\n    \"bundlePath\": \"{}\",\n    \"hostPath\": \"{}\"\n  }},\n  \"pending\": {{\n    \"action\": \"upgrade\",\n    \"startedAt\": 100000\n  }}\n}}\n",
            esc(&old_bundle),
            esc(&old_host),
            esc(&new_bundle),
            esc(&new_host)
        ),
    )
    .unwrap();
    assert_eq!(
        should_delegate_active(Some(&new_host), &dir.0, false, false),
        Some(fs::canonicalize(&old_host).unwrap())
    );

    // Pending handoff expires cleanly after PENDING_HANDOFF_TTL_MS.
    assert!(pending_handoff_active_at(&dir.0, 105_000));
    assert!(pending_handoff_active_at(
        &dir.0,
        100_000 + PENDING_HANDOFF_TTL_MS
    ));
    assert!(!pending_handoff_active_at(
        &dir.0,
        100_000 + PENDING_HANDOFF_TTL_MS + 1
    ));

    // OS installer handoff (Windows Setup) pauses watch() for OS_HANDOFF_TTL_MS and expires cleanly.
    fs::write(
        dir.0.join("updates/state.json"),
        r#"{"osHandoff":{"kind":"windows-setup","targetVersion":"0.2.0","installerPath":"C:\\staged\\Zenith-Setup-0.2.0.exe","startedAt":500000}}"#,
    )
    .unwrap();
    assert!(pending_handoff_active_at(&dir.0, 510_000));
    assert!(pending_handoff_active_at(
        &dir.0,
        500_000 + OS_HANDOFF_TTL_MS
    ));
    assert!(!pending_handoff_active_at(
        &dir.0,
        500_000 + OS_HANDOFF_TTL_MS + 1
    ));
}
