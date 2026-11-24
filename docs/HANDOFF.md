# Zenith handoff
date: 2026-11-24 · for: the next session that picks up Zenith

Start as `AGENTS.md` says (it reads `docs/CREED.md` and `docs/STATUS.json` too), then this page.

## Where things stand
Phase 0 was built on 2026-11-24 by Relay task 1403 (carrying on task 1394), with two crew
workflows of Opus helpers and a critic panel. Phase 1 waits until Emerson has seen Phase 0.

## Verified (run, with results)
- `bin/zenith-dev check --tests` from the repo root: "check: 0 problems (21 fine, 0 skipped)",
  with zenith-dev 67 tests, zenith-core 29 tests and zenith-ui 72 node tests passing
  (run by the controller at the end).
- `packages/zenith-ui/showcase/selftest.html` in headless Chrome: "selftest: 54 passed, 0 failed".
- 28 screenshots in `docs/shots/` (generated, gitignored), retaken after the last fixes.
- Code critics tried to break the new code: 17 confirmed bugs in zenith-dev and 5 in
  zenith-core (two serious: no lock against two writers; a failed start threw new data away).
  All were fixed, each with a regression test.
- A fresh drift critic compared the docs with the code: 13 findings, all fixed.

## Design panel (Opus, Sonnet, Haiku, Gemini; an access critic in round 1)
- Plan round on the brief: 6.0 (v0), which led to brief v1.
- Round 1 on the screens: 7.53 mean, 35 fixes applied. `docs/reviews/2026-11-24-design-round-1.md`
- Round 2: 8.07 mean (Gemini 8.57, Opus 8.21, Sonnet 8.07, Haiku 7.43), below the 8.5 bar,
  21 fixes applied after it and not scored yet. `docs/reviews/2026-11-24-design-round-2.md`
- Open: whether tint mode shows enough of the wallpaper (round 2's one high issue, reworked
  with a wash layer but not re-scored); in tint night the rail and gutter differ by 9 RGB
  steps where the fixer allowed 3. More in `packages/zenith-ui/DESIGN.md` section 7.

## Decisions made in this phase (say if Emerson wants otherwise)
- Rust core from day one: `crates/zenith-core` is the undo store v0 (creed line 1), standard
  library only. The window host (Tauri 2 or wry) is picked in Phase 1 and builds on the Halo.
- zenith-dev stays stdlib Python: a dev tool outside the product (ADR-007).
- Kept v1's layout: one header for the whole window plus a title strip per pane (the panel's
  choice); the header follows the focused pane (address, back and forward).
- Adwaita Sans is bundled with its licence so the look is the same on every machine.
- The screenshot script calls the laptop's Forge screenshot tool; a Zenith-native one is
  planned (dev tooling only, not product code).

## Zenith's own looks (task 1430, 2026-11-24 evening)
Emerson asked for "a few looks that are Zenith only ... more alien but still cool". Built four
real themes beside the plain one: Abyss, Corona, Hive, Nacre (`packages/zenith-ui/DESIGN.md`
section 8; registry `packages/zenith-ui/tokens/looks.json`, one stylesheet each in
`packages/zenith-ui/src/looks/`). Setting `look.style`; showcase `?look=<id>`.
- Verified: `bin/zenith-dev check --tests` "check: 0 problems (21 fine, 0 skipped)" with
  zenith-ui at 86 node tests (14 in `packages/zenith-ui/tests/looks.test.mjs`: every pair in
  every look, surface-lit, sheen, backdrop maths, scoping, motion rules, setting, parameter);
  `packages/zenith-ui/showcase/selftest.html` "selftest: 55 passed, 0 failed" (one new look check, Undo included).
- Shots: `docs/shots/zenith-ui-look-<id>-1536x864.png` and `-closed.png` (generated).
- Critic round: `docs/reviews/2026-11-24-looks-round-1.md` (Sonnet, Haiku on the shots; an Opus
  code critic). Not a scored design-panel round.
