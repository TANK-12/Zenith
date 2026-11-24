# ADR-008: Fresh copies, check and redo
date: 2026-11-24

## Status
proposed: waiting for Emerson to confirm this reading of his words.

## Context
The creed says Zenith takes Forge's lessons, not its code, and that Forge
keeps running until Zenith can take over. On 2026-11-24 Emerson said Forge
work comes over as fresh copies that are checked and redone. The exact
reading is still to be confirmed (`docs/STATUS.json`, `waiting_on`).

## Decision
- Nothing from Forge is linked, symlinked or imported in place.
- Anything brought over (code, data, models, the speech stack) is copied
  fresh, checked against the creed and Zenith's rules, and redone where it
  falls short.
- Forge's original Habit Net stays untouched; Zenith builds its own.
- Zenith sessions treat `~/Forge` as read-only.

## Consequences
- Locks in: Zenith never breaks when Forge changes, and Forge never breaks
  because of Zenith.
- Cost: copies take disk, which counts against the few-GB budget; copying
  big models is avoided where a smaller fresh pick will do.
- To undo: allow links for named, large, read-only assets such as model files.
- Revisit when: Emerson confirms or corrects the reading, or a copy would
  break the storage budget.
