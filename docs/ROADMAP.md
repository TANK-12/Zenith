# Zenith roadmap
date: 2026-11-24 · for: Emerson and every session that plans Zenith work

This page holds no progress: that is tracked only in `docs/STATUS.json`
(Phase 0 is under way there; everything later is planned). This page says
where Zenith is going and how each step is proven done.

The direction (Emerson, 2026-11-24): plan B's core (a small, stable core
that runs, tests, ships and undoes the parts, so Zenith can change fast and
safely) with plan C's reach (Zenith follows him across devices and into
typing, even with no Zenith window open), plus plan A's "Change this"
button on every screen. Rust core, web faces. The plans are in `docs/PLANS/`.

Lengths are left out on purpose: the plans' estimates were guesses, and each
phase ends when its proof passes, not on a date.

## Phase 0: Seed
Delivers: the rules every model reads (`AGENTS.md` and pointers), the
generated index, `bin/zenith-dev` (map, info, index, graph, check, new,
status), the Cargo workspace with the undo store v0 in Rust, zenith-ui
(tokens, themes, rail, header, drawers, showcase), the decisions log, the
status tracker and a design panel round on the showcase.
Proven done when: `bin/zenith-dev check --tests` passes; the undo store's
randomised crash and rollback sweep passes; the showcase passes the design
panel; a fresh session given only `AGENTS.md` adds a toy unit and gets it
through the checks.

## Phase 1: Core and window
Delivers: the Rust core running on Linux; the window host, Tauri 2 or wry,
picked from measured start time, memory and disk; the shell with its places,
search and ask; the "Change this" button (it records the wish; building it
comes in Phase 2); a settings registry; a recovery page; the sound setting
and a simple music player; the bridge that opens every Forge app inside
Zenith; the importer as a dry run (fresh copies, checked).
Proven done when: Emerson uses it for a full day; a kill-and-corrupt sweep
passes; every Forge app opens through the bridge; light and dark
screenshots pass the panel; the light-hardware budgets are met.

## Phase 2: The loop and the second machine
Delivers: wishes become changes (the AI writes them; tests, screenshots, a
critic and a slow rollout decide whether they ship); health checks with
automatic rollback; a headless core on the Halo, pairing, sync of settings,
look and the project index, and jobs sent to the Halo (Rust builds included).
Proven done when: 20 real wishes have shipped; a planted bad change is
caught or rolled back with no hand help; a job sent from the laptop runs on
the Halo; a sweep of offline-edit conflicts loses nothing.

## Phase 3: Native units, words and voice
Delivers: the most used Forge tools rebuilt as Zenith units; the new Habit
Net; typing help on the desktop (an IBus engine, suggest-only at first);
speech in and out; the music visualiser; the phone face.
Proven done when: each rebuilt unit replaces its Forge app for a week with
no rollback; Habit Net beats Forge's original on his held-out habits;
speech meets its power budget; Emerson confirms typing on his own desktop.

## Phase 4: Modules and community
Delivers: a module kit and sandbox; remix and propose-back; a review
pipeline; wider rollout rings; a catalogue site.
Proven done when: planted bad modules are all refused; an outside tester's
remix passes review and one is accepted back.

## Phase 5: Launch
Delivers: code signing, Windows and macOS builds, and the commercial parts
Emerson picks (see `waiting_on` in `docs/STATUS.json`).
Proven done when: his launch checklist passes, including a sandbox test
purchase and refund and clean signed installs.

## Stage 6: The whole desktop
Zenith becomes the desktop session itself: panel, launcher, calm
notifications, wallpaper and window rules, on Wayland (Hyprland today).
Proven done when: Emerson runs a week on the Zenith session with Forge
and his old desktop as the fallback.

## Stage 7: Zenith OS
An Arch-based system with Zenith as its face: an installer, and updates that
undo in one move (whole-system snapshots), carrying creed line 1 to the OS.
Proven done when: it installs on a spare machine, survives a planted bad
update by rolling back, and fits the disk budget.

## Core requirements
These cut across every phase. Each needs a measured check before it counts
as met. All planned.

- **Speech in and out**, built in, easy and light on power: small
  CPU-friendly local models, loaded on demand and unloaded when idle, never
  an always-on GPU.
- **Habit Net, new and better**: Zenith's own neural net, woven through
  typing, commands, search, voice and predicting what he wants. Not a
  bolt-on. Forge's original Habit Net stays untouched.
- **Music as a setting from off to full**: a built-in player and visualiser;
  sounds and musical touches dial from off to full; nothing plays unasked.
- **One Zenith across the laptop and the Halo**: files, apps and work move
  between them; Rust builds may run on the Halo.
- **Storage budgets**: Zenith fits in a few GB, not tens, models and build
  folders included. Every phase measures its disk use.
- **Undo in one move** for every change, from a setting to an update.
- **Offline first**: every core feature works with no network.
- **Fresh copies, check and redo**: Forge work comes over as fresh copies,
  checked and redone, never linked (ADR-008, waiting for Emerson's confirmation).
