# zenith-host

Zenith's window: a thin wry window (WebKitGTK on Linux) that opens zenithd's address and
starts zenithd if nothing answers. It holds no state and draws nothing of its own.

## What it owns
- Finding zenithd: GET /api/health on 127.0.0.1 at ZENITH_PORT (default 47860), one
  deadline for the whole answer, must be JSON that opens with the name zenithd; anything
  else on that port is refused, never talked to further.
- Starting zenithd when nothing answers: `zenithd serve` in its own process group, so it
  outlives the window like a service and the next window opens at once. Its output is
  added to $XDG_STATE_HOME/zenith/zenithd.log (default ~/.local/state; over 1 MiB it moves
  to .old). The answer must come from that zenithd (health gives its process id); when a
  second window's zenithd won the port, that one is used. One that does not answer within
  10 s is stopped with its whole process group.
- The window: 1280x800 titled Zenith, zenithd's root address, which sends on to the shell.
  A link a page opens in a new window (Open in browser) goes to the system's browser
  through xdg-open: web addresses with a host only, one each half second.
- The trouble page: when zenithd cannot be reached (or ZENITH_PORT is not a port), the
  window says why in plain words; it then exits 1. It needs nothing from zenithd.
- Restarting: each second the window asks the port; when nothing listens it starts zenithd
  again (at most 5 times in 30 s, `Supervisor`) and tells the page (`zenith:core-restarted`:
  the shell fetches its new token); past the cap, or failing, the trouble page.
- `--install-desktop`: zenith.desktop and `assets/zenith.svg` under $XDG_DATA_HOME (default
  ~/.local/share), Exec ZENITH_EXEC (bin/zenith sets itself); no window. App id: zenith.

## Public entry points
- `src/main.rs`: the zenith-host program. `bin/zenith` builds and starts it.
- `src/lib.rs`: `ensure`, `probe`, `read_health`, `port_from`, `zenithd_path`,
  `log_path`, `may_open_outside`, `trouble_page`, `Supervisor`, `install_desktop`.
- Environment: ZENITH_PORT; ZENITHD (which zenithd to start; default the one beside this
  program, then PATH); ZENITH_HOST_EXIT_AFTER_MS (close that long after the first page
  loads, for headless checks).

## Key files
- `src/lib.rs`: the logic, tested without a display.
- `src/main.rs`: the window (wry over tao), Broadway's missing dpi pinned to 96.
- `src/tests.rs`: fake servers on free ports and scripts standing in for zenithd.
- `check-broadway.sh`: the headless check of the real window.

## Tests & checks
- `cargo test -q -p zenith-host`: ports, the health answer, probing (zenithd, another
  program, a silent one, one that drips its answer, nothing), starting a stand-in zenithd,
  two windows at once, a zenithd that fails (this start's words only) or hangs (its group
  stopped), the link rule, the escaped trouble page, the restart cap and the desktop entry.
- `crates/zenith-host/check-broadway.sh [SHOT.png]`: the real window under GTK's Broadway
  backend with a private broadwayd and a scratch zenithd home and port, never on the
  screen. Run 1 starts zenithd and loads the shell (photographed through Broadway's web
  view), run 2 finds it running, run 3 refuses a port another program holds, run 4 a bad
  ZENITH_PORT, run 5 kills zenithd and sees the window start it again. Needs broadwayd
  (gtk3), node, curl and the Flatpak Chrome that shot.mjs uses.
- Reasoned, not tested: Open in browser reaching xdg-open (WebKit opens no window without
  a real click, and Broadway checks cannot click).

## Boundaries
- Only talks to zenithd over HTTP on 127.0.0.1; it never reads the store or Forge. It does
  not limit where the top page goes: only zenithd's pages run there, and framed apps
  cannot move it (their sandbox has no allow-top-navigation).
- The one crate in the workspace with crates.io dependencies (wry, tao, gtk; ADR-006).
- Linux only for now (process groups, xdg-open, WebKitGTK); Windows and macOS are later.
