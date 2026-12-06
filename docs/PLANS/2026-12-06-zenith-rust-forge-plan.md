# Zenith as the Rust Version of Forge: Architecture & Porting Plan

date: 2026-12-06 · for: Relay task 1850 and follow-on sessions

## Goal
Zenith becomes Forge rewritten in Rust: the same hub model (declarative app
registry, unified launcher with sections, pins, recents, `Alt+1..9` shortcuts
and shared core tools), with Forge apps brought over one by one as lightweight
Rust + plain-ES-module units inside one `zenithd` process (~3–5 MiB PSS, zero
Python virtualenvs). Everything Zenith already does stays intact and becomes
part of the hub.

## 1. Architecture: One File + One Entry per App

### Declarative Hub Registry (`crates/zenithd/registry/hub-apps.json`)
- **Sections** (`life`, `create`, `system`, `research`, `assistants`, `watch`,
  `play`, `learn`) matching Forge's mental model.
- **One entry per native Rust app:** `id`, `label`, `tagline`, `section`,
  `icon`, `monogram`, `kind` (`"place"` for built-in rail places or `"app"` for
  modular hub apps), `module` (`"<id>.js"`), `replaces` (Forge app names it
  supersedes), `localOnly`, `defaultPinned`, and search `keywords`.
- Adding a ported Forge app requires no scattered edits:
  1. **Backend:** one pure-stdlib Rust file `crates/zenith-hub/src/<id>.rs`
     (registered in `crates/zenith-hub/src/lib.rs`).
  2. **Frontend:** one plain ES module `packages/zenith-apps/src/<id>.js` using
     shared helpers in `packages/zenith-apps/src/kit.js` and Zenith's `--z-*`
     OKLCH tokens.
  3. **Registry:** one JSON object in `crates/zenithd/registry/hub-apps.json`.

### Two New Clean Zenith Units (No Boundary Cycles, Fast Incremental Builds)
- `crates/zenith-hub` (`uses = []`, standard library only, `unsafe_code = "forbid"`):
  holds the hub state (`ZENITH_HOME/hub/state.json`: pinned apps, recent opens,
  launch counts, one-move undo) and all per-app Rust backends under
  `/api/app/<id>/*`. Keeps `cargo test -p zenith-hub` sub-2-second while
  `crates/zenithd` enforces Host, `X-Zenith-Token`, `Origin`, `Sec-Fetch-Site`,
  the 423 sign-in lock gate, and `remote` checks on `localOnly` apps.
