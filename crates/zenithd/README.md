# zenithd

Zenith's core service: one local server, on 127.0.0.1 only, that serves the
web faces and keeps what must never break. Standard library only, like
zenith-core. Phase 1, slices 1 and 3 (tasks 1394, 1435).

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
- Music (`registry/music.json`): files in the `music.folders` setting, asked
  for by id, served with byte ranges only at a sound level in `playsAt`.
- The Forge bridge (`registry/forge.json`), read-only: apps from Forge's and
  the Store's manifests, their state from Forge's status file or a port
  probe; Start in Forge only asks Forge's own socket, never starts a program.
- The importer dry run (`registry/import-forge.json`); search over
  `registry/search-sources.json`; faces from `registry/faces.json`; /recovery.

## Public entry points
- `src/main.rs`: `zenithd [serve]`, `status`, `recover`, `rollback UNIT`,
  `roll-forward UNIT` (these three refuse while it runs), `import --dry-run`.
- `src/lib.rs`: `Server::bind(Config)`, `Server::run`, `core::Core`.
- HTTP GET: /api/health, session, settings, settings/registry, units,
  notices, search?q=, wishes, asks, music, music/play/ID, forge/apps,
  /recovery. POST: /api/settings, settings/undo, settings/redo, wishes,
  asks, wishes/state, asks/state, forge/start, /recovery/ forms.
- Environment: ZENITH_HOME, ZENITH_REPO, ZENITH_PORT (47860), FORGE_ROOT,
  FORGE_STORE_APPS, FORGE_SOCKET, FORGE_CONFIG.

## Key files
- `src/server.rs`: routing, the guard, headers, static faces, bridge routes.
- `src/http.rs`, `src/json.rs`: the reader, writer and JSON (depth-limited).
- `src/core.rs`: the store, registry sync, notices, rollback and repair.
- `src/settings.rs`, `src/records.rs`, `src/search.rs`, `src/recovery.rs`,
  `src/music.rs`, `src/forge.rs`, `src/import.rs`.
- `src/tests.rs`: a real server on a free port, driven over TCP.
- `tests/sweep.rs`: the kill-and-corrupt sweep on the built program (SIGKILL mid-change,
  every home file damaged); `-- --ignored --nocapture` measures the budgets.

## Tests & checks
- `cargo test -q` here: unit tests per module and end-to-end tests (guard,
  undo across restarts, registry versions served and rolled back, recovery,
  path escapes, ranges, music gating, the bridge with a fake Forge socket).
- From the repo root: cargo fmt --check and cargo clippy -D warnings.

## Boundaries
- Uses zenith-core only; no crates.io dependencies, no unsafe code.
- Reads faces, registries, Forge's files and music folders; writes only in
  its home. Never starts, stops or changes a Forge app or Forge's files.
- Not built yet: pruning old store versions, local times on /recovery,
  bringing Forge's settings over for real (waits on ADR-008).
