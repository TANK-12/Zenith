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
  zenithd [serve]            run the service on 127.0.0.1 (port 47860, ZENITH_PORT)
  zenithd status             list the store's parts, versions and notices
  zenithd recover            check and repair the store
  zenithd rollback UNIT      roll a part back one version
  zenithd roll-forward UNIT  undo the latest rollback of a part
  zenithd import --dry-run   say what would come over from Forge's settings
                             (FORGE_CONFIG); writes nothing
  zenithd signin-reset       forget a forgotten passcode and unlock Zenith
                             (works whether zenithd is running or not)

Home: ZENITH_HOME (default ~/.local/share/zenith). Repo: ZENITH_REPO.
recover, rollback and roll-forward refuse while zenithd is running:
use its recovery page then, at http://127.0.0.1:PORT/recovery.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let config = Config::from_env();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] | ["serve"] => serve(config),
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

/// Forgets the passcode and unlocks Zenith: through the running zenithd
/// (it keeps the sign-in in memory), or in the file when none runs. A
/// damaged sign-in file is set aside, never deleted.
fn signin_reset(config: Config) -> ExitCode {
    let done = if running(config.port) {
        reset_running(config.port)
    } else {
        zenithd::signin::SignIn::load(&config.home).0.reset()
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

/// One request to the zenithd on 127.0.0.1:`port` (a change when `token`
/// is given, with no Origin: a terminal, not a page): its status and body.
fn ask(port: u16, path: &str, token: Option<&str>) -> Result<(u16, String), String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|e| format!("zenithd did not answer ({e})"))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let host = format!("Host: 127.0.0.1:{port}\r\nConnection: close\r\n");
    let req = match token {
        Some(t) => format!(
            "POST {path} HTTP/1.1\r\n{host}X-Zenith-Token: {t}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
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

fn reset_running(port: u16) -> Result<String, String> {
    let (_, session) = ask(port, "/api/session", None)?;
    let token = zenithd::json::parse(&session)
        .ok()
        .and_then(|v| v.str_of("token").map(str::to_string))
        .ok_or("zenithd gave no token")?;
    let (status, body) = ask(port, "/api/signin/reset", Some(&token))?;
    let v = zenithd::json::parse(&body).map_err(|e| e.to_string())?;
    if status == 200 {
        Ok(v.str_of("said").unwrap_or("Done.").to_string())
    } else {
        Err(v.str_of("error").unwrap_or("zenithd refused").to_string())
    }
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
