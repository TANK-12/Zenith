# Zenith handoff
date: 2026-12-21 · for: the next session that picks up Zenith

Start as `AGENTS.md` says (it reads `docs/CREED.md` and `docs/STATUS.json` too), then this page.

## 2026-12-21 · Follow-up UI polish across Calendar, Studio PDF, Mobile Today & Home (Relay task 2424)

- Closed the open UI follow-ups left by task 2411 and fixed every code-critic and visual-critic finding across 3 off-screen polish passes (`~/Forge/outputs/checks/2026-12-21-polish-2424/pass3/`):
  - **Calendar (`packages/zenith-apps/src/calendar.js`, `packages/zenith-apps/src/apps.css`)**: fixed the `.za-row` -> `.za-item` selector typo that left `Coming up next` cards uncompacted and clipped row 2; scoped compact hairline-separated rows strictly to `.zc-coming` (desktop `max-height: 9.75rem` inside `@container zs-page (min-width: 54rem)` so stacked mobile views are never cramped); omitted long notes in the compact `Coming up next` preview (`compact: true`) so 600-char notes cannot re-clip row 2; matched all three action buttons (`Done`, `Edit`, `Remove`) at `30px` height and `14px` (`--z-text-s`) text (`>= 36px` on phones); removed the resize grip from the notes `<textarea>`. Both 2-item (zero scroll) and 4-item (clean 3rd-row peek) views keep `Add to calendar` above the 757px desktop fold.
  - **Studio PDF & Media PDFs (`crates/zenithd/src/server.rs`, `crates/zenithd/src/tests.rs`, `packages/zenith-shell/src/logic/studio.js`, `packages/zenith-shell/src/studio.js`, `packages/zenith-shell/src/music.js`, `packages/zenith-shell/src/shell.css`)**: added `pdfPreviewFilename()` (trims whitespace first, keeps `.pdf` visible, only strips Studio's `1–5` digit export stamp for `source === "studio"`, preserving years/numbers on user `~/Documents` PDFs) so Chromium's PDF toolbar shows full `sample-architecture-spec.pdf`; fixed `/api/media/stream/<id>/<filename>` route parsing (strict single filename segment; 404 on multi-slash tails) and shared `inline_disposition()` with ASCII control-byte stripping + RFC 5987 `filename*=UTF-8''...` across Studio and Media PDFs; updated Media → Read PDF viewer (`packages/zenith-shell/src/music.js`) to use clean preview filenames too; fixed stale/initial `state.selectedPdfId` active-row highlighting; dropped the duplicate `Studio` H1 header and collapsed the grey extracted-text `<pre>` dump into a `▸ Extracted text` disclosure bar, expanding the PDF preview to `509px`.
  - **Mobile Today (`packages/zenith-ui/src/logic/header-fit.js`, `packages/zenith-ui/src/header.js`, `packages/zenith-ui/tests/header.test.mjs`, `packages/zenith-shell/src/desk.js`, `crates/zenithd/registry/desk.json`)**: added `phoneAddressLabel()` so phones show friendly place labels (`Today`, `Today/focus`, `Studio/pdf`, `Media`) instead of raw route IDs (`projects`) while keeping canonical `zenith://...` in `aria-label`, `data-tip`, and `Copy address`; hid empty `Undo`/`Redo` bar on Today; balanced the 4 mobile filter chips into a full-width 4-column grid; made starter task copy device-neutral (`Use Ask...`).
  - **Home (`packages/zenith-shell/src/places.js`, `packages/zenith-shell/src/shell.css`)**: laid out `Machine pulse` as a compact 2×2 grid (`CPU`, `Memory`, `Storage (/)` with total capacity, `Battery`) with stretched equal-height bench panels (`top: 498, bottom: 707` on 1440×757 — all 4 meters and both bottom borders cleanly above the fold) and unified `Machine pulse` casing.
- **Verified**: `bin/zenith-dev check` (**0 problems, 18 fine, 0 skipped**); `node --test packages/zenith-ui/tests/*.test.mjs packages/zenith-apps/tests/*.test.mjs packages/zenith-shell/tests/*.test.mjs` (**233 passed, 0 failed**); `cargo test --offline -p zenith-core -j4 -q` (**37 passed**); `cargo test --offline -p zenith-hub -j4 -q` (**17 passed**); `cargo test --offline -p zenithd -j4 -q` (**206 passed** + `tests/sweep.rs` **4 passed, 1 ignored**); `tools/zenith-dev` unittest (**74 passed**); off-screen `packages/zenith-ui/showcase/selftest.html` (**58 passed, 0 failed**) and `packages/zenith-ui/showcase/layoutcheck.html` (**56 passed, 0 failed**); fresh-context visual critic Pass 3 passed at **8.85 / 10** mean (Home 9.0, Studio PDF 8.8, Calendar 8.5, Mobile Today 9.1; 0 High issues).

## 2026-12-21 · Recovery of ENOSPC-truncated server.rs, bug fixes & Pass 4–5 UI polish (Relay task 2411)

- Restored `crates/zenithd/src/server.rs` (3,754 lines) from git HEAD after the 01:12 AWST ENOSPC run truncated it to 0 bytes while task 2403 ran; confirmed zero other 0-byte files in `~/Zenith`, `~/Forge-Rust`, or `~/Forge`.
- Verified and hardened task 2403's uncommitted fixes across Calendar, Arcade, Studio PDF, Apps, Today, and Home, fixing code-critic and visual-critic findings:
  - `crates/zenith-hub/src/calendar.rs`, `crates/zenith-hub/src/util.rs`, `packages/zenith-apps/src/calendar.js`: local `?today=YYYY-MM-DD` overrides UTC for upcoming/missed counts; `valid_iso_date()` now requires exact ASCII digits (rejects `2026-+1-+1`); `today` refreshes dynamically on `load()`/`postAndDraw()`; compact `Coming up next` keeps the full `Add event or reminder` card and `Add to calendar` button above the desktop fold; responsive `.zc-form .za-form-grid` avoids crushing inputs on narrow screens; quiet `New event` button no longer competes with submit.
  - `crates/zenith-hub/src/arcade.rs`, `packages/zenith-apps/src/arcade.js`, `packages/zenith-apps/src/apps.css`: `POST /api/app/arcade/score` strictly rejects negative, fractional (`12.5`), overflow (`1e20`), non-numeric, null, or missing scores with `400`; Ready/Pause/visibility guards stop idle rAF drain (`mountMemory` now pauses on tab hide too; `togglePause` ignores starting while hidden); daily seeded PRNG re-seeds cleanly on `reset()`; landscape `480×300` Orbit Breaker with 5 colored brick rows; coral Snake food with highlight; fixed-width soft `Playing` pill prevents `Daily pick` height jump; friendly challenge date (`Dec 21, 2026`).
  - `crates/zenithd/src/server.rs`, `packages/zenith-shell/src/studio.js`, `packages/zenith-shell/src/shell.css`, `packages/zenith-shell/src/apps.js`: `/api/studio/file/<id>/<filename>` sets `Content-Disposition: inline; filename="..."` and feeds the document's `.pdf` name so Chromium's PDF viewer no longer shows raw `out_...` temp IDs; singularized `1 page`; widened `.zst-split-shell`; single-line ellipsis on `.zh-dock-title` (all 9 dock tiles equal height); replaced `Native Rust` / `Python bridge` / `Replaces in Rust:` / `Filter Rust & Forge apps` jargon with plain owner copy; aligned Home `.zh-capture > .z-btn` flush with `.zh-capture-input`.
- Verified: `bin/zenith-dev check` (0 problems on all changed files + `packages/zenith-shell/src/apps.js`), `cargo test --offline -p zenith-hub -j4 -q` (**17 passed, 0 failed**), `cargo test --offline -p zenithd -j4` (**206 passed, 0 failed**; `tests/sweep.rs` **4 passed, 1 ignored**; post-Pass-5 `studio` subset **5 passed, 0 failed**), `cargo build --offline -p zenithd -j4` (green), `node --test packages/zenith-apps/tests/*.test.mjs packages/zenith-shell/tests/*.test.mjs` (**124 passed, 0 failed**).
- Off-screen Chrome visual polish (`~/Forge/outputs/checks/2026-12-21-overnight-2403/after-pass4/` & `after-pass5/`): fresh-context visual critics passed Arcade (`Breaker` + `Snake`), `Home` quick-capture alignment, `Apps` (25 cards, 9 equal-height single-line dock tiles, jargon removed), `Studio PDF`, `Calendar` (submit above fold), and `Today` phone (`390/390`, 0 overflow). Minor follow-ups noted: `Coming up next` 2nd-row clip on desktop, PDF toolbar truncating `.pdf` suffix, `projects v` mobile top label, and `Machine pulse` async settle wait in the capture script.

## Where things stand
Zenith is now **Forge rewritten in Rust** (Relay task 1850, 2026-12-06): it combines Forge's
declarative hub architecture (`crates/zenithd/registry/hub-apps.json`, `crates/zenith-hub`,
`packages/zenith-apps`, `Alt+1..9` pinned dock, recents, section/runtime filters) with all of
Zenith's existing undo store, looks, arrangements, Ask/NL explorer, `Change this` + SEED +
`mods/`, sign-in, paired reach, built-in places and Phase 2 health/gate rollback. Twelve
high-frequency Forge apps (`Calendar`, `Files`, `Mission Control`, `Clipboard`, `Prompts`,
`Logs & Services`, `Wallpapers`, `Librarian`, `Convert`, `Reps`, `Power & Processes`, `Arcade`)
are ported to pure stdlib Rust alongside six native Zenith places (18 native Rust apps total
across all 8 Hub sections), while unported Python/GPU/Godot apps stay reachable behind the
read-only Forge bridge.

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

## Phase 1, Neon round 3 and slices 4 and 5 (task 1435, 2026-11-25)
Opus built and checked; Gemini Neon reviewed the screens; Gemini Carbon and a fresh Opus
critic reviewed the code (results below).
- Neon's round 2 items, built: Apps in three groups (Running, Asleep in Forge, Not running)
  with neutral tiles, no repeated state words and "141 apps · 10 running"; a Forge app's
  pane is edge to edge with All apps, Reload and Open in browser in the strip, takes
  Zenith's accent (`unify_accent` in the theme message) and gets Forge's "bar" message, so
  the app hides its own Full screen and Close app, as under Forge's hub bar; Music titles lose track numbers
  (`packages/zenith-shell/src/logic/music.js`), line two is the folder, a filter above 12
  tracks, the Sound card replaces Play and Next; one link style (`.zs-link`); every filter
  has a search icon (`packages/zenith-shell/src/filter.js`); Style is five pills; strip text
  actions have a border and an ink-2 detail ("Undo · Mode: light to dark").
- Neon round 3 (`docs/reviews/2026-11-25-shell-neon-review-3.md`): mean 8.57 (6.71 before),
  all five round 2 changes landed; its high item (Calendar's own title and Close app) and
  four medium ones were then fixed and looked at again. One critic, not the scored panel.
- Slice 4, verified: `crates/zenith-host` (wry 0.57, tao 0.37, gtk 0.18), started by
  `bin/zenith`. It asks 127.0.0.1:ZENITH_PORT/api/health for the name zenithd, refuses a
  port another program holds, otherwise starts `zenithd serve` in its own process group
  (log in ~/.local/state/zenith/zenithd.log) and waits up to 10 s; window.open links go to
  xdg-open, http and https only; a plain trouble page when zenithd cannot be reached.
  `cargo test -q -p zenith-host` 11 passed; `crates/zenith-host/check-broadway.sh` printed
  "check-broadway: 4 runs fine" (starts zenithd and loads the shell, photographed through
  Broadway's web view; finds it running; refuses a taken port; a bad ZENITH_PORT). Never
  run on the screen.
  Picked: zenithd keeps running after the window closes, like a service (say if Emerson
  wants the window to stop a zenithd it started). The bench folder's crates were copied
  to ~/.cargo/registry, so `~/.cache/zenith-host-bench` could go (see below).
- Slice 5, verified: budgets written into `docs/STATUS.json` first, then measured with
  `crates/zenithd/tests/sweep.rs` on the built zenithd: start median 3 ms (budget 300);
  300 kills at random moments kept all 9336 acknowledged changes, none lost, slowest
  restart 8 ms; every home file emptied, halved, filled with junk or removed (56 starts)
  still left health and the recovery page answering; 2.3 MiB at rest (budget 16); home
  110 KiB after 1000 changes (budget 5 MiB); the window loads the shell in 408-622 ms and
  uses 170-225 MiB under Broadway (budget 250, close). Reasoned only: a real power cut;
  Wayland numbers.
- Critics: a fresh Opus critic (high effort) and Gemini Carbon tried to break the diff.
  Fixed, each with a test or a re-run: naming the frame forge-framed hid many Forge apps'
  tabs and actions (now the bar message, which hides only Full screen and Close app); the
  health probe could be held for hours by a server answering a byte at a time (one
  deadline now); two windows at once both said they started zenithd and left a zombie
  (health now gives zenithd's process id, the loser is stopped and the winner used); the
  log was emptied by each start and an old reason could show (now added to, this start's
  lines only); a timed-out zenithd's wrapper children lived on (the whole group stops);
  a slow zenithd counted as another program (longer probes); a forking wrapper counted as
  failed; a bad ZENITH_PORT opened no window (now the trouble page, exit 1); Reload could
  stay hidden after a jump inside the page; track titles such as "24-7" or "1.5 Degrees"
  lost their numbers; apps in a state Zenith does not know vanished; the track filter
  missed the folder line; Escape during text composition emptied a filter; links with
  no host passed the browser rule; the check script could leave the window running.
  Not changed, with reasons: the window does not limit top-level navigation (WebKit asks
  for frames too, so it would block framed apps' own pages); Open in browser reaching
  xdg-open is reasoned, not tested (no real click under Broadway).
- Checks: in a clean worktree with only these changes, `bin/zenith-dev check --tests`
  printed "check: 0 problems (24 fine, 0 skipped)" with zenithd 51, zenith-host 11,
  zenith-core 37, zenith-shell 19, zenith-ui 90 and zenith-dev 67 tests (the shared tree
  also held task 1437's unfinished work, so it was checked apart).
  `crates/zenith-host/check-broadway.sh` printed "check-broadway: 4 runs fine".

## Zenith's own arrangements (task 1437, 2026-11-25 night)
Emerson on the looks: "Keep all the zenith look but I meant more layout and ui". The four looks
stay as they are; three arrangements sit beside the plain grid, each working under every look:
Oculus, Stratum and Meridian (`packages/zenith-ui/DESIGN.md` section 9; registry
`packages/zenith-ui/tokens/layouts.json`, a stylesheet each in `packages/zenith-ui/src/layouts/`).
Setting Look, Arrangement (`look.arrangement`); showcase `?layout=<id>`. Gemini Neon designed
them (pair mode) and reviewed the code; Gemini Carbon reviewed the shots; Opus built and checked.
- Verified: zenith-ui `node --test` 98 passed; `bin/zenith-dev check --tests` 0 problems; `packages/zenith-ui/showcase/selftest.html` 56 passed, 0 failed
  (new: Arrangement moves the rail and header and Ctrl+Z undoes it);
  `packages/zenith-ui/showcase/layoutcheck.html`
  (new, headless sweep: every arrangement at 1536x864, 1280x720, 768x864, 900x700, 1024x768,
  1199 and 1200 wide, 1920x1080, text 112/125/150, rail words, one pane) 52 passed, 0 failed;
  it caught two planted faults.
  `cargo test -q -p zenithd` 47 passed after adding `optionsFrom.layouts` to
  `crates/zenithd/registry/settings-sources.json` and a fake layouts file to its test repo.
  zenithd on a scratch home served the shell face in Meridian and Oculus under Hive (looked at).
- Shots: `docs/shots/zenith-ui-layout-*.png` (generated; `packages/zenith-ui/showcase/shots.json`).
- Reasoned only: WebKitGTK (wry) has no `corner-shape`, so chrome corners fall back to round
  there, as for the looks.
- Open: at 900px wide and text 150% the Ask icon covers the end of the address (Oculus and
  the plain layout alike; header fit, not this work).
- Waiting on Emerson: which arrangement he likes (asked on WhatsApp with the shots).

## Phase 1, slice 6: the scored design panel (task 1435, 2026-11-25)
Gemini Neon, Opus, Sonnet and Haiku scored the shell on twelve headless pictures (light,
dark, 768px), served from a clean checkout. Round 1: mean 7.84
(`docs/reviews/2026-11-25-shell-panel-round-1.md`). Built from it: app, track and settings
lists in two columns on wide panes; Undo only in the header's quiet line (the Settings
strip's boxed Undo is gone; Ctrl+Z and the quiet line's Undo remain); Style and
Arrangement on the shared segmented track; quiet Open buttons and strip pills with 12px
end padding; links in the accent; Quick places without borders; Music rows on the reading
axis. Round 2: mean 8.29 (Neon 8.84, Opus 8.29, Sonnet 8.21, Haiku 7.8), no critic under
7.5, no open high issue, not passed (bar 8.5); the open items are in
`docs/reviews/2026-11-25-shell-panel-round-2.md`. Verified: `bin/zenith-dev check --tests`
"check: 0 problems (24 fine, 0 skipped)" after these changes (zenith-ui 98, zenith-shell
19). Note for shots: a framed app fades in once painted, so `shot.mjs --budget 12000` for
app panes, or a picture can catch it mid-fade (it did in round 2).

## Phase 1, slice 7: shell design pass and second scored panel (task 1445, 2026-11-25)
Gemini 4 Neon wrote the visual spec for `docs/reviews/2026-11-25-shell-panel-round-2.md`'s open
items; Opus 5.5 built both passes; Opus 5.5 and subagent code critics reviewed the diffs;
Gemini 4 Neon, Opus 5.5, Sonnet 5.5 and Haiku 5.5 ran a fresh two-round scored panel on twelve
headless pictures served from a clean checkout (`--budget 30000` on dark Calendar so its fade
completed in full; `data-frame="painted"` verified in light and dark).
- Built: one 84rem page and one shared 24rem-to-30rem column grid across Home, Apps, Music and
  Settings (three columns from a 76rem page, two from 50rem, one 30rem column at 768px);
  Settings balanced at four visible controls per column (`Look`: Style, Mode, Wallpaper tint,
  Fixed hue; `Shell`: Arrangement, Rail, Text size, Motion, ids unchanged; `Sound` and `Music`:
  Sound, Speech, `Music visualiser` Planned, `Music folders` at two rows; showcase settings
  excluded from Settings and Ask); Home aligned to the three-column grid (`Running apps` up to
  eight across columns 1–2, `Quick places` 2×2 on `surface` over `Recent wishes` in column 3);
  one 28px resting pill for `Open` and `Start`, two-line app descriptions, proportional hyphens
  on row metadata, camelCase two-character monograms (`BentoPDF` -> `BP`), trailing downloader
  `[id]` tags stripped from displayed track titles, compact `Sound is Off` notice in Music, the
  `tune` slider icon on every non-Settings strip (labelled `Zenith settings` on framed apps),
  clipped hue-band ticks, no focus bar on a lone plain pane, and `--z-border` sent to framed
  Forge apps.
- Fresh scored design panel: round 1 mean 8.23 (Neon 8.57, Haiku 8.36, Opus 8.14, Sonnet 7.86,
  0 high; `docs/reviews/2026-11-25-shell-panel-round-3.md`); round 2 mean **8.47** (Neon 8.89,
  Opus 8.57, Haiku 8.43, Sonnet 8.00, 0 high, no critic under 7.5;
  `docs/reviews/2026-11-25-shell-panel-round-4.md`). Short of the 8.5 bar by 0.03 after the two
  allowed rounds, so the item stays `in progress` until Emerson accepts 8.47 or asks for a
  follow-on pass on round 4's open items (`--z-edge` on dark-mode resting pills/cards, column-major
  or play-glyph Music track list, `align-items: start` on wrapped app rows).
- Critics fixed: Music redraws after `save()`/`step()` finishes for both `sound.level` and
  `music.folders`, and pauses orphaned audio if the playing track's folder was removed;
  `z-pane-settings` scrolls `.z-drawer-body` directly with `preventScroll: true` focus;
  `openAppNamed` and `openAppNamedInPlace` guard stale responses on both success and error;
  picking a track in Ask below Sound Full explains why instead of triggering a 403 error;
  `trackTitle` requires a digit or camelCase inside `[...]` so tags such as `[Instrumental]` or
  `[Remaster]` stay intact; keyboard range edits capture `start` on `input` so `commit` fires;
  collapsed `text: true` strip actions carry `aria-label` into `More actions` and skip disabled
  items; removed noisy `aria-live` from `#page` and guarded `Try again` against double clicks;
  `packages/zenith-ui/showcase/selftest.js` restores `look.arrangement` and pane focus after its
  one-pane bar check.
- Picked (say if Emerson wants otherwise): moved `look.arrangement` into `Shell` (id unchanged)
  so all three Settings columns hold four controls and `Sound` stays with `Music`; kept single
  pane without a split button in Phase 1; labelled framed apps' strip `tune` button `Zenith
  settings`.
- Verified: `bin/zenith-dev check --tests` printed "check: 0 problems (24 fine, 0 skipped)"
  (zenith-core 37, zenith-host 11, zenithd 51, zenith-shell 25, zenith-ui 98, zenith-dev 67);
  `packages/zenith-ui/showcase/selftest.html` "selftest: 58 passed, 0 failed";
  `packages/zenith-ui/showcase/layoutcheck.html` "layoutcheck: 52 passed, 0 failed".
- Reasoned only: open-drawer visual alignment in screenshots (tested by CSS and selftest, not
  in the 12 static panel shots); `Open in browser` reaching `xdg-open`.

## Shell panel pass, critics' items, host supervisor and Plan C reach (task 1456, 2026-11-25)
Emerson settled the direction (Wed 09:38–09:40): Rust core with web faces, combining B Living
Core and C Everywhere while looking good, and both Opus 5.5 and Gemini 4 Neon write code and
review the look (`AGENTS.md`, `docs/CREED.md`). Built in four slices and checked by three
fresh critics (Gemini 4 Neon on mobile/reach shots, Opus 5.5 code/security breaker, and a
fresh diff/security subagent):
- **Slice 1 (shell face passed at 8.61):** built all seven open items from
  `docs/reviews/2026-11-25-shell-panel-round-4.md` (`packages/zenith-ui/DESIGN.md` section 11:
  `--z-edge` resting outlines on `Open`, `Start`, `Quick places` and `Set Sound to Full`;
  column-first Music tracks from a 50rem page with `ink-2` play glyphs flush on the 24px axis,
  `Player` heading, one-line Sound-off copy, `Music` root subline and normalised downloader
  punctuation; top-aligned app rows; capital two-character monograms; Settings 15/500 labels
  over 14/400 help, `Sound level`, static dotted-ring `Planned` glyphs and `music.folders` in
  `Sound`; 768px quiet-line room, full-width single-column lists and a 92rem wide page;
  `--z-border-strong` text inputs and auto-sized mono `Music folders`). Fresh four-critic
  panel: round 1 mean 8.36 (`docs/reviews/2026-11-25-shell-panel-round-5.md`), round 2 mean
  **8.61 — passed** (`docs/reviews/2026-11-25-shell-panel-round-6.md`: Neon 8.86, Opus 8.60,
  Haiku 8.50, Sonnet 8.47; 0 high issues, lowest critic 8.47).
- **Slice 2 (critics' three open items):** `packages/zenith-shell/src/apps.js` and
  `packages/zenith-shell/src/app.js` ask framed Forge apps `{forge: "unsaved?"}` (180 ms
  timeout) before leaving, closing, reloading or stepping Back/Forward, showing a modal
  Stay/Discard dialog (`Stay` preserves history and cancels `Start` on another app);
  `crates/zenithd/src/http.rs` returns `200 OK` (whole file) on valid overlapping multi-part
  `Range` headers and `416` when malformed or wholly outside the file; Music scanning and
  Forge manifest/socket reads run outside `shared.core`'s mutex (`crates/zenithd/src/core.rs`,
  `crates/zenithd/src/server.rs`).
- **Slice 3 (`zenith-host` supervisor, desktop entry and icon):** background health watcher in
  `crates/zenith-host/src/main.rs` and `Supervisor` in `crates/zenith-host/src/lib.rs` restart
  a stopped `zenithd` (capped at 5 in 30 s, then the trouble page), notify the webview via
  `zenith:core-restarted` (`packages/zenith-shell/src/api.js` refetches `/api/session` and
  retries a stale-token `403` once), set GTK's program class after GTK starts, and install
  `~/.local/share/applications/zenith.desktop` plus `crates/zenith-host/assets/zenith.svg` via
  `bin/zenith --install-desktop`.
- **Slice 4 (Plan C paired device reach and phone shell):** `docs/DECISIONS/ADR-010-paired-device-reach.md`
  (proposed), `crates/zenithd/src/devices.rs` (stdlib SHA-256, `0600` hash-only device store,
  6-digit single-use pairing code with 5-try/60 s rate limit, default-route-first LAN/Tailscale
  URL discovery, peer-IP gate, `/pair` HTML page with 3:1 input borders and `3+3` code format),
  `packages/zenith-shell/src/logic/qr.js` (ISO/IEC 18004 QR SVG encoder, 56/56 symbols decoded
  by `zbarimg`), `packages/zenith-shell/src/devices.js` (`Devices and reach` modal with live QR,
  `Ctrl+Z` support, honest bind-error state), `packages/zenith-shell/manifest.webmanifest`
  (`crossorigin="use-credentials"`), `packages/zenith-shell/icon.svg`, remote-honest app/recovery
  states (`On main machine`), and the `<= 640px` phone shell (`packages/zenith-ui/DESIGN.md`
  section 12).
- **Verified:** `bin/zenith-dev check --tests` printed `"check: 0 problems (24 fine, 0 skipped)"`
  (zenith-core 37, zenith-host 13, zenithd 65, zenith-shell 39, zenith-ui 100, zenith-dev 67);
  `packages/zenith-ui/showcase/selftest.html` `"selftest: 58 passed, 0 failed"`;
  `packages/zenith-ui/showcase/layoutcheck.html` `"layoutcheck: 52 passed, 0 failed"`;
  `crates/zenith-host/check-broadway.sh` `"check-broadway: 5 runs fine"` (run 5 killed `zenithd`
  and verified automatic restart); `bin/zenith --install-desktop` installed both desktop files;
  headless Chrome shots at `1536x864`, `768x864`, `390x844` and `360x800` checked.
- **Reasoned only:** pairing from a physical phone over Wi-Fi or Tailscale (tested over real
  LAN TCP + curl + headless Chrome on the laptop); home-screen PWA install on iOS/Android;
  `unsaved?` against a live Forge app with unsaved edits; asking unsaved state on native OS
  window close (`CloseRequested`).

## Ask that acts (task 1462, 2026-11-25)
Item 1 of the ranked list in `~/Forge/docs/library/zenith/2026-11-25-best-desktop-ranked-list.md`
(Opus and Neon each challenged the other's picks). What changed:
- **Forgiving search** (`crates/zenithd/src/fuzzy.rs`): whole words, word starts, initials
  ("mc"), text inside, letters in order, and typos priced by the QWERTY keyboard (a
  neighbouring key, a swapped pair or a doubled letter costs less; at most about two slips).
  Guesses show only when nothing matched as typed; zenithd then says `near` and the shell
  puts "No exact match for ... These are close:" over the results.
- **Answer row** (`crates/zenithd/src/calc.rs`, no eval): sums, powers, percentages ("18% of
  240", "240 + 15%"), square roots and unit conversions from
  `crates/zenithd/registry/units.json`; always first; Enter copies it.
- **Do group**: setting values (only where the Settings place draws the setting now, never one
  a dialog draws, never local-only settings for a paired device, never the showcase's own)
  and actions from `crates/zenithd/registry/actions.json` (Undo, Redo, Change this screen,
  Devices and reach, Quick settings, What Zenith learnt). Something that acts shows only when
  the query names it in whole words: the value, and the setting too ("night mode", "motion
  off", "hue 240", "text 125"), unless the option's `alone` list in the settings registry
  names the value by itself ("dark", "light", "mute", "unmute"). Never on a typo, a word
  start (only the setting's name may be cut short as the last word: "dark mod"), a stray word
  or a learned shortcut. Rows that act carry a verb (Set, Copy, Undo, Open); a Do pick saves
  like the Settings place and says it with Undo. A sweep of 31,709 English words and the
  numbers 0 to 400 against a live zenithd left only those intended words acting first.
- **Learned picks** (`crates/zenithd/src/picks.rs`): each pick is kept under an HMAC-SHA256 of
  the typed text with a random key (no query text on disk, but the key sits beside it, so it
  stops casual reading, not someone with the file who guesses; the folder is 0700 and the file
  0600). Only a result the text really finds can be learnt (zenithd searches again to check);
  picks lift a result, and after two the text finds it as typed. Paired devices can neither
  learn nor forget, and are not told the file's path. `search.learn` (on by default) stops
  learning in zenithd itself; What Zenith learnt (`packages/zenith-shell/src/learned.js`,
  also `/?open=learned`) shows the counts, the switch and Forget search picks.
- Groups now come best match first (the registry order breaks ties), so Enter takes the best
  hit; `/?ask=text` opens Ask with the text in it (the shot hook).
- Reviews: Gemini 4 Neon (pair review) and a fresh Opus critic both found that typo and
  word-start matches let everyday words act ("info" ran Undo, "stop" set Motion off, "300"
  set the hue); fixed by the whole-word rules above, with tests. Also taken from them: real
  results only for learning, paired devices refused, calculator fixes (a bracketed function
  argument binds before ^ and %, "125%" alone is not a sum, 0X/0O/0B prefixes, below absolute
  zero refused, small numbers keep their digits), the guess line never over an answer, the
  showcase's settings left out of search, Enter waits for the newest results, a screen-reader
  status for the guess line and one name per row, the dialog's Forget waits for its count.
- Visual critic (Opus, `packages/zenith-ui/DESIGN.md` section 6), three rounds on the real shots:
  Ask results 7.6, 8.2, then 8.6; What Zenith learnt 8.3, then 8.6. Declined: lower-case "Now
  auto" (registry labels) and 4-digit conversions (absolute zero would read -273.1).
- Verified: `bin/zenith-dev check --tests`: check: 0 problems (24 fine), zenithd 86 tests
  (three end-to-end search tests, the paired-device test and calculator tests extended),
  zenith-shell 41, zenith-ui 100. Before and after headless shots in
  `~/Forge/outputs/1462/shots/` (the before and after sheet there: before, drak, calnder and 18% of
  240 found only the Ask row).

## Behaviour sign-in, slice A: the passcode lock (task 1462, 2026-11-25)
Item 2 of the ranked list, first slice: a passcode and a lock that zenithd holds. The
behaviour model (slice B) is not built yet. What there is:
- **zenithd holds the lock** (`crates/zenithd/src/signin.rs`). The passcode is kept only as a
  PBKDF2-HMAC-SHA256 hash (600,000 rounds, a 16-byte salt, compared in constant time) in
  signin/signin.json under zenithd's home (0600 in a 0700 folder, never through a symbolic
  link). Four free wrong tries, then waits of 15 s, 30 s, 2, 5, 15 and 30 minutes, saved (a
  restart keeps them) and timed on the steady clock (changing the clock does not shorten
  them). A try is saved as counted before the slow hash (killing zenithd mid-check cannot
  take it back) but shows only once it proves wrong. One check at a time: a second try
  meanwhile is told to wait a moment (429, not counted); a lock that comes during a check
  waits for it, so an unlock in flight cannot undo it. A sign-in file that cannot be read,
  lacks a field or holds a strange value keeps Zenith locked, with no passcode field, until
  the terminal reset, which sets the file aside (never deletes it).
- **While locked** (`locked_gate` in `crates/zenithd/src/server.rs`) everything private
  answers 423: settings, search, wishes, asks, music, devices, notices, units. Only the
  shell's own files, health (without notices), the session token, `GET /api/signin` (with
  just the nine look values the lock screen draws in), the plain recovery page with its
  no-script unlock form, and the sign-in steps stay open. Other devices (the reach port) never
  see the sign-in (403) and learn of the lock only when paired; a pairing try while locked
  fails as usual for a wrong code and gets 423 only for the right one, which is not used up.
- **A forgotten passcode**: `zenithd signin-reset` in a terminal on this machine. A running
  zenithd writes signin/reset-key.json in its home at each start (its port, pid and a 64-hex
  key, 0600).
  The command resets that zenithd live with the key; with no zenithd running for the home it
  resets the file; when this home's zenithd runs without a usable key it refuses and changes
  nothing (health carries a home id, 16 hex digits of a SHA-256 of the home path, so another
  home's zenithd on the same port is left alone). Web pages can never reset (any Origin or
  Sec-Fetch header is refused), nor can anything without the key.
- **Shell**: `packages/zenith-shell/src/lock.js` is an opaque modal over everything: the shell
  behind it is inert and not drawn (find in page and print reach nothing), the window title
  says only that Zenith is locked, Esc does nothing, Tab stays inside; Caps Lock line, Show, a
  wrong try shakes and marks the field (red edge and an error glyph), a countdown while a wait
  runs, the clock at one height in every state; it asks zenithd every 5 s and on focus
  whether it may go (so a terminal reset ends it by itself). A phone shows "Zenith is locked
  on the main machine" with Check again and never a field.
  `packages/zenith-shell/src/signin.js` is the Sign-in dialog (set, change, remove, Lock now;
  `/?open=signin`); `packages/zenith-shell/src/app.js` asks nothing private before the
  lock check, and a 423 anywhere, another window, the window's focus or a 5 s poll shows a lock
  made elsewhere. Ctrl+Alt+L and Ask's Lock Zenith lock. The recovery page reloads itself
  when a wait ends.
- Honest limits: this locks Zenith, not the desktop; a program running as this account can
  still read Zenith's files; behaviour may lock but will never unlock, pair or delete.
- Reviews: Gemini 4 Neon designed with Opus (turn 4) and reviewed twice (turns 5 and 6; turn 6
  found that a fast path in lock() let an unlock in flight undo a lock, that the reset could
  rename a file through a linked folder, and that the early count showed a wait a right
  passcode was about to end, all fixed with tests). Two fresh Opus code critics on a real
  zenithd and Chrome: the first found 7 issues, none past the gate (696 locked requests); the
  second could not break the lock and found 2 reset-command issues, fixed. Visual critic
  (Opus, DESIGN.md section 6), three rounds on the real shots: average 8.15, then 8.59, then
  all 11 screens at 8.5 or more (about 8.62).
- Verified: `bin/zenith-dev check --tests`: check: 0 problems (24 fine), zenithd 107 tests
  (21 sign-in unit tests, end-to-end tests for the lock, the reset key, pairing and health
  while locked), zenith-shell 48. `/tmp/z1462/check_lock.py` (a real zenithd in headless
  Chrome, re-runnable: `python3 check_lock.py PORT`): 69 of 69 checks, among them nothing
  private fetched while locked, opacity read through a canvas, Tab, a lock by plain HTTP
  shown in about 4 s, a phone paired over the reach port, and a damaged file reset from the
  terminal. Release build: set 0.32 s, a wrong try 0.27 s, lock 1 ms, health 0.4 ms; a lock
  sent 50 ms into a right unlock waited 0.25 s and Zenith stayed locked. Shots in
  `~/Forge/outputs/1462/shots/` (after-lock-*, after-signin-*, after-recovery-*). Reasoned,
  not run: a real phone over Wi-Fi.

## Behaviour sign-in, slice B: the behaviour model (task 1462, 2026-11-25)
Item 2 of the ranked list, second slice, on top of slice A's passcode lock. Off by default,
local, see-and-delete; it can lock Zenith, never unlock it, pair a device or delete
anything.
- **Capture** (`packages/zenith-shell/src/behaviour.js`, rules in
  `packages/zenith-shell/src/logic/behaviour.js`): inside Zenith's own window only, keys
  become one of six zones with press and release times (never which key), pointer moves
  become steps over the window's diagonal (never a position), thinned to 60 a second, sent
  in batches of at most 64 events. Nothing is captured while off, paused, locked, in
  password or code fields, the lock screen, the passcode check, or while an input method
  composes.
- **zenithd** (`crates/zenithd/src/behaviour/`): windows of 24 keys or 12 strokes become 24
  or 16 numbers (`features.rs`); from 10 windows a shrinkage-covariance distance model
  scores (made at once, so the 11th window and the first after a restart are scored); from
  30 a small denoising neural net (24-8-24, 16-6-16) is tried and used only when it
  separates simulated other people better and is no harsher on the owner (`model.rs`).
  Scores move one trust number: under 0.65 careful actions
  (`crates/zenithd/registry/careful.json`, plus its own off, pause, Test mode, reset,
  delete) answer 428 and the shell asks for the passcode; three windows under 0.55 show the
  banner; three under 0.35 lock. After a behaviour lock the prompt offers to learn that
  keyboard (with the passcode again); "That was me" does the same from the banner. Up to
  three keyboards and pointers. One file, signin/behaviour.json in zenithd's home (0600):
  numbers only; models are rebuilt from it at start, never loaded.
- **Pages**: the see-and-delete page (`packages/zenith-shell/src/behaviour-page.js`,
  `/?open=behaviour`, Ask "behaviour sign-in", the Sign-in card), the header dot (only for
  test, paused, unfamiliar), the banner, the passcode check (names the action), the lock
  screen's reason line, and on `/recovery` a passcode form while trust is low (careful undo,
  redo and settings rollback wait for it). Paired phones never see any of it.
- **Found and fixed by this session's tests** (simulated typists): a model from only 10
  windows gave one owner a median score of 0.58 (now a wide spread floor narrowing to 30
  windows: owner medians 0.86 to 0.96, hunt-and-peck 0.00 to 0.08); a 150-window owner day
  locked the owner 6 times (the calibration cut into the owner's own odd windows and the net
  was calibrated on 11 windows; now the 0.5 point is at least the owner's 95th percentile
  and the net has a 4-fold out-of-fold calibration: ten 150-window owner days, no banner, no
  lock); Learn it after a lock could learn nothing while saying it did (fixed, and the shell
  now says learning only when zenithd shows it).
- Reviews: Neon design (turn 7) and review (turn 8, all ten items fixed); Opus code critic 1
  (nine items, all fixed: Learn without the passcode, recovery past the careful gate, phone
  answers carrying behaviour data, unscored windows after a restart, a check stuck after a
  lock, and four lower); visual critic round 1 (mean 8.0) and round 2 (mean 8.48, 5 of 12
  screens at 8.5; fixed), code critic 2 (seven items, all fixed, among them toggles that reset
  trust and learning that took a stranger), visual round 3 (mean 8.51; the sticky head had
  regressed, fixed) and round 4 (14 of 14 screens at 8.5 or more, mean 8.76; its three low
  items fixed: test box height, balanced lines, a hairline under the head once scrolled).
- Verified: `cargo test -q -p zenithd` 134 passed (three runs in a row); zenith-shell 56
  node tests; release budget: a 64-event batch 0.06 ms, training 500 + 500 windows 186 ms;
  `~/Forge/outputs/1462/check_behaviour.py` (a real zenithd and the real shell in headless
  Chrome): 60 of 60, among them nothing but zones, times and steps on the wire, a 0600 file
  of numbers, the careful gate and its passcode check, the lock and its reason, Learn it
  with the passcode, a lock closing the check, restart scoring, the recovery form, a phone
  refused, Delete. Shots in `~/Forge/outputs/1462/shots/` (after-behaviour-*,
  before-after-behaviour.jpg).
- Honest limits: only Zenith's own window counts; behaviour can be imitated, so it only adds
  to the passcode; a typist much like the owner is not told apart in 24-key windows; every
  figure comes from simulated typists, not real people; one odd window can make a careful
  action ask for the passcode.

## Wishes that come true, first rung (task 1462, 2026-11-25)
Item 3 of the ranked list. Change this reads a wish as it is typed and shows what Apply does.
- **zenithd** (`crates/zenithd/src/wish.rs`, `crates/zenithd/registry/wishes.json`): a wish
  is cut at punctuation and at whole joining words (never inside a label that holds one,
  such as "Icons and words"); each part is matched in whole words against the settings in
  use (a value's words, the setting's name, filler skipped; a range takes the one number
  typed), and step words ("bigger", "quieter", "less motion") move through the option order
  (`steps` in `packages/zenith-ui/src/settings.json`). The plan: Ready now (from and to),
  Already ("Mode is already Dark"; "the least it goes" at an end), clashes (two parts set
  one setting two ways, at the ends of the order too; they block Apply) and the rest, kept
  as a wish. POST /api/wishes/plan writes nothing; /api/wishes/apply writes every ready
  change as one settings change (one Undo takes them back) and saves the rest as a wish.
  Apply sends the changes it showed (`seen`): a plan that reads otherwise now (a setting
  changed meanwhile, a second click) writes nothing and answers 409 with the new plan.
  Careful settings ask for the passcode, checked under the same hold of the lock as the
  write; phones never get local-only settings; 423 while locked.
- **Faces**: `packages/zenith-ui/src/change.js` (the live plan under the box, Apply leads, a
  clash keeps Apply in view but blocked, a failed plan is said), `packages/zenith-shell/src/app.js`
  (after Apply the quiet line names one change or counts them, its tooltip has every value
  and the kept rest; Home's recent wishes are drawn again). The header's quiet line now
  keeps 14rem (was 10rem), so such a line shows whole at 112% text. A behaviour lock
  empties Change this as it does Ask.
- Reviews: code critic (1 high, 4 medium, 7 low: a double click on Apply stepped twice, a
  stale plan applied, opposite steps at the ends, options sharing a word clashed with
  themselves, joins across line breaks, numbers like 12.5, "i'd like", the careful recheck,
  a failed plan said nothing, Change this kept across a behaviour lock, a flaky behaviour
  test; all fixed except L1 below) and visual critic round 4 (wishes 2 of 7 at 8.5, mean
  8.00: Apply clipped on a phone, the applied line cut short, the clash plain, "Saved for
  later" before anything was saved; all fixed).
- Verified (2026-11-25, session 9): `cargo test -p zenithd` 151 passed (new: opposite steps
  at both ends, labels holding a join, joins across line breaks, 12.5 and "12 200", "i'd
  like it dark", a repeated or stale Apply answered 409 with the new plan, a careful wish);
  node 157 (zenith-ui 101, zenith-shell 56); `bin/zenith-dev check --tests` 0 problems;
  `~/Forge/outputs/1462/check_wish.py` (a real zenithd and the real shell in headless
  Chrome): 23 of 23, among them a double click changing Text size once, the phone row with
  nothing scrolling sideways, the quiet line whole, the clash's edge and blocked Apply, the
  rest shown beside Already lines, a too-long wish said, a behaviour lock emptying Change
  this (lock screen drawn for a behaviour answer; a hand lock keeps it). Behaviour check
  after this session's shell changes: 67 of 67. Shots: `~/Forge/outputs/1462/shots/after-wish-*.png`.
- Open question, closed (session 11): opening Change this and closing it just before the
  stranger types made "Learn it" after the lock learn nothing, twice. The cause was the
  shell, not zenithd: the passcode check in `packages/zenith-shell/src/behaviour.js`
  answered no from its close listener for whichever check was open, and a close event comes
  a task after the close, so Cancel then Learn it at once let the cancelled check's late
  close event shut the new one; the passcode went into the shell and no confirm was sent
  (seen in a diagnostic run: the check closed, its field empty, focus on the shell). Timing
  decided how often (more often under load). Fixed: a close that comes while a new check is
  open is left alone. Verified: `~/Forge/outputs/1462/repro_close.py` (asks again in the
  same task) went from 0 of 5 checks staying open to 5 of 5;
  `~/Forge/outputs/1462/check_behaviour.py` checks it ("a check asked again at once after a
  Cancel stays open") and passed 68 of 68 in 3 runs in a row. The other dialogs' close
  listeners only tidy up and nothing reopens them by code, so they are as they were.
- Left on purpose (L1): Undo after Apply takes the settings back and keeps the saved rest
  (wishes are never deleted; Withdraw in Change this). Honest limits: whole words only, so
  "drak" or "bigger bigger" wait as a wish; hue names ("teal") are not wish words yet; a
  wish changes settings only, never layout or new cards.

## History you can restore (task 1462, 2026-11-25)
Item 4 of the ranked list: every settings change, who made it, and a way back.
- **zenithd** (`crates/zenithd/src/settings.rs`, `core.rs`, `server.rs`): each change keeps
  who made it (`by`: you, phone, ask, wish, restore, reset; an older file reads as you).
  GET /api/settings/history (newest first: when, who, each setting from and to in the
  registry's words, undone and now; what differs from the defaults; the 200 kept).
  POST /api/settings/restore {seq} (settings back to how they stood right after that change)
  and /api/settings/reset (every saved value that differs from its default cleared): one
  new change each, so Undo takes it back; 409 for an undone or forgotten change, careful
  when they touch a careful setting, phones refused local-only settings, 423 while locked.
  POST /api/settings takes `"by": "ask"` from Ask's Do group. `settings::describe()` (the
  quiet line's Undo and Redo, Ask's Last change, Recovery) now says values as History does,
  "Mode: Auto to Dark", not "Mode: the default to dark".
- **Shell** (`packages/zenith-shell/src/history.js`, words in
  `packages/zenith-shell/src/logic/history.js`): a
  History button at the foot of the right Settings drawer, Ask's "Settings history" and
  `/?open=history` open one dialog: a Defaults card (what differs now; Reset to defaults asks
  inline, Keep focused), changes by day (time, "Mode: Auto → Dark", who, Restore to here or
  Now; undone rows quieter with "· Undone"; four parts or more fold behind "and N more"), and
  a foot line saying what happened, with Undo (Ctrl+Z works inside too). Restore and reset
  run in the shell's save queue (`post()` in `packages/zenith-shell/src/app.js`); a redraw
  keeps the focus on the same row's control. The Settings page has a History link too.
- **zenith-ui**: `renderSettings` draws a quiet 6px ink-2 dot after a setting's label while
  its value differs from the default (drawer and Settings page; named "Changed from the
  default (Auto)"); dialogs that draw a setting themselves (What Zenith learnt, Devices and
  reach) use `markChanged` and `showChanged` for the same dot; `Settings.commit(id, value,
  meta)` carries who asked; a `history` icon. Quiet buttons (shell-wide) are 14px, grow with
  Text size and look disabled when they are.
- **Who**: anything from another device is saved as made by another device (`made_by` in
  `crates/zenithd/src/server.rs`), a wish, restore or reset from a phone too. A restore or
  reset skips a step that leaves a value as it is in effect (a saved "off" against an "off"
  default), so nothing is recorded that changes nothing, and the phone and passcode checks
  judge only what would really change (`saved_steps`).
- Verified (2026-11-25, session 10): `cargo test -p zenithd` 152 + 4 passed; node
  zenith-shell 67, zenith-ui 106; `~/Forge/outputs/1462/check_history.py` (a real zenithd
  and the real shell in headless Chrome): 51 of 51 (empty History and a disabled-looking
  Reset, the dot and its name in the drawer, on the Settings page and in What Zenith learnt,
  rows by who and day, Restore to here then the foot's Undo, Reset's ask following an undo,
  Keep, Reset, Ctrl+Z and Ctrl+Shift+Z said in the rows' words, Esc leaving the drawer open,
  Ask's Do group saved as Ask, Ask, the Settings link and `/?open=history` opening it, a
  restore that would change nothing recording nothing, light, a 390px phone, no script
  errors). Regressions: `~/Forge/outputs/1462/check_wish.py` 23 of 23;
  `~/Forge/outputs/1462/check_behaviour.py` 67 of 67 in 2 of 4 runs of the final faces, the
  other 2 failing the learn-after-lock step of the open question above (the last commit's
  faces: 1 run, 67 of 67); its cause, a passcode check's late close event, was fixed in
  session 11 (68 of 68 in 3 runs in a row since). Shots: `~/Forge/outputs/1462/shots/after-history-*.png`; before
  and after: `~/Forge/outputs/1462/shots/before-after-history.jpg`.
- Reviews: code critic (`~/Forge/outputs/1462/code-critic-history.md`: 0 high, 4 medium, 10
  low; fixed: a stale Reset question, Off-to-Off restores, a phone's wish or restore saved
  without the device, no dot for dialog-drawn settings, phone and passcode checks judging
  untouched settings, a forgotten setting's raw "null", a Reset press lost while busy, the
  help line's count, "A phone" for any device; kept: the focus goes to the dialog after the
  foot's Undo, an ignored saved value stays after Reset, a huge seq answers 409, a restore
  drops the Redo tail as any new change does, a long Undo line is cut with a tooltip).
  Visual critic round 6 (mean 8.49 over 11 screens; disabled buttons looking live, the who
  line reading as a button, quiet buttons not growing with Text size; all fixed with 5 of
  its 6 lows) and round 7: passes, mean 8.69, no screen under 8.4 (the phone). Its lows
  left: the phone's outlined Restore to here, a thin scrollbar for 6px at one size, the
  quiet line's "Undone: Mode: Dark to Auto" beside the foot's "Undid Mode: Dark → Auto".

## Three alien UI versions: Khora, Solis and Chiral (task 1479, 2026-11-26)
Emerson asked for a brand-new, completely alien look and UI for Zenith, then asked to build all
three directions as switchable options of `look.style` in `packages/zenith-ui/tokens/looks.json`,
keeping Zenith, Abyss/Corona/Hive/Nacre, every Arrangement and the phone layout intact
(`packages/zenith-ui/DESIGN.md` section 14).
- **Built:**
  - **Khora** (`packages/zenith-ui/src/looks/khora.css`): volcanic obsidian and jade-teal, split
    bottom horizon keel (no top bar or left sidebar), upward-blooming Command Aperture launcher
    over `--z-scrim`, carved squircle vessels, Space Grotesk + Readex Pro.
  - **Solis** (`packages/zenith-ui/src/looks/solis.css`): sunlit travertine ceramic and carmine
    light mode, flipped right-hand vertical totem rail whose active place juts 10px left,
    cantilevered top drafting bridge, bevelled slabs with solid press-ledge shadows, framed
    Architectural Drafting Sheet launcher.
  - **Chiral** (`packages/zenith-ui/src/looks/chiral.css`): zero-top-chrome forest-obsidian and
    solar gold, floating detached mid-left navigation capsule, floating bottom optical bridge,
    upward Chiral Focal Lens launcher, diagonally asymmetric lens vessels with solar-gold rim light.
  - Bundled SIL OFL 1.1 static fonts in `packages/zenith-ui/fonts/` (~770 KB total):
    `SpaceGrotesk-{Regular,Medium,SemiBold,Bold}.otf`, `SpaceGrotesk-OFL.txt`,
    `ReadexPro-{Regular,Medium,SemiBold,Bold}.ttf`, `ReadexPro-OFL.txt`.
  - Additive shared support in `packages/zenith-ui/src/`: `packages/zenith-ui/src/shell.js` watches `data-z-look` for
    `planLayout()`, `packages/zenith-ui/src/rail.js` reads `--z-rail-axis: horizontal`, `packages/zenith-ui/src/tooltip.js` and `packages/zenith-ui/src/menu.js`
    support `--z-tip-side: above` and `left` (clearing the rail edge), `packages/zenith-ui/src/settings.js` attaches
    each Style/Arrangement description as `data-tip`, and `packages/zenith-ui/src/zenith-ui.css` wraps 6+ Style options
    into a 4x2 grid (2x4 in drawers) and wraps long tooltips to 24rem.
- **Critic review (fresh-context code + visual critic):** scored initial pass Khora 8.4, Chiral 8.3,
  Solis 7.9 and found 6 high, 6 medium and 5 low issues. All 6 high and all 6 medium issues were
  fixed (plus low polish): replaced `calc()` on `--z-lo-*` with plain `rem` lengths so `cssNumber`
  parses `rail=words`, hid Khora `.z-rail-foot` words and stacked its keel cleanly on narrow/words/125%-150%
  text, converted all font sizes and bar heights to `rem`, wrapped `.z-tooltip` to 24rem, tuned Solis
  and Chiral drawer/margin budgets so both drawers push cleanly beside two 480px panes at 1536x864,
  guarded asymmetric vessel corners from `Arrangement: Meridian` and phone widths, restored Khora's
  `Ctrl K` hint at 1536px, anchored active tab underlines, added `max-height` scroll safety to Chiral's
  capsule, matched `.zs-app-tile` to `2rem`, kept Open/Start contrast in Khora, gave Solis vertical
  tray drawers so overlay close never crosses the right totem, gated hover transforms on motion,
  matched `packages/zenith-ui/src/tooltip.js` `railLeft` spacing, normalised `packages/zenith-ui/fonts/ReadexPro-Bold.ttf` and `packages/zenith-ui/fonts/SpaceGrotesk-OFL.txt`.
  Kept: Home's empty-wishes hint still mentions `(top right)` in `packages/zenith-shell`.
- **Verified:** `bin/zenith-dev check --tests` printed `"check: 0 problems (24 fine, 0 skipped)"`
  (zenith-core 37, zenith-host 13, zenithd 156, zenith-shell 67, zenith-ui 107, zenith-dev 67);
  `packages/zenith-ui/showcase/selftest.html` `"selftest: 58 passed, 0 failed"`;
  `packages/zenith-ui/showcase/layoutcheck.html` `"layoutcheck: 52 passed, 0 failed"`;
  live `zenithd` on a scratch home served all 8 styles via `/api/settings/registry`, switched
  cleanly via `POST /api/settings`, and undid cleanly (`Style: Solis to Chiral -> now: solis`);
  21 headless Chrome screenshots (`docs/shots/zenith-shell-{khora,solis,chiral}-{home,settings,ask,768x864,phone-390x844}.png`
  and `docs/shots/zenith-ui-look-{khora,solis,chiral}-1536x864*.png`) plus `rail=words&text=125`
  checks inspected visually; finished shots sent to Emerson on WhatsApp.
- **Reasoned only:** WebKitGTK (`crates/zenith-host`) lacks `corner-shape`, so squircle/bevel
  corners fall back to rounded radii there, as for Abyss/Corona/Hive/Nacre.

## Zenith 0.1.0 release, Windows port and open-item sweep (task 1515, 2026-11-26)
Brought Zenith up to date across docs, open items and Windows support, bumped to `0.1.0`, added
the GNU General Public License v3.0 (`LICENSE`, confirmed by Emerson), built and headlessly
verified Linux and Windows `x86_64` release archives, and published the public GitHub repository
<https://github.com/TANK-12/Zenith> and `v0.1.0` release
(<https://github.com/TANK-12/Zenith/releases/tag/v0.1.0>).
- **Open items closed:**
  - Native window-close unsaved-work guard: `CloseGuard` in `crates/zenith-host/src/lib.rs`,
    IPC wiring in `crates/zenith-host/src/main.rs`, and `beforeCloseHost` in
    `packages/zenith-shell/src/logic/frame.js` + `packages/zenith-shell/src/app.js` ask framed
    Forge apps `unsaved?` on `CloseRequested` (400 ms fallback, paused while Stay/Discard is open).
  - Header fit at 900x700 and 150% text: `packages/zenith-ui/src/header.js` collapses `--z-ask-w`
    to `0px` while measuring `.z-header-start` and `.z-header-tools` so the 17.5rem Ask box never
    squeezes `.z-header-start` in CSS Grid before free space is computed; regression case and
    crumb/tools overlap assertion added to `packages/zenith-ui/showcase/layoutcheck.js`.
  - Removed `(top right)` from Home's empty-wishes hint in `packages/zenith-shell/src/places.js`
    so bottom-bar looks (Khora, Chiral) and phone layouts read accurately.
  - Reconciled `README.md`, `docs/MAP.md`, `INDEX.md`, `crates/zenith-host/README.md` and
    `docs/STATUS.json` with Phase 1 reality; added `docs/RELEASE-NOTES.md` and
    `THIRD-PARTY-NOTICES.txt`.
- **Windows port & relocatable bundles:**
  - `crates/zenithd/src/config.rs`: `repo_from_exe()` locates `crates/zenithd/registry` and
    `packages/zenith-shell` beside or above `current_exe()`, eliminating baked build-machine
    paths in release binaries; `%LOCALAPPDATA%\Zenith` default home on Windows.
  - `crates/zenithd`: Windows `BCryptGenRandom` thread-seeded `random_bytes` (zero `unsafe`,
    zero crates.io deps) and `ipconfig` LAN IP discovery in `crates/zenithd/src/devices.rs`;
    `/` separator normalisation and `~\` expansion in `crates/zenithd/src/music.rs`; `--version`.
  - `crates/zenith-core/src/fsx.rs`: non-Unix `sync_dir` directory check on Windows NTFS.
  - `crates/zenith-host`: Windows `CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW` spawn and
    `taskkill /F /T`, Winsock `TimedOut` connect handling on closed loopback ports, `rundll32`
    external URL handler, `WebContext` profile inside `ZENITH_HOME/webview`, clean Windows exit,
    and `--version`/`--help`.
  - `tools/zenith-dev`: declarative release packager and binary/repo forbidden-string scanner in
    `tools/zenith-dev/registry/release.json` and `tools/zenith-dev/zenith_dev/release.py`
    (`bin/zenith-dev release --audit-repo` and `--target`), shipping `WebView2Loader.dll` beside
    `zenith.exe` and `zenithd.exe` on Windows.
- **Verified:**
  - Linux: `bin/zenith-dev check --tests` -> `"check: 0 problems (24 fine, 0 skipped)"`
    (zenith-core 37, zenith-host 15, zenithd 158, zenith-shell 68, zenith-ui 107, zenith-dev 70);
    `packages/zenith-ui/showcase/layoutcheck.html` -> `"layoutcheck: 56 passed, 0 failed"`;
    `crates/zenith-host/check-broadway.sh` -> `"check-broadway: 5 runs fine"`; unpacked
    `outputs/release/0.1.0/zenith-0.1.0-linux-x86_64.tar.gz` started `zenithd`, answered
    `/api/health` (`version: "0.1.0"`), served `packages/zenith-ui/showcase/walls/day.jpg`
    wallpaper tint, and rendered cleanly under headless Broadway and Chrome.
  - Windows 11 (Halo `D:\Zenith`, portable `stable-x86_64-pc-windows-gnullvm` + `llvm-mingw`,
    isolated `ZENITH_HOME` on `D:\Zenith`): `cargo test` passed (`zenith-core` 33, `zenith-host`
    10, `zenithd` 153 + 3 live kill-and-corrupt sweep); unpacked
    `outputs/release/0.1.0/zenith-0.1.0-windows-x86_64.zip` ran `zenith.exe`, started `zenithd.exe`,
    isolated `WebView2` and logs under `ZENITH_HOME`, switched and undid styles, self-exited
    cleanly, and rendered `Zenith`, `Khora`, `Solis` and `Chiral` in headless Microsoft Edge
    (`outputs/release/0.1.0/shots/windows-release-*.png`).
  - Clean check, fresh critics & live GitHub release: `bin/zenith-dev release --audit-repo` and
    Forge's `clean.scan_repo` verified zero secrets, zero personal emails/names across all commit
    headers (`TANK-12` repo-local author/committer), zero leaked builder/profile paths, and
    `root/root` tar headers. Two fresh-context critic rounds reviewed all 1515 changes (round 1:
    16 code/packaging items; round 2 pre-publish: commit author header scrub, full BSD-3-Clause /
    MIT / Unicode-3.0 / Apache-2.0 binary redistribution notices in `THIRD-PARTY-NOTICES.txt`,
    GPLv3 copyright & source URL in `README.md`, `tools/zenith-dev/registry/areas.json` licence defaults, and
    `publish-github.sh` detached-worktree pre-flight); all confirmed findings fixed and
    re-verified. Published `https://github.com/TANK-12/Zenith` (`public`, `gpl-3.0`) and release
    `v0.1.0` with `zenith-0.1.0-linux-x86_64.tar.gz`, `zenith-0.1.0-windows-x86_64.zip`,
    `SHA256SUMS` and `outputs/release/0.1.0/release-manifest.json` (both archives verified HTTP `200` via `curl -fsSLI`).
- **Reasoned only:** interactive click on native Windows X button with a live dirty Forge app
  (`CloseGuard` and `beforeCloseHost` are unit-tested in Rust and Node; Halo runs headless).

## Scrimmage: Decide · Practise · Trade & By-hand vs AI judgement drills (task 1525, 2026-11-26)
Built from the 2026-11-26 YouTube review (Dylan Davis's quiet-alarm trap and Wall Street/Deloitte
judgement practice, aligned with Creed 5: Honest and Creed 3: Offline first):
- **Backend (`crates/zenithd/src/scrimmage.rs`, `crates/zenithd/registry/scrimmage.json`, `crates/zenithd/registry/actions.json`, `crates/zenithd/src/core.rs`, `crates/zenithd/src/server.rs`, `crates/zenithd/src/tests.rs`):**
  - Declarative lanes (`keep`, `review`, `trade`), quiet-alarm verdicts (`alarm_caught`, `both_learned`, `blind_spot`, `aligned`), and optional starter skills in `crates/zenithd/registry/scrimmage.json`.
  - Plain atomic JSON files under `ZENITH_HOME/scrimmage/` (skill map and per-drill files, outside the undo store; corrupt skill maps moved aside with a unique suffix; withdrawn drills kept on disk).
  - Step 1 locks the user's manual first pass with a server timestamp (`humanLockedAt`); Step 2 compares AI output against it without ever altering `humanPass` or `humanLockedAt`, refuses re-completion, and updates `lastPractisedAt`.
  - Covered by zenithd's 423 lock gate, token/Origin/Sec-Fetch-Site guards, and Ask (`scrimmage`, `judgement`, `practise`, `alarm`, `skills`).
- **Shell (`packages/zenith-shell/src/scrimmage.js`, `packages/zenith-shell/src/logic/scrimmage.js`, `packages/zenith-shell/src/app.js`, `packages/zenith-shell/src/places.js`, `packages/zenith-shell/src/shell.css`, `packages/zenith-shell/tests/scrimmage.test.mjs`):**
  - Calm modal dialog opened from Home's Quick places (`Scrimmage`), Settings toolbar, Ask, or `/?open=scrimmage`, using only `--z-*` OKLCH tokens.
- **Critic round (fresh-context `research` subagent `956868f7`, 7 findings — all 7 fixed):**
  refused re-completing completed drills, validated drill JSON objects on load/mutate, surfaced unreadable file warnings and propagated rename errors, eliminated dialog horizontal overflow and fixed `.z-input` vertical padding/height, rejected unknown skill ids on update instead of silently creating duplicates, handled 423 (`err.locked`) and `reload()` failures cleanly, and added registry-empty `<option>` fallbacks, Step 2 `maxLength`, backdrop click dismissal, and scroll reset on open.
- **Verified (post-critic clean run):**
  - `bin/zenith-dev check --tests`: `check: 0 problems (24 fine, 0 skipped)` (`zenith-core` 37, `zenith-host` 15, `zenithd` 160, `zenith-shell` 71, `zenith-ui` 107, `zenith-dev` 70).
  - `bin/zenith-dev release --audit-repo`: `ok repo and git history pass release audit`.
  - Headless Chrome screenshots inspected in light/dark (`~/Forge/outputs/checks/2026-11-26-1525-zenith-scrimmage/{zenith-home-scrimmage,zenith-scrimmage-drills,zenith-scrimmage-skills,zenith-scrimmage-dark}.png`).
- **Reasoned only:** Windows build and native WebKitGTK/WebView2 rendering of the Scrimmage dialog (verified in headless Chrome on Linux).

## Simpler consolidated apps, Zenith Media, browser navigation & SEED plan (task 1541, 2026-11-27)
Emerson asked to make Zenith clearly better and simpler than Forge by folding Forge's 140+ apps into a handful of calm native apps, keeping old Forge apps untouched until retired, measuring Zenith vs Forge resources side-by-side, fixing mouse Back/Forward and search, and planning SEED-backed AI behind Change this.
- **Declarative 143-to-6 map (`crates/zenithd/registry/app-groups.json`, `GET /api/apps/groups`):** maps every live Forge + Store app (116 Forge + 27 Store = 143, 0 unmapped) into 6 Zenith apps (`Media`, `Studio`, `Assistant`, `Play`, `Knowledge`, `System`) with features kept, dropped duplicates & reasons, and 8 simplicity rules. Shown cleanly at the top of Zenith's Apps place (`packages/zenith-shell/src/apps.js`) above the untouched Forge bridge.
- **Zenith Media (`crates/zenithd/src/media.rs`, `crates/zenithd/registry/media.json`, `packages/zenith-shell/src/music.js`, `packages/zenith-shell/src/logic/media.js`):** replaces 15 scattered media/visualiser/reader apps in one calm screen with 4 inline views (`Listen`, `Visualiser`, `Watch`, `Read & Look`) and zero second top bar:
  - Listen: transport controls (Play/Pause, Prev/Next, -15s/+30s, Shuffle, Repeat One/All/Off, 0.75x-2x speed, Seek, Volume/Mute), persisted Favourites, Playlists (create, add via menu for 2+ playlists, remove, collection-scoped playback queue), and Carry-on resume positions (saved in ZENITH_HOME records/media-state.json, atomic 0600 writes, refuses to overwrite corrupt files).
  - Visualiser: lazy Web Audio `AnalyserNode` canvas (`Spectrum`, `Wave`, `Halo`) using live OKLCH tokens, 0% idle CPU when paused/hidden, resumes on `visibilitychange`, respects `look.motion` (`off`, `calm`, `prefers-reduced-motion`).
  - Watch: byte-range local video streaming (`GET /api/media/stream/:id`), playback speed, carry-on resume, and Sound-level mute enforcement (`volumechange` + immediate mute when Sound drops).
  - Read & Look: filterable local Markdown/text/PDF reader (text size 100-140%, `maxReadBytes` cap on inline text, `'self'` in `frame-src` for paired remote PDFs) and picture gallery + lightbox.
- **Browser Back/Forward & unified Ask search:** mouse side buttons (3/4) in `packages/zenith-ui/src/shell.js` (guarded behind lock/modal/overlay checks) + `Alt+Left`/`Alt+Right` step through places, Media views and opened items; `crates/zenithd/src/search.rs` + `crates/zenithd/registry/search-sources.json` now search Zenith app groups and scanned media files alongside Forge apps, settings, tracks, wishes and asks.
- **Measured Zenith vs Forge resources (Heat laptop, offscreen Broadway, 3 trials each):**
  - Window at rest (0 apps open): Zenith **191.2 MiB PSS** (`zenithd` 2.6 MiB) vs Forge **379.0 MiB PSS** (Hub WebView 277.4 MiB) — ~50% less RAM.
  - Window start-to-loaded: Zenith **1.95 s** vs Forge **3.94 s** — 2x faster.
  - Daily live footprint: release `zenithd` **2.99 MiB PSS** after `/api/apps/groups` + `/api/media` + `/api/search` (2.4 MB release binary) vs live Forge hub tree **2,240+ MiB PSS** (2,651 MiB incl. AI CLIs).
  - Disk: Zenith **2.6 MiB** release tar / **34.5 MiB** source (+ 2.74 GiB dev `target/`) vs Forge **45.41 GiB** repo (110 `.venv`s = 5.72 GiB) + **14.84 GiB** user data.
- **Plan PDF v2 & SEED coordination:** sent 5-page Plan PDF (`outputs/2026-11-27-zenith-simple-apps-plan-v2.pdf`) + after-shots collage (`outputs/2026-11-27-zenith-media-after-shots.png`) to Emerson. Coordinated with Task 1544 (`SEED` v0.1.0 at `~/Seed`, port 8544), which exposes `/api/v1/engine/{plan,apply}` for Zenith's `Change this` bridge next.
- **Critic round (fresh-context `research` subagent `b9d69fab`, 10 findings — all 10 fixed):** fixed Back to `zenith://music` resetting view & Ask->Media `mayLeave()` check, guarded Media shortcuts & mouse Back/Forward behind lock/modal/overlay/roving checks & paused `<video>` on lock, enforced video mute on `volumechange` and immediate `sound.level` drop, added `'self'` to CSP `frame-src`, enforced `maxReadBytes` on inline text reads, fixed Visualiser `Motion: Calm` + `prefers-reduced-motion` + `visibilitychange` resume, added `openMenu` playlist picker for 2+ playlists & collection-scoped playback queue, added pre-open FIFO metadata guard & pre-validation in `set_position`, exported `leaveMedia()` + `ctx.live()` async guards, and gave each media kind its own scan budget + Read & Look filter box & ARIA attributes.
- **Verified (post-critic clean run):**
  - `bin/zenith-dev check --tests`: `check: 0 problems (24 fine, 0 skipped)` (`zenith-core` 37, `zenith-host` 15, `zenithd` 163, `zenith-shell` 75, `zenith-ui` 107, `zenith-dev` 70).
  - `bin/zenith-dev release --audit-repo`: `ok repo and git history pass release audit`.
  - `packages/zenith-ui/showcase/selftest.html`: `selftest: 58 passed, 0 failed`; `packages/zenith-ui/showcase/layoutcheck.html`: `layoutcheck: 56 passed, 0 failed`.
  - Live `zenithd`: 143/143 Forge apps mapped (0 unmapped), 40 tracks / 3 videos / 19 docs / 332 pictures indexed, 8 headless Chrome shots inspected.
- **Reasoned only:** interactive physical mouse side-button hardware clicks and live Web Audio `AnalyserNode` speaker playback (headless Chrome runs with `--mute-audio`; logic, DOM and API routes verified).

## Zenith Studio, SEED Change-this bridge, isolated mods/ & --safe-mode (task 1546, 2026-11-27)
Follow-on to commit `5171385` delivering App #2 (**Zenith Studio**), the live **SEED** bridge inside **Change this**, the isolated `mods/` loader, and `--safe-mode`:
- **Zenith Studio (`crates/zenithd/src/studio.rs`, `crates/zenithd/registry/studio.json`, `packages/zenith-shell/src/studio.js`, `packages/zenith-shell/src/logic/studio.js`, `packages/zenith-shell/tests/studio.test.mjs`):**
  - Marked `studio` as `built` in `crates/zenithd/registry/app-groups.json` and added the `Studio` rail place (`zenith://make`) in `packages/zenith-ui/src/places.json` and `packages/zenith-shell/src/places.js`, keeping all 8 simplicity rules (single header, inline `Write | PDF tools | Canvas` switcher, mouse Back/Forward + `Alt+Left`/`Alt+Right`, Ask search integration, one-move undo, OKLCH tokens).
  - **Write:** plain Markdown (.md) notes under `ZENITH_HOME/studio/notes` plus optional configured folders (`studio.folders` setting in `packages/zenith-shell/src/settings.json`, drawn in Studio's right drawer so Settings stays 4-4-4 balanced), Edit/Split/Preview modes, `Ctrl+S` save, title/heading sync, one-move undo/redo (with trash backup on delete), and pure-Rust PDF 1.4 export (`render_markdown_pdf`, zero external dependencies).
  - **PDF tools:** inspects, merges, splits (validated page ranges), rotates, compresses (`qpdf`), and extracts text straight into a Write note (`pdftotext`) via lock-free subprocesses with 20 s timeouts and bounded output capture; originals stay untouched and outputs land in `ZENITH_HOME/studio/outputs`.
  - **Canvas:** vector strokes (`Pen`, `Line`, `Box`, `Arrow`, `Eraser`, colour swatches, brush sizes), in-place tool updates, snapshot-based `Undo stroke` / `Redo stroke` / undoable `Clear`, saved vector JSON shelf (`ZENITH_HOME/studio/sketches`), and validated PNG export.
  - Wired Studio unsaved edits into `globalThis.__zenithBeforeClose` in `packages/zenith-shell/src/app.js` so native window close prompts Stay/Discard before losing work.
- **SEED bridge, isolated `mods/` & `--safe-mode` (`crates/zenithd/src/seed.rs`, `crates/zenithd/src/mods.rs`, `crates/zenithd/registry/mods.json`, `packages/zenith-ui/src/change.js`, `packages/zenith-shell/src/mods.js`, `crates/zenith-host/src/lib.rs`, `crates/zenith-host/src/main.rs`):**
  - Loopback-only HTTP/1.0 TCP client to SEED (`127.0.0.1:8544` or `ZENITH_SEED_URL`) exposing `/api/seed/status`, `/api/seed/plan`, and `/api/seed/apply` (guarded by Zenith's token, Origin, 423 lock, and careful-action checks).
  - Isolated `ZENITH_HOME/mods/` store with strict null-origin CSP sandbox (`/mods/:id/...`), independent Rust static safety auditor, allowlisted CSS custom property tweaks (mapping `--seed-*` onto `--z-*`), one-move undo/redo across revisions, and shareable .zenith-mod.json / .seed.json export, inspect (honest `verified`/`missing`/`mismatch` SHA-256 status), and import (with explicit restricted-permission approval).
  - `--safe-mode` flag in `zenithd`, `zenith-host` (both when spawning `zenithd` and via `enable_safe_mode` when reusing an already-running `zenithd`), the Mods dialog, and the script-free `/recovery` page.
- **Fresh-context critic round (subagent `81834763`, 21 findings — all 21 fixed):** wired Studio into native window-close guard, made `zenith-host --safe-mode` activate Safe Mode on already-running `zenithd`, moved all PDF tool subprocesses outside `shared.core` mutex with 20 s timeouts and cached tool probes, hardened Studio undo path containment against `..` traversal and checked rename errors before advancing cursor, synced explicit Write titles with `# ` headings, hardened static mod auditor (padded ids, whitespace-collapsed calls, `<script src>`/`<iframe src|srcdoc>`/`<meta http-equiv=refresh>`/`location.*`/`window[`/`document[`/`image-set`), added `seedSeq` stale-plan cancellation in `packages/zenith-ui/src/change.js`, guarded all Studio dirty transitions and async `ctx.live()` checks, widened careful-action gates to `/api/mods/{redo,safe-mode(off),toggle(on)}` and `/recovery`, reported honest `checksumStatus` + restricted-permission import approval checkbox, matched JSON body caps (`655360`/`786432`), preserved Canvas dimensions/focus + added Redo stroke, and fixed lowercase copy & token shadows.
- **Verified (post-critic clean run):**
  - `bin/zenith-dev check --tests`: `check: 0 problems (24 fine, 0 skipped)` (`zenith-core` 37, `zenith-host` 16, `zenithd` 173, `zenith-shell` 80, `zenith-ui` 107, `zenith-dev` 70).
  - `bin/zenith-dev release --audit-repo`: `ok repo and git history pass release audit`.
  - `packages/zenith-ui/showcase/selftest.html`: `selftest: 58 passed, 0 failed`; `packages/zenith-ui/showcase/layoutcheck.html`: `layoutcheck: 56 passed, 0 failed`.
  - Live release `zenithd` + real `~/Seed`: release `zenithd` PSS = **3.39 MiB** (< 5 MiB budget), live `qpdf` merge/split/rotate/compress (`1704 -> 1281 B`) and `pdftotext` extract (`467 chars`) passed, live SEED bridge connected (`available=True`, `seedSynced=True`), `--safe-mode` verified (`health.safeMode=true`, `/mods/*` returns 403), 8 headless Chrome shots + 2×3 collage (`outputs/2026-11-27-zenith-studio-seed-after-shots.png`) inspected and sent to Emerson.
- **Reasoned only:** live LLM code generation inside SEED `/api/v1/engine/plan` against an external/local model provider (the loopback HTTP bridge, safety auditor, apply sync, sandboxed iframe serving, and live `~/Seed` status/apply endpoints are all verified live).

## Natural-language explorer for files, settings, apps & conversational direct actions (task 1562, 2026-11-27)
Emerson asked for a natural-language explorer across files, settings, apps, and direct actions with conversational follow-ups (`more`, `a bit more`, `less`, `again`, `undo`, `bigger first`), a visible context chip, and safety confirmation for destructive file operations in both Forge search and Zenith:
- **Backend (`crates/zenithd/registry/nl-actions.json`, `crates/zenithd/src/nl.rs`, `crates/zenithd/src/forge.rs`, `crates/zenithd/src/core.rs`, `crates/zenithd/src/search.rs`, `crates/zenithd/src/server.rs`):**
  - Fresh Zenith-native declarative action registry (`crates/zenithd/registry/nl-actions.json`) covering brightness, volume/mute, night light, Wi-Fi, Bluetooth, do-not-disturb, microphone, airplane mode, power mode, morning brief (`forge-morning-brief.timer`), open/close apps, window & workspace moves, timers, Zenith settings (`look.mode`, `look.text`, `look.motion`, wallpaper blur), and file sort/filter.
  - Pure-stdlib offline file index & rule/synonym parser (~0 MB extra RAM, <10 ms latency, zero cloud usage) plus Forge manifest `tags`/`asks` indexing in `crates/zenithd/src/forge.rs`.
  - Direct execution with one-move undo stack, 120 s conversational follow-up context (`supports_step` flag), destructive file-operation guard (`delete`/`move`/`overwrite` never execute automatically), real GVariant `PowerSaveMode` + Hyprland DPMS screen guard on both forward actions and undo, live hardware state readers when not in dry-run mode, `sync_from_settings`, and remote-session stripping (`remote == true` never leaks local NL context or file paths).
  - HTTP routes `/api/nl/context`, `/api/nl/run`, `/api/nl/undo`, `/api/nl/context/clear` guarded by zenithd's token, Origin, Sec-Fetch-Site, and 423 lock checks, integrated into `/api/search`.
- **UI & Shell (`packages/zenith-ui/src/header.js`, `packages/zenith-ui/src/zenith-ui.css`, `packages/zenith-shell/src/logic/sync.js`, `packages/zenith-shell/src/app.js`, `packages/zenith-shell/tests/nl.test.mjs`):**
  - `header.setContext(ctx)` renders an OKLCH `.z-nl-chip` stacked cleanly above `.z-ask-results` showing what follow-ups apply to, hiding `More`/`Less` when `supports_step` is false, with inline `Undo` wired to `/api/nl/undo` and dismiss wired to `/api/nl/context/clear`.
  - Direct action execution, undo, confirmation notices, timer countdown/cancel, and Files open wired in `packages/zenith-shell/src/app.js`.
- **Critic round (fresh-context `research` subagent `927791fd`, 14 findings across Forge & Zenith — all 14 fixed):**
  fixed GVariant `PowerSaveMode` parsing + Hyprland DPMS fallback, added screen guard on `undo_last`, fixed `look.text` (`"100"|"112"|"125"|"150"`) and `look.motion` (`"system"|"off"`) enums + surfaced `set_settings_by` errors, added live hardware state readers (`wpctl`, `gsettings`, `nmcli`, `bluetoothctl`, `powerprofilesctl`, `systemctl --user`, `hyprctl`) + `sync_from_settings`, removed mismatched quiet-line settings undo on NL actions, prevented bare nouns (`wifi`, `bluetooth`, `music`, `light`, `snow`, `silence`) from auto-toggling, blocked `"move my old videos to desktop"` behind the destructive guard, added `supports_step` + muted-volume `"less"` unmute, suppressed local NL context/file paths on `remote == true` paired sessions, and handled timer/file UI effects.
- **Verified (post-critic clean run):**
  - 45-query real plain-words benchmark (`~/Forge/shared/forge_nl_score.py --target zenith`): **1/45 (2.2%) BEFORE -> 45/45 (100.0%) AFTER** (files 9/9, safety 2/2, actions 16/16, apps 5/5, settings 3/3, followups 10/10).
  - `bin/zenith-dev check --tests`: `check: 0 problems (24 fine, 0 skipped)` (`zenith-core` 37, `zenith-host` 16, `zenithd` 178, `zenith-shell` 82, `zenith-ui` 107, `zenith-dev` 70).
  - Headless Chrome screenshots inspected (`~/Forge/outputs/checks/2026-11-27-nl-explorer/zenith-nl-action-followup.png` and `~/Forge/outputs/checks/2026-11-27-nl-explorer/zenith-nl-files.png`).
- **Reasoned only:** live desktop hardware actuators (`brightnessctl`, `wpctl`, `nmcli`, `bluetoothctl`, `gsettings`, `powerprofilesctl`, `systemctl --user`, `hyprctl`) were tested via `ZENITH_NL_DRY_RUN=1` and unit tests on output parsers because the laptop panel is blanked (`PowerSaveMode 3`).

## Phase 2, slice 1: the loop (task 1599, 2026-11-28)
Emerson asked to carry the rebuild on to the next phase. The shell is now kept as versions,
each edit is a checked change, and a new version that breaks is put back by itself.
- **Versioned shell** (`crates/zenithd/src/faces.rs`, `crates/zenithd/registry/faces.json`
  unit, exclude, dependsOn): the shell's files are store unit `face.zenith-shell`; an edit in the repo shows on
  the next load as a new version, through the gates. zenith-ui stays served live from the repo.
- **Health** (`crates/zenithd/src/health.rs`, `crates/zenithd/registry/health.json`,
  `crates/zenithd/faces/health.js`): zenithd puts its own
  `/core/health.js?boot=ID` right after the doctype of each served shell page. A boot is judged
  only once the script reports (curl or a prefetch never is), never on the reach port. Did not
  finish starting, or never ready twice: zenithd puts the last good version back, the page
  reloads itself, a notice and a calm Home card say what happened. Running errors are only noted.
  The first version is never rolled back; if zenith-ui changed since go-live it says so instead.
- **Changes** (`crates/zenithd/src/changes.rs`, `crates/zenithd/registry/gates.json`,
  `crates/zenithd/registry/rings.json`): gates (files whole,
  size budget, Zenith can watch the page, scripts parse in Node, no new web addresses, tests kept,
  a critic's and screens' pass for changes from an AI or from you); held changes wait for a yes,
  refused ones never go live. Ring 0 is this computer (watched 30 min); ring 1 waits for the Halo.
  Routes: GET /api/changes, POST /api/changes (builders), /allow, /undo, /forward, /seen.
- **Shell**: Changes dialog (`packages/zenith-shell/src/changes.js`,
  `packages/zenith-shell/src/logic/changes.js`; Ask
  "changes", `?open=changes`, a Quick place, a Settings link) and the Home card. A planned 7th app
  group "Lab" for Silicon Lab Pro (`crates/zenithd/registry/app-groups.json`, Emerson's note during the task).
- **Verified**: `bin/zenith-dev check --tests` (via forge_offload): all tests pass (zenith-core 37,
  zenith-host 16, zenithd 189, zenith-shell 89, zenith-ui 107, zenith-dev 70).
  Live: `~/Forge/outputs/checks/2026-11-28-1599-zenith-loop/loop_e2e.py` (real debug zenithd on a
  scratch home, headless Chrome over CDP, every step asserted), run in two modes. `crash`: the
  planted app.js throws; it went live as version 2 (7 gates passed), the page's calm note showed
  about 1.3 s after loading, version 1 was back and the page reloaded itself, ready, about 3.7 s
  after loading; a change reaching https://weather.example held; 5 pages that would blind the watch
  (own security policy, an entity in its name, no doctype, a base address, a second
  `<html data-ready>`) refused; another site's or a non-script load of the script told nothing,
  and a bare fetch never judged; no sideways overflow dark and light; Changes 8 cards; Lab card;
  after a restart version 1 in use and all 8 records the same. `missing-import`: app.js imports a
  file that is not there; put back the same way ("Could not load /ui/zenith-shell/src/app.js").
  Screenshots in the same folder (looked at).
- **Reviews**: Gemini Neon (pair, 3 turns, 6 calls, 1270 s of partner time): design, review, and a
  second review of the fix round. Taken from the second: a version put back is no longer "good";
  a note on a silent hang and the right words when reloading was paused; left before start, all
  reports keepalive, ready and left never capped; the clock waits while hidden, locked or asleep;
  no slow mark for a page once hidden; extension errors by stack; eviction keeps watched boots;
  the script copies its boot and fetch first; inline import failures; summary from the clean
  slate; the stronger live check. Left: injecting after `<html>` (a data-ready anywhere in the page
  is refused instead), persisting raised alarms across restarts (at worst a repeated notice), the
  lock-screen case in the page's own timer. Opus critics, 2 rounds: round 2 confirmed 7 (a
  non-UTF-8 page escaped the watch; a comment before the doctype broke the page; a held repo
  change stuck after its base moved; a roll forward from the recovery page went unwatched; the
  zenith-ui check by file times; four ways past the page check; settled too early): all fixed with
  regression tests (the reverse zenith-ui case is a known gap below).
- **Picked** (say if you want otherwise): zenith-ui stays live from the repo (3 MB of fonts per
  version otherwise); running errors never roll back; Zenith tokens, not Neon's fixed colours.
- **Known gaps**: no pruning of kept shell versions yet (about 0.5 MB each); no tests-run gate;
  the store lock is held while gates run (Node checks, up to 20 s); a page loaded mid-upgrade can
  mix versions until it reloads; a held change's files are not stashed atomically; only the shell
  is a versioned face so far; if zenith-ui and the shell break in one edit, the shell is put
  back though zenith-ui is the cause.

## Calm Daily Command Bench: Living Home, Today & Focus, Toolbox & Machine Pulse (task 1615, 2026-11-28)
Emerson asked to fill Zenith with real things to use immediately, picking our own vision.
- **Vision & alternatives:** Picked **Calm Daily Command Bench** (`docs/PLANS/2026-11-28-zenith-vision.md`), with three runner-up directions saved beside it (`docs/PLANS/2026-11-28-zenith-vision-runner-ups.md`: Spatial Canvas OS, Ambient Voice-First Companion, Keyboard Tiling Cockpit).
- **Floating hover help & UI (`packages/zenith-ui/src/{tooltip.js,zenith-ui.css,rail.js,icons.js,places.json}`):** Upgraded `.z-tooltip` to render two-line floating help (`data-tip` + `data-tip-detail`) with high-contrast OKLCH styling; added 5 line icons (`timer`, `wrench`, `cpu`, `bookmark`, `spark`), descriptive rail tips in `packages/zenith-ui/src/places.json`, and 360px phone bottom-bar fit across all 7 places.
- **Rust backend (`crates/zenithd/src/{desk.rs,sysinfo.rs}`, `crates/zenithd/registry/desk.json`):**
  - Persisted atomic JSON desk store (ZENITH_HOME/desk/state.json) for daily Tasks (`today`/`next`/`someday`), Focus sessions, 7-day Habits (with leap-year calendar validation) and Snippets/Bookmarks, with one-move undo/redo and Ask search (`crates/zenithd/registry/search-sources.json`).
  - Pure-stdlib live Machine Pulse (`GET /api/system/stats`, local-only 403 over paired reach, dedicated `Shared.sys` mutex so `df` never blocks `Core`) reading CPU%, cores/loadavg, RAM/swap, local block drives, battery, uptime and `zenithd` RSS.
  - Updated `crates/zenithd/registry/app-groups.json` marking `knowledge` and `system` built.
- **Living Home & Built-in Apps (`packages/zenith-shell/src/{places.js,desk.js,toolbox.js,app.js,apps.js,music.js,studio.js,shell.css}`):**
  - **Living Home (`zenith://home`):** Hero greeting with live clock & date, balanced 3×2 workspace launchpad with live stats, Quick Capture straight to Today tasks or Studio notes, interactive Today tasks + Focus timer mini-bar, and live Machine Pulse bars — keeping Running Forge apps, Tools & safety (`Scrimmage`, `Changes`, `Mods & SEED`, `Recovery`, `Settings`), Attention notice and Recent wishes intact.
  - **Today (`zenith://projects`):** Inline `Tasks | Focus | Habits` switcher with arrow-key support, circular SVG Focus ring + Web Audio chime (strictly silent when `sound.level === "off"`), shared background countdown synced with Home, 7-day habit grid with streaks, and one-move Undo/Redo.
  - **Toolbox (`zenith://library`):** Inline `Utilities | Snippets | Machine Pulse` switcher with safe offline calculator & unit converter, WCAG colour & contrast lab, Text & Dev bench (JSON format/minify, Base64, URL, SHA-256 with pure-JS LAN fallback, crypto UUID v4, passphrase, timestamp), searchable Snippets shelf with one-click Copy, and live Rust Machine Pulse (0% idle CPU when hidden/left).
- **Fresh-context critic round (`acf36478`, 10 findings — all 10 fixed):** moved `SysSampler` onto its own mutex outside `Core`, fixed `renderMachine()` async interval/listener leak, fixed Home Media `m.music?.tracks?.length`, refetched `/api/desk` in Snippets & clarified shared desk Undo copy, expanded 3-digit hex via `rgbToHex`, added non-SecureContext UUID v4 + pure-JS SHA-256 fallback, fixed Focus completion log/undo refresh + double-click guard + paused session resume on Home, fixed Browser Back view reset + Ask filter clearing, added real calendar month/leap-year validation + dual-battery fallback + 423 lock regression tests, and added tablist arrow keys, explicit `aria-label`s, in-place filter pills, and 360px phone rail sizing.
- **Verified (post-critic clean run):**
  - `bin/zenith-dev check --tests`: `check: 0 problems (24 fine, 0 skipped)` (`zenith-core` 37, `zenith-host` 16, `zenithd` 193, `zenith-shell` 93, `zenith-ui` 107, `zenith-dev` 70).
  - `bin/zenith-dev release --audit-repo`: `ok repo and git history pass release audit`.
  - `packages/zenith-ui/showcase/layoutcheck.html`: `layoutcheck: 56 passed, 0 failed`.
  - 12 real headless Chrome screenshots inspected in `outputs/2026-11-28-zenith-bench-shots/` and 2×3 collage sent to Emerson (`outputs/2026-11-28-zenith-bench-collage.png`).
- **Reasoned only:** live speaker chime audition (headless Chrome runs `--mute-audio`; `sound.level === "off"` gate checked in code) and Windows rendering of Machine Pulse (falls back cleanly to `null` Linux `/proc` metrics).

## Zenith becomes the Rust version of Forge: Rust Hub + 12 ported apps (task 1850, 2026-12-06)
Emerson asked on WhatsApp: *"Also get more of forge working on zenith let's change Zenith to be the rust version of forge"*.
- **Architecture & porting plan (`docs/PLANS/2026-12-06-zenith-rust-forge-plan.md`, reviewed by fresh-context critic `66372321`):**
  - Declarative `crates/zenithd/registry/hub-apps.json` + zero-dependency `crates/zenith-hub` (`#![forbid(unsafe_code)]`, stdlib only) + plain-ES `packages/zenith-apps` (mounted at `/ui/zenith-apps/` in `crates/zenithd/registry/faces.json`, `dependsOn` of `face.zenith-shell`, shipped in `tools/zenith-dev/registry/release.json`).
  - Adding a ported Forge app is strictly **one Rust file + one JS module + one registry entry**. Keeping ported app UIs in unversioned `packages/zenith-apps` preserves `face.zenith-shell`'s 50% Phase 2 per-version growth budget (`crates/zenithd/registry/gates.json`).
  - `/api/hub`, `/api/hub/*` and `/api/app/*` run under per-app `Shared.app_locks` **outside** `Shared.core` in `crates/zenithd/src/server.rs` (with `SlotGuard` panic-safe connection counters), fail-closed `localOnly` enforcement over paired reach, `crates/zenithd/registry/careful.json` coverage, and CSP-sandboxed (`sandbox; default-src 'none'` + `nosniff`) raster-only image streaming on `/api/app/{files,wallpapers}/raw` with symlink-chain, protected-folder and `(dev, ino)` TOCTOU checks.
  - Unified Hub Launcher in `packages/zenith-shell/src/{app.js,apps.js,logic/sync.js,shell.css}`: `Alt+1..9` pinned dock (`Alt+0` goes Home, avoiding reserved `Ctrl+0..2`), Recent launches, runtime/section filters, `portedTo` badges on bridged Forge apps, Ask search integration (`crates/zenithd/src/search.rs`), and modal `<dialog>` unsaved-work navigation/reload/window-close guards.
- **First 12 Forge apps ported to pure Rust + plain ES modules (18 native Rust apps total across all 8 sections):**
  1. `calendar` (`crates/zenith-hub/src/calendar.rs`, `packages/zenith-apps/src/calendar.js`): Month/Week/Day/Reminders views, daily mood + journal, secret masking, folded Hub app-open timeline, RFC 5545 `.ics` import/export, one-move undo.
  2. `files` (`crates/zenith-hub/src/files.rs`, `packages/zenith-apps/src/files.js`): `localOnly`, symlink-chain & protected-folder guards (`.ssh`, `.gnupg`, `.secrets`, `.git`, `signin`), Quick folders, Starred, Recent, UTF-8-safe text/image preview, inline-confirmed Zenith Trash staging (`$ZENITH_HOME/apps/files/trash/`, bounded `gio trash` fallback, never `rm`), one-move undo.
  3. `mission` (`crates/zenith-hub/src/mission.rs`, `packages/zenith-apps/src/mission.js`): `localOnly`, bounded read-only scanner of newest 80 Relay task files (`~` path redaction), Zenith wishes & gated changes, reusable Workflows with shell-safe `relay` CLI copy and undo.
  4. `clipboard` (`crates/zenith-hub/src/clipboard.rs`, `packages/zenith-apps/src/clipboard.js`): `localOnly`, `0600` state, deduplication, auto-tags (`link`, `path`, `code`, `colour`, `secret`), blurred secrets until hovered/toggled, bounded 500 ms concurrently-drained `wl-paste`/`xclip` capture (stripped `DBUS_SESSION_BUS_ADDRESS`), one-move undo.
  5. `prompts` (`crates/zenith-hub/src/prompts.rs`, `packages/zenith-apps/src/prompts.js`): Suno Style + Lyrics dual-box templates, Blender 3D & coding starters, auto-extracted `{{variables}}` form (`Enter` jumps to next blank), favourites, custom templates and persisted undo.
  6. `logs` (`crates/zenith-hub/src/logs.rs`, `packages/zenith-apps/src/logs.js`): `localOnly`, read-only viewer over `zenithd` notices, `$HOME/.local/state/zenith` logs, `$FORGE_ROOT/logs`, and concurrently-drained `systemctl --user` status with `Copy last error`.
  7. `wallpapers` (`crates/zenith-hub/src/wallpapers.rs`, `packages/zenith-apps/src/wallpapers.js`): `localOnly`, scans `~/Pictures/Wallpapers` + `packages/zenith-ui/showcase/walls` (refusing symlinked folders), parses PNG/JPEG/GIF/BMP/WEBP dimensions directly from header bytes in pure Rust, persists favourites & active Zenith wallpaper with undo, and tints Zenith's OKLCH glass look live without touching desktop compositors.
  8. `librarian` (`crates/zenith-hub/src/librarian.rs`, `packages/zenith-apps/src/librarian.js`): `localOnly`, heading-aware Markdown/text search (`"quoted phrases"`, `prefix*`, automatic partial-match fallback, `#q=` hash sync, `/` focus shortcut) across Zenith docs, Studio notes, read-only Forge guides and user folders under `~`, with strict source-ownership checks and `Copy path:line`.
  9. `convert` (`crates/zenith-hub/src/convert.rs`, `packages/zenith-apps/src/convert.js`): `localOnly`, re-saves CSV, JSON, Markdown, HTML, pure-Rust PDF 1.4, images and audio into `~/Downloads/Converted` with collision-free naming (`name (2).ext`), optional `ffmpeg`/`magick`/`pdftotext` subprocesses (stripped `DBUS_SESSION_BUS_ADDRESS`), and undo into private trash.
  10. `reps` (`crates/zenith-hub/src/reps.rs`, `packages/zenith-apps/src/reps.js`): strength sets (Epley 1RM & volume), cardio and daily habits with leap-year-accurate streaks, `atRisk` indicators, 14-day bar chart and one-move undo.
  11. `power` (`crates/zenith-hub/src/power.rs`, `packages/zenith-apps/src/power.js`): `localOnly`, pure-stdlib `/sys` & `/proc` battery wear %, wattage draw, time-remaining estimate, CPU thermals/governor, busiest processes and `~/.config/autostart` entries (stripping `env`/`KEY=VALUE` secrets).
  12. `arcade` (`crates/zenith-hub/src/arcade.rs`, `packages/zenith-apps/src/arcade.js`): zero-dependency OKLCH cabinet (`Vector Snake`, `Orbit Breaker`, `2048 Tiles`, `Pulse Sequence`) with seeded daily challenge, persisted high scores and scoped undo.
- **What stays Python behind the bridge for now:** GPU/ML/stem pipelines (`ai-studio`, `pulseforge`, `cutroom`, `voice`, `forge-models`), live daemons (`claude`/Parley, `relay`, `petal`, `seed`), third-party web suites (`code`, `office`, `kiwix`, `searxng`) and Godot 3D games (`eightysix`, `cosmos`, `garage`).
- **Fresh-context critic rounds (21 confirmed findings across 2 rounds — all 21 fixed with regression tests):**
  - Critic #1 (`ab846f41`, 11 findings): fixed UTF-8 byte-slice panic in `.ics` `DTSTART` + added `SlotGuard` panic-safe connection decrement (`H1`), hardened `app_raw_image` & `wallpapers` against protected folders, relative paths, intermediate symlinks & TOCTOU (`H2`), made `is_local_only()` fail-closed + blocked remote `POST /api/hub/*` (`H3`), fixed `.za-search` vertical flex basis & secondary `.z-btn` borders across all faces (`H4`), drained subprocess stdout concurrently >64 KiB + bounded `gio trash` (`M1`), replaced `globalThis.confirm` with accessible `<dialog>` + gated native `Reload` (`M2`), handled >64 KiB split UTF-8 previews + preserved `hidden`/`cwd` in Files (`M3`), preserved pins on `HubStore::toggle_pin` save error (`M4`), fixed `.ics` backslash unescape order (`M5`), and guarded `Alt+1..9` key repeat/`navTurn` + Librarian `/` modal collisions + post-`await` `ctx.live()` (`L1`, `L2`).
  - Critic #2 (`555bb72d`, 10 findings): verified non-symlink `Pictures/Wallpapers` root in `app_raw_image` (`#1`), made `verify_no_symlink_chain` fail-closed + unified `"secrets"` guard (`#2`), scoped `ArcadeSnapshot` so undoing `Star` preserves high scores (`#3`), routed `.pdf -> .png` to `magick` + single-frame flags (`#4`), sharded `Shared.app_locks` per `app_id` (`#5`), scoped `packages/zenith-apps/src/arcade.js` `keydown` away from buttons/menus/rail (`#6`), cleared stale `hasUnsaved()` across view switches (`#7`), added cross-FS copy fallback on `convert` undo (`#8`), stripped `env`/`KEY=VALUE` prefixes in `crates/zenith-hub/src/power.rs` autostart (`#9`), and wired live scoreboard updates + `daily.seed` PRNG + `&query_today` in `crates/zenith-hub/src/reps.rs` (`#10`).
- **Verified (single clean post-critic run):**
  - `bin/zenith-dev check --tests`: `check: 0 problems (26 fine, 0 skipped)` (`zenith-core` 37, `zenith-host` 16, `zenith-hub` 17, `zenithd` 194, `zenith-apps` 24, `zenith-shell` 94, `zenith-ui` 107, `zenith-dev` 70 — **559 automated tests passed, 0 failed**).
  - `bin/zenith-dev release --audit-repo`: `ok repo and git history pass release audit`.
  - `packages/zenith-ui/showcase/selftest.html`: `selftest: 58 passed, 0 failed`; `packages/zenith-ui/showcase/layoutcheck.html`: `layoutcheck: 56 passed, 0 failed`.
  - 15 real headless Chrome screenshots + 4×3 overview collage inspected in `~/Forge/outputs/checks/2026-12-06-1850-zenith-forge-rust/` (never pushed to GitHub; waiting for Emerson's yes before pushing).
- **Reasoned only:** `wl-paste`/`xclip` live desktop clipboard read when no Wayland/X11 session is attached (tested via fallback & clip API unit tests); external `ffmpeg`/`magick` media conversion on machines without those binaries installed (pure-Rust CSV/JSON/MD/HTML/PDF 1.4 conversions tested end-to-end).

## Host in-app desktop updates, release gates & stale-service replacement (task 2303, 2026-12-20)
Built actual desktop app updates for Zenith (for parent task #2301) under `AGENTS.md` (Gemini 4
Neon, authorised Zenith writer; `relay pair status` was solo while Opus 5.5 rested; 100% local
with Halo untouched, no publication, no real desktop interaction, Forge and Files untouched):
- **Declarative release & channel registries (`crates/zenithd/registry/updates.json`, `tools/zenith-dev/registry/release.json`):**
  - Covers all five delivery channels separately: `linux-x86_64` (`.tar.gz` side-by-side archive upgrade & rollback), `windows-x86_64-setup` (`.exe` verified OS handoff with normal UAC confirmation), `windows-x86_64` (`.zip` portable side-by-side), `macos-universal` (`.dmg` verified Finder handoff), and `macos-homebrew` (detects Caskroom receipts for `/Applications/Zenith.app` and preserves `brew upgrade --cask zenith`, never overwriting via raw DMG).
  - Hardened `tools/zenith-dev/zenith_dev/release.py` and `tools/zenith-dev/zenith_dev/cli.py` to write binary-bound zenith-release.json provenance inside release archives, validate ELF (`ET_EXEC`/`ET_DYN`), PE32+ (non-DLL `.exe`, allowing `WebView2Loader.dll`), and UDIF DMG (`koly` trailer) headers plus native `--version` output, refuse mixed-version or duplicate manifests, verify `--verify-dir` (requiring non-symlink archives on disk) and `--verify-manifest`, and audit updater readiness (`crates/zenithd/registry/updates.json`, `crates/zenithd/registry/actions.json`, `crates/zenithd/registry/careful.json`, shell UI files) inside `bin/zenith-dev release --audit-repo`.
- **Rust host updater & safe stale-service replacement (`crates/zenithd/src/updates.rs`, `crates/zenithd/src/crypto.rs`, `crates/zenithd/src/config.rs`, `crates/zenithd/src/server.rs`, `crates/zenith-host/src/{lib.rs,main.rs}`):**
  - Pure-stdlib `crates/zenithd/src/updates.rs` running on its own lock outside `Core`: binds running `zenithd` + companion `zenith-host` SHA-256 digests to packaged zenith-release.json; excludes `.git` source checkouts, Cargo `target/` builds, mismatched records and private builds without an explicit feed (zero public requests, never falls through to public installers).
  - Validates SemVer strictly newer versions, exact channel filenames, `asset_url`/`url` parity, allowed HTTPS prefixes (forbidding non-default ports and `/../`), streaming `Sha256` + `curl --include` HTTPS with instant cancel-watcher reaping and proxy `200 Connection established` header handling, pure-Rust safe `.tar.gz` (byte-safe PAX parsing, zero symlinks/traversal/bombs) and `.zip` (LFH/CD filename parity, duplicate & mode rejection) checks, pre-flight private smoke boot, and supervised `zenithd finish-handoff` with re-verified bundle integrity, atomic Linux `.desktop` refresh when pointing to the previous bundle, and automatic rollback on spawn or first-boot failure.
  - Exposes `/api/updates` and `/api/updates/{check,download,cancel,discard,apply,rollback}` (local-only 403 over paired reach, 423 while locked, 428 careful passcode gate on `/apply` & `/rollback` via `crates/zenithd/registry/careful.json`) plus `/api/system/shutdown` gated by constant-time `X-Zenith-Control` from `0600` runtime service metadata (refusing web `Origin`/`Sec-Fetch-Site` and remote requests).
  - `crates/zenith-host` adds a pure-stdlib JSON parser, checks `version`/`home`/`exeId` on `/api/health`, refuses another `ZENITH_HOME`'s service, stops a stale same-home `zenithd` only after authenticated control-key or Linux 4-point `/proc` kernel ownership proof, pauses `watch()` during bounded 30 s pending handoffs, relaunches verified replacement hosts (clearing `ZENITHD`/`ZENITH_REPO`/`ZENITH_EXEC`), and delegates older packaged shortcuts at startup to the verified active bundle without ever downgrading newer manual or private installs.
- **Updates UI (`packages/zenith-shell/src/{updates.js,logic/updates.js,places.js,app.js,shell.css}`, `crates/zenithd/registry/actions.json`):**
  - Discoverable from Settings toolbar (`Updates` beside `Changes`), Home `Tools & safety` (balanced 3×2 grid), Ask (`updates` action distinct from `changes`) and `/?open=updates`, with an `Open Changes` cross-link keeping `Changes` dedicated to screen revisions and automatic screen rollback.
  - Shows installed version and delivery channel before any network work, keeps `Not checked`, `Offline`, `No newer version`, `Cannot verify`, `Cancelled`, `Source build`, `Private build`, `Verified · Ready`, and `Rollback ready` distinct, updates download progress in place without breaking keyboard focus on `Cancel`, requires separate explicit confirmation (with unsaved-work guard), and surfaces one-move rollback.
- **Adversarial code critics & scored design panel:**
  - Fresh-context Adversarial Code Critic (`2c250440`): 14 confirmed findings (4 High, 6 Medium, 4 Low); all 14 fixed with regression tests. Fresh-context Spot-Check Critic (`1d95fc2a`): verified 14/14 closed and found 3 subtle edge cases (newer/private manual bundle delegation guard, Windows `%SystemRoot%\explorer.exe` fallback, `tools/zenith-dev/zenith_dev/release.py` `"."` / `./` duplicate normalisation); all 3 fixed with tests.
  - Scored Visual Design Panel (3 fresh read-only visual critics, `packages/zenith-ui/DESIGN.md` section 6): Round 1 mean **8.30** (1 High; `docs/reviews/2026-12-20-updates-panel-round-1.md`) -> fixed pinned flex header/footer, `40rem` `rem` width, `--z-shadow-2` + `--z-edge` dark/light contrast, `--z-ink-2` neutral chip dot, 32px/36px button parity, `Reload Zenith` promoted into verified banner, 1-column checklist -> Round 2 mean **8.70 — passed** (`docs/reviews/2026-12-20-updates-panel-round-2.md`: Critic A 8.66, Critic B 8.67, Critic C 8.76; lowest axis 7.8; **0 High issues**), followed by post-panel scroll-divider/fade/chip-border/a11y polish re-verified in live headless captures.
- **Verified (single clean post-polish runs):**
  - `bin/zenith-dev check --tests`: `check: 0 problems (26 fine, 0 skipped)` (`zenith-core` 37, `zenith-host` 21, `zenith-hub` 17, `zenithd` 204, `zenith-apps` 24, `zenith-shell` 98, `zenith-ui` 107, `zenith-dev` 71 — **579 tests passed, 0 failed**).
  - `bin/zenith-dev release --audit-repo`: `ok repo and git history pass release audit`; `bin/zenith-dev release --verify-manifest outputs/release/0.1.0/release-manifest.json`: `ok release manifest verified`.
  - `crates/zenith-host/check-broadway.sh` (private bus): `check-broadway: 5 runs fine`.
  - `packages/zenith-ui/showcase/selftest.html`: `selftest: 58 passed, 0 failed`; `packages/zenith-ui/showcase/layoutcheck.html`: `layoutcheck: 56 passed, 0 failed`.
  - Disposable live Linux rehearsal (`~/.local/share/forge/relay/outputs/2303/rehearsal-report.json`): packed and verified real `0.1.0` and disposable `0.2.0` archives, rejected mixed manifest & wrong `--version` binary, ran 15/15 Chrome CDP UI checks & 17 screenshots (0 overflow) including real live UI upgrade `0.1.0 -> 0.2.0` and rollback `0.2.0 -> 0.1.0` retaining settings, undo/redo, Today task and Arcade score 2303 (identical state file SHA-256), verified failed first-boot automatic rollback, verified Broadway stale-service replacement (`0.1.0 -> 0.2.0`), and verified warm+cold post-upgrade old-shortcut delegation (`0.1.0 -> 0.2.0`). All disposable `/tmp` scratch removed.
- **Reasoned / remaining platform limits:**
  - Native Windows Setup (`.exe` UAC ShellExecute), Windows portable (`.zip` `tar.exe` side-by-side unpack), and macOS (`.dmg` `open` + real `/Applications/Zenith.app` Homebrew Caskroom) runtime handoffs were verified through pure-Rust/Python container validators, unit tests, and shell UI/API checks, not executed on native Windows or macOS hosts (Halo was left untouched per Emerson's standing instruction).
  - Public downloads verify TLS 1.2+ host/prefix rules plus pinned manifest SHA-256 digests; separate publisher code-signing keys/notarisation remain planned in Phase 5 (`docs/STATUS.json` `waiting_on`).
  - No public release or git push was performed.

## Actual Windows Setup and macOS universal update packaging (task 2373, 2026-12-20)
Closed the real-world packaging and verification gaps for Windows Setup (`.exe`) and macOS universal (`.dmg` / `.app`) releases on the laptop only (Halo untouched, no publication, no git push):
- **Windows Setup (`inno-setup-x64`) vs strict x64 PE32+ (`pe-x86_64`):**
  - Added pure-Rust `crates/zenithd/src/pkg_verify.rs` and mirrored pure-Python checks in `tools/zenith-dev/zenith_dev/release.py` to distinguish real Inno Setup 6.3+ PE32 x64 wrappers (`inno-setup-x64`: CRC-verified `rDlPtS` offset table, Authenticode certificate-table bounds, pure LZMA1 + zlib `Setup0` `Block0` decoder with strict EOS trailing-byte enforcement, x64-only `ArchitecturesAllowed` / `ArchitecturesInstallIn64BitMode` expression evaluator, `AppName` / `AppVersion` checks, and declarative `expected_installer_files` from `crates/zenithd/registry/updates.json` & `tools/zenith-dev/registry/release.json`) from strict PE32+ x64 application binaries (`pe-x86_64`).
  - Coordinated Windows Setup handoff shutdown (`osHandoff` 180 s watcher pause in `crates/zenith-host`, `zenithd stop [--for-update]` in `crates/zenithd/src/main.rs`) so `zenithd.exe` releases file locks cleanly before Setup replaces files.
- **macOS universal `.app` companion host resolution & `codesign` sealing (`macho-code-sha256`):**
  - Resolved `Contents/MacOS/zenith` as the companion host beside `zenithd` and broke the macOS `codesign` resource-sealing circular dependency using signature-invariant `macho-code-sha256` across both `x86_64` and `arm64` Mach-O slices (`crates/zenithd/src/pkg_verify.rs`, `crates/zenithd/src/updates.rs`, `tools/zenith-dev/zenith_dev/release.py`), while `--verify-stage` checks `CodeResources` sealing of the bundled provenance receipt. DMG and Homebrew `.app` bundles without a matching `Contents/Resources/` receipt stay strictly ineligible.
- **Registry-driven release staging & verification (`tools/zenith-dev/zenith_dev/release.py`, `docs/GUIDES/release-packaging.md`):**
  - Added `bin/zenith-dev release --stage-target`, `--verify-stage`, `--verify-asset` and `--register-asset` across all declared targets and external targets, keeping private and source builds strictly ineligible for public feeds and verifying `expected_installer_files` parity between `tools/zenith-dev/registry/release.json` and `crates/zenithd/registry/updates.json`.
- **Two fresh critic rounds (Gemini Carbon & Neon — 12 Round-1 + 4 Round-2 findings, all fixed with regression tests):**
  - Round 1 (12 findings): hardened Mach-O `ncmds` bounds & trailing slice checks, bounded Inno arch expression recursion depth & ARM64 rejection, tightened `CodeResources` sealing (rejecting `optional`/`omit`/hashless/symlinked entries), nested `.git` detection, CLI flag forwarding, strict HTTPS `manifest_url` validation, and clean rollback on failed `--register-asset`.
  - Round 2 (4 findings): fixed `cargo clippy` `identity_op` in `crates/zenithd/src/pkg_verify.rs`, enforced LZMA1 EOS range-coder final normalization & zero trailing bytes parity between Rust and Python, moved `expected_installer_files` into `crates/zenithd/registry/updates.json` + `audit_updater_readiness`, and aligned `_verify_bundle_contents` provenance checks (`repo`, `visibility`, `manifest_url`) with `verify_stage`.
- **Verified (laptop runs):**
  - Tested against the real 4,343,085-byte v0.1.0 Windows Setup `.exe` and 3,801,833-byte v0.1.0 macOS universal `.dmg` plus synthetic negative fixtures in both Python (`tools/zenith-dev/tests/test_release.py`) and Rust (`crates/zenithd/src/pkg_verify.rs`, `crates/zenithd/src/updates.rs`).
  - `bin/zenith-dev check --tests`, `bin/zenith-dev release --audit-repo`, `crates/zenith-host/check-broadway.sh` (`check-broadway: 5 runs fine`), `packages/zenith-ui/showcase/selftest.html` (`58 passed, 0 failed`), and `packages/zenith-ui/showcase/layoutcheck.html` (`56 passed, 0 failed`).
- **Reasoned only:**
  - Native Windows Inno Setup UAC execution and native macOS `codesign` / `hdiutil` execution (no native Windows or macOS machines used; Halo remained untouched).

## Waiting on Emerson
His yes before `git push` to `TANK-12/Zenith` or cutting a new release archive; his reading of
"fresh copies, check and redo" (ADR-008, proposed) and paired network reach (ADR-010, proposed);
the seed direction in `docs/CREED.md` (candidate); the business and aesthetic picks in
`docs/STATUS.json` `waiting_on`.

## Next steps
1. **Wave 3 Forge-to-Rust app ports** into `crates/zenith-hub` + `packages/zenith-apps`:
   `passwords` (encrypted local vault), `dossier` (sourced research portfolios), `backup`
   (encrypted snapshots & restore) and `gambit` (offline chess with move explanations).
2. Network-change / TLS hardening for `reach.lan` (`docs/DECISIONS/ADR-010-paired-device-reach.md`).
3. Phase 2 ("The loop and the second machine" in `docs/ROADMAP.md`): `Change this` handing a
   wish to a builder that POSTs `/api/changes`; a tests-run gate; pruning kept versions; Silicon
   Lab Pro's face into the Lab slot; then the headless core on the Halo (ring 1).
