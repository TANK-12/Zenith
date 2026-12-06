# Zenith map
date: 2026-12-06 · for: anyone finding their way round the repo

Zenith is Forge rewritten in Rust. The repo is split into areas, and every
folder directly inside an area is one unit with its own native manifest and
README. The areas live as data in `tools/zenith-dev/registry/areas.json`, so
`bin/zenith-dev map` always shows what really exists.

## Areas and units today

### `tools/`: developer tools
- `tools/zenith-dev/`: the dev command behind `bin/zenith-dev`. It owns the
  repo map, the generated index (`INDEX.md` and `zenith.index.json`), the
  boundary graph, the status view, release packaging and the one-command check,
  plus `new` for making units. Stdlib Python, no venv.
  Its registries in `tools/zenith-dev/registry/` say what it does:
  - `tools/zenith-dev/registry/areas.json`: the areas and what `new` writes for each kind of unit.
  - `tools/zenith-dev/registry/manifests.json`: which native manifest files count and where each keeps
    its name, summary and Zenith section.
  - `tools/zenith-dev/registry/checks.json`: which file checks and repo checks `check` runs.
  - `tools/zenith-dev/registry/docs.json`: doc line limits, pointer files, README headings, ADR rules,
    path rules and the status file rules.
  - `tools/zenith-dev/registry/boundaries.json`: which kind of unit may use which, and how the JS,
    CSS and Rust import scans find imports (comments and strings are blanked first).
  - `tools/zenith-dev/registry/release.json`: shipped paths, OS targets and forbidden secret/path rules.
- Tools are outside the product. They never import product code, and
  product code never imports them (ADR-007).

### `packages/`: front-end packages
- `packages/zenith-ui/`: Zenith's look and shared shell pieces: OKLCH design
  tokens as data, light, dark and wallpaper-tinted themes, eight looks
  (`packages/zenith-ui/tokens/looks.json`), four arrangements
  (`packages/zenith-ui/tokens/layouts.json`), the rail, focus-aware header,
  panes, context drawers and showcase self-tests (`packages/zenith-ui/DESIGN.md`).
- `packages/zenith-apps/`: plain ES module faces and shared UI kit for 12 ported
  Forge apps (`Calendar`, `Files`, `Mission Control`, `Clipboard`, `Prompts`,
  `Logs & Services`, `Wallpapers`, `Librarian`, `Convert`, `Reps`,
  `Power & Processes` and `Arcade`), mounted at `/ui/zenith-apps/`.
- `packages/zenith-shell/`: the desktop and phone shell face (`Home`, `Apps`
  Rust hub launcher with `Alt+1..9` pinned dock, `Today`, `Studio`, `Toolbox`,
  `Media` and `Settings`, plus Ask/NL search, `Change this`, History, Sign-in,
  Changes and paired reach). Served from store unit `face.zenith-shell` at
  `/ui/zenith-shell/` (`packages/zenith-shell/DESIGN.md`).
- Packages may use other packages only. They stay free of tool and core code
  so any face can load them (ADR-005).

### `crates/`: the Rust core, app hub and window
- `crates/zenith-core/`: the undo store v0: immutable version folders, atomic
  pointer flips, data snapshots, rollback and roll forward, file locking and
  crash recovery. Standard library only.
- `crates/zenith-hub/`: the Rust app hub and modular Forge app backends: merges
  `crates/zenithd/registry/hub-apps.json` with bridged Forge manifests, keeps
  pins, recents and activity with one-move undo, and serves `/api/app/<id>/*`.
  Standard library only.
- `crates/zenithd/`: the core service on `127.0.0.1` (plus opt-in paired reach)
  that serves the faces, settings undo/history, Ask/NL search, `Change this` +
  SEED + `mods/`, sign-in and behaviour trust, built-in places (`Today`,
  `Studio`, `Media`, `Toolbox`, `Machine Pulse`, `Scrimmage`), the read-only
  Forge bridge, Phase 2 gated changes and health rollback, and `/recovery`.
  Standard library only (ADR-009, ADR-010).
- `crates/zenith-host/`: the thin `wry` desktop window (WebKitGTK on Linux,
  WebView2 on Windows) started by `bin/zenith` or `zenith.exe` (ADR-006).
- `Cargo.toml`: the workspace at the repo root (members `crates/*`), with one
  shared `target/` folder that git ignores.
- Crates may use crates only, so the core never depends on front-end or tool code.

### `docs/`: the written record
- `docs/CREED.md`: what Zenith is and the lines every change is checked against.
- `docs/RELEASE-NOTES.md`: user-facing release notes by version.
- `docs/HANDOFF.md`: the running state for the next session.
- `docs/STATUS.json`: the one progress tracker (ADR-003).
- `docs/ROADMAP.md`: phases and core requirements.
- `docs/DECISIONS/`: ADRs, numbered from 001.
- `docs/GUIDES/`: how-to guides.
- `docs/PLANS/`: architecture and porting plans.
- `docs/reviews/`: design panel and critic results.

## How they fit
```
             reads as files
 tools/zenith-dev  ───────────────►  every unit, doc and registry
                                     (never imported by product code)

 crates/zenith-host ──opens──► http://127.0.0.1:47860/
                                          │
 packages/zenith-ui ◄── zenith-apps ◄── packages/zenith-shell
                                          │
                                          ▼
         crates/zenith-hub ◄──uses── crates/zenithd ──uses──► crates/zenith-core
```
- Adding a ported Forge app is one Rust file in `crates/zenith-hub/src/`, one ES
  module in `packages/zenith-apps/src/`, and one entry in `crates/zenithd/registry/hub-apps.json`.
- `bin/zenith-dev graph` checks declared `uses` against real imports.

## Next horizons
- Porting Wave 3+ Forge apps to `crates/zenith-hub` while keeping GPU/ML and
  Godot suites bridged cleanly on demand.
- Multi-machine sync and ring 1 rollout on Halo (Phase 2).
- Habit Net, speech in/out and community module kit (Phases 3–4).
