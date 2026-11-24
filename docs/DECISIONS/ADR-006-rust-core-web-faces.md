# ADR-006: Rust core with web faces
date: 2026-11-24

## Status
accepted (Rust core: Emerson decided 2026-11-24 18:06; window host: wry, picked from the measurements in `docs/reviews/2026-11-24-window-host-bench.md`, task 1394).

## Context
Plan B wanted a Python core first; plan C wanted Rust. Emerson chose Rust
for the core, with web faces. The core holds what must never break:
storage, undo and updates. A window host shows the web faces in a native
window; the two candidates are Tauri 2 and wry (the window library Tauri
is built on). Rust builds are slow and big on the laptop.

## Decision
- The core is Rust, one Cargo workspace at the root, `Cargo.toml`, whose
  members are every folder in `crates/`. Phase 0 holds one crate,
  `crates/zenith-core`, standard library only, with unsafe code forbidden.
- Faces are web pages built with zenith-ui (ADR-005).
- The window host is wry (with tao), picked from measured build time,
  disk, binary size, start time and memory (wry 67 s cold build, 577 MB
  target, 1.2 MB binary; Tauri 2 146 s, 1.1 GB, 6.3 MB; start and memory
  close). It is the one exception to standard-library-only crates, and only
  for the window: zenithd and zenith-core stay standard library only.
- The faces are served by zenithd over http on 127.0.0.1 (ADR-009), so the
  window, a browser and later a phone all show the same pages.
- Rust builds may run on the Halo, which has more power and disk.

## Consequences
- Locks in: a fast, small core with no runtime to ship; faces that can
  change without a rebuild.
- Cost: compile times slow AI sessions; one shared `target/` folder at the
  root keeps disk use down.
- To undo: the undo store's idea (version folders, pointer flip,
  snapshots) carries to any language; only the code would be rewritten.
- Revisit when: Phase 1's host measurements are in, or Rust build times
  block daily work even on the Halo.
