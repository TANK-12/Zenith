# Add a unit
date: 2026-11-24 · for: any session adding a package, a tool or a crate

A unit is one folder directly inside an area, holding its native manifest
and a README. The areas and what each kind of unit starts with are data in
`tools/zenith-dev/registry/areas.json`. Never make a unit folder by hand.

## 1. Make it
```
bin/zenith-dev new package NAME --summary "What it does, in one line"
bin/zenith-dev new tool NAME --summary "What it does, in one line"
bin/zenith-dev new crate NAME --summary "What it does, in one line"
```

- NAME is lower-case words of letters and digits joined by single hyphens,
  starting with a letter. `new` refuses a name already used, a folder that
  exists, and names the scan skips (such as `target`). The summary is one
  line of plain text: empty or multi-line summaries and ones with tabs or
  control characters are refused.
- `new` writes the folder, the area's manifest template with your name and
  summary filled in, and a README with every required heading (each one
  saying "To write."). Then it regenerates the index.
- What each kind gets:
  - package: a folder in packages/ with a package.json: an ES module
    package with a `zenith` section (entry, tests `node --test`, uses).
  - tool: a folder in tools/ with a pyproject.toml: stdlib Python with a
    `[tool.zenith]` section (tests through `unittest discover -s tests`).
    It starts with no tests folder, so `check --tests` fails until you add
    `tests/` with at least one test file.
  - crate: a folder in crates/ with a Cargo.toml that has a
    `[package.metadata.zenith]` section (tests `cargo test -q`) and a
    starter src/lib.rs with one test. The root `Cargo.toml` takes every
    folder in crates/ as a member, so nothing else needs editing.

## 2. Fill in the README
At most 60 lines, with these headings. Replace every "To write." (the check
looks for the headings and the length, not the words, so this is on you):

- What it owns: the one job of this unit, in a sentence or two.
- Public entry points: the files or commands other units may use.
- Key files: the few files a reader should open first.
- Tests & checks: the test command and anything it needs.
- Boundaries: what it must never import or touch.

Backticked paths in the README must exist, unless their line says (planned).

## 3. Fill in the manifest's Zenith section
- `entry`: the public entry files, relative to the unit folder.
- `tests`: the command that runs its tests, from the unit folder.
- `uses`: the other units it imports. Only kinds allowed by
  `tools/zenith-dev/registry/boundaries.json` may be listed: packages may
  use packages, crates may use crates, tools may use nothing.

## 4. Check it
```
bin/zenith-dev info NAME        # what zenith-dev sees for the unit
bin/zenith-dev check --tests    # everything, including the new unit's tests
```
How the checks react:
- A missing README or heading, or a README over 60 lines, fails the docs check.
- A `uses` entry that names an unknown unit fails.
- A unit folder that is a symlink is reported as a problem and left out.
- An import from another unit that is not in `uses`, a use the boundaries
  table forbids, or a cycle fails `bin/zenith-dev graph` and the check.
- Changing a summary, entry or test list makes the index stale: the check
  fails until you run `bin/zenith-dev index`.

## 5. A new kind of unit
If no area fits (a service, a face), add one entry to `tools/zenith-dev/registry/areas.json` with its
path, kind, about line and `new` template, and a rule to `tools/zenith-dev/registry/boundaries.json`.
If it uses a manifest not listed in
`tools/zenith-dev/registry/manifests.json`, add that too. Then write an ADR
in `docs/DECISIONS/` saying why the kind exists and how to undo it.

## 6. Finish
Add the unit to `docs/MAP.md` and an item to `docs/STATUS.json`, then run
`bin/zenith-dev check --tests` and paste the real result.
