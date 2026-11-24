# Zenith plan C: Everywhere

date: 2026-11-24 · for: Emerson · Relay task 1394 · planner C

Measured means I ran the command on the laptop on 2026-11-24. Estimated or reasoned means I did not.

## 1. In plain words

- Zenith is a small helper that lives on each of your devices. The window is one way in; the phone, the browser, the keyboard and your other PCs are others.
- Your typing help, AI, backgrounds, projects and jobs follow you to every device, even when no Zenith window is open.
- It is the last thing you need to install: new abilities arrive as modules that sit on one small, stable core.
- It gets better in three rings: it learns your habits on your devices, it turns what you ask for into updates, and the community remixes and improves modules.
- Each change ships in stages and can be undone. Nothing it learns leaves your devices unless you send it.
- Forge goes inside Zenith: its apps keep running there, and Forge stops being a separate product once Zenith works on your laptop and phone.

## 2. How Zenith improves itself

What "the last program" means in practice: no program lasts forever, but a contract can. The Unix system calls and the web have outlived thousands of programs because their core changed slowly and everything on top changed fast. Zenith copies that. A small core with a versioned contract changes rarely. Everything people see (views, backgrounds, typing helpers, workers) is a replaceable module. "Constantly changing" then means modules change daily while the core changes about every quarter.

For ordinary people (not just Emerson) that means:

- They install once. They need no account for local use, and they pair a phone by scanning a QR code.
- It runs on the hardware they already have: a 4 GB Windows laptop, a budget Android phone.
- Their data stays as plain files plus one SQLite file per device, and it can all be exported. If Zenith dies, their things survive.
- It works offline. Large text, a screen reader and spelling in their own language are core features, not extras.

AI does not only build Zenith; it defines it and keeps shaping it after launch. AI sessions read the wish queue and friction counts, propose new modules and redesigns, and critique each other's work, while a person decides what ships.

### The three rings

1. Personal ring (on the device, day one). This is Habit Net's model carried over. Each helper is a "head" with Off / Suggest / Act. It is scored against a simple baseline. Every action records an Undo, and it never deletes, sends or buys (all of this exists today in `apps/habitnet`, measured from its README). Zenith runs the heads for every face, not just the hub: layout, shortcuts, next project, typing.
2. Maker ring (Emerson plus AI sessions, day one through Relay). Signals go into a local wish queue. Emerson picks from it, Relay runs an AI session, and the change goes through the gates below to his devices first. Three kinds of signal feed the queue:
    - An "I wish Zenith could..." box on every face: the window, the phone, the hotkey popup.
    - Friction counters: leaving a view within 3 seconds, a search with no result, an error page, an undo straight after an automatic action.
    - Crash and rollback counts per module version.
3. Community ring (later, Phase 5). People remix a module, send an improvement upstream or publish a fork. If a user opts in, a module's page shows counted wishes and friction for that module ("12 people looked for export to PDF here"). Makers then improve what people actually ask for.

### Safety gates (every ring, every update)

- Capability diff. A version that asks for more (a new network host, file access, a job runner) needs a person to approve it, and the user sees the change before updating.
- Automatic checks:
    - Tests and a headless screenshot in light and dark.
    - A dead-end sweep: every address in the module opens and has a way back.
    - The cheap-laptop budget (see section 3).
- Rings of devices. An update reaches the maker's own devices first for 48 hours, then opt-in "living" users, then a growing share of everyone. Crash and rollback counts above a threshold stop the rollout and roll devices back.
- Code and data roll back together. A module's data is snapshotted before each update.
- AI sessions never ship to users directly. Only a release signed with a key held by a person (Emerson) goes out.
- Learned behaviour stays local. Shared counts are opt-in. A count is only shown once enough different people reported it, and the person sees exactly what is sent before it goes.

Day one runs the personal ring (the Habit Net heads, ported) and the maker ring (wish box plus the existing Relay). Rings of devices and rollback come in Phase 4; the community ring and shared counts come in Phase 5.

This differs from the 2026-11-22 plan, which treats improvement as the community remix loop alone. Without users there is no community, so the first two rings must work before the third means anything.

