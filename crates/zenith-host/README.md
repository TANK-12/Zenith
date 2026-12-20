# zenith-host

Zenith's window: a thin wry window (WebKitGTK on Linux, WebView2 on Windows) that opens
zenithd's address and starts zenithd if nothing answers. It holds no state of its own.

## What it owns
- Finding zenithd: GET /api/health on 127.0.0.1 at ZENITH_PORT (default 47860), one
  deadline for the whole answer, verifying name, version, `home` and `exeId`. Another
  home's service is refused; a stale build for this home is stopped only after
  authenticated (ZENITH_HOME/runtime/service.json) or kernel ownership proof.
- Starting zenithd when nothing answers: `zenithd serve` detached (its own process group on
  Linux, no console window on Windows), so it outlives the window. Output goes to
  $XDG_STATE_HOME/zenith/zenithd.log (~/.local/state on Linux, %LOCALAPPDATA%\Zenith\logs
  on Windows). One that fails to answer within 10 s is stopped with its process tree.
- The window: 1280x800 titled Zenith. External links (`window.open`) go to the system
  browser (`xdg-open` on Linux, `rundll32` URL handler on Windows), http/https with a host
  only, at most one per half second. On Windows, WebView2 keeps its profile inside
  ZENITH_HOME/webview (or %LOCALAPPDATA%\Zenith\webview) so the program folder stays clean.
- Unsaved-work close guard (`CloseGuard`): on `CloseRequested`, asks the shell via IPC
  whether a framed app holds unsaved work (`CLOSE_WAIT` 400 ms fallback; paused while the
  Stay/Discard dialog is open).
- Supervisor & handoff: restarts a stopped zenithd (up to 5 in 30 s), pauses during
  verified update handoffs, relaunches a verified replacement host on upgrade/rollback,
  and supports `--install-desktop` (Linux), `--safe-mode`, `--version` and `--help`.

## Public entry points
- `src/main.rs`: `zenith-host` (`bin/zenith` on Linux, `zenith.exe` in Windows releases).
- `src/lib.rs`: `ensure`, `ensure_matching`, `probe`, `read_health`, `health_matches`,
  `parse_args`, `port_from`, `zenithd_path`, `log_path`, `webview_data_dir`,
  `may_open_outside`, `trouble_page`, `Supervisor`, `CloseGuard`, `install_desktop`.
- Environment: ZENITH_PORT, ZENITHD, ZENITH_HOME, ZENITH_HOST_EXIT_AFTER_MS.

## Key files
- `src/lib.rs`: display-free logic, process supervision and close guard.
- `src/main.rs`: wry + tao window, IPC close handshake and Linux Broadway DPI fix.
- `src/tests.rs`: fake servers, stand-in scripts and `CloseGuard` state tests.
- `check-broadway.sh`: five-run headless Broadway window check on Linux.

## Tests & checks
- `cargo test -q -p zenith-host`: probing, starting/supervising zenithd, race handling,
  URL rules, escaped trouble page, desktop entry and `CloseGuard` transitions.
- `crates/zenith-host/check-broadway.sh`: headless Broadway runs on Linux, never on screen.
- On Windows (Halo): headless `ZENITH_HOST_EXIT_AFTER_MS` run and Edge headless render.

## Boundaries
- Talks to zenithd over HTTP on 127.0.0.1 only; never reads the store or Forge directly.
- The one crate in the workspace with crates.io dependencies (wry, tao, gtk on Linux; ADR-006).
