# Zenith plan B: Living Core

date: 2026-11-24 · for: Emerson · Relay task 1394 · planner B

Facts about Forge were measured on 2026-11-24 from the files named; the rest
is design or a labelled estimate. Earlier plan: `2026-11-22-zenith-rebuild-plan.md`.

## 1. In plain words

- Zenith is a small, stable core plus hundreds of swappable parts called units.
- The core only runs, tests, ships and undoes units. Everything you see is a unit.
- AI defines and keeps reshaping it; anyone can wish for a change.
- Tests, a second AI critic and a slow rollout decide what ships; bad ones undo.
- Forge goes inside Zenith: its apps run there from day one, then Zenith replaces it.
- So it never needs replacing: it rebuilds itself one piece at a time.

## 2. How Zenith improves itself

Forge already changes fast. `git log` shows 3,796 commits since 2026-09-26,
3,045 of them in the last 30 days, and Relay is at task 1394. Writing code is
no longer the slow part. Trusting it is. So Zenith is built around the trust
machinery, and the features hang off it.

AI does not only build Zenith; after launch it keeps defining it. The Steward
and build sessions propose new units, redesigns and removals from the
signals, not just fixes; Emerson and the gates decide what stays.

### The loop: from "someone wished for X" to "everyone has X"

1. **Wish.** A wish is a small JSON file in `wishes/`. It comes from the wish
   box (Ctrl+K, "I wish ...") or a "this is wrong" button that attaches the
   unit, version and a screenshot; from WhatsApp through Relay; from a crash
   (the core writes it); from private usage counts; or from a remix.
2. **Triage.** A Steward agent groups wishes about the same unit, adds the
   evidence, and labels the size: fix, tweak, feature or new unit. Emerson
   sees one card per group on his phone and taps yes, later or no. Rules he
   sets can pre-approve a class (for example: crash fixes on his own machines).
3. **Build.** Relay hands the card to an AI session, scoped to one unit's
   folder. The brief is generated from the unit's manifest, README and the
   wish, so a session starts with a few hundred lines, not a 1 MB status file
   (Forge's `PROGRESS.json` is 1,061,421 bytes today).
4. **Gates.** The change must pass every gate in `gates.json` (a registry: a
   new gate is one entry), cheapest first:
    - schema and version bump; a new permission (files, network, microphone,
      another unit's data) stops for a human;
    - the unit's tests plus the core's contract tests for its kind; a change
      may not weaken or delete its own unit's tests (that is a separate,
      separately approved change);
    - headless screenshots of every declared route, light and dark, diffed
      against the approved ones and judged by a visual critic;
    - a code critic from a different provider than the author;
    - budgets: start time, RAM, size, copy lint.
5. **Ship in rings.** Signed, then: ring 0 the laptop dev build at once; ring
   1 his three PCs (laptop, XPS, Halo); later ring 2 opted-in testers and
   ring 3 everyone in steps (say 5%, 25%, 100%). Each ring waits for a quiet
   period with no health alarms.
6. **Watch.** Each unit version has a health score from local events: start
   failures, crashes, error rate, slow starts, and the "undo this change"
   button. Crossing a threshold rolls that unit back on that machine and
   pauses the rollout everywhere.
7. **Learn.** The outcome goes back on the wish card and into the unit's
   `LESSONS.md`, which the next session's brief includes.

### What makes rollback instant

- Units live in **immutable version folders** (`store/unit-id/1.4.2/`) with
  one `active.json` pointer per unit. Update writes a folder and flips the
  pointer; rollback flips it back. The last 3 good versions are kept.
- Before a version that changes its data format starts, the core snapshots
  the unit's data folder; rollback restores it (later, down-migrations keep
  new data).
- Safe mode: if the shell unit fails twice, the last good shell starts; if
  that fails, the core's one built-in page lists units with roll back buttons.
- Forge already has most of this thinking for whole apps:
  `shared/forge_update.py` stages packs, checks digests, keeps backups,
  starts what changed and undoes a run whose start fails, and holds back one
  broken app (task 1114). Zenith narrows it to units and makes it the centre.

### Private signals, and day one versus later

- Usage is counts only, on the device (unit, route, time, command, undo; no
  text, no file names). Sending a summary or a crash report is opt-in and
  shown in full first.
- Day one (Phases 0-2): wishes as files, Relay builds, gates on the laptop,
  rings 0-1, pointer rollback, safe mode, local health.
- Later (Phases 3-5): other users' wishes, opt-in signals, rings 2-3, remix
  proposals, marketplace review on a server.

## 3. Architecture and stack

