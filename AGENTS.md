# Zenith: rules for every model

Zenith is Emerson's new Forge, built fresh: a Rust core with web faces.
It starts as the better Forge, grows into the whole desktop, then its own OS.

`CLAUDE.md`, `GEMINI.md` and `CODEX.md` only point here. These rules apply to
every model and every session, helper or controller.

## Start routine
1. Read this file.
2. Run `bin/zenith-dev map`: every area, unit, decision and command on one screen.
3. Read the README of the unit you will touch (`bin/zenith-dev info NAME`).
4. Read `docs/STATUS.json`, where things stand and what waits on Emerson.
   `bin/zenith-dev status` prints the current phase item by item.
5. Read `docs/CREED.md`. Every design and change is checked against it.
6. If you pick up running work, read `docs/HANDOFF.md` too.

## Rules
- **Declarative registries over hardcoded lists.** Areas, manifests, checks,
  doc rules and boundaries live as data in `tools/zenith-dev/registry/`.
  Adding a kind of thing is one registry entry, not new code.
- **One unit is one folder** with its native manifest (package.json,
  pyproject.toml or Cargo.toml) and a README of at most 60 lines with the
  headings What it owns, Public entry points, Key files, Tests & checks and
  Boundaries. Make units with `bin/zenith-dev new`, never by hand.
  See `docs/GUIDES/add-a-unit.md`.
- **Check before any commit:** `bin/zenith-dev check --tests`. It runs the doc
  rules, the status file rules, the index freshness check, the boundary graph,
  format and lint (Python, Rust, JS), types for Python (pyright) and Rust
  (cargo clippy), the zenith-ui tokens check and every unit's tests. A red check means no commit.
- **Honest status words.** verified (you ran it; name the command and the
  result), reasoned (thought through, not run), planned (not started). Never
  write verified without evidence. Keep the three apart in docs and replies.
- **Plain copy.** No ALL-CAPS shouting in UI copy, logs or messages. British
  spelling (colour, visualiser). Short sentences; explain any jargon.
- **Commit only your own files.** In a crew, helpers never commit; the
  controller does. Never `git add -A`, stash, checkout or reset others' work.
- **Forge is read-only.** Zenith takes Forge's lessons, not its code. Anything
  brought over is a fresh copy, checked and redone on the way in, never
  linked or imported in place (ADR-008, proposed until Emerson confirms).
- **Who writes what.** Opus 5.5 and Gemini 4 Neon both write code and both
  critique and give feedback on the look. Sonnet, Haiku, Gemini Carbon and
  Codex later critique; dedicated critics in a round do not edit files.
- **Design panel.** A screen counts as done only after the critic panel
  passes it: mean score 8.5 or more, no critic under 7.5, no open
  high-severity issue (rules in `packages/zenith-ui/DESIGN.md`, section 6).
- **Light on disk and power.** No `node_modules`, no vendored models, no
  second copies of big files. One shared Rust target folder at the root
  (git ignores it). Zenith's budget is a few GB, not tens.
- **Headless checks.** Never open a window on Emerson's screen to test.
- **Ask, don't guess at scope.** Business and legal choices are Emerson's
  (see `waiting_on` in `docs/STATUS.json`).

## Where things live
| Path | What it is |
|---|---|
| `bin/zenith-dev` | The dev command: map, info, index, graph, check, new, status |
| `tools/zenith-dev/` | Its code (stdlib Python) and tests |
| `tools/zenith-dev/registry/` | The registries that drive it |
| `packages/zenith-ui/` | The look and shared shell pieces (brief: `packages/zenith-ui/DESIGN.md`) |
| `crates/zenith-core/` | Rust core; Phase 0 holds the undo store v0 |
| `Cargo.toml` | The Cargo workspace at the root; every folder in `crates/` is a member |
| `INDEX.md` | Hand-written intro plus the generated unit table |
| `docs/MAP.md` | Areas and units and how they fit |
| `docs/STATUS.json` | The one progress tracker (ADR-003) |
| `docs/ROADMAP.md` | Phases 0 to 5, then the desktop and OS stages |
| `docs/DECISIONS/` | ADRs: what each decision locks in and how to undo it |
| `docs/GUIDES/` | How-to guides |
| `docs/PLANS/` | The three original plans and the pick (read-only history) |
| `docs/reviews/` | Design panel results, one file per round |

## Doc limits (checked)
`AGENTS.md` 120 lines, `README.md` 150, `INDEX.md` 250, `docs/MAP.md` 150,
pointer files 5. Every backticked path in these docs must exist, unless its
line says (planned) or the root .gitignore names it (generated output).
Rules: `tools/zenith-dev/registry/docs.json`.

## Finish a session
1. Run `bin/zenith-dev index` if you added, renamed or removed a unit or doc,
   or changed a manifest's summary, entry or tests.
2. Run `bin/zenith-dev check --tests` and paste the real result lines.
3. Update `docs/STATUS.json`: move items between states only with evidence.
4. Update `docs/HANDOFF.md` (in a crew, tell the controller instead): what
   you did, what is verified, what is only reasoned, what is next.
5. Leave no stray prints, commented-out code or temp files.
