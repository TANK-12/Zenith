# zenithd

Zenith's core service: one local server, on 127.0.0.1, that serves the web
faces and keeps what must never break, plus paired Phone and browser reach
(off by default). Standard library only. Phase 1, slices 1, 3 and 4A.

## What it owns
- The HTTP server: strict request reading (16 KiB head, 1 MiB body, no
  chunked bodies, one 10 s deadline), one thread per connection (64 at most),
  HEAD as GET, strict Content-Security-Policy, Referrer-Policy same-origin.
- The guard (ADR-009): the Host must be zenithd; every change needs this
  start's token (`X-Zenith-Token`, or the recovery forms' hidden field) and,
  when sent, zenithd's own Origin and `Sec-Fetch-Site: same-origin`; GET
  /api/* refuses other sites, other local ports included.
- Settings: the registry from `registry/settings-sources.json`, copied into
  the store unit `settings` (a registry change is a new version) and served
  to the faces from the version in use; values with a log of 200 changes, so
  undo and redo are one move each. Kinds: choice, toggle, range, folders.
- Wishes and asks: one JSON file each under `records/`, never deleted.
- Reach (ADR-010): while `reach.lan` is on, a second port on every address;
  single-use six-digit codes (5 min, 5 wrong a minute); a `Zenith-Device`
  cookie kept only as SHA-256. Recovery, pairing, Forge starts stay local.
- Music (`registry/music.json`): files in the `music.folders` setting, asked
  for by id, with byte ranges (several parts: the whole file, or 416), only
  at a sound level in `playsAt`; listed outside the core's lock, as Forge's.
- The Forge bridge (`registry/forge.json`), read-only: apps from Forge's and
  the Store's manifests, their state from Forge's status file or a port
  probe; Start in Forge only asks Forge's own socket, never starts a program.
- The importer dry run (`registry/import-forge.json`); search over
  `registry/search-sources.json`; faces from `registry/faces.json`; /recovery.

## Public entry points
- `src/main.rs`: `zenithd [serve]`, `status`, `recover`, `rollback UNIT`,
  `roll-forward UNIT` (refused while it runs), `import --dry-run`. `src/lib.rs`:
  `Server::bind(Config)`, `run`, `reach_port`, `core::Core`.
- HTTP GET: /api/health, session, settings, settings/registry, units,
  notices, search?q=, wishes, asks, music, music/play/ID, forge/apps, devices,
  /recovery, /pair. POST: /api/settings, settings/undo|redo, wishes, asks,
  wishes|asks/state, forge/start, devices/code|revoke, /recovery/ forms, /pair.
- Environment: ZENITH_HOME, ZENITH_REPO, ZENITH_PORT (47860), ZENITH_REACH_PORT
  (47861), FORGE_ROOT, FORGE_STORE_APPS, FORGE_SOCKET, FORGE_CONFIG.

## Key files
- `src/server.rs`: routing, the guards, the reach listener, static faces.
- `src/http.rs`, `src/json.rs`, `src/core.rs` (store, registry, rollback).
- `src/settings.rs`, `src/records.rs`, `src/search.rs`, `src/recovery.rs`,
  `src/music.rs`, `src/forge.rs`, `src/import.rs`, `src/devices.rs`.
- `src/tests.rs` (a real server over TCP); `tests/sweep.rs`: kill-and-corrupt
  sweep (`-- --ignored` measures budgets).

## Tests & checks
- `cargo test -q` here (unit and TCP end-to-end: guard, undo, registries,
  recovery, ranges, music, Forge, reach); root: cargo fmt --check, clippy.

## Boundaries
- Uses zenith-core only; no crates.io code, no unsafe code. Reads faces,
  registries, Forge's files and music folders; writes only in its home.
  Never starts, stops or changes a Forge app or Forge's files.
- Not built yet: pruning old store versions, local times on /recovery, real
  Forge import (ADR-008).
