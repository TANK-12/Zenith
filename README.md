# Zenith

Zenith is a personal desktop workspace with a Rust core and plain web faces.
Every change undoes in one move, everything works offline first in plain files,
and nothing tracks you or begs for attention.

Version 0.1.0 (Phase 1: core and window) · GNU GPL v3.0 (`LICENSE`).
Release notes: `docs/RELEASE-NOTES.md`.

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
  open `http://127.0.0.1:47860/`. Settings, store versions and wishes live in
  `~/.local/share/zenith` (`%LOCALAPPDATA%\Zenith` on Windows) so replacing the
  program folder keeps your data.

### From source
```sh
bin/zenith                     # build and open Zenith's window (starts zenithd)
cargo run -p zenithd           # run only the local service on 127.0.0.1:47860
```

## What exists in 0.1.0
States follow `docs/STATUS.json`: verified means run with recorded output.

- `crates/zenith-core/`: the undo store (standard library only): immutable
  version folders, atomic pointer flips, data snapshots, rollback and roll
  forward, file locking and crash recovery.
- `crates/zenithd/`: the local service on `127.0.0.1` (standard library only):
  settings with one-move undo and full history restore, forgiving search with a
  built-in calculator and learned picks, live wish planning (`Change this`),
  passcode and local behaviour sign-in, opt-in paired device reach on the home
  network or Tailscale, music folder playback gated by Sound level, a read-only
  Forge app bridge, and a script-free `/recovery` page.
- `crates/zenith-host/`: the thin `wry` desktop window (WebKitGTK on Linux,
  WebView2 on Windows) that starts and supervises `zenithd` and checks framed
  apps for unsaved work before closing.
- `packages/zenith-ui/`: OKLCH design tokens, light, dark and wallpaper-tint
  modes, eight switchable looks (`Zenith`, `Abyss`, `Corona`, `Hive`, `Nacre`,
  `Khora`, `Solis`, `Chiral`), four shell arrangements (`Default`, `Oculus`,
  `Stratum`, `Meridian`), and custom elements in light DOM with no framework.
- `packages/zenith-shell/`: the desktop and phone shell (`Home`, `Apps`, `Music`
  and `Settings`, plus `Devices and reach`, `History`, `Sign-in` and `What
  Zenith learnt`), scored 8.61 by the four-critic design panel
  (`docs/reviews/2026-11-25-shell-panel-round-6.md`).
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
