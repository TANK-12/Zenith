# ADR-007: Dev tools stay stdlib Python, outside the product
date: 2026-11-24

## Status
accepted (2026-11-24, Phase 0).

## Context
The dev tool (`tools/zenith-dev`) was written and tested in task 1394 in
plain Python. Both leaned plans keep dev tools in Python. Moving it to Rust
would cost build time and buy nothing a user sees.

## Decision
- Repo tools are Python 3.11 or newer, standard library only, no venv.
- They read the repo as files and never import product code; product code
  never imports them (`tools/zenith-dev/registry/boundaries.json`).
- They call each language's own tools (black, ruff, pyright, rustfmt, cargo
  clippy, node, deno) as programs, as listed in
  `tools/zenith-dev/registry/checks.json`; a missing tool fails its check.

## Consequences
- Locks in: the tools themselves run anywhere Python runs, with nothing to
  install; the checks they call need those language tools present.
- Cost: two languages in the repo; tool code is not shared with the core.
- To undo: rewrite a tool in Rust behind the same `bin/zenith-dev` command.
- Revisit when: a tool needs to share real logic with the core.
