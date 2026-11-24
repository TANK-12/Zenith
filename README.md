# Zenith

Zenith is Emerson's new Forge, built fresh in its own repo. It has a Rust
core with web faces, and takes Forge's lessons but not its code. It starts
as the better Forge, grows into the whole desktop, then becomes its own
Arch-based OS. Forge keeps running until Zenith can take over.

This is Phase 0: the groundwork every later session stands on. There is no
app to open yet.

## The creed in one line each
Full text and the pillars: `docs/CREED.md`.

1. Never breaks your stuff: every change undoes in one move.
2. Yours, not theirs: no ads, no tracking, no selling attention.
3. Offline first: the cloud is a bonus, never a requirement.
4. Calm: no begging pop-ups or badges.
5. Honest: shows checked versus guessed.
6. Change it by asking: any screen reshaped by saying how.
7. Built to outlast: plain files, open formats.
8. Light: fast on old hardware, easy on battery, a few GB on disk.
9. Grows with you: simple on day one, deep when wanted.
10. Music runs through it: a setting from off to full; nothing plays unasked.
11. One Zenith across the laptop and the Halo.

## What exists today
States follow `docs/STATUS.json`: verified means someone ran it and named
the result; everything else is in progress or planned.

- `bin/zenith-dev`, the dev command (code in `tools/zenith-dev/`). It maps
  the repo, writes the index, checks boundaries, shows the status and runs
  every check. It is driven by the registries in `tools/zenith-dev/registry/`.
  Its 64 unit tests pass (run 2026-11-24, after the breaker fixes).
- `crates/zenith-core/`, the Rust undo store v0 in the root Cargo workspace
  (`Cargo.toml`): version folders, an atomic pointer flip, data snapshots,
  rollback and roll forward, a store lock and recovery after a crash. Its 29
  tests pass, including a randomised crash and rollback sweep. A library
  only: no daemon or window yet.
- `packages/zenith-ui/`, the look and the shared shell pieces (tokens,
  themes, rail, header, panes, drawers and a showcase page with a
  self-test). Its brief is `packages/zenith-ui/DESIGN.md`. Both allowed
  scored design rounds ran and neither passed: round 2 scored 8.07 against
  the 8.5 needed (`docs/reviews/2026-11-24-design-round-2.md`). The screens
  wait for a choice: a third round, or accept them with the open items in
  DESIGN.md section 7.
- The docs: rules, map, roadmap, decisions, status and guides.

## Run the checks
The dev tool itself is stdlib Python 3.11 or newer. The check also runs
these tools, and a missing one fails its check
(`tools/zenith-dev/registry/checks.json`): black, ruff and pyright for
Python; cargo with rustfmt and clippy for Rust; node and deno for the
JavaScript. Screenshots use Chrome through Flatpak.

```
bin/zenith-dev map             # the whole repo on one screen
bin/zenith-dev info NAME       # one unit: entry points, tests, README
bin/zenith-dev status          # the current phase, item by item
bin/zenith-dev graph           # unit dependencies and boundary problems
bin/zenith-dev check           # docs, status, index, boundaries, format, lint, types
bin/zenith-dev check --tests   # the same plus every unit's tests
bin/zenith-dev check FILES     # limit the file checks and tests to these
bin/zenith-dev check --fix     # format and regenerate the index first
bin/zenith-dev index           # regenerate INDEX.md's table and zenith.index.json
bin/zenith-dev new KIND NAME --summary TEXT   # a new crate, package or tool
```

`bin/zenith-dev check --tests` must pass before any commit.

## Read next
- `AGENTS.md`: the working rules, for models and people alike.
- `INDEX.md`: every unit, decision and doc, partly generated.
- `docs/MAP.md`: the areas and how they fit together.
- `docs/ROADMAP.md`: phases 0 to 5, then the desktop and the OS.
- `docs/STATUS.json`: where things stand and what waits on Emerson.
- `docs/DECISIONS/`: why things are the way they are, and how to undo them.
- `docs/GUIDES/add-a-unit.md`: adding a package, tool or crate.
- `docs/PLANS/`: the three original plans and the pick.
- `docs/reviews/`: the design panel's results, one file per round.