## 3. Architecture and stack

Shape: one core per device, many faces, and jobs that move between devices.

- The core (`zenith daemon`) is one small native process per device. It holds:
    - the person's store (SQLite) and device-to-device sync;
    - the capability broker for modules and the AI broker (keys stay in the OS keyring);
    - the job router and a process supervisor for workers.
    It serves the UI to local faces over a loopback socket. It runs headless on the XPS and Halo with no window.
- Faces are all web UI, served by the core:
    - the desktop window: a thin Tauri 2 wrapper for the window, tray, global hotkey and updater;
    - the phone: the existing no-Gradle WebView APK, extended;
    - any browser tab;
    - the openzenith.app web pages;
    - the wallpaper: the existing GNOME extension in `desktop/gnome-extension` and the phone theme in `phone/theme`.
- Words engine: a Rust crate (spelling, personal pairs, the small Habit Net nets). The same crate compiles to WASM for browsers and the window, and to a native library for the Linux input method, the Android keyboard and later Windows.
- Workers are processes declared by manifest: WASM, Python through uv, or native. They run under an OS sandbox (bwrap on Linux) and only when a job needs them. Forge apps run as workers through a bridge (section 7).

### Why this stack, against this laptop

- Rust for the core and the words engine.
    - It is already installed system-wide: rustc 1.99.0 from pacman (measured), with no `~/.cargo` or `~/.rustup` yet.
    - One crate reaches every face, including keyboards and input methods, where a JS engine is not available.
    - A single static binary fits a cheap laptop. Its idle memory is estimated in the tens of MB; Phase 0 measures it.
    - Go is the honest alternative: faster builds, easy cross-compiles. But it would add a toolchain and gives a weaker path into Android and Windows input methods. The Phase 0 spike decides.
- Web for every face, because it is the only UI technology the phone, the browser add-on, the website and the window all share. Habit Net's typing help already runs this way: `shared/forge_spell.js`, 1,642 lines, checked in headless Firefox and Chrome (measured from `apps/habitnet/WIP.md`).
    - Plain ES modules and web components, with no UI framework, so nothing locks in.
- Tauri only as a wrapper, because the UI does not depend on it. If Tauri disappoints, the same UI runs in a GTK WebKit window (as Forge does today) or in a browser tab.
    - On Linux it uses WebKitGTK. webkit2gtk-4.1 2.54.1 is installed (measured), and it is the engine Forge's 34 live scenes already run in on this Iris Xe.
- Python stays where it earns its place: dev tools (stdlib only) and heavy workers (media, training, Blender). No Python process runs at idle.

### Cheap-laptop budgets (targets, to be measured from Phase 1)

| Item | Forge today (measured 2026-11-24) | Zenith target |
|---|---|---|
| Backend processes at idle | 13 uvicorn processes, 993 MiB RSS together | one core, under 50 MB, no Python |
| Window web process | largest WebKit web process 1,247 MiB (which page it holds was not checked) | under 350 MB with a film backdrop |
| App venvs | 8.8 GB across `apps/*/.venv` | shared uv cache, workers on demand |
| Cold start to usable | not measured | under 1.5 s on this laptop |

A "cheap profile" check runs every face under `systemd-run --user -p MemoryMax=4G -p AllowedCPUs=0-1`. It records memory, CPU and start time, and a regression fails the build.

### Extension model

A module is one folder holding a `zenith.json` manifest. It declares:

- its kind: view, widget, backdrop, theme, words helper, answer provider, or worker;
- the faces it supports: window, phone, web, headless;
- its capabilities: own storage, picked files, network hosts, AI, jobs;
- the needs of any job: GPU, RAM, a long run.

Views run in opaque-origin sandboxed frames and talk only through the SDK. The core places each module on the faces it fits and sends each job to a paired device that meets its needs: a render goes to the Halo's RTX 3060 and a phone request runs on the laptop. Adding a module stays one folder plus a catalogue entry, and the shell never names a module.

### Data layout

