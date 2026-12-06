# zenith-hub

Zenith's Rust app hub and native Forge apps: keeps pinned favourites, recent
launches and app-open history, merges native Rust apps with bridged Forge apps,
and dispatches per-app Rust backends. Standard library only.

## What it owns

- Hub state (`$ZENITH_HOME/hub/state.json`): pinned app ids (`Alt+1..9`),
  recent launches, open counts, activity log for Calendar, and one-move undo/redo.
- Merged hub overview: combines `crates/zenithd/registry/hub-apps.json` (native
  Rust apps and built-in places) with `zenithd`'s Forge manifest listing,
  marking bridged Python apps that already have a native Rust port.
- Per-app pure-Rust backends under `/api/app/<id>/*`: one module per ported
  Forge app, with safe path containment and atomic `0600` state files.

## Public entry points

- `src/lib.rs`: `HubStore`, `AppContext`, `dispatch_hub`, `dispatch_app`.
- `src/json.rs` and `src/util.rs`: strict RFC 8259 JSON parser/writer, atomic
  writes, query decoding and safe user-root path checks.

## Key files

- `src/lib.rs`: crate root, context and per-app route table.
- `src/hub.rs`: hub state, pins, recents, activity feed, undo/redo and merge.
- `src/json.rs`, `src/util.rs`: shared zero-dependency JSON and filesystem helpers.

## Tests & checks

- `cargo test -q -p zenith-hub`: hub merge, pin/recent undo, path containment
  and every ported app's unit tests. Root: `rustfmt --check` and `cargo clippy`.

## Boundaries

- Standard library only; no crates.io dependencies, no `unsafe` code.
- Writes only inside `ZENITH_HOME` (or user-requested safe file operations in
  Files); treats `~/Forge` and external logs as strictly read-only.
