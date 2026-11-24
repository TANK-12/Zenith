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

## Phase 1, slice 3 (task 1435, 2026-11-24/25 night)
Opus built and checked; Gemini Carbon reviewed the plan (and the code, see below) and
Gemini Neon reviewed the screens (Emerson, 23:59: he wants Carbon and Neon doing much of
Zenith's work; Carbon is reachable on this login).
- Built: Music (`music.folders` setting of a new folders kind, owned by
  `packages/zenith-shell/src/settings.json`; zenithd `src/music.rs` and
  `crates/zenithd/registry/music.json`; plays only at Sound Full, in zenithd and in the player); the Forge
  bridge (`crates/zenithd/src/forge.rs`, `crates/zenithd/registry/forge.json`: Forge's and the Store's manifests read-only,
  state from Forge's own status file while Forge is open so sleeping apps stay asleep, Start
  in Forge only asks Forge's socket; an Apps place; a running app opens in a sandboxed frame
  that speaks Forge's frame contract); `zenithd import --dry-run` (`src/import.rs`,
  `crates/zenithd/registry/import-forge.json`); the registry served from the settings unit's version in use
  (GET /api/settings/registry, zenith-ui `useRegistry`); zenith-core repoints a damaged,
  missing or dangling pointer to the last intact version the history put in use; GET
  /api/* refuses other local sites (Sec-Fetch-Site); Gemini's zenith-ui items (rail lists
  only built places via `<z-rail places>`, 3-column Style grid, no gear and a labelled Undo
  on Settings' strip, 24px fade, firmer Home card borders).
- Verified: `bin/zenith-dev check --tests` "check: 0 problems (23 fine, 0 skipped)" with
  zenithd 47, zenith-core 35, zenith-shell 15 and zenith-ui 90 tests. Live, read-only, on
  the laptop: 141 Forge apps listed in 27 ms with 0 manifest problems; the frame contract
  reached painted (the app took Zenith's theme) on five running apps, Calendar, Focus,
  Habit Net, Devices and Power (`node packages/zenith-ui/build/shot.mjs
  "http://127.0.0.1:PORT/ui/zenith-shell/?app=NAME" --dom`, data-frame="painted"); the import
  dry run on Emerson's Forge settings listed 6 to bring over and 3 left, and wrote nothing.
  Shots: `docs/shots/zenith-shell-<place>-<mode>-1536x864.png` (generated).
- Picked (say if Emerson wants otherwise): Touches does not play music, only Full; with
  Forge closed, Start in Forge says so and does not start Forge; Zenith does not draw a
  Forge app's tabs (the apps draw their own); Forge's emoji icons stay in Forge (letter
  tiles in the app's colour).
- Critics: an Opus critic (fresh, high effort) and Gemini Carbon both tried to break the
  diff. Fixed, each with a test or a re-run: app titles and labels were put into the pane
  strip's HTML unescaped (now escaped); a search hit on a track did nothing before Music had
  loaded; Set Sound to Full raced its own save; the music list was not redone after the
  folders setting changed (play could serve a removed folder); repoint could go above the
  version last in use and undo a rollback; losing pointer and history deleted a unit with
  data; a Forge socket that never answers held requests (now 2 s, at most two waiting, then
  "busy" and no probes); with Forge open, apps its status leaves out were probed (now
  "unknown"); Forge and import files must be regular files (no pipes); folder paths lose a
  trailing slash and refuse control characters; "*" in import maps catches words only; a
  slow place no longer draws over a newer one. Results: `docs/reviews/2026-11-25-frame-contract-check.md`.
- Open from the critics: Forge asks an app "unsaved?" before closing its frame and Zenith
  does not yet; ranges with several parts get 416 rather than the whole file; music
  listing and Forge reading run under zenithd's one lock (fine at 141 apps and 31 tracks).
- Gemini Neon, round 2 on the screens: mean 6.71 (round 1 5.57); its issues are the next
  session's first job, listed in `docs/reviews/2026-11-25-shell-neon-review-2.md`.
- Reasoned only: Start in Forge against the real Forge (it would raise Forge's window on
  Emerson's screen, so it was tested with a fake socket); every one of the 141 apps framing
  cleanly (five were checked).

## Waiting on Emerson
His reading of "fresh copies, check and redo" (ADR-008, proposed); the seed direction in
`docs/CREED.md` (candidate); the business picks in `docs/STATUS.json` waiting_on.

## Next steps
0. Neon's round 2 items (`docs/reviews/2026-11-25-shell-neon-review-2.md`), then a Neon
   re-score; task 1437 is adding layouts to zenith-ui at the same time, so pull first.
1. Slice 4: a crates/zenith-host unit on wry (sources in ~/.cache/zenith-host-bench/wry;
   that 2 GB scratch folder can go once copied), starting zenithd if needed, bin/zenith (planned)
   starts it, checked headless under GTK's Broadway backend only.
2. Slice 5: kill-and-corrupt sweep against the real zenithd process; budgets (start time,
   memory, disk) written into STATUS first, then measured.
3. Slice 6: scored design panel on the shell screens (Gemini Neon, Opus, Sonnet, Haiku),
   bar 8.5, no critic under 7.5; fresh drift critic; commit per slice.
4. Phase 0 leftovers below still stand.

### Phase 0 leftovers
1. One scored panel round on the current screens, then accept or fix once more.
2. Phase 0 exit items still open: a fresh session from another provider adds a toy unit
   using only `AGENTS.md`; a measured cheap-laptop profile.
3. Phase 1 (core and shell) once Emerson says go; Rust builds on the Halo's Zenith drive
   (path comes from Relay task 1402).
