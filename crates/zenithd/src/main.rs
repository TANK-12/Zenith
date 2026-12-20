//! The zenithd command: runs the core service, or repairs and moves the
//! store from the command line when no browser can.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::ExitCode;
use std::time::Duration;
use zenithd::core::{describe_change, Core};
use zenithd::{Config, Server};

const HELP: &str = "zenithd: Zenith's core service

Usage:
  zenithd [serve] [--safe-mode]  run the service on 127.0.0.1 (port 47860, ZENITH_PORT)
                                 --safe-mode starts cleanly with all mods paused
  zenithd status                 list the store's parts, versions and notices
  zenithd recover                check and repair the store
  zenithd rollback UNIT          roll a part back one version
  zenithd roll-forward UNIT      undo the latest rollback of a part
  zenithd import --dry-run       say what would come over from Forge's settings
                                 (FORGE_CONFIG); writes nothing
  zenithd signin-reset           forget a forgotten passcode and unlock Zenith
                                 (works whether zenithd is running or not)
  zenithd stop [--for-update]    gracefully stop the running zenithd for this home
                                 (authenticated via runtime/service.json; --for-update
                                 pauses zenith-host auto-respawn while Setup writes)
  zenithd --version              print the version and exit

Home: ZENITH_HOME (default ~/.local/share/zenith, or %LOCALAPPDATA%\\Zenith on Windows).
Repo: ZENITH_REPO. SEED bridge: ZENITH_SEED_URL (default http://127.0.0.1:8544).
recover, rollback and roll-forward refuse while zenithd is running:
use its recovery page then, at http://127.0.0.1:PORT/recovery.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    if matches!(words.as_slice(), ["-V" | "--version" | "version"]) {
        println!("zenithd {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let mut config = Config::from_env();
    match words.as_slice() {
        [] | ["serve"] => serve(config),
        ["--safe-mode"] | ["serve", "--safe-mode"] | ["--safe-mode", "serve"] => {
            config.safe_mode = true;
            serve(config)
        }
        ["status"] => status(config),
        ["recover"] => offline(config, |core| {
            let said = core.repair();
            if core.settings.is_some() {
                Ok(said)
            } else {
                Err(said)
            }
        }),
        ["rollback", unit] => offline(config, |core| core.rollback(unit)),
        ["roll-forward", unit] => offline(config, |core| core.roll_forward(unit)),
        ["import", "--dry-run"] => import_dry_run(config),
        ["signin-reset"] => signin_reset(config),
        ["stop"] => match zenithd::updates::stop_local_service(&config.home, config.port, false) {
            Ok(msg) => {
                println!("{msg}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("zenithd stop: {e}");
                ExitCode::FAILURE
            }
        },
        ["stop", "--for-update"] => {
            match zenithd::updates::stop_local_service(&config.home, config.port, true) {
                Ok(msg) => {
                    println!("{msg}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("zenithd stop: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        ["finish-handoff", port_s, pid_s] => {
            let Ok(port) = port_s.parse::<u16>() else {
                eprintln!("zenithd finish-handoff: invalid port {port_s:?}");
                return ExitCode::from(2);
            };
            let Ok(old_pid) = pid_s.parse::<u32>() else {
                eprintln!("zenithd finish-handoff: invalid pid {pid_s:?}");
                return ExitCode::from(2);
            };
            match zenithd::updates::run_finish_handoff(&config, port, old_pid) {
                Ok(msg) => {
                    println!("{msg}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("zenithd finish-handoff: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        ["import", ..] => {
            eprintln!(
                "Only zenithd import --dry-run exists: bringing Forge's settings over waits until Emerson confirms ADR-008 (fresh copies, checked and redone)."
            );
            ExitCode::from(2)
        }
        ["-h" | "--help" | "help"] => {
            println!("{HELP}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{HELP}");
            ExitCode::from(2)
        }
    }
}

fn serve(config: Config) -> ExitCode {
    let home = config.home.display().to_string();
    match Server::bind(config) {
        Ok(server) => {
            println!(
                "zenithd: listening on http://127.0.0.1:{} (home {home})",
                server.port()
            );
            for n in server.notices().iter().rev() {
                println!("zenithd: {n}");
            }
            server.run();
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("zenithd: could not listen: {e}");
            ExitCode::FAILURE
        }
    }
}

fn import_dry_run(config: Config) -> ExitCode {
    let rules_path = config
        .repo
        .join("crates")
        .join("zenithd")
        .join("registry")
        .join("import-forge.json");
    let rules = match std::fs::read_to_string(&rules_path)
        .map_err(|e| e.to_string())
        .and_then(|t| zenithd::json::parse(&t).map_err(|e| e.to_string()))
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("Could not read {}: {e}", rules_path.display());
            return ExitCode::FAILURE;
        }
    };
    let registry = match zenithd::import::repo_registry(&config) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("Could not read Zenith's settings registry: {e}");
            return ExitCode::FAILURE;
        }
    };
    match zenithd::import::dry_run(&config, &registry, &rules) {
        Ok(report) => {
            print!(
                "{}",
                report.text(&config.forge_config.display().to_string())
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}.");
            ExitCode::FAILURE
        }
    }
}

/// Forgets the passcode and unlocks Zenith for this home: through the
/// zenithd running for it (it keeps the sign-in in memory, and takes the
/// reset only with the key it wrote into this home at start), or in the
/// file when none runs for it. A damaged sign-in file is set aside, never
/// deleted.
fn signin_reset(config: Config) -> ExitCode {
    let live = zenithd::signin::read_reset_key(&config.home)
        .filter(|k| zenithd_pid(k.port) == Some(k.pid));
    let offline = || zenithd::signin::SignIn::load(&config.home).0.reset();
    let done = match &live {
        Some(key) => reset_running(key),
        // No zenithd answers by this home's key. One may still answer on the
        // configured port: for another home it is left alone; for this home
        // (or one that cannot say) a reset of the file alone would be undone
        // by its next save, so nothing is changed.
        None => match health(config.port) {
            None => offline(),
            Some(h) => {
                let mine = zenithd::signin::home_id(&config.home);
                match h.str_of("home") {
                    Some(theirs) if theirs != mine => {
                        println!(
                            "The zenithd answering on port {} runs for another home, so it was left alone.",
                            config.port
                        );
                        offline()
                    }
                    _ => Err(format!(
                        "the zenithd on port {} runs for {} but left no reset key that matches it; restart zenithd (that writes a new key), then run zenithd signin-reset again",
                        config.port,
                        config.home.display()
                    )),
                }
            }
        },
    };
    match done {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Nothing changed: {e}.");
            ExitCode::FAILURE
        }
    }
}

/// One request to the zenithd on 127.0.0.1:`port`: a change when `post`
/// gives the token and the reset key, with no Origin (a terminal, not a
/// page). Its status and body.
fn ask(port: u16, path: &str, post: Option<(&str, &str)>) -> Result<(u16, String), String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|e| format!("zenithd did not answer ({e})"))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let host = format!("Host: 127.0.0.1:{port}\r\nConnection: close\r\n");
    let req = match post {
        Some((t, k)) => format!(
            "POST {path} HTTP/1.1\r\n{host}X-Zenith-Token: {t}\r\nX-Zenith-Reset: {k}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
        ),
        None => format!("GET {path} HTTP/1.1\r\n{host}\r\n"),
    };
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut text = String::new();
    s.read_to_string(&mut text).map_err(|e| e.to_string())?;
    let odd = || "zenithd's answer made no sense".to_string();
    let (head, body) = text.split_once("\r\n\r\n").ok_or_else(odd)?;
    let status = head
        .get(9..12)
        .and_then(|c| c.parse().ok())
        .ok_or_else(odd)?;
    Ok((status, body.to_string()))
}

fn reset_running(key: &zenithd::signin::ResetKey) -> Result<String, String> {
    let (_, session) = ask(key.port, "/api/session", None)?;
    let token = zenithd::json::parse(&session)
        .ok()
        .and_then(|v| v.str_of("token").map(str::to_string))
        .ok_or("zenithd gave no token")?;
    let (status, body) = ask(key.port, "/api/signin/reset", Some((&token, &key.secret)))?;
    let v = zenithd::json::parse(&body).map_err(|e| e.to_string())?;
    if status == 200 {
        Ok(v.str_of("said").unwrap_or("Done.").to_string())
    } else {
        Err(v.str_of("error").unwrap_or("zenithd refused").to_string())
    }
}

/// The health of the zenithd answering on `port`, if one does.
fn health(port: u16) -> Option<zenithd::json::Value> {
    let (status, body) = ask(port, "/api/health", None).ok()?;
    let v = zenithd::json::parse(&body).ok()?;
    (status == 200 && v.str_of("name") == Some(zenithd::NAME)).then_some(v)
}

/// The process id the zenithd on `port` gives in its health, if one answers there.
fn zenithd_pid(port: u16) -> Option<u64> {
    let pid = health(port)?.get("pid")?.as_f64()?;
    (pid > 0.0 && pid.fract() == 0.0).then_some(pid as u64)
}

/// Whether a zenithd answers on the configured port.
fn running(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let req = format!("GET /api/health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    if s.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut text = String::new();
    let _ = s.read_to_string(&mut text);
    text.contains("\"name\":\"zenithd\"")
}

fn offline(config: Config, act: impl FnOnce(&mut Core) -> Result<String, String>) -> ExitCode {
    if running(config.port) {
        eprintln!(
            "zenithd is running; use its recovery page at http://127.0.0.1:{}/recovery, or stop it first.",
            config.port
        );
        return ExitCode::FAILURE;
    }
    let mut core = Core::open(config);
    for n in &core.notices {
        println!("notice: {}", n.text);
    }
    match act(&mut core) {
        Ok(m) => {
            println!("{m}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Nothing changed: {e}.");
            ExitCode::FAILURE
        }
    }
}

fn status(config: Config) -> ExitCode {
    if running(config.port) {
        println!(
            "zenithd is running; its recovery page shows the store: http://127.0.0.1:{}/recovery",
            config.port
        );
        return ExitCode::SUCCESS;
    }
    let root = config.home.join("store");
    if !root.is_dir() {
        println!("There is no store at {} yet.", root.display());
        return ExitCode::SUCCESS;
    }
    let store = match zenith_core::Store::open(&root) {
        Ok(s) => s,
        Err(e) => {
            println!("The store at {} will not open: {e}", root.display());
            return ExitCode::FAILURE;
        }
    };
    for name in store.units().unwrap_or_default() {
        let cur = store
            .current(&name)
            .map(|v| v.to_string())
            .unwrap_or_else(|e| e.to_string());
        println!("{name}: version {cur} in use");
        for v in store.history(&name).unwrap_or_default() {
            let what: Vec<String> = v
                .changes
                .iter()
                .map(|e| describe_change(&e.change))
                .collect();
            println!("  version {}: {}", v.version, what.join("; "));
        }
    }
    ExitCode::SUCCESS
}
