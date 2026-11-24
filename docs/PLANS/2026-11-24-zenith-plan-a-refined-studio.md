# Zenith plan A: Refined Studio

date: 2026-11-24 · for: Emerson · Relay task 1394 · planner A

Starting point: the 2026-11-22 plan (`docs/plans/2026-11-22-zenith-rebuild-plan.md`). This plan keeps its stack and its safety ideas, cuts about half of its machinery for a one-person team, and puts self-improvement at the centre. Facts about Forge marked "measured" were read from the files on 2026-11-24; everything about Zenith is design, not yet built.

## 1. In plain words

- Zenith is one window of small, fast tools on top of your animated backgrounds, with one bar to get around and one search for everything.
- Its new idea: every screen has a "Change this" button. You say what you want; an AI builds it in a safe copy, checks it, and shows it beside the old one. Keep it, throw it away, or share it.
- The same loop, run by your AI crew over everyone's requests and crash reports, is how Zenith itself grows: small checked changes every day, rolled out in stages, measured, undone on their own when they go wrong.
- It is the last program people need because it does not stay finished: what it lacks, people ask for, and it changes.
- Forge goes into Zenith step by step; Forge stops being a product and stays your workshop until each part has moved.

## 2. How Zenith improves itself

### What Zenith is under this plan

Zenith is a studio whose software is grown by AI from people's requests. The tools matter, but the product is the loop: a request in plain words becomes a checked change, for one person or for everyone. Forge already runs this loop by hand (3,796 commits since 2026-09-26, 548 in the last 7 days, almost all from Relay tasks; measured with `git log`). Zenith turns that loop into the core of the program instead of something around it.

### One record for every change

Every improvement, from anyone, uses one data format: a **proposal** (a small JSON file). Fields: what was asked, where (module, view, version), evidence (screenshot, error report, numbers), who asked, the claim (what should get better and how it will be measured), status, and links to the change and its results. A user's private tweak, a crash fix, a community remix and Emerson's own idea are all proposals. One format means one inbox, one set of checks and one history.

### The loop, step by step

