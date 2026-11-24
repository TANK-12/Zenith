# ADR-003: docs/STATUS.json is the one tracker
date: 2026-11-24

## Status
accepted (2026-11-24, Phase 0).

## Context
Creed line 5: Zenith shows checked versus guessed and never pretends. In
Forge, progress lived in several handoff files and claims of "done" were
sometimes only reasoned about. Progress spread over many files drifts.

## Decision
- `docs/STATUS.json` is the only progress tracker. It has `project`,
  `updated`, `current_phase`, `phases` (each with items of `what`, `state`
  and `evidence`) and an optional `waiting_on` list for Emerson's open picks.
- States: verified, reasoned, planned, in progress, waiting, blocked.
- Verified needs evidence: the command that was run and its real result.
  Backticked paths in evidence must exist.
- `docs/HANDOFF.md` tells the story of the running work; the roadmap says
  where Zenith is going. Neither tracks progress.
- `bin/zenith-dev check` enforces the shape; `bin/zenith-dev map` shows a
  summary and `bin/zenith-dev status` the current phase item by item.

## Consequences
- Locks in: one file answers "where are we"; verified claims carry proof.
- Cost: every session must update the file, and evidence takes a line of
  writing.
- To undo: let other docs carry state again and drop the status check.
- Revisit when: the file grows too big to read (then split it by phase,
  still checked by the same rules).
