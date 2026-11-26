# Zenith map
date: 2026-11-26 · for: anyone finding their way round the repo

The repo is split into areas. Every folder directly inside an area is one
unit, with its own native manifest and README. The areas are listed as data
in `tools/zenith-dev/registry/areas.json`, so `bin/zenith-dev map` always
shows what really exists. This page explains how the pieces fit.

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
- `packages/zenith-ui/`: Zenith's look and the shell pieces every screen
  shares: OKLCH design tokens as data, light, dark and wallpaper-tinted
  themes, eight looks (`packages/zenith-ui/tokens/looks.json`), four arrangements
  (`packages/zenith-ui/tokens/layouts.json`), the rail, the focus-aware header, panes, the two
  context drawers and a showcase page with self-tests (`packages/zenith-ui/DESIGN.md`).
- `packages/zenith-shell/`: the shell face (Phase 1): Home, Apps, Music and
  Settings, forgiving Ask search and calculator, Change this live wishes,
  History restore, Sign-in and behaviour lock, and paired device reach, all
  kept by `zenithd`. Served at `/ui/zenith-shell/` (`packages/zenith-shell/DESIGN.md`).
- Packages may use other packages only. They stay free of tool and core code
  so any face can load them (ADR-005).

### `crates/`: the Rust core and window
- `crates/zenith-core/`: the core library. Holds the undo store v0: version
  folders, an atomic pointer flip, data snapshots, rollback and roll forward,
  file locking and crash recovery. Standard library only.
- `crates/zenithd/`: the core service (Phase 1): HTTP on `127.0.0.1` (plus an
  opt-in paired reach port) that serves the faces, keeps settings with one-move
  undo and history, plans and records wishes, searches, checks passcode and
  behaviour sign-in, streams music, reads Forge's apps, and serves `/recovery`
  with no JavaScript. Standard library only (ADR-009, ADR-010).
- `crates/zenith-host/`: the thin `wry` desktop window (WebKitGTK on Linux,
  WebView2 on Windows) started by `bin/zenith` or `zenith.exe`. It probes or
  starts `zenithd`, supervises restarts, opens external web links safely, and
  checks framed apps for unsaved work before closing (ADR-006).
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
- `docs/PLANS/`: the original plans and the pick, kept as history.
- `docs/reviews/`: design panel and critic results.

## How they fit
```
             reads as files
 tools/zenith-dev  ───────────────►  every unit, doc and registry
                                     (never imported by product code)

 crates/zenith-host ──opens──► http://127.0.0.1:47860/
                                          │
 packages/zenith-ui ◄── loaded by ── packages/zenith-shell
                                          │
                                          ▼
                     crates/zenithd ──uses──► crates/zenith-core
```
- The core holds the parts that must never break: storage, undo, sign-in.
- Faces are web pages drawn with `zenith-ui` that talk to `zenithd` over HTTP.
- `bin/zenith-dev graph` checks declared `uses` against real imports.

## Future areas (planned)
- Multi-machine sync and checked rollout loop (planned, Phase 2).
- Native units, speech in and out, and the new Habit Net (planned, Phase 3).
- Module kit, sandbox and community catalogue (planned, Phase 4).