1. **Gather.** Four sources feed the inbox:
    - "Change this" in every pane header and `Ctrl+K` ("suggest: ..."), with an optional screenshot of that pane only.
    - Crash and error reports, sent only after the user says yes once (Forge's `shared/forge_reports.py` pipeline to a Cloudflare D1 database already does this; it moves over).
    - Local counters (start time, frame time, errors per module), kept on the device; a weekly summary is sent only if the user opts in, and they can see exactly what is sent.
    - Community signals: remixes people keep, proposals sent upstream, reviews.
2. **Sort.** A cheap AI job groups duplicates, links proposals to reports, and writes a short brief for each cluster. It never edits code.
3. **Choose.** Emerson approves from WhatsApp through Relay ("ok 12"), or a written rule approves it: some kinds of change go ahead with no human (see the gates below).
4. **Build.** Relay starts an AI session (Claude, Gemini or OpenAI, per `model-pick`) on a branch in a worktree. The brief demands a failing test or before-screenshot first, then the change, then updated docs and index.
5. **Check.** `zenith-dev check` (format, lint, types, tests, index freshness, size and speed budgets, light and dark screenshots, contrast), then a critic from a different provider. A change that adds a permission or touches a protected path stops for Emerson.
6. **Roll out in stages.** Each module ships as its own signed pack (Forge's `shared/forge_update.py` already does signed per-app packs with rollback). Rings: dev (the laptop, every merge), canary (the XPS, the Halo PC, opted-in testers, nightly), stable (everyone). Risky changes also sit behind a flag in a `flags.json` registry, turned on for a share of installs.
7. **Measure.** Every proposal carries its claim. After a set time on a ring, a job compares the numbers before and after and writes the result into the change record: kept, or rolled back.
8. **Roll back.** Three levels. A module that crashes twice in a row goes back to its previous pack and its data snapshot on that device. A signed "hold" entry in the update index stops a rollout everywhere. A flag can be switched off remotely without a new release.
9. **Tell people.** Each release gets a plain-words "what changed and why" note in the app, built from the change records. Lessons from failed changes go into one lessons file that every session reads.

### The personal layer (the new part for users)

- "Change this" on a user's own computer runs a confined AI builder: it may only read and write files inside a copy of that module, then run that module's checks. No shell, no network beyond the AI provider, no other modules' data. This is the earlier plan's Co-Builder rule, kept.
- A kept change becomes a personal overlay on top of the official module, pinned to its version. When the official module updates, the builder re-applies the same request to the new version and re-runs the checks; if that fails, the user keeps the old version and is told why.
- "Offer this to everyone" sends the overlay as a proposal to the module's maker (Emerson, for first-party modules). Accepted overlays credit their author in the module's lineage.

### Safety gates

- AI sessions can open branches and build canary packs. They never hold the stable signing key; promotion to stable is a separate step on Emerson's laptop.
- Protected paths always need Emerson plus a cross-provider critic: the capability broker, the sandbox, the updater, signing, payments, and the loop's own rules.
- No-human approval only for: copy and docs fixes, a bug fix with a failing-then-passing test and no permission change, and speed fixes that pass the budgets. Everything else waits for a yes.
- Auto-promotion to stable only after a canary period with no new crash signature and no new permission. Budgets (start time, pack size, frame time) are numbers in a registry, so a change cannot quietly make Zenith slower.
- A daily cap on AI spend and on open proposals, so the loop cannot outrun Emerson's review time or his subscriptions.

### Day one versus later

- Phase 0: the proposal and change-record formats, `zenith-dev propose` and `zenith-dev loop`, the docs rules. Relay already runs sessions, so the loop works by hand on the Zenith repo from the first day.
- Phase 1: "Change this" writes local proposals; crash reports flow; dev and canary rings.
- Phase 2: flags, measure jobs, automatic rollback, release notes from change records.
- Phase 3: the personal layer with the confined builder.
- Phase 4: community proposals upstream and remix lineage in the catalog.

## 3. Architecture and stack

### Pieces

- **Host: Tauri 2, one small Rust crate** (`zenith-host`): window, tray, global shortcut, file pickers, keyring, the capability broker, the process supervisor and the updater. The earlier plan had four crates; one is enough until it passes about 5,000 lines. Rust stays small on purpose: it is slow to compile on this laptop and fewer AI sessions write it well.
- **Shell and modules: web code**, TypeScript built with esbuild (small, fast, no framework chosen in Phase 0; the shell may pick a small one later in an ADR).
- **Two kinds of module, not three:**
    - Web modules: a sandboxed frame (`sandbox="allow-scripts"`, no same-origin), talking only through the Zenith SDK over `postMessage` to the host. Storage, picked files, AI calls and events go through the broker. This is the default and the only kind third parties may sell at first.
    - Service modules: a Python (or native) process the host starts on demand, with a declared API and declared permissions. First-party and invited makers only, until each OS sandbox (bubblewrap, AppContainer, Seatbelt) is proven by tests. Python runs through `uv` with environments made lazily per pack and one shared wheel cache. Start with one pack (`core`) plus the Forge bridge; add packs only when a module needs one.
- **Forge bridge:** a service module that starts a Forge app from `~/Forge/apps` and shows it in a Zenith pane with its own top bar hidden.
- Cut from the earlier plan for now: the spatial canvas, Tier 3 as its own tier, five Python packs up front, time-warped detonation, dual licensing machinery, the web live-demo adapter (later, Phase 4).

### Manifest

One `zenith.json` per module, theme, scene or space, kept close to the earlier plan's v2 manifest, but marked `"schema": 0` (unstable) until Phase 2 ends. A schema check in `zenith-dev check` rejects unknown fields, so changes to it are deliberate.

### Data layout

- `~/.config/zenith/`: settings, look, keys index (secrets stay in the OS keyring).
- `~/.local/share/zenith/modules/`: one folder per module for its own data.
- `~/.local/share/zenith/packs/`, `snapshots/`, `overlays/` (personal changes), `loop/` (local proposals).
- Projects stay where they are and are registered as roots, never copied. Windows uses its standard app-data folders with the same inner layout.

### Install size (estimates, not measured)

- Linux: the Zenith binary is likely 10-20 MB using the system WebKitGTK; an AppImage that bundles WebKitGTK is likely 80-120 MB. Windows: likely 10-20 MB, since WebView2 ships with Windows 11.
- Python packs come only when a module needs them: `uv` plus a standalone Python is likely 50-80 MB, more with heavy libraries.
- For comparison, measured: a full Forge 0.4.7 release is about 2.1 GB (`release/README.md`), and Forge's app venvs take 8.8 GB on this laptop (`du` over `apps/*/.venv`, 97 venvs).

### Cost to build on the laptop

- Measured: Rust 1.99 and cargo are already installed system-wide (`/usr/lib/rustlib` is 160 MB); `webkit2gtk-4.1` 2.54.1 and Node 26 are installed; `~/.cargo` does not exist yet; 32 GB free on `/`.
- Estimated: cargo registry and sources 0.5-1 GB; a Tauri debug `target/` 2-4 GB, a release build 1-2 GB more; Node packages 0.2-0.5 GB; use the prebuilt Tauri CLI from npm rather than `cargo install`. Total about 4-7 GB. Put `CARGO_TARGET_DIR` on the 1 TB drive if free space falls under 20 GB.
- The Phase 0 spike measures these numbers before anything is locked.
- Windows and macOS builds run on GitHub's machines, as Forge's Mac builds already do.

## 4. Shell, navigation and look

### One frame

- A slim left rail (spaces and pinned modules) and one top bar. That is all the chrome. Modules cannot draw their own top navigation; they declare tabs and main actions, and the top bar shows them. This removes Forge's hub bar, suite rail and in-app tabs stacked together.
- One search, `Ctrl+K`, over modules, views, open panes, recent projects, every setting and every proposal.
- Every view has an address (`zenith://notes/doc/123`-style), so Back, Forward, history and links always work and nothing is a dead end. An empty view always offers a next step.
- `Esc` steps back one layer, in a fixed order: search or dialog, side drawer, split zoom, full screen, then the space's home.
- Split panes (two, at most three) come in Phase 2; the top bar follows the focused pane.

### Settings

- One Settings module. Each module registers its settings as a schema, so every setting shows up in one place and in `Ctrl+K`, with live preview and undo.
- The "Change this" button sits in the top bar beside settings, so asking for something is never buried.

### Look

- Design tokens live as data (one JSON file in the W3C design-token format), with OKLCH colours, generated into CSS. Light and dark are both first-class; the check computes contrast for every token pair and fails below WCAG AA.
- Animated backgrounds move over as they are: Forge's 34 live scenes, 7 companions, 6 loop films with their theme sidecars and 49 theme files (counted in `shared/live`, `shared/companions`, `shared/live/films`, `shared/themes`). They run in a sandboxed background frame that provides `window.ForgeLive`, as the earlier plan proposed. Companions that walk in front run in a click-through layer above the panes.
- Power rules carry over: films on battery, frame-rate caps, everything paused when the window is hidden.
- Code size rules stop the next monolith: Forge's `hub/index.html` is 13,033 lines today (12,938 two days ago); in Zenith, `zenith-dev check` fails any source file over 800 lines.

## 5. Benefits outside the Zenith window

- **Habit Net becomes Zenith Assist**, a background service that keeps running from the tray when the window is closed. Its trial heads and per-head switches (Off, Suggest, Act) carry over unchanged; learning stays on the device.
- **Typing help.** Forge already has a browser add-on for Firefox and Chrome with light fixes and opt-in stronger rewrites through a local bridge (`apps/habitnet/README.md`, task 1377). Zenith ships that add-on on day one.
    - Desktop-wide typing in native apps needs an input method engine: IBus or Fcitx on Linux (a system install and a change of input source, as the Habit Net README says), Text Services Framework on Windows. That is real work, planned for after Phase 3, and only reasoned about here.
- **Quick bar.** A global shortcut opens a small Zenith search-and-ask bar over any app (on Wayland through the desktop's shortcut portal or a Hyprland bind).
- **Phone.** Zenith serves the endpoints Forge for Android (`app.forge.phone`) uses today, so the phone stays paired; a renamed Zenith phone app comes later. The phone gets "Change this" too: a request typed on the phone becomes a proposal.
- **Other PCs.** Petal and Relay become Zenith services, so the XPS and the Halo PC can run builds, renders and checks for the loop. Personal settings and Habit Net weights sync between a person's own devices over the existing pairing link, encrypted, never through a server that can read them.

## 6. Community, remixing and marketplace

- **One format for everything.** A remix is a fork with lineage (parent, version, contributors). An improvement sent back is a proposal. Makers see community proposals in the same inbox Emerson uses.
- **Order of opening.**
    1. Free, first-party modules, themes and scenes in a catalog on openzenith.app.
    2. Invited makers, web modules only, free.
    3. Open submissions for web modules.
    4. Paid items, once the business decisions below are made.
- **Review before publishing.** For every new item and every update:
    - Automatic: schema and permission check, the file-plus-network rule from the earlier plan (a module that reads picked files and talks to the network gets extra scrutiny and a visible banner), dependency and secret scans, size budget.
    - A headless run in a sealed sandbox with fake files carrying canary strings and a logging network trap; light and dark screenshots.
    - Two AI reviewers from different providers, read-only, advisory only.
    - A human yes, then signing with a marketplace key kept apart from the Zenith update key.
    - Time-warped runs and heavier fuzzing come when open submissions start.
- **After publishing.** A signed revocation list can switch off a bad item everywhere and roll users back to their snapshot.
- **Left open for Emerson:** pricing, checkout and payment provider, tax handling, refunds, the revenue split, payouts, the licence of the core and of the SDK, and remix commercial rights. This plan does not pick them; the earlier plan's Section 9 lists options.

## 7. Keeping Forge's good parts and migrating his things

### Does Zenith take in Forge?

Recommendation: yes, Zenith takes Forge in, in steps, and Forge stops being a separate product.

- Two products would split the loop, the docs and Emerson's time; the 2.1 GB Forge release and 110+ apps cannot be the thing Zenith sells.
- Forge keeps running on the laptop as the workshop: Relay, Petal, Habit Net, Codec Lab and the release tools stay there until their Zenith versions pass the same tests.
- How they meet: the Forge bridge shows any Forge app inside Zenith from Phase 1; Zenith Assist reuses Habit Net's model; Relay takes Zenith tasks from day one.
- Forge public releases freeze at the first Zenith beta (bug and security fixes only). Each Forge app then ends one of three ways: rebuilt as a Zenith module, kept behind the bridge, or retired with its data left in place.

### Good parts that move over

- Discovery over hardcoding: manifests and JSON registries (`shared/` has 65 registry files today).
- `forge_ax.py` becomes `zenith-dev`; `forge_check.py` becomes `zenith-dev check`.
- Signed per-app pack updates with rollback (`forge_update.py`), problem reports (`forge_reports.py`), Ed25519 signing (`forge_ed25519.py`).
- Relay, critic passes, and handoff docs that say what is verified and what is only reasoned about.
- Backdrops, themes, companions, Habit Net, the phone link.

### Migration (read-only on Forge)

- `zenith migrate --from-forge --dry-run` lists every setting, wallpaper, theme, disk rule, phone pairing file and project root it would import, and changes nothing.
- The real run copies into `~/.config/zenith`, checks hashes, keeps unmapped settings in a `legacy_forge` block, and never writes to `~/Forge`, `~/.config/forge` or `~/.local/share/forge`.
- App data stays in place behind the bridge; a native module imports a copy only when the user says yes.
- The earlier plan's migration table (Section 5) is kept as the inventory; it should be checked again against the live files when the migrator is built (for example, `~/.local/share/forge` has 82 entries today).

## 8. Phases

Lengths are estimates for Emerson plus AI sessions, not measured.

| Phase | Length | Delivers | Proven done when |
|---|---|---|---|
| 0 Groundwork | 1 week | Docs and index rules, `zenith-dev`, proposal format, tokens as data, look prototype, Tauri spike | Gate in Section 9 passes |
| 1 Shell you can live in | 3 weeks | Tauri host, rail, top bar, `Ctrl+K`, addresses and Back, backdrops, Forge bridge, migrator dry-run, "Change this" to local inbox, crash reports, dev and canary rings | Emerson uses Zenith instead of the Forge window for a week; all 34 scenes render; dry-run on his real config changes nothing (hashes) |
| 2 Modules and the measured loop | 4 weeks | SDK, sandbox, capability broker, Settings, Files, AI, Notes as native modules; flags, measure jobs, automatic rollback, release notes | Sandbox escape tests pass on WebKitGTK and WebView2; a planted bad update rolls itself back on canary |
| 3 Personal layer | 4 weeks | Confined AI builder, overlays that survive updates, Zenith Assist outside the window | A user request becomes a kept overlay; it survives an upstream update or reports why; the builder's shell attempts are refused in tests |
| 4 Community | 4-6 weeks | Catalog on openzenith.app, invited makers, review pipeline, revocation list, upstream proposals | Planted bad packages are all caught; a clean one passes and installs; a revocation test switches it off |
| 5 Paid and signed | open | Payments, licences, code signing for Windows and macOS | Waits on Section 12 decisions |

## 9. Phase 0 under this plan

Aim: make the next sessions fast and lock in nothing that a spike has not measured. No Rust, no Tauri and no framework enter the main tree in Phase 0. The repo itself is being set up by another session; these are the contents this plan asks for.

### Deliverables

1. `AGENTS.md` (at most 120 lines): start routine, rules, checks, where things go. `CLAUDE.md`, `GEMINI.md` and `CODEX.md` are a few lines pointing to it.
2. `README.md` (at most 150 lines) and a generated `INDEX.md` plus `zenith.index.json`: every folder, what it owns, its entry points, its tests.
3. `docs/STATUS.json`: one status file with verified and reasoned fields, instead of a WIP file per folder.
4. `docs/decisions/`: short ADRs, each with a status of open, chosen or replaced, and what would make it change. ADR-001 (host stack) stays open until the spike is read.
5. `zenith-dev`, Python standard library only: `map`, `info`, `index`, `check`, `propose`, `loop list`. `check` runs the doc rules, size caps, index freshness, schema checks and contrast checks.
6. Schemas, marked unstable: manifest v0, proposal and change record, flags, budgets.
7. Design tokens as JSON, generated CSS, and a static look prototype (plain HTML, served locally) of the rail, top bar, `Ctrl+K` and one backdrop, with headless Chrome screenshots in light and dark at 1536x864 and 1920x1080.
8. A time-boxed Tauri spike in `spikes/` (not the main tree). It measures disk used, cold and warm build times, start time, and whether a sandboxed frame plus `postMessage` behaves the same on WebKitGTK and WebView2. It ends in a short report with numbers.
9. A read-only Forge inventory script: what the migrator will see, as JSON. Nothing is imported yet.

### Exit gate

- `zenith-dev check` passes on the whole repo.
- A fresh session from each of Claude, Gemini and OpenAI, given only `AGENTS.md`, answers five set "where is" questions correctly and makes one small change through `propose`, a branch, `check` and a change record. Their transcripts are kept.
- Screenshots of the prototype in light and dark exist and pass the contrast check.
- The spike report has measured numbers, and ADR-001 is chosen or kept open with a reason.
- No file breaks a size cap; nothing is written into `~/Forge`.

## 10. Stack-neutral groundwork

These Phase 0 pieces hold whichever plan or stack wins:

- `AGENTS.md`, the pointer files, the README and index rules, folder README rules, size caps.
- `docs/STATUS.json` and the ADR format.
- `zenith-dev` (Python standard library, reads data files, calls whatever build tools the stack uses).
- The proposal and change-record format, the flags and budgets registries, and the loop rules. They describe changes, not code.
- Design tokens as JSON (any stack can generate CSS, Qt styles or native colours from them).
- The Forge inventory script and the migration table.

Neutral only for web-view stacks (Tauri, Electron, a plain browser shell), not for a fully native UI:

- The look prototype in HTML, the backdrop frame that hosts `window.ForgeLive`, and the sandboxed-frame SDK idea.

Not neutral, and so kept out of the main tree until chosen:

- The Tauri spike and anything in Rust.

## 11. Risks, costs and what would make this plan fail

- **The loop outruns its owner.** AI can make more changes than one person can review. Guard: daily caps, no-human classes kept narrow, a canary period before stable.
- **Quality drifts under constant change.** Many small AI changes can each pass and still make the whole worse. Guard: budgets as numbers, screenshots on every UI change, a monthly whole-app critic pass.
- **Bad AI changes reach users.** Guard: protected paths, the signing key only on the laptop, staged rings, automatic rollback. Fails if signing is ever automated without a human step.
- **Two products at once.** If Forge keeps getting features after the Zenith beta, both stall. The freeze rule only works if Emerson keeps it.
- **WebKitGTK differs from WebView2.** Sandboxed frames, video and WebGL may behave differently; the spike and the escape tests must cover both. Wayland limits global shortcuts and desktop-wide typing.
- **Rust cost on this laptop.** 4-7 GB of disk (estimated) out of 32 GB free, long link times, fewer reliable AI Rust writers. Guard: one small crate, logic in TypeScript and Python where safety allows.
- **AI cost for users' "Change this".** Someone pays for tokens. If it needs a paid key to feel good, the main feature is behind a wall. Guard: a local-model path, plus bring-your-own subscription.
- **Privacy.** Reports and screenshots can leak personal data. Guard: opt-in, a preview of exactly what is sent, pane-only screenshots, and no screenshots by default.
- **Security review is a full-time job.** Opening paid third-party code too early is the biggest risk in the whole plan. Guard: the staged opening in Section 6.
- **Fails outright if** Zenith never becomes Emerson's own daily window (Phase 1's gate), or if the loop is built last instead of first.

## 12. Open decisions for Emerson

1. **Zenith takes in Forge, or Forge stays its own product?** Recommendation: Zenith takes it in step by step; Forge freezes as a product at the first Zenith beta and stays your workshop until each part moves.
2. **Host stack.** Recommendation: Tauri 2 with one small Rust crate, confirmed only after the Phase 0 spike numbers.
3. **What may AI change with no human yes?** Recommendation: only docs and copy, bug fixes with a passing new test and no new permission, and speed fixes that meet the budgets.
4. **Who pays for users' AI?** Recommendation: a local model by default, and users can link their own Claude, Gemini or OpenAI account. Whether Zenith also sells AI credit is a business decision for later.
5. **Reports and usage numbers.** Recommendation: off until the user says yes, with a preview of what is sent.
6. **When the code goes public, and under which licence.** Open for you; it only needs deciding before the first public push.
7. **Pricing, checkout, tax, refunds, revenue split and payouts.** Open for you. Recommendation on timing only: decide before Phase 5, after a talk with an Australian accountant; none of Phases 0 to 4 depends on it.
8. **Phone app name.** Recommendation: keep `app.forge.phone` working through Phase 3, then ship a Zenith-named app that takes over the pairing.