- Reasoned only: corner-shape needs Chrome 139+; other engines fall back to round corners.
- Waiting on Emerson: which looks to keep or mix (asked on WhatsApp).

## Phase 1, slices 1 and 2 (task 1394, 2026-11-24 night)
Emerson said "get building Zenith" (22:13) after seeing Phase 0, with Opus and
Gemini together. Plan: `docs/PLANS/2026-11-24-phase-1-plan.md`; an Opus plan
critic's findings were designed in before building (token in a header, not a
cookie; settings undo as one-move changes, not store versions; wishes outside
the store; recovery that works with a broken store; no second launcher for
Forge apps).
- Built: `crates/zenithd` (the core service, ADR-009), `packages/zenith-shell`
  (Home, Settings, ask and search, Change this, undo through zenithd),
  zenith-core `set_lock_wait` and a Send store, two additive hooks in zenith-ui
  (`header.search`/`header.askable`, a `store` for Change this).
- Window host: wry, from measured numbers (`docs/reviews/2026-11-24-window-host-bench.md`).
- Gemini wrote the shell design brief (`packages/zenith-shell/DESIGN.md`);
  Opus built it and lists where the build differs at its top.
- Verified: `cargo test -q -p zenithd` 34 passed, zenith-core 31 passed,
  zenith-shell `node --test` 8 passed; live zenithd on a scratch home served
  the shell; headless shots of Home and Settings (light, dark, 1536x864 and
  1920x1080) and /recovery looked at. Results of `bin/zenith-dev check --tests`
  are in the task's State.
- Critic on the result (Opus, fresh): 2 high, 2 medium, 4 low. Fixed: the
  recovery forms were refused in Chrome (Referrer-Policy no-referrer made
  Origin null; now same-origin); the shell no longer fails to load when a saved
  value is not in its registry (it names it and keeps it); repair says when
  settings still cannot load and `zenithd recover` then exits 1; undo goes back
  to following the default; a missing settings.json falls back to its spare;
  one 10 s deadline per request; duplicate JSON keys checked with a set;
  duplicate Host and non-digit Content-Length refused; HEAD works on GET routes.
  Open: the shell reads the registry from the repo, not zenithd's version
  (serve it from zenithd); a damaged pointer file is not repointed to the newest
  intact version (zenith-core change).
- Gemini reviewed the first screens: mean 5.57
  (`docs/reviews/2026-11-24-shell-gemini-review-1.md`, outcomes per issue).
  Open from it, all in zenith-ui's shared pieces: the rail shows unbuilt places,
  the wrapped Style control, the gear and icon-only undo in the pane strip, the
  bottom fade, card border tokens.
- Run it: `ZENITH_HOME=/tmp/zh cargo run -q -p zenithd`, then open
  http://127.0.0.1:47860/ in a browser (never on Emerson's screen for checks).

## Waiting on Emerson
His reading of "fresh copies, check and redo" (ADR-008, proposed); the seed direction in
`docs/CREED.md` (candidate); the business picks in `docs/STATUS.json` waiting_on.

## Next steps
1. Phase 1 slice 3: Music place and the sound level; the Forge bridge (list
   apps from manifests and Store, open running ones in a sandboxed pane,
   "Start in Forge" for stopped ones; test the frame contract on five real
   apps); `zenithd import --dry-run`.
2. Slice 4 (planned): a crates/zenith-host unit on wry (copy from ~/.cache/zenith-host-bench/wry),
   starting zenithd if needed, checked headless under Broadway.
3. Slice 5: kill-and-corrupt sweep against the real zenithd process; budgets
   set first, then measured. Slice 6: design panel on the shell screens.
4. Phase 0 leftovers below still stand.

### Phase 0 leftovers
1. One scored panel round on the current screens, then accept or fix once more.
2. Phase 0 exit items still open: a fresh session from another provider adds a toy unit
   using only `AGENTS.md`; a measured cheap-laptop profile.
3. Phase 1 (core and shell) once Emerson says go; Rust builds on the Halo's Zenith drive
   (path comes from Relay task 1402).
