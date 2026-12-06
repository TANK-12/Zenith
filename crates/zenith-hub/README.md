# zenith-hub

Zenith's Rust app hub and native Forge apps: keeps pinned dock slots, recent
launches and app-open history, merges native Rust apps with bridged Forge apps,
and dispatches per-app Rust backends. Standard library only.

## What it owns

- Hub state (`$ZENITH_HOME/hub/state.json`): pinned app ids (`Alt+1..9`),
  recent launches, open counts, activity log for Calendar, and one-move undo/redo.
- Merged hub overview: combines `crates/zenithd/registry/hub-apps.json` (18
  native Rust apps and built-in places) with `zenithd`'s Forge manifest listing,
  marking bridged Python apps that already have a native Rust port (`portedTo`).
- Twelve pure-Rust Forge app backends under `/api/app/<id>/*`: Arcade,
  Calendar, Clipboard, Convert, Files, Librarian, Logs & Services, Mission
  Control, Power & Processes, Prompts, Reps and Wallpapers, each with path
  containment guards, fail-closed `localOnly` checks and atomic `0600` state.

## Public entry points

- `src/lib.rs`: `AppContext`, `is_local_only`, `dispatch_hub`, `dispatch_app`.
- `src/hub.rs`: `HubStore`, `ActivityEvent` and `/api/hub*` handlers.
- `src/json.rs` and `src/util.rs`: strict RFC 8259 JSON parser/writer, atomic
  `0600` writes, URL query decoding and calendar date validation.

## Key files

- `src/lib.rs`, `src/hub.rs`, `src/json.rs`, `src/util.rs`: hub core and helpers.
- `src/calendar.rs`, `src/files.rs`, `src/mission.rs`, `src/clipboard.rs`: Wave 1a ports.
- `src/prompts.rs`, `src/logs.rs`, `src/wallpapers.rs`, `src/librarian.rs`: Wave 1b & 2a ports.
- `src/convert.rs`, `src/reps.rs`, `src/power.rs`, `src/arcade.rs`: Wave 2b ports.

## Tests & checks

- `cargo test -q -p zenith-hub`: hub merge, pin/recent undo, image header
  dimensions, Markdown chunking, path/symlink guards and per-app unit tests.
- Root workspace: `rustfmt --check` and `cargo clippy -- -D warnings`.

## Boundaries

- Standard library only; no crates.io dependencies, `#![forbid(unsafe_code)]`.
- Writes only inside `$ZENITH_HOME` (plus explicit user-confirmed file ops in
  Files); treats `$FORGE_ROOT`, logs and external docs as strictly read-only.