### The core (the part that must not change often)

Seven jobs and nothing else: supervisor (start, stop, restart with backoff),
unit store (versions, pointers, snapshots), capability broker (the only way a
unit reaches files, network or other units), gate runner, updater (signed
versions per channel and ring), health log (append-only per unit version),
and the resident service that runs with the window closed (Section 5).

The core's own boundary is written as **contracts** (`contracts/`): JSON
Schemas for `unit.json`, the broker messages and the event log, plus a
conformance test suite. The contracts are what is locked in, not the language.

### Runtime pick: Python core now, a native core later only if measured

- Core language: **Python 3, standard library only**, run by a bundled
  Python. Reasons:
    - the loop's speed matters more than the core's: a Python change is
      testable in seconds, with no compile step;
    - Forge's updater, Relay, Habit Net and checks (`black`, `pyright`,
      `pytest`) are already Python;
    - Forge's bundled Python is a measured 32.1 MB pack and its core pack
      26.3 MB (the 0.4.7 linux-x64 update index built for task 1387);
    - if the core ever needs to be Rust (installer size, security audits), a
      rewrite must pass the same conformance suite, and no unit changes.
- Window: **one thin native host** on every system (pywebview: WebKitGTK on
  Linux, WebView2 on Windows, WKWebView on macOS). That ends Forge's split
  between `forge.py` (3,641 lines, GTK) and `forge_portable.py`.
- Units: **plain web** (HTML, CSS, JS modules, no bundler, no npm tree) in
  sandboxed frames with an opaque origin, talking to the core by message.
  Types via JSDoc, checked with `deno check`; format and lint with `deno fmt`
  and `deno lint` (Deno 2.9.7 is installed; one binary, no `node_modules`).
- Unit backends, when needed: a Python worker from one of a few **shared
  runtime packs** (base, media, ml), never a venv per unit. WASM units allowed
  later. Today Forge's 114 app folders hold 8.8 GB of `.venv`s (measured).

### Extension model: everything is a unit

A unit is a folder with `unit.json` (id, kind, version, capabilities,
routes, settings schema, tests, owner, lineage). Kinds: `shell` (frame, rail,
palette: the shell is replaceable too), `view`, `service`, `scene` (animated
background), `theme`, `skill` (an AI recipe) and `bridge` (wraps a Forge
app). A new kind is a schema entry plus a contract test, not a core edit.

- `~/.local/share/zenith/`: `store/`, `data/` (one folder per unit),
  `snapshots/`, `events/`, `wishes/`; `~/.config/zenith/settings.json` keyed
  by unit id and checked against each unit's schema.
- Repo: `core/`, `contracts/`, `units/`, `gates/`, `tokens/`, `docs/`,
  `AGENTS.md`, generated `INDEX.md`.

### Install size and build cost

- First installer: estimated 40-70 MB compressed (Forge's bundled Python is
  32 MB measured; core, first units, scenes and wallpapers the rest). A Tauri
  build starts near 10-15 MB, but the first Python unit brings a runtime pack
  anyway. Both reasoned, not built.
- Laptop cost: no new toolchain. Python 3.14.7, uv, Deno 2.9.7, Node 26,
  webkit2gtk-4.1 2.54.1 and Chrome through Flatpak (152) are installed.
  Expect under 2 GB for the repo, two runtime packs and screenshot baselines
  (estimate), against 32 GB free. A Rust core would add an estimated 2-5 GB
  of `target/` per profile, which is why it is deferred.

## 4. Shell, navigation and look

Forge's pains: double nav bars (hub bar, suite rail, app tabs), buried
settings, dead ends, a 13,033-line `hub/index.html`. Fixes, each enforced by
a gate rather than by good intentions:

- **One frame.** Only the `shell` unit draws global chrome: a slim left rail
  and one header. View units declare tabs and actions in `unit.json`; the
  header draws them. A gate fails a view that draws its own top bar.
- **Every place has an address** (`zenith://settings/look/blur`). Back and
  forward work everywhere, the palette searches addresses, and a wish
  attaches the exact address.
- **No dead ends.** The screenshot gate walks every declared route and
  fails one with no way back or forward.
- **Settings are data.** Each unit's settings schema appears in one Settings
  view and in the palette. Search "blur" and land on the control.
- **Small files.** A file over a set size (proposal: 800 lines) fails a gate
  and becomes a wish to split it.
- **Animated backgrounds** stay first-class: Forge's 34 scenes in
  `shared/live/*.js` (host `forge_live.js`, 755 lines) and films become
  `scene` units in one layer behind translucent surfaces, with battery tiers
  and pause-when-hidden, and an FPS and CPU budget gate on the Iris Xe.
