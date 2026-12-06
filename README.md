# Zenith

Zenith is Forge rewritten in Rust: a personal desktop workspace and app hub
with a zero-dependency Rust core and plain web faces. It keeps Forge's hub
architecture — a declarative app registry, unified launcher, sections, pinned
dock (`Alt+1..9`), recents and shared tools — while porting Forge apps to pure
Rust one by one (`one Rust file + one JS module + one registry entry`) and
bridging unported Python apps read-only alongside them. Every change undoes in
one move, everything works offline first in plain files, and nothing tracks you
or begs for attention.

Version 0.1.0 · GNU GPL v3.0 (`LICENSE`).
Release notes: `docs/RELEASE-NOTES.md`. Porting plan: `docs/PLANS/2026-12-06-zenith-rust-forge-plan.md`.

## The creed in one line each
Full text and pillars: `docs/CREED.md`.

1. Never breaks your stuff: every change undoes in one move.
2. Yours, not theirs: no ads, no tracking, no selling attention.
3. Offline first: the cloud is a bonus, never a requirement.
4. Calm: no begging pop-ups or badges.
5. Honest: shows checked versus guessed.
6. Change it by asking: any screen reshaped by saying how.
7. Built to outlast: plain files, open formats.
8. Light: fast on old hardware, easy on battery, a few GB on disk.
9. Grows with you: simple on day one, deep when wanted.
10. Music runs through it: a setting from off to full; nothing plays unasked.
11. One Zenith across your machines.

## Install and run

### From a release archive
- **Linux (`x86_64`):** unpack `zenith-0.1.0-linux-x86_64.tar.gz` (needs GTK 3 and
  WebKitGTK 4.1) and run `zenith-0.1.0-linux-x86_64/bin/zenith`. Run with
  `--install-desktop` once to add Zenith to your application launcher.
- **Windows 10 and 11 (`x86_64`):** unzip `zenith-0.1.0-windows-x86_64.zip`
  anywhere (uses Microsoft Edge WebView2, built into Windows 10/11) and run
  `zenith.exe` inside the `Zenith` folder.
- **Browser or headless service:** run `zenithd` (`zenithd.exe` on Windows) and
  open `http://127.0.0.1:47860/`. Settings, hub state, app data and store
  versions live in `~/.local/share/zenith` (`%LOCALAPPDATA%\Zenith` on Windows).

### From source
```sh
bin/zenith                     # build and open Zenith's window (starts zenithd)
cargo run -p zenithd           # run only the local service on 127.0.0.1:47860
```

## What exists today
States follow `docs/STATUS.json`: verified means run with recorded output.

- `crates/zenith-core/`: the undo store (standard library only): immutable
  version folders, atomic pointer flips, data snapshots, rollback and roll
  forward, file locking and crash recovery.
- `crates/zenith-hub/`: the Rust app hub and native Forge app backends (standard
  library only): merges `crates/zenithd/registry/hub-apps.json` with bridged
  Forge apps, persists the pinned dock (`Alt+1..9`), recents and activity log
  with one-move undo, and runs pure-Rust backends for `Calendar`, `Files`,
  `Mission Control`, `Clipboard`, `Prompts`, `Logs & Services`, `Wallpapers`,
  `Librarian`, `Convert`, `Reps`, `Power & Processes` and `Arcade` (18 native
  Rust apps alongside 6 built-in places).
- `crates/zenithd/`: the local service on `127.0.0.1` (standard library only):
  settings with one-move undo and history restore, forgiving Ask search,
  calculator and natural-language explorer, live `Change this` wishes + SEED
  bridge + isolated `mods/`, passcode and behaviour sign-in, paired device
  reach, `Today & Focus`, `Studio` (Markdown, pure-Rust PDF export, PDF tools,
  Canvas), `Media` (Listen, Visualiser, Watch, Read & Look), `Toolbox & Machine
  Pulse`, `Scrimmage`, Phase 2 gated changes with automatic health rollback, and
  script-free `/recovery`.
- `crates/zenith-host/`: the thin `wry` desktop window (WebKitGTK on Linux,
  WebView2 on Windows) that starts and supervises `zenithd` and guards unsaved work.
- `packages/zenith-ui/`: OKLCH design tokens, light, dark and wallpaper-tint
  modes, eight switchable looks (`Zenith`, `Abyss`, `Corona`, `Hive`, `Nacre`,
  `Khora`, `Solis`, `Chiral`), four arrangements (`Default`, `Oculus`,
  `Stratum`, `Meridian`), and light-DOM custom elements with no framework.
- `packages/zenith-apps/`: plain ES module faces and shared kit for ported Forge
  apps, mounted in-pane with zero Python virtualenvs and zero build step.
- `packages/zenith-shell/`: the desktop and phone shell (`Home`, `Apps` hub
  launcher, `Today`, `Studio`, `Toolbox`, `Media` and `Settings`), scored 8.61
  by the four-critic design panel (`docs/reviews/2026-11-25-shell-panel-round-6.md`).
- `tools/zenith-dev/`: the stdlib Python developer CLI behind `bin/zenith-dev`.

## Run the checks
`bin/zenith-dev` is stdlib Python 3.11+. Full checks run `black`, `ruff` and
`pyright` for Python, `cargo` with `rustfmt` and `clippy` for Rust, and `node`
and `deno` for JavaScript (`tools/zenith-dev/registry/checks.json`).

```sh
bin/zenith-dev map             # the whole repo on one screen
bin/zenith-dev info NAME       # one unit: entry points, tests, README
bin/zenith-dev status          # the current phase, item by item
bin/zenith-dev graph           # unit dependencies and boundary problems
bin/zenith-dev check --tests   # docs, status, index, boundaries, lint, types, tests
bin/zenith-dev index           # regenerate INDEX.md's table and zenith.index.json
```

## Read next
- `AGENTS.md`: working rules for people and models.
- `INDEX.md`: every unit, decision and doc.
- `docs/MAP.md`: how the areas and units fit together.
- `docs/ROADMAP.md`: phases 0 to 5, then the desktop and OS stages.
- `docs/STATUS.json` and `docs/HANDOFF.md`: verified progress and running notes.
- `docs/DECISIONS/`: architecture decision records (ADRs).
- `docs/GUIDES/add-a-unit.md`: adding a crate, package or tool.

## Licence
Copyright (C) 2026 TANK-12. Zenith is free software under the GNU General
Public License v3.0 (`LICENSE`). Source and releases live at
<https://github.com/TANK-12/Zenith>. Bundled font and window-host notices are
listed in `THIRD-PARTY-NOTICES.txt`.
