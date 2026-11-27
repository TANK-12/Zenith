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
    Answer::Zenithd(Health { pid: None })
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
    assert_eq!(read_health(HEALTH), Some(Health { pid: None }));
    let with_pid = "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\n\r\n\
                    {\"name\":\"zenithd\",\"version\":\"0.0.0\",\"pid\":4242,\"store\":\"open\"}";
    assert_eq!(read_health(with_pid), Some(Health { pid: Some(4242) }));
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
        Answer::Zenithd(Health { pid: Some(pid) }) => {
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
