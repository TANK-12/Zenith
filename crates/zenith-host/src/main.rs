//! zenith-host: Zenith's window. It makes sure zenithd answers (starting it when nothing
//! does), then shows zenithd's address in a wry webview; a link a page opens in a new window
//! goes to the system's browser. When zenithd cannot be reached it shows a plain page that
//! says why. ZENITH_HOST_EXIT_AFTER_MS closes the window that long after the first page has
//! loaded, for headless checks under GTK's Broadway backend. It exits 1 after showing the
//! trouble page, so a script can tell.

use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::{NewWindowResponse, PageLoadEvent, WebViewBuilder};
use zenith_host::{
    ensure, home_url, log_path, may_open_outside, port_from, trouble_page, zenithd_path, Ready,
};

enum UserEvent {
    Quit,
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
    match Command::new("xdg-open")
        .arg(url)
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

fn main() -> ExitCode {
    let port = port_from(std::env::var("ZENITH_PORT").ok());
    let exit_after = std::env::var("ZENITH_HOST_EXIT_AFTER_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok());
    let zenithd = zenithd_path(std::env::var("ZENITHD").ok(), std::env::current_exe().ok());
    let log = log_path(
        std::env::var("XDG_STATE_HOME").ok(),
        std::env::var("HOME").ok(),
    );
    let ready = port.clone().and_then(|port| {
        ensure(port, &zenithd, log.as_deref(), Duration::from_secs(10)).map(|r| (port, r))
    });
    match &ready {
        Ok((port, Ready::Running)) => println!("zenithd: already running on port {port}"),
        Ok((port, Ready::Started(pid))) => {
            println!("zenithd: started, process {pid}, port {port}")
        }
        Err(e) => println!("zenithd: not reachable: {e}"),
    }
    let code = if ready.is_ok() { 0 } else { 1 };

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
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

    let builder = WebViewBuilder::new()
        .with_new_window_req_handler(|url, _| {
            open_outside(&url);
            NewWindowResponse::Deny
        })
        .with_on_page_load_handler(move |event, url| {
            static TIMING: AtomicBool = AtomicBool::new(false);
            if let PageLoadEvent::Finished = event {
                println!("loaded {url}");
                if let Some(ms) = exit_after.filter(|_| !TIMING.swap(true, Ordering::SeqCst)) {
                    let proxy = proxy.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(ms));
                        let _ = proxy.send_event(UserEvent::Quit);
                    });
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
    let _webview = match webview {
        Ok(v) => v,
        Err(e) => {
            eprintln!("zenith-host: the page view could not open: {e}");
            return ExitCode::FAILURE;
        }
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(UserEvent::Quit)
            | Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::ExitWithCode(code),
            _ => {}
        }
    })
}
