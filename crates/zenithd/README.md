# zenithd

Zenith's core service: one local server, on 127.0.0.1, that serves the web
faces and keeps what must never break, plus paired Phone and browser reach
(off by default). Standard library only. Phase 1, slices 1, 3 and 4A.

## What it owns
- The HTTP server: strict request reading (16 KiB head, 1 MiB body, no
  chunked bodies, one 10 s deadline), one thread per connection (64 at most),
  HEAD as GET, strict Content-Security-Policy, Referrer-Policy same-origin.
- The guard (ADR-009): the Host must be zenithd; a change needs this start's
  token (`X-Zenith-Token` or the recovery forms' field) and, when sent, zenithd's
  Origin and `Sec-Fetch-Site: same-origin`; GET /api/* refuses other sites.
- Settings: `registry/settings-sources.json`, copied into the store unit
  `settings` (a registry change is a new version), served from the version in
  use; a log of 200 changes (undo, redo). Kinds: choice, toggle, range, folders.
- Wishes and asks: one JSON file each under `records/`, never deleted.
- Reach (ADR-010): while `reach.lan` is on, a second port on every address;
  single-use six-digit codes (5 min, 5 wrong a minute); a `Zenith-Device`
  cookie kept only as SHA-256. Recovery, pairing, Forge starts stay local.
- Music (`registry/music.json`): files in `music.folders` by id, byte ranges (several
  parts: the whole file, or 416), only at a `playsAt` sound level, listed unlocked.
- The Forge bridge (`registry/forge.json`), read-only: apps and their state from
  Forge's and the Store's files or a port probe; Start only asks Forge's socket.
- The importer dry run (`registry/import-forge.json`); search over
  `registry/search-sources.json`; faces from `registry/faces.json`; /recovery.

## Public entry points
- `src/main.rs`: `zenithd [serve]`, `status`, `recover`, `rollback UNIT`,
  `roll-forward UNIT` (refused while it runs), `import --dry-run`. `src/lib.rs`:
  `Server::bind(Config)`, `run`, `reach_port`, `core::Core`.
- HTTP, every route in `route()` (`src/server.rs`): GET /api/ health, session,
  settings (and settings/history), units, notices, search, wishes, asks, music, forge/apps, devices,
  signin, behaviour, plus /recovery and /pair; POSTs beside them (`api_post`).
  `zenithd signin-reset` resets a forgotten passcode from the terminal.
- Environment: ZENITH_HOME, ZENITH_REPO, ZENITH_PORT (47860), ZENITH_REACH_PORT
  (47861), FORGE_ROOT, FORGE_STORE_APPS, FORGE_SOCKET, FORGE_CONFIG.

## Key files
- `src/server.rs`: routing, the guards, the reach listener, static faces.
- `src/http.rs`, `src/json.rs`, `src/core.rs` (store, registry, rollback).
- `src/settings.rs`, `src/records.rs`, `src/search.rs`, `src/recovery.rs`,
  `src/music.rs`, `src/forge.rs`, `src/import.rs`, `src/devices.rs`.
- Ask: `src/fuzzy.rs`, `src/calc.rs` (`registry/units.json`), `src/picks.rs` (picks under
  an HMAC), `src/crypto.rs`, `registry/actions.json`; wishes: `src/wish.rs`, `registry/wishes.json`.
- Sign-in: `src/signin.rs` (passcode, waits, the 423 gate), `src/behaviour/`
  (opt-in: `features.rs` windows, `model.rs` models, `store.rs` its 0600 file,
  `mod.rs` trust and locks), `registry/careful.json` (passcode while trust is low).

## Tests & checks
- `cargo test -q` here: units, `src/tests.rs` (a real server over TCP: guard, undo,
  registries, recovery, ranges, music, Forge, reach, sign-in) and `tests/sweep.rs`
  (kill-and-corrupt; `-- --ignored` measures budgets). Root: fmt --check, clippy.

## Boundaries
- Uses zenith-core only; no crates.io code, no unsafe code. Reads faces,
  registries, Forge's files and music folders; writes only in its home.
  Never starts, stops or changes a Forge app or Forge's files.
- Not built yet: pruning old store versions, local times on /recovery, real
  Forge import (ADR-008).
