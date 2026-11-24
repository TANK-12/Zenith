# zenithd

Zenith's core service: one local server, on 127.0.0.1 only, that serves the
web faces and keeps what must never break. Standard library only, like
zenith-core. Phase 1, slice 1 (task 1394).

## What it owns
- The HTTP server: strict request reading (16 KiB head, 1 MiB body, no
  chunked bodies, one 10 s deadline per request), one thread per connection
  (64 at most), HEAD answered as GET, every response closes the connection
  and carries a strict Content-Security-Policy and Referrer-Policy same-origin.
- The guard on changes: the Host must be zenithd itself (stops DNS
  rebinding); every change needs this start's token (`X-Zenith-Token`, or a
  hidden form field on the recovery page) and, when the browser sends them,
  zenithd's own Origin and `Sec-Fetch-Site: same-origin`. ADR-009.
- Settings: the registry from `registry/settings-sources.json`, copied into
  the store unit `settings` (a registry change is a new version); values in
  that unit's data folder with a log of the last 200 changes, so undo and
  redo are one move each.
- Wishes and asks: one JSON file each under `records/` in its home, outside
  the store, never deleted (withdrawing is one move and can be undone).
- Search over `registry/search-sources.json`; the faces in
  `registry/faces.json`; the recovery page at /recovery (no JavaScript).

## Public entry points
- `src/main.rs`: `zenithd [serve]`, `status`, `recover`, `rollback UNIT`,
  `roll-forward UNIT` (the last three refuse while zenithd is running).
- `src/lib.rs`: `Server::bind(Config)`, `Server::run`, `core::Core`.
- HTTP: GET /api/health, /api/session, /api/settings, /api/units,
  /api/notices, /api/search?q=, /api/wishes, /api/asks, /recovery; POST
  /api/settings, /api/settings/undo, /api/settings/redo, /api/wishes,
  /api/asks, /api/wishes/state, /api/asks/state and the /recovery/ forms.
- Environment: ZENITH_HOME (default ~/.local/share/zenith), ZENITH_REPO,
  ZENITH_PORT (default 47860).

## Key files
- `src/server.rs`: routing, the guard, security headers, static faces.
- `src/http.rs`, `src/json.rs`: the reader, writer and JSON (depth-limited).
- `src/core.rs`: the store, registry sync, notices, rollback and repair.
- `src/settings.rs`, `src/records.rs`, `src/search.rs`, `src/recovery.rs`.
- `src/tests.rs`: a real server on a free port, driven over TCP.

## Tests & checks
- `cargo test -q` in this folder: unit tests per module plus end-to-end
  tests (host and token checks, undo across restarts, registry versions
  rolling back with their values, a store that will not open, path escapes,
  byte ranges, records, search, bad requests).
- From the repo root: cargo fmt --check and cargo clippy -D warnings.

## Boundaries
- Uses zenith-core only; no crates.io dependencies, no unsafe code.
- Reads faces and registries from the repo as files; never imports them.
- Not built yet: music, the Forge bridge, the importer, pruning of old store
  versions, local times on the recovery page (it shows UTC).
