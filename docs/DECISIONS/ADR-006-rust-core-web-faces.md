# ADR-006: Rust core with web faces
date: 2026-11-24

## Status
accepted for the Rust core (Emerson decided 2026-11-24 18:06); the window host part is proposed.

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
- Proposed: the window host is picked in Phase 1 from measured start time,
  memory and disk, not from opinion.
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
