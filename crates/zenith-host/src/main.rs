//! zenith-host: Zenith's window. It makes sure zenithd answers (starting it when nothing
//! does), then shows zenithd's address in a wry webview; a link a page opens in a new window
//! goes to the system's browser. When zenithd cannot be reached it shows a plain page that
//! says why. ZENITH_HOST_EXIT_AFTER_MS closes the window that long after the first page has
//! loaded, for headless checks under GTK's Broadway backend. It exits 1 after showing the
//! trouble page, so a script can tell.
//!
//! While the window is open a watcher asks zenithd's port every second; when nothing
//! listens there any more (zenithd stopped), it starts zenithd again, at most five times in
//! 30 seconds, and tells the page (`zenith:core-restarted`) so the shell fetches its new
//! token. `zenith-host --install-desktop` installs the desktop entry and icon and exits
//! without opening a window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::WindowBuilder;
#[cfg(windows)]
use wry::WebContext;
use wry::{NewWindowResponse, PageLoadEvent, WebViewBuilder};
#[cfg(target_os = "linux")]
use zenith_host::APP_ID;
use zenith_host::{
    enable_safe_mode, ensure_matching, health_matches, home_url, log_path, may_open_outside,
    parse_args, pending_handoff_active, port_from, probe, resolve_zenith_home,
    should_delegate_active, trouble_page, verified_handoff_host, zenithd_path, Answer, CliAction,
    CloseGuard, ExpectedService, Ready, ServiceMatch, Supervisor, CLOSE_WAIT,
};
#[cfg(windows)]
use zenith_host::{system32_exe, webview_data_dir};

const HELP: &str = "zenith-host: Zenith's desktop window

Usage:
  zenith-host                    open Zenith (starts zenithd if nothing answers)
  zenith-host --safe-mode        open Zenith with all mods and tweaks paused
  zenith-host --install-desktop  install the Linux desktop entry and icon
  zenith-host --version          print the version and exit
  zenith-host --help             print this help and exit

Environment:
  ZENITH_PORT               port zenithd listens on (default 47860)
  ZENITHD                   path to zenithd (default beside zenith-host, then PATH)
  ZENITH_HOME               Zenith's data folder
  ZENITH_HOST_EXIT_AFTER_MS close that many ms after first load (headless checks)";

enum UserEvent {
    Quit,
    /// Top-level page started loading (clears any stale close dialog state).
    PageLoadStarted,
    /// Page IPC message (`close:allow:<token>`, `close:prompt:<token>`, `close:stay:<token>`).
    Ipc(String),
    /// Fallback deadline for a `CloseRequested` check.
    CloseTimeout(u64),
    /// zenithd answers again on this port after it stopped.
    Restarted(u16),
    /// A verified update or rollback activated a new host binary to hand off to.
    Relaunch(PathBuf),
    /// zenithd stopped and could not be started again: why.
    Trouble(String),
}

/// `--install-desktop`: the desktop entry and icon under $XDG_DATA_HOME (or
/// ~/.local/share), starting ZENITH_EXEC when set (bin/zenith sets itself), else this
/// program. Opens no window.
fn install() -> ExitCode {
    #[cfg(not(unix))]
    {
        eprintln!(
            "zenith-host: --install-desktop is for Linux (.desktop files); on Windows, pin zenith.exe to Start or the taskbar"
        );
        return ExitCode::FAILURE;
    }
    #[cfg(unix)]
    {
        use std::path::PathBuf;
        use zenith_host::{data_home, install_desktop};
        let exec = std::env::var("ZENITH_EXEC")
            .ok()
            .filter(|v| v.starts_with('/'))
            .map(PathBuf::from)
            .or_else(|| std::env::current_exe().ok());
        let Some(exec) = exec else {
            eprintln!("zenith-host: could not tell which program the desktop entry should start");
            return ExitCode::FAILURE;
        };
        let Some(data) = data_home(
            std::env::var("XDG_DATA_HOME").ok(),
            std::env::var("HOME").ok(),
        ) else {
            eprintln!(
                "zenith-host: neither XDG_DATA_HOME nor HOME is set, so there is nowhere to install"
            );
            return ExitCode::FAILURE;
        };
        match install_desktop(&data, &exec) {
            Ok((icon, entry)) => {
                println!("installed {}", entry.display());
                println!("installed {}", icon.display());
                println!("it starts {}", exec.display());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("zenith-host: the desktop entry was not installed: {e}");
                ExitCode::FAILURE
            }
        }
    }
}

