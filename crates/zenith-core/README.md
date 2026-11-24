# zenith-core

Zenith's Rust core. Phase 0 holds one thing: the undo store v0, the mechanism
behind creed line 1, "Never breaks your stuff: every change undoes in one
move". Standard library only. The API is unstable (v0) and will change.

## What it owns
The undo store. A store folder holds units (an app, a tool, a set of
settings). Each unit keeps numbered versions that never change once committed
(a completeness marker is written last), a current pointer file replaced in
one atomic move (temp file, flush, rename, flush the folder), a live data
folder, a copy of that data taken before each update, the data each rollback
replaced, a plain-text history and, only while a change is under way, an
intent journal. Rollback is one move: the pointer goes back and the data
comes back from the copy. Roll forward undoes a rollback the same way, so no
data is thrown away. A version that fails its start check rolls back by
itself. Every change holds a lock on the store's lock file, so stores open
on one folder take turns. Sockets and FIFOs in data are skipped by copies. After a crash at any step,
recover leaves every pointer on a complete version that starts, with the data
that version expects; running it twice changes nothing.

## Public entry points
- `src/lib.rs`: everything public is re-exported here.
- Store: open, root, install, update, rollback, roll_forward, start, check,
  recover, history, events, current, units, data_dir, version_files,
  set_start_probe, set_lock_wait (give up with Error::Busy instead of
  waiting for ever); the constant NAME. A Store can move to another thread.
- Types: Error, Result, Change, Event, Reason, Started, FailedStart,
  StartCheck, StartProbe, Repair, VersionInfo.

## Key files
- `src/store.rs`: the operations, the order of their steps, and how recover
  finishes or undoes each one.
- `src/fsx.rs`: durable file steps and the test-only crash hook.
- `src/format.rs`: the plain-text files (journal, history, manifest, meta,
  marker, pointer).
- `src/error.rs`: the one error type.
- `src/sweep.rs`: the randomised crash sweep and the every-step crash test,
  both checked against an in-memory model.
- `src/tests.rs`: focused tests, one behaviour each.
- `src/testkit.rs`: temp folders, tree readers, the seeded xorshift generator.

## Tests & checks
- Run `cargo test -q` in this folder: 29 tests in debug, the sweep is the
  bulk. Add `-- --nocapture` to print the coverage lines.
- The sweep runs 4000 seeded random sequences with crashes injected after a
  random step (inside recover too); ZENITH_SWEEP_SEQUENCES and
  ZENITH_SWEEP_SEED change its size and seed.
- From the repo root: cargo fmt --check, and cargo clippy --workspace
  --all-targets -- -D warnings.
- Tests work in folders under the system temp folder and remove them.

## Boundaries
- Standard library only, no crates.io dependencies, no unsafe code.
- Uses no other unit; never imports front-end or tool code.
- v0 is a library; zenithd (Phase 1) is the service that uses it. Also not built: pruning old versions and kept data,
  keeping file permissions and timestamps in copies.
- The crash tests stop an operation in-process after a step and leave its
  partial files. They cannot show what a real power cut does to writes not
  yet flushed: the flush order is reasoned, not tested.