- `~/.config/zenith/` holds settings and pairings. `~/.local/share/zenith/` holds the store (one SQLite file), the module folders and the per-module sandboxes.
- The person's files stay where they are. Zenith indexes them.
- Each device writes its own append-only change log, and paired devices replicate each other's logs. A plain value is last-writer-wins by hybrid logical clock; lists merge as sets. (Reasoned, not built.)
- Large files are not copied everywhere. The index syncs, and a file is fetched from the device that has it, the way the phone hub's `files.json` works today. This matters with 32 GB free on the laptop (measured).
- Sync runs over the LAN and Tailscale at first (a Tailscale service is running, measured). An encrypted relay on openzenith.app is a later cost decision.

### Install size and build cost (estimated unless marked)

- Desktop install: about 15 to 30 MB with the core and one default film. The six current films are 17 MB together (measured).
- The Rust crates cache: about 0.5 to 1 GB.
- A Tauri workspace target directory: about 2 to 5 GB in debug. Use one shared target directory, with a hard cap of 8 GB checked by `zx`.
- Android: the existing kit is 8.8 GB (measured) and has no NDK. The NDK adds an estimated 2 to 3 GB, needed only from Phase 3.
- Windows and Mac builds run as jobs on the Windows PCs and on CI, so the laptop never holds those toolchains.

## 4. Shell, navigation and look

Forge's pains, measured or from his asks:

- `hub/index.html` is 13,033 lines (measured).
- Settings are buried.
- Suites add a second rail inside the hub, and app tabs add a third.
- There are dead ends.

The rules below fix them:

