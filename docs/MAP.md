# Zenith map
date: 2026-11-24 · for: anyone finding their way round the repo

The repo is split into areas. Every folder directly inside an area is one
unit, with its own native manifest and README. The areas are listed as data
in `tools/zenith-dev/registry/areas.json`, so `bin/zenith-dev map` always
shows what really exists. This page explains how the pieces fit.

## Areas and units today

### `tools/`: developer tools
- `tools/zenith-dev/`: the dev command behind `bin/zenith-dev`. It owns the
  repo map, the generated index (`INDEX.md` and `zenith.index.json`), the
  boundary graph, the status view and the one-command check, plus `new` for
  making units. Stdlib Python, no venv.
  Its registries in `tools/zenith-dev/registry/` say what it does:
  - `tools/zenith-dev/registry/areas.json`: the areas and what `new` writes for each kind of unit.
  - `tools/zenith-dev/registry/manifests.json`: which native manifest files count and where each keeps
    its name, summary and Zenith section.
  - `tools/zenith-dev/registry/checks.json`: which file checks and repo checks `check` runs.
  - `tools/zenith-dev/registry/docs.json`: doc line limits, pointer files, README headings, ADR rules,
    path rules and the status file rules.
  - `tools/zenith-dev/registry/boundaries.json`: which kind of unit may use which, and how the JS,
    CSS and Rust import scans find imports (comments and strings are blanked first).
- Tools are outside the product. They never import product code, and
  product code never imports them (ADR-007).

### `packages/`: front-end packages
- `packages/zenith-ui/`: Zenith's look and the shell pieces every screen
  shares: OKLCH design tokens as data, light, dark and wallpaper-tinted
  themes, the rail, the focus-aware header, panes, the two context drawers
  and a showcase page with a self-test. Brief: `packages/zenith-ui/DESIGN.md`.
  Both scored design rounds ran and neither passed (round 2: 8.07 against
  8.5, `docs/reviews/2026-11-24-design-round-2.md`); a third round or
  acceptance waits on a choice (DESIGN.md section 7).
- `packages/zenith-shell/`: the shell face (Phase 1): Home and Settings,
  ask and search, Change this and undo, all kept by zenithd. Served at
  /ui/zenith-shell/. Design brief by Gemini: `packages/zenith-shell/DESIGN.md`.
- Packages may use other packages only. They stay free of tool and core code
  so any face can load them (ADR-005).

### `crates/`: the Rust core
- `crates/zenith-core/`: the core library. Phase 0 holds only the undo store v0:
  version folders, an atomic pointer flip and data snapshots. Rollback keeps
  the data it replaces, so a roll forward can undo it; every change holds a
  lock on the store's lock file; recover finishes or undoes a change a crash
  stopped. Tested by a randomised crash and rollback sweep. Standard library
  only.
- `crates/zenithd/`: the core service (Phase 1): http on 127.0.0.1 that
  serves the faces, keeps settings with one-move undo (registry versions in
  the store), records wishes and asks, searches, and serves the recovery
  page with no JavaScript. Change rules: ADR-009.
- `Cargo.toml`: the workspace at the repo root (members `crates/*`), with one
  shared `target/` folder that git ignores.
- The crate kind is in the areas and boundaries registries: crates may use
  crates only, so the core never depends on front-end or tool code.

### `docs/`: the written record
- `docs/CREED.md`: what Zenith is and the lines every change is checked against.
- `docs/HANDOFF.md`: the running state for the next session.
- `docs/STATUS.json`: the one progress tracker (ADR-003).
- `docs/ROADMAP.md`: phases and core requirements.
- `docs/DECISIONS/`: ADRs, numbered from 001.
- `docs/GUIDES/`: how-to guides.
- `docs/PLANS/`: the three original plans and the pick, kept as history.
- `docs/reviews/`: the design panel's results, one file per round.

## How they fit
```
             reads as files
 tools/zenith-dev  ───────────────►  every unit, doc and registry
                                     (never imported by product code)

 packages/zenith-ui  ◄── loaded by ──  packages/zenith-shell (later the phone face)
                                          │
                                          │ http on 127.0.0.1 (ADR-009)
                                          ▼
                     crates/zenithd ──uses──► crates/zenith-core
```
- The core holds the parts that must never break: storage, undo, updates.
- Faces are web pages drawn with zenith-ui. They ask zenithd for things over
  http through `packages/zenith-shell/src/api.js`; they never touch its
  files directly.
- `bin/zenith-dev graph` reads each unit's declared `uses` and its real
  imports, and fails on an undeclared import, a use the boundaries table
  forbids, or a cycle.

## Future areas (names not picked yet)
- A window host unit on wry, picked from measured numbers (ADR-006); its crate is planned for Phase 1.
- Faces: the main window first, the phone later (planned, Phases 1 and 3).
- Services: speech in and out, the new Habit Net (planned, Phase 3).
- Contracts: the unit schema, marked unstable at first (planned).
- The bridge that opens Forge apps inside Zenith (planned, Phase 1).
