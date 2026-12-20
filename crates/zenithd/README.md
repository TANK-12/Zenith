# zenithd

Zenith's core service: one local server on `127.0.0.1` that serves the web
faces, runs the Rust app hub and built-in tools, keeps settings and undo,
offers opt-in paired reach, and watches Phase 2 gated changes. Standard library only.

## What it owns
- HTTP server (`16 KiB` head, `1 MiB` body, `10 s`, 64 threads max), strict CSP,
  Host/Origin/`X-Zenith-Token` guards (ADR-009), and 423 sign-in lock gate.
- Settings (`registry/settings-sources.json`) as store unit `settings`, with a
  200-step undo/redo and restore log, plus `/recovery` (no JavaScript).
- Rust app hub (`registry/hub-apps.json`, `/api/hub*`, `/api/app/*`) via
  `zenith-hub` under `Shared.app_lock` (outside `Core` mutex), raster-only
  sandboxed previews, and the read-only Forge bridge (`registry/forge.json`).
- Built-in suites: Desk/Today (`src/desk.rs`), Studio (`src/studio.rs`), Media
  (`src/media.rs`), Machine Pulse (`src/sysinfo.rs`), Scrimmage (`src/scrimmage.rs`),
  Ask/NL explorer (`src/search.rs`, `src/nl.rs`), Wishes + SEED + isolated
  `mods/` (`src/wish.rs`, `src/seed.rs`, `src/mods.rs`), and Reach (`src/devices.rs`).
- Phase 2 loop: versioned faces (`registry/faces.json`), static gates
  (`registry/gates.json`), ring 0 watch (`faces/health.js`) and auto-rollback.
- Host updates (`src/updates.rs`, `registry/updates.json`): binary-bound provenance,
  strict manifest and SHA-256 verification, safe archive checks, OS/Homebrew handoff,
  supervised side-by-side restart (`finish-handoff`) and one-move rollback.

## Public entry points
- `src/main.rs`: `zenithd [serve] [--safe-mode]`, `status`, `stop [--for-update]`, `recover`,
  `rollback UNIT`, `roll-forward UNIT`, `import --dry-run`, `signin-reset`, `finish-handoff`.
- `src/lib.rs`: `Server::bind(Config)`, `run`, `core::Core`.
- Environment: `ZENITH_HOME`, `ZENITH_REPO`, `ZENITH_PORT` (47860),
  `ZENITH_REACH_PORT` (47861), `FORGE_ROOT`, `FORGE_STORE_APPS`, `FORGE_SOCKET`.

## Key files
- `src/server.rs`, `src/http.rs`, `src/json.rs`, `src/core.rs`: HTTP, guards, core.
- `src/faces.rs`, `src/changes.rs`, `src/health.rs`: versioned faces, gates, rollback.
- `src/settings.rs`, `src/desk.rs`, `src/studio.rs`, `src/media.rs`, `src/sysinfo.rs`.
- `src/search.rs`, `src/nl.rs`, `src/wish.rs`, `src/seed.rs`, `src/mods.rs`, `src/scrimmage.rs`.
- `src/signin.rs`, `src/behaviour/`, `src/devices.rs`, `src/forge.rs`, `src/recovery.rs`.

## Tests & checks
- `cargo test -q -p zenithd`: unit and live TCP server tests (`src/tests.rs`:
  guards, undo, hub/apps, studio, media, NL, sign-in, reach, changes, health)
  plus `tests/sweep.rs` (`-- --ignored` measures hardware budgets).

## Boundaries
- Uses `zenith-core` and `zenith-hub` only; no crates.io code, no `unsafe` code.
- Writes only inside `ZENITH_HOME` (or user-confirmed Files actions); never
  starts, stops or mutates Forge's own files.