/// Says a line on standard output at once (checks read it while the window is open).
fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// Watches zenithd's port while the window is open and starts zenithd again when nothing
/// listens there. Only a refused connection counts: a zenithd too busy to answer in time is
/// left alone. Ends when `closing` is set, or after telling the window it gave up.
fn watch(
    port: u16,
    zenithd: &Path,
    log: Option<&Path>,
    expected: &ExpectedService,
    closing: &AtomicBool,
    proxy: &EventLoopProxy<UserEvent>,
) {
    let mut supervisor = Supervisor::default();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if closing.load(Ordering::SeqCst) {
            return;
        }
        match probe(port, Duration::from_secs(2)) {
            Answer::Zenithd(h) => {
                if matches!(
                    health_matches(&h, expected),
                    ServiceMatch::StaleBuild { .. }
                ) {
                    if let Some(ver) = h.version.as_deref() {
                        if let Some(next_host) = verified_handoff_host(&expected.home, ver, port) {
                            say(&format!(
                                "zenith-host: handing off to verified Zenith {ver}"
                            ));
                            let _ = proxy.send_event(UserEvent::Relaunch(next_host));
                            return;
                        }
                    }
                }
                continue;
            }
            Answer::Other => continue,
            Answer::Nothing => {
                if closing.load(Ordering::SeqCst) {
                    return;
                }
                // Pause while an approved update or rollback handoff swaps zenithd.
                if pending_handoff_active(&expected.home) {
                    continue;
                }
            }
        }
        if let Err(reason) = supervisor.record_attempt(Instant::now()) {
            eprintln!("zenith-host: zenithd stopped too many times: {reason}");
            let _ = proxy.send_event(UserEvent::Trouble(reason));
            return;
        }
        match ensure_matching(port, zenithd, log, Duration::from_secs(10), Some(expected)) {
            Ok(Ready::Started(pid)) => {
                say(&format!("zenithd: restarted, process {pid}, port {port}"));
                let _ = proxy.send_event(UserEvent::Restarted(port));
            }
            Ok(Ready::Running) => {
                say(&format!("zenithd: running again on port {port}"));
                let _ = proxy.send_event(UserEvent::Restarted(port));
            }
            Err(reason) => {
                say(&format!("zenithd: could not restart: {reason}"));
                let _ = proxy.send_event(UserEvent::Trouble(reason));
                return;
            }
        }
    }
}

/// Broadway has no real monitor: GDK's screen resolution and gtk-xft-dpi read -1, which
/// WebKit turns into a device pixel ratio of -1/96. Pin 96 dpi whenever GTK has no real
/// value (nothing changes on a normal session).
#[cfg(target_os = "linux")]
fn pin_dpi_if_unset() {
    use gtk::prelude::*;
    let fix = |s: &gtk::Settings| {
        if s.gtk_xft_dpi() <= 0 {
            s.set_gtk_xft_dpi(96 * 1024);
        }
        if let Some(screen) = gtk::gdk::Screen::default() {
            if screen.resolution() <= 0.0 {
                screen.set_resolution(96.0);
            }
        }
    };
    if let Some(s) = gtk::Settings::default() {
        fix(&s);
        s.connect_gtk_xft_dpi_notify(fix);
    }
}

/// A link for the system's browser, handed to xdg-open, at most one every half second (a
/// page cannot flood the desktop with browsers); xdg-open is reaped when it ends.
fn open_outside(url: &str) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    if !may_open_outside(url) {
        eprintln!("zenith-host: kept a link that is not a web address from leaving: {url:?}");
        return;
    }
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
            eprintln!("zenith-host: too many links at once; kept {url} from leaving");
            return;
        }
        *last = Some(Instant::now());
    }
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("open");
        c.arg(url);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new(system32_exe("rundll32.exe"));
        c.args(["url.dll,FileProtocolHandler", url])
            .creation_flags(0x0800_0000);
        c
    };
    match cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => eprintln!("zenith-host: the browser could not open {url}: {e}"),
    }
}

/// Marks the host closing, flushes its lines and ends the window loop (exiting the process
/// straight away on Windows, where WebView2 COM teardown can stall headless sessions).
fn finish_host(closing: &AtomicBool, code: i32, control_flow: &mut ControlFlow) {
    closing.store(true, Ordering::SeqCst);
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    #[cfg(windows)]
    {
        let _ = control_flow;
        std::process::exit(code);
    }
    #[cfg(not(windows))]
    {
        *control_flow = ControlFlow::ExitWithCode(code);
    }
}

