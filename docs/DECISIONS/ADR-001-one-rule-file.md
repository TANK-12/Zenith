# ADR-001: One rule file for every model
date: 2026-11-24

## Status
accepted (2026-11-24, Phase 0).

## Context
Zenith is built by several models: Opus writes the code, and Sonnet, Haiku,
Gemini and later Codex critique. Each provider looks for its own rule file
(`CLAUDE.md`, `GEMINI.md`, `CODEX.md`). Forge's lesson: rules copied into
several files drift apart, and long rule files get skimmed, not read.

## Decision
- The rules live in one file, `AGENTS.md`, at most 120 lines.
- `CLAUDE.md`, `GEMINI.md` and `CODEX.md` are pointers of at most 5 lines
  that name `AGENTS.md` and hold no rules of their own.
- The root docs have line limits: `README.md` 150, `INDEX.md` 250,
  `docs/MAP.md` 150. Unit READMEs are at most 60 lines with fixed headings.
- `bin/zenith-dev check` enforces all of this from
  `tools/zenith-dev/registry/docs.json`.

## Consequences
- Locks in: one place to change a rule; a short rule file every model can
  read in full at the start of a session.
- Cost: a rule that does not fit in 120 lines has to move into a guide in
  `docs/GUIDES/` and be linked.
- To undo: change the limits or the pointer list in the docs registry, or let a
  pointer file carry provider-specific notes.
- Revisit when: a provider stops reading `AGENTS.md` through its pointer, or
  the rules keep hitting the line limit.
