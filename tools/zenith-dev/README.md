# zenith-dev

The developer and agent CLI for this repo: a map of every unit, a generated
index, the dependency graph with its boundary rules, one-command checks and
the project status. Stdlib Python 3.11+, no venv, outside the product.

## What it owns
Everything under `tools/zenith-dev/`, the launcher `bin/zenith-dev` and the
root `.gitignore`. It reads the repo as files and never imports product code.

## Public entry points
- `bin/zenith-dev map [--json]`: the whole repo on one screen.
- `bin/zenith-dev info UNIT`: one unit's entry points, tests and README.
- `bin/zenith-dev index`: regenerate zenith.index.json and INDEX.md.
- `bin/zenith-dev graph [--json]`: unit dependencies and boundary problems.
- `bin/zenith-dev check [FILES] [--tests] [--fix]`: every check, problems
  grouped by check, then one line such as `check: 0 problems`; exit 1 on any.
- `bin/zenith-dev new KIND NAME --summary TEXT`: a new crate, package or tool.
- `bin/zenith-dev status [--json]`: where status lives and the current phase.
- `bin/zenith-dev release`: audit repo, pack Linux/Windows archives, stage and
  verify Windows Setup or macOS `.app` provenance, and verify/register assets
  (see `docs/GUIDES/release-packaging.md`).

## Key files
- `zenith_dev/cli.py`: commands and the `new` templates.
- `zenith_dev/repo.py`: finds units and reads their native manifests.
- `zenith_dev/graph.py`: import scans and boundary rules.
- `zenith_dev/check.py`: file, repo and test checks, the summary line.
- `zenith_dev/docs.py`, `zenith_dev/index.py`, `zenith_dev/status.py`, `zenith_dev/release.py`.
- `registry/areas.json`: areas (`crates`, `packages`, `tools`) and templates.
- `registry/manifests.json`: Cargo.toml, package.json and pyproject.toml.
- `registry/boundaries.json`: who may use whom; JS, CSS and Rust import scans.
- `registry/checks.json`: black, ruff, pyright, rustfmt, node, deno lint and
  fmt, json; repo checks cargo clippy (`when_exists` the root Cargo.toml) and
  the zenith-ui tokens check.
- `registry/docs.json` and `registry/release.json`: doc rules and release bundles.

Adding a language, area or check is one registry entry, no code.

## Tests & checks
    cd tools/zenith-dev && python3 -m unittest discover -s tests -q
    bin/zenith-dev check tools/zenith-dev bin/zenith-dev --tests
`tests/test_zenith_dev.py` and `tests/test_phase0.py` build throwaway repos in
a temp folder with a copy of the registries. They prove crates, the Rust
import scan, `when_exists`, `--fix`, the summary line, status, and unit tests
run inside the unit folder with `node --test` and `cargo test -q` (those two
skip when node or cargo is missing).
`tests/test_breaker.py` holds one regression test per bug a breaker found
(task 1403): imports in comments and strings, odd manifest and STATUS.json
shapes, links, text that is not UTF-8, `new` names and summaries.

## Boundaries
- Kind `tool`: may use no other unit (`registry/boundaries.json`).
- Stdlib only; external tools (black, ruff, pyright, rustfmt, cargo, node,
  deno) are run as programs and a missing one fails its check.
- Writes only INDEX.md, zenith.index.json, new unit folders, `outputs/release/`
  archives and, with `--fix`, the formatters' edits.