fn main() -> ExitCode {
    let safe_mode_requested = match parse_args(std::env::args().skip(1)) {
        Ok(CliAction::Run { safe_mode }) => {
            if safe_mode {
                // Propagated to any zenithd process spawned or restarted by this host.
                std::env::set_var("ZENITH_SAFE_MODE", "1");
            }
            safe_mode
        }
        Ok(CliAction::Version) => {
            println!("zenith-host {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Ok(CliAction::Help) => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Ok(CliAction::InstallDesktop) => return install(),
        Err(msg) => {
            eprintln!("zenith-host: {msg}\n\n{HELP}");
            return ExitCode::from(2);
        }
    };

    // If an older packaged shortcut was launched after an in-app upgrade or rollback,
    // delegate directly to the verified active bundle recorded in ZENITH_HOME/updates/state.json.
    if let Some(active_host) = should_delegate_active(
        std::env::current_exe().ok().as_deref(),
        &resolve_zenith_home(),
        std::env::var_os("ZENITH_ACTIVE_DELEGATED").is_some(),
        std::env::var_os("ZENITHD").is_some_and(|v| !v.is_empty()),
    ) {
        let mut cmd = Command::new(&active_host);
        cmd.args(std::env::args_os().skip(1))
            .env("ZENITH_ACTIVE_DELEGATED", "1")
            .env_remove("ZENITHD")
            .env_remove("ZENITH_REPO")
            .env_remove("ZENITH_EXEC");
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            let err = cmd.exec();
            eprintln!(
                "zenith-host: could not delegate to active {}: {err}",
                active_host.display()
            );
        }
        #[cfg(not(unix))]
        {
            match cmd
                .stdin(Stdio::null())
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .spawn()
            {
                Ok(_) => return ExitCode::SUCCESS,
                Err(err) => eprintln!(
                    "zenith-host: could not delegate to active {}: {err}",
                    active_host.display()
                ),
            }
        }
    }
    let port = port_from(std::env::var("ZENITH_PORT").ok());
    let exit_after = std::env::var("ZENITH_HOST_EXIT_AFTER_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok());
    let zenithd = zenithd_path(std::env::var("ZENITHD").ok(), std::env::current_exe().ok());
    let expected = ExpectedService::for_current(&zenithd);
    let log = log_path(
        std::env::var("XDG_STATE_HOME").ok(),
        std::env::var("HOME").ok(),
    );
    let ready = port.clone().and_then(|port| {
        let r = ensure_matching(
            port,
            &zenithd,
            log.as_deref(),
            Duration::from_secs(10),
            Some(&expected),
        )?;
        if safe_mode_requested && matches!(r, Ready::Running) {
            enable_safe_mode(port, Duration::from_secs(3))?;
        }
        Ok((port, r))
    });
    match &ready {
        Ok((port, Ready::Running)) => println!("zenithd: already running on port {port}"),
        Ok((port, Ready::Started(pid))) => {
            println!("zenithd: started, process {pid}, port {port}")
        }
        Err(e) => println!("zenithd: not reachable: {e}"),
    }
    let mut code = if ready.is_ok() { 0 } else { 1 };

    // The window's app id (Wayland) and class (X11) match zenith.desktop, so docks group
    // the window under its entry and icon. The program name must be set before GTK starts;
    // the class only once GDK is up (the event loop starts it), or GDK panics (Broadway).
    #[cfg(target_os = "linux")]
    gtk::glib::set_prgname(Some(APP_ID));
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(target_os = "linux")]
    gtk::gdk::set_program_class(APP_ID);
    let proxy = event_loop.create_proxy();
    let window = match WindowBuilder::new()
        .with_title("Zenith")
        .with_inner_size(LogicalSize::new(1280.0, 800.0))
        .with_min_inner_size(LogicalSize::new(640.0, 480.0))
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => {
            eprintln!("zenith-host: no window could open: {e}");
            return ExitCode::FAILURE;
        }
    };
    #[cfg(target_os = "linux")]
    pin_dpi_if_unset();

    #[cfg(windows)]
    let mut web_context = WebContext::new(webview_data_dir(
        std::env::var("ZENITH_HOME").ok(),
        std::env::var("LOCALAPPDATA").ok(),
    ));
    #[cfg(windows)]
    let builder = WebViewBuilder::new_with_web_context(&mut web_context);
    #[cfg(not(windows))]
    let builder = WebViewBuilder::new();

    let ipc_proxy = event_loop.create_proxy();
    let builder = builder
        .with_ipc_handler(move |req| {
            let _ = ipc_proxy.send_event(UserEvent::Ipc(req.body().clone()));
        })
        .with_new_window_req_handler(|url, _| {
            open_outside(&url);
            NewWindowResponse::Deny
        })
        .with_on_page_load_handler(move |event, url| {
            static TIMING: AtomicBool = AtomicBool::new(false);
            match event {
                PageLoadEvent::Started => {
                    let _ = proxy.send_event(UserEvent::PageLoadStarted);
                }
                PageLoadEvent::Finished => {
                    println!("loaded {url}");
                    if let Some(ms) = exit_after.filter(|_| !TIMING.swap(true, Ordering::SeqCst)) {
                        let proxy = proxy.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(ms));
                            let _ = proxy.send_event(UserEvent::Quit);
                        });
                    }
                }
            }
        });
    let builder = match &ready {
        Ok((port, _)) => builder.with_url(home_url(*port)),
        Err(e) => builder.with_html(trouble_page(e)),
    };

    #[cfg(target_os = "linux")]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        match window.default_vbox() {
            Some(vbox) => builder.build_gtk(vbox),
            None => {
                eprintln!("zenith-host: the window has no GTK box to hold the page");
                return ExitCode::FAILURE;
            }
        }
    };
    #[cfg(not(target_os = "linux"))]
    let webview = builder.build(&window);
    let webview = match webview {
        Ok(v) => v,
        Err(e) => {
            eprintln!("zenith-host: the page view could not open: {e}");
            return ExitCode::FAILURE;
        }
    };

    let closing = Arc::new(AtomicBool::new(false));
    if let Ok((port, _)) = &ready {
        let (port, closing, proxy) = (*port, Arc::clone(&closing), event_loop.create_proxy());
        let log = log.clone();
        let watch_expected = expected.clone();
        std::thread::spawn(move || {
            watch(
                port,
                &zenithd,
                log.as_deref(),
                &watch_expected,
                &closing,
                &proxy,
            )
        });
    }

    let mut close_guard = CloseGuard::default();
    let close_proxy = event_loop.create_proxy();

    event_loop.run(move |event, _, control_flow| {
        #[cfg(windows)]
        let _keep = &web_context;
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(UserEvent::Restarted(port)) => {
                let _ = webview.evaluate_script(&format!(
                    "window.dispatchEvent(new CustomEvent('zenith:core-restarted', \
                     {{ detail: {{ port: {port} }} }}));"
                ));
            }
            Event::UserEvent(UserEvent::Relaunch(next_host)) => {
                let mut cmd = Command::new(&next_host);
                cmd.env("ZENITH_ACTIVE_DELEGATED", "1")
                    .env_remove("ZENITHD")
                    .env_remove("ZENITH_REPO")
                    .env_remove("ZENITH_EXEC")
                    .stdin(Stdio::null())
                    .stdout(Stdio::inherit())
                    .stderr(Stdio::inherit());
                let _ = cmd.spawn();
                finish_host(&closing, 0, control_flow);
            }
            Event::UserEvent(UserEvent::PageLoadStarted) => {
                close_guard.reset();
            }
            Event::UserEvent(UserEvent::Trouble(reason)) => {
                code = 1;
                close_guard.reset();
                let _ = webview.load_html(&trouble_page(&reason));
            }
            Event::UserEvent(UserEvent::Ipc(msg)) => {
                if close_guard.on_ipc(&msg) {
                    finish_host(&closing, code, control_flow);
                }
            }
            Event::UserEvent(UserEvent::CloseTimeout(seq)) => {
                if close_guard.on_timeout(seq) {
                    finish_host(&closing, code, control_flow);
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if let Some((seq, token)) = close_guard.request() {
                    let check = format!(
                        "if (typeof window.__zenithBeforeClose === 'function') \
                         window.__zenithBeforeClose('{token}'); \
                         else if (window.ipc) window.ipc.postMessage('close:allow:{token}');"
                    );
                    if webview.evaluate_script(&check).is_err() {
                        finish_host(&closing, code, control_flow);
                    } else {
                        let proxy = close_proxy.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(CLOSE_WAIT);
                            let _ = proxy.send_event(UserEvent::CloseTimeout(seq));
                        });
                    }
                }
            }
            Event::UserEvent(UserEvent::Quit) => {
                finish_host(&closing, code, control_flow);
            }
            _ => {}
        }
    })
}