- One frame. The window has one slim place list (Home, Projects, Make, Library, Market, Settings) and one top bar: back, where you are, the module's page tabs, and Search/Ask. A module cannot draw its own navigation; it declares its pages and the shell shows them. The phone shows the same places as bottom tabs.
- Everything has an address (`zenith://projects/novel/chapter-3`). Back, links from the phone, AI answers and notifications all open the same place on any face. A dead-end sweep in CI opens every address, in both modes, and fails on an error page or a view with no way back.
- One search and ask bar everywhere: in the window, on the phone and in a system-wide hotkey popup (Forge's `apps/habitnet/chat_popup.py` is the seed). It finds modules, places, projects, single settings and Market items, and it can ask the AI.
    - The hotkey is configurable. GNOME already uses Super+Space to switch input sources.
- Settings: one typed registry, searchable by any word, plus a gear on every module header that opens the same registry filtered to that module. There are no hidden settings tabs and no Simple/Advanced switch.
- Home is "now and next" across devices: what you were doing on any device, jobs running on other PCs, and at most three suggestions with reasons. It fits on one screen at 1536×864 with no scrolling.

The look:

- Living backgrounds are a module kind ("backdrop"). The same scene can be the window background, the desktop wallpaper and the phone background.
    - Forge's 34 scenes and 7 companions run in a sandboxed frame with a `ForgeLive` shim, as the earlier plan worked out.
    - A device on battery plays the prerendered film (Forge's battery rule, kept), and live scenes run when it is plugged in.
- Light and dark come from design tokens kept as data: one JSON file per theme with both modes, generated into CSS variables. Each backdrop declares its mode or gets a scrim. A sweep over every scene and theme in both modes measures text contrast on real screenshots, and anything under WCAG AA fails.

## 5. Benefits outside the Zenith window

This is the heart of plan C. The words engine and the AI broker reach the person wherever they type.

| Where | How | State today (measured from Habit Net docs) | Zenith phase |
|---|---|---|---|
| Websites in Firefox and Chrome | browser add-on on the words engine (WASM) | built and checked headless (22 Firefox checks, 47 Chrome checks); not installed in his real profiles | 3 (port to the crate) |
| Linux apps, terminals, GTK, Qt, Electron | IBus input method engine calling the words crate | not covered; needs root install and his choice of input source | 3 |
| Android, every app | an Android keyboard (InputMethodService) in the phone APK | phone typing examples collected, no keyboard | 3 |
| Windows | browser add-on first; a TSF text service later | none | 6 |
| Any device, any app | hotkey popup: rewrite, explain or answer about the selected text (copies only on a key press) | Habit Net chat popup in Forge | 1 (Linux), 2 (phone share sheet) |

- The session running today is GNOME (gnome-shell measured), and IBus is GNOME's own input method system, so a Linux engine fits without new daemons. On Hyprland, the same engine runs through ibus-daemon.
- Fast fixes come from the dictionary, the personal pairs and the tiny nets. Habit Net's net file `model.npz` is 157 KB (measured), small enough for any phone.
- The neural speller (SmolLM2-360M with a LoRA, task 1379) stays a "suggest, never fix" helper that runs as a job on a plugged-in device. It is not part of the keyboard.
- The port is proven with a sweep. The Rust crate must give the same output as `forge_spell.js` on the same 991,043-word corpus Habit Net used, plus the existing Node tests used as fixtures.
- AI: one broker for every face. The phone's Ask, the popup, the window and modules all use it, and keys never reach a module.
- Other PCs: Petal's model (pair with one press on each side, then the PC takes jobs) becomes the core's device mesh. Every device runs `zenith daemon`, and jobs go where their needs fit. Relay's WhatsApp reach stays in Forge until Phase 5, then becomes one more face if he still wants it.

## 6. Community, remixing and marketplace

- One unit, the module folder. Remix copies it with lineage (parent and version, contributors). The remix gets its own sandbox storage and can import a copy of the parent's data if the person chooses.
- Studio is a Make place in the window. It has a live preview, plus an AI co-builder confined to the module folder, with no shell and only verified file tools.
- Sending an improvement upstream packages a diff with its checks and screenshots. If the maker accepts it, the remixer is credited.
- Review pipeline before anything reaches other people:
    - Automated: a manifest and capability diff, a sandboxed run with canary files and a network sinkhole, screenshots in light and dark, the cheap-laptop budget, a secret scan and licence checks.
    - Advisory AI review, read-only.
    - Human sign-off and signing.
    - The same rings of devices as section 2.
    - A signed revocation list can pull a module from every device.
- Faces matter for creators: a module that declares phone and web works on every device the day it ships, and that reach is the pitch to makers.
- Open for Emerson, not picked here:
    - prices and free versus paid tiers;
    - payment and checkout provider;
    - the core code licence and the module licence options;
    - creator revenue share and payouts;
    - refunds;
    - code signing spend.

## 7. Keeping Forge's good parts and migrating his things

### Does Zenith take in Forge?

Recommendation: yes. Zenith takes Forge in, and Forge stops being a separate product. Two products would split a solo developer's time and confuse buyers about which one to get.

- In the meantime, the Forge bridge runs every Forge app (Relay, Habit Net, Petal and the rest) as a worker inside Zenith, with its data left where it is. Forge itself keeps running beside Zenith.
- Forge public releases carry on, fixes only from Phase 2, until Zenith passes Phase 2 (laptop and phone) with every app he uses daily working through the bridge.
- Then Forge releases stop. The last Forge release stays downloadable, and its page points people to Zenith and the importer.

Keep these ideas:

- apps are discovered, not declared;
- registries as data;
- Habit Net's head model with Undo;
- the battery rule for films;
- Petal pairing;
- the phone hub's scoped login;
- `forge_ax.py` as the agent entry;
- the `forge-framed@` rule that hides an app's own header inside a suite.

Migration is read-only on Forge, and Forge keeps running beside Zenith for as long as he wants.

- `zenith import --from-forge --dry-run` lists every item it would bring and changes nothing. The proof is a checksum of every file under `~/.config/forge` and `~/.local/share/forge` before and after the run, all equal.
- What it brings, as copies (counts measured 2026-11-24):
    - 127 settings keys, with unknown keys kept as they are;
    - wallpapers and favourites;
    - 50 themes;
    - 34 scenes and 7 companions;
    - the films;
    - desktop widget layouts;
    - disk rules, including the failing-drive read-only rule;
    - phone pairing and the APK signing key reference (the key itself stays where it is);
    - Petal pairings;
    - Habit Net's learned data (personal pairs, net file, history), with his consent shown item by item.
- Projects are registered where they live (NovelMakerData, MediaForgeData, anime-codec-lab and the rest). Nothing is moved.
- Forge bridge: any unported Forge app runs as a worker and shows in a Zenith place with its own header hidden. Its data stays in `~/.local/share/forge`.

Port first: Notes, Files, Music, Ask, and Habit Net's heads. Everything else stays bridged until its users ask for a native module (the maker ring decides the order).

## 8. Phases

Lengths are estimates for AI-run sessions.

| Phase | Length | Delivers | Proven done when |
|---|---|---|---|
| 0 Groundwork | 1 week | docs, index, `zx` CLI, tokens, manifest draft, Forge inventory, cheap-laptop harness, stack spike | exit gate in section 9 |
| 1 Core and window | 3 weeks | `zenith daemon`, the window face, places, search and ask, settings registry, backdrops with all 34 scenes, the importer dry-run, the bridge | the cheap profile meets the budgets; a dead-end sweep and screenshots pass in both modes; the dry-run checksums are equal |
| 2 Second device | 3 weeks | phone face, headless core on the XPS and Halo, QR pairing, sync of settings, look and the project index, job routing | changing the look on the laptop changes the phone; a render sent from the phone runs on the Halo; a sweep of offline-edit conflict cases loses nothing |
| 3 Words everywhere | 4 weeks | the words crate, the add-on on it, the IBus engine, the Android keyboard | the 991k-word corpus gives the same output as `forge_spell.js`; headless checks pass per face; Emerson confirms on his own phone and desktop |
| 4 Modules and maker ring | 4 weeks | SDK, sandbox, workers, wish queue to Relay to gates to rings, rollback | planted bad modules are refused; a wish typed on the phone ships as an update on his devices and a forced crash rolls back code and data |
| 5 Community | 6 weeks | catalogue on openzenith.app, remix, upstream proposals, review pipeline, opt-in shared counts, revocation | planted malicious packages are all caught; an outside tester remixes a module and its upstream proposal is accepted |
| 6 Commercial and more systems | after his decisions | checkout, licences, Windows signing and TSF typing, macOS | a real test purchase and refund in sandbox mode; clean signed installs |

## 9. Phase 0 under this plan

Another session is setting up `~/Zenith` today (it did not exist when I checked), so compare these with what it has rather than duplicate them. Phase 0 builds the parts that stay true whichever plan wins, and runs one throwaway spike to decide the stack.

Deliverables:

1. `AGENTS.md` (120 lines at most) as the one set of rules for every model, with three-line `CLAUDE.md`, `GEMINI.md` and `CODEX.md` files that point to it, and a `README.md` front door of 150 lines at most.
2. Index rules: every folder has a `README.md` of 60 lines at most with five headings (what it owns, entry points, key files, checks, what it must not import). `zx index` writes `INDEX.md` and `zenith.index.json`, and a freshness test fails when either is stale or a README is missing.
3. The `zx` agent CLI, Python stdlib only, with these commands:
    - `map`
    - `show`
    - `check` (which checkers to run per language comes from a `checks.json` registry)
    - `new` (scaffolds a module, theme or backdrop: one folder plus one entry)
    - `status`
4. `docs/STATUS.json` as the one status file, with "verified" and "reasoned" kept apart. `docs/decisions/` holds ADRs marked "proposed", each with a "revisit when" line.
5. Design tokens as data. A JSON schema for a theme in light and dark, a generator to CSS variables, a showcase page, and a contrast check on headless screenshots.
6. Manifest draft (`schema: 0`, documented as "will change") with three examples: a view, a backdrop and a worker.
7. Forge inventory: a read-only stdlib script that writes a JSON list of everything a migration would bring, run once on his real folders.
8. The cheap-laptop harness: the systemd-run profile plus a measuring script for memory, CPU and start time.
9. The stack spike in `spikes/`, marked disposable:
    - a Rust core that serves a page, writes SQLite and holds one websocket;
    - a Tauri window showing it;
    - optionally the same core in Go.
    The numbers to record: clean build time, target directory size, binary size, idle memory and window memory under the cheap profile. They go into a docs library note.

Exit gate (all checked, not assumed):

- `zx check` passes. The freshness test is shown failing when a README is removed, then passing again.
- Token screenshots in light and dark at 1536×864 pass the contrast check.
- The inventory runs, and every file under the Forge folders has the same checksum after the run as before.
- The spike numbers are written down, and the stack ADR is decided from them.
- Navigation test: fresh Claude, Gemini and Codex sessions, given only `AGENTS.md`, each find where to add a theme and where status lives in 10 tool calls or fewer.
- No product code imports anything from `spikes/`.

## 10. Stack-neutral groundwork

These Phase 0 pieces are stack-neutral and serve any plan, including a desktop-only Tauri plan or a Python plan:

- `AGENTS.md` and its pointers, the README contract, and `zx index` with its freshness test;
- the `zx` CLI (stdlib Python; it calls whatever checkers `checks.json` lists);
- `docs/STATUS.json` and the ADR format;
- design tokens as JSON with both modes, the CSS generator and the contrast-check harness;
- the Forge inventory and its checksum proof;
- the cheap-laptop harness;
- the 991k-word spelling corpus and the `forge_spell.js` outputs used as an oracle for any port.

These are plan-C-specific:

- the `faces` and `jobs` fields in the manifest draft;
- the per-device change-log sync idea;
- the words crate;
- the spike itself, which exists to choose the stack.

The manifest draft is mostly neutral (id, kind, capabilities), but its `faces` and `jobs` fields are plan C's.

## 11. Risks, costs and what would make this plan fail

- Scope. "Everything, everywhere, for everyone" can finish nothing. The answer is phases that each end in something he uses daily, and porting only what the wish queue asks for.
- Input methods are hard and differ per system: IBus, Android, and Windows TSF (the hardest, so it is last). Each needs a real-device check by Emerson, and a bad keyboard is worse than none, so every engine starts in suggest-only.
- Sync can lose data. It needs a conflict sweep in tests, plus a pre-sync snapshot on each device, before it carries anything he cares about.
- Running other people's code on every device multiplies the security surface. The sandbox must be proven on WebKitGTK, WebView2 and Android WebView separately.
- Rust compile times slow AI sessions. To soften this, keep the core thin and stable, and keep fast-changing work in web modules and Python workers, which need no rebuild.
- Disk: 32 GB free (measured), with Rust targets and later the NDK on top. The `zx` size cap and one shared target directory cover this.
- The phone face depends on his one Android phone and the hand-built APK pipeline. A Play Store release is outside this plan.
- Shared counts touch privacy law. They stay opt-in, show what is sent, and count only above a minimum number of people.
- It fails if Phase 2 does not feel like magic. If the second device adds friction, plan C collapses into a desktop app with extras. It also fails if the core contract churns, because "last program" depends on modules from year one still running.

## 12. Open decisions for Emerson

1. Core language: Rust or Go. Recommendation: Rust, confirmed or overturned by the Phase 0 spike numbers.
2. Which second face comes first: the phone or the browser add-on. Recommendation: the phone (Phase 2), since it proves "everywhere" and the add-on already works.
3. Sync path: LAN and Tailscale only, or also an encrypted relay on openzenith.app. Recommendation: LAN and Tailscale first; a relay later, once its running cost is known.
4. Sharing counts with the community: off by default, or on. Recommendation: off by default, opt-in per module, always showing what is sent.
5. Linux typing: an IBus engine or fcitx5. Recommendation: IBus, because GNOME uses it natively.
6. Forge after Phase 2: feature-frozen (fixes only) or still growing. Recommendation: fixes only, so effort moves to Zenith.
7. Relay over WhatsApp: keep it in Forge or make it a Zenith face. Recommendation: keep it in Forge until Phase 5.
8. Payment, checkout, licences, revenue share and payouts: open, and this plan does not pick. Recommendation: get one Australian accountant and lawyer check before Phase 6 and decide then. Nothing before Phase 6 depends on these choices.