- **Light and dark** come from `tokens/` (OKLCH colours, spacing, radius,
  motion, as JSON; CSS variables generated). Every screenshot gate runs both.

## 5. Benefits outside the Zenith window

The window is one client of the core; the resident service keeps running.

- **Habit Net typing help.** Today it reaches outside Forge through a browser
  add-on (Firefox and Chrome) and a local bridge on 127.0.0.1:8642 (task 1377,
  `apps/habitnet/README.md`). Native apps and terminals are not covered:
  Wayland needs an input method engine. Plan:
    - the add-on and bridge move over unchanged as a `service` unit;
    - later: an opt-in IBus engine on Linux (root install, his choice), a
      Windows text service (TSF), and the Android app's keyboard.
  All call one local typing API, so all improve through the same loop.
- **AI anywhere.** A global shortcut opens a small palette over any app (ask,
  rewrite the selection, file a wish), served by the resident service.
- **Phone.** The Android app pairs over the LAN, opens units with a phone
  layout, and is where wishes are filed and approved.
- **Other PCs.** Each runs the same core; ring 1 is his three PCs, so every
  change meets Linux and Windows first. Petal and Relay become `service` units.

## 6. Community, remixing and marketplace

- **Remix** is "fork a unit": a copy with a `lineage` field, changed with AI
  help, through the same gates locally. The original never changes.