- `packages/zenith-apps` (`uses = ["zenith-ui"]`, mounted at `/ui/zenith-apps/`
  - Stays unversioned in `crates/zenithd/registry/faces.json` (like `zenith-ui`)
    and listed in `dependsOn` of `face.zenith-shell`, keeping `packages/zenith-shell`
    well within `gates.json`'s 50% per-version growth gate.

### Unified Launcher, Shared Tools & Zero Lost Features
- **Existing Zenith features kept 100% working:**
  - Built-in places (`Home`, `Apps`, `Today`, `Studio`, `Library/Toolbox`,
    `Media`, `Settings`) stay in the rail and appear as native Rust apps in the
    hub (`today`, `studio`, `toolbox`, `pulse`, `media`).
  - Undo store (`zenith-core`), 8 looks (`Zenith`, `Abyss`, `Corona`, `Hive`,
    `Nacre`, `Khora`, `Solis`, `Chiral`), 4 arrangements, Ask + calculator +
    offline NL explorer, `Change this` + SEED + isolated `mods/`, passcode +
    behaviour sign-in, paired phone reach, Scrimmage, and Phase 2 health/gate
    rollback all remain untouched and shared by every native app.
  - Existing `/api/apps/groups` and `/api/forge/apps` routes stay backwards
    compatible so all 193 existing `zenithd` tests keep passing.
- **Hub Launcher (`zenith://apps` + `Home` + `Alt+1..9`):**
  - Merges native Rust apps (`runtime: "rust"`) and bridged Forge/Store apps
    (`runtime: "python-bridge"`) into one searchable launcher with **Pinned
    dock** (`Alt+1..9` from anywhere, `Alt+0` for Home — avoiding `Ctrl+0..2`
    reserved/pane chords), **Recent apps**,
    runtime filter (`All`, `Native Rust`, `Running in Forge`, `Python bridge`),
    and section pills.
  - When a Forge app has been ported (`replaces`), the Native Rust app leads
    while the legacy Python app remains reachable under `Python bridge` with a
    clear note until retired.

## 2. Porting Order: Most-Used & Highest-Win Forge Apps First

### Wave 1 (This Run — Daily Drivers & System Essentials)
1. **`calendar` (Calendar & Timeline, `life`)** — `start_at_launch` & active
   daily in Forge: Month, Week and Day views, upcoming reminders (with missed
   items & mark-done), daily mood + one-sentence journal ("How was today?"),
   app-open activity log from the hub, instant search, one-move undo, and
   optional read-only import of existing Forge calendar events.
2. **`files` (Files, `system`)** — pure-Rust file manager scoped to safe user
   roots (`$HOME` and removable mount roots), Quick places + Starred + Recent,
   drive usage bars, instant filter/sort, text/Markdown/image preview, safe
   `New folder` / `Duplicate` / `Rename` / `Move to Trash` (`gio trash`, never
   `rm`), one-move undo, `localOnly: true`.
3. **`mission` (Mission Control, `system`)** — active daily in Forge: live
   read-only dashboard of Relay tasks (`inbox`, `waiting`, `blocked`, `done`),
   crew board claims/notes, Zenith wishes & gated changes, and a saved
   Workflows/Quick-queue starter shelf with one-move undo (`localOnly: true`).
4. **`clipboard` (Clipboard, `system`)** — searchable clip shelf with automatic
   kind detection (`Text`, `Link`, `Path`, `Code`, `Colour`), Pin/Unpin,
   optional on-demand system clipboard read, one-click Copy, and one-move undo.
5. **`prompts` (Prompts, `create`)** — fill-in prompt studio for Suno, Blender
   3D scenes, Claude/Gemini and coding with live `{{variable}}` form inputs,
   category tabs, instant rendered copy, and undoable template edits.
6. **`logs` (Logs & Services, `system`)** — searchable read-only viewer over
   Zenith notices/`zenithd.log`, Forge app logs (`~/Forge/outputs/logs`), and
   `systemctl --user` service/timer health with severity filtering (`localOnly: true`).

### Wave 2 (Completed in Self-Continuing Run)
7. **`wallpapers` (Wallpapers, `create`)** — browse `~/Pictures/Wallpapers` and
   Zenith walls, favourite, preview, and apply live to Zenith's wallpaper tint.
8. **`librarian` (Librarian, `research`)** — pure-Rust heading-aware full-text
   search across Zenith docs, notes, ADRs and Forge's docs library (read-only).
9. **`convert` (Convert, `system`)** — re-save CSV, JSON, Markdown, HTML, PDF 1.4,
   images and audio into `~/Downloads/Converted` without overwriting files.
10. **`reps` (Reps, `life`)** — strength sets (Epley 1RM & volume), cardio and
    daily habits with leap-year-accurate streaks, at-risk flags and 14-day bars.
11. **`power` (Power & Processes, `system`)** — pure-stdlib `/sys` & `/proc`
    battery health, wattage draw, CPU thermals, busiest programs and autostart.
12. **`arcade` (Arcade, `play`)** — zero-dependency OKLCH cabinet (`Vector Snake`,
    `Orbit Breaker`, `2048 Tiles`, `Pulse Sequence`) with persisted high scores.

## 3. What Stays Python Behind the Bridge for Now
- **Heavy ML, GPU, video & audio-stem engines:** `ai-studio`, `pulseforge`,
  `cutroom`, `animeforge`, `spatial`, `forge-models`, `modellab`, `jan-tune`,
  `voice`, `voicecall`, `acchan` (wraps PyTorch, CUDA, ffmpeg, llama.cpp).
- **Live multi-agent daemons & mesh:** `claude` (Parley), `relay` boss daemon,
  `petal` cross-PC worker daemon, `seed` engine service.
- **Bundled third-party web servers & 3D/Godot games:** `code` (OpenVSCode),
  `office` (ProseMirror), `excalidraw`, `drawio`, `kiwix`, `searxng`,
  `eightysix`, `cosmos`, `emberfield`, `driftpeaks`, `garage`.
Every one of these continues to list, search, start via Forge's socket, and
open cleanly inside Zenith's themed, unsaved-guarded iframe pane.