- **Propose back.** A remix can go to the original as a wish with code; its
  owner (or the Steward, for Zenith's units) takes it through the same gates
  and rings. This is how people improve what other people make.
- **Publish** adds review on top of the gates: capability, dependency,
  licence and secret scans; a sandboxed run of every route with fake data;
  an AI security reviewer from another provider; a human look for anything
  asking for files, network or other units' data. Published units start in
  ring 2, and a revoke list can disable a bad unit everywhere.
- Open for Emerson, not picked here: prices, checkout and payment provider,
  the creator's share and payouts, the core and SDK licence, refunds, tax.

## 7. Keeping Forge's good parts and migrating his things

### Does Zenith take in Forge?

- Recommendation: yes. Zenith takes Forge in (its apps, Relay, Habit Net and
  the rest), and Forge stops being a separate product. Two products would
  split every session's work in two.
- In the meantime: a `bridge` unit opens every Forge app inside Zenith, and
  Forge keeps running untouched as Emerson's daily tool until each app's
  Zenith unit has run a clean week.
- Forge public releases carry on (fixes, small updates) until Zenith's first
  public release, then one last Forge release points users to Zenith's importer.

- Forge stays untouched and keeps running. Zenith reads Forge; it never
  writes to it, moves anything or deletes anything.
- A `bridge` unit lists every Forge app from its `forge_app.json` and opens
  it in a Zenith frame (Forge chrome hidden). Day one, all 114 apps work.
- Importers copy, then verify, into Zenith's own folders: `settings.json`,
  `wallpapers.json`, `ambience.json`, themes, desktop widgets, phone pairing,
  disk rules (all in `~/.config/forge/`, 700 KB measured). Big data (24 GB in
  `~/.local/share/forge/`, `~/NovelMakerData`, AN3 and the rest) stays where
  it is and is mounted read-write by the unit that owns it.
- **Port by real use.** Usage counts decide which Forge apps become native
  units first, not a list made today. A ported unit runs beside its Forge app
  until Emerson says the Forge one can be hidden.
- Kept: manifests and discovery, registries, `forge_ax.py`'s agent CLI
  idea, signed pack updates, Relay, Habit Net, scenes, critics, headless checks.

## 8. Phases

| Phase | Length (estimate) | Delivers | Proven done when |
|---|---|---|---|
| 0 Seed | 1-2 weeks | docs and index rules, contracts v0, `zen` CLI, tokens, gate runner, unit store prototype | exit gate in Section 9 passes |
| 1 Core and shell | 3 weeks | core on Linux, window host, shell unit, recovery page, bridge unit, settings, look and scene units, importers | Emerson uses it a full day; kill and corrupt sweep passes; all Forge apps open via bridge |
| 2 The loop | 3-4 weeks | wish box, Steward, Relay builds, all gates, rings 0-1, health and auto-rollback, Windows host | 20 real wishes shipped; a planted bad change is caught or rolled back with no hand help |
| 3 Native units | 4-6 weeks | top used Forge tools as units, Habit Net service, phone client, global AI palette | each ported unit replaces its Forge app on his PCs for a week with no rollback |
| 4 Community | 4-6 weeks | remix, propose back, publish review, rings 2-3, catalogue on openzenith.app | outside testers' remixes pass review; one is accepted back upstream |
| 5 Launch | open | signing, macOS, commercial parts he picks | his launch checklist |

## 9. Phase 0 under this plan

Goal: the machinery every later session uses, with as few binding choices
as possible: no native window, sandbox or marketplace. Deliverables (in the
new repo another session is building; this plan does not touch it):

1. `AGENTS.md` for every provider (at most 120 lines; `CLAUDE.md` and
   `GEMINI.md` point to it) and a folder README rule (owns, entry points,
   tests, must not import; at most 60 lines).
2. `INDEX.md` and `index.json` generated from manifests and READMEs, with a
   check that fails when they are stale.
3. `contracts/unit.schema.json` v0, marked unstable; each schema change ships
   with a converter for existing units, so changing it stays cheap.
4. `zen` agent CLI (Python stdlib): `map`, `show`, `new`, `check`, `gate`,
   `wish add`, `wish list`, each with `--json`.
5. `tokens/` OKLCH light and dark as JSON, generated CSS, one sample page.
6. `gates.json` and a runner with five gates: schema, tests, test protection,
   headless screenshot (Chrome Flatpak) in light and dark, copy lint.
7. Unit store prototype: version folders, pointer flip, data snapshot.
8. `docs/decisions/`: each decision names what it locks and how to undo it.
9. Formats for wishes and health events (schemas only).

Exit gate (all measured, pasted in the Phase 0 handoff):

- A rollback sweep: thousands of random sequences of install, update, crash
  mid-write, failed start and rollback; every run ends with a pointer to a
  version that starts and data matching its snapshot.
- A fresh session from another provider, given only `AGENTS.md`, adds a toy
  `view` unit and gets it through the gates, without reading outside the repo.
- Adding a unit without docs fails the index check; a view drawing its own
  top bar fails the screenshot gate on a planted example.

## 10. Stack-neutral groundwork

- **Stack-neutral** (useful whatever stack wins, Tauri included): items 1, 2,
  4, 5, 6, 8 and 9: `AGENTS.md` and the README rule, the generated index, the
  `zen` CLI (dev tooling can stay Python under any runtime), tokens as data,
  the gate registry and runner (it calls each stack's own tools), the
  decisions log, and the wish and event formats.
- **Not stack-neutral:** item 3's fields for Python workers and runtime packs,
  and item 7's Python store code (the idea carries to a Rust core; the code
  does not). The Python core and pywebview window are not built in Phase 0
  at all, on purpose; they start in Phase 1.

## 11. Risks, costs and what would make this plan fail

- **Churn.** Daily change can feel unstable: stable moves at most weekly, and
  a "settled" unit's look changes only with Emerson's yes.
- **Gate gaming.** AI can write tests that pass trivially: gates live in the
  core repo, tests are protected, critics come from another provider, and
  each phase runs a planted-bug drill. If drills keep slipping through, the
  loop is not trustworthy and this plan fails.
- **Emerson as bottleneck.** Feature cards wait for his tap: pre-approval
  rules and batched cards help; how many he will read is untested.
- **Token cost.** A build session plus two critics per change; cheaper
  models for small fixes. Not measured.
- **Python packaging.** Windows startup and size are estimates; measure in
  Phase 1 before public builds rely on it.
- **WebView differences.** WebKitGTK, WebView2 and WKWebView differ, and the
  Linux headless checks run in Chrome, not the shipped engine.
- **Security.** The updater and broker change only by hand-approved changes
  with two critics, never through the automatic loop.
- **Privacy and disk.** Counts are personal (opt-in, shown before sending);
  32 GB free, so baselines and old versions are pruned.

## 12. Open decisions for Emerson

1. **Core language.** Python (fast loop) or Rust/Tauri (smaller installer).
   Recommend Python now; the conformance suite keeps a switch possible.
2. **How much ships without you.** Recommend: crash and start fixes on your
   own PCs ship by themselves; anything you can see needs your tap.
3. **Usage signals.** Recommend off by default for others, on for you, local.
4. **First testers (ring 2).** Recommend Eric and a few creators you know.
5. **First platform after Linux.** Recommend Windows (XPS and Halo already in
   ring 1); macOS at launch.
6. **When Forge retires.** Recommend never on a date: each Forge app hides
   once its Zenith unit has run a clean week on your PCs.
7. **Prices, checkout, payment provider, creator share, payouts, licence.**
   Open; this plan does not pick them.
