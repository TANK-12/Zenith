# Zenith Vision: Calm Daily Command Bench

date: 2026-11-28 · pick for Zenith's shape (Emerson gave free rein, Relay task 1615)

## The problem we are fixing
Phases 0 to 2 built a rock-solid engine: a tiny Rust core (`zenithd`), OKLCH themes and alien looks, one-move undo, behaviour sign-in, health checks with automatic rollback, and a Forge bridge. Yet when you open Zenith, Home feels nearly empty — a bare greeting, a quiet list, and plumbing dialogs. A computer should feel worth opening the second it appears.

## The pick: Calm Daily Command Bench
Zenith is **one calm, fast, offline-first personal workbench** where your whole day lives on seven clear rail places — big readable text, generous spacing, zero visual noise, and helpful floating hover tips on every button so nothing is ever mysterious.

- **One living Home screen (`zenith://home`):** A live clock and date, big quick-launch cards for every built-in app with real live counts, a one-line quick capture box (add a task or jot a Studio note straight from Home), your top Today tasks with a one-click Focus timer, and a live Machine Pulse card — while keeping Running Forge apps, Quick places (Scrimmage, Changes, Mods & SEED, Recovery) and Recent wishes right below.
- **Built-in daily apps that work immediately offline:**
  - **Today (`zenith://projects`):** Daily tasks in calm priority lanes (`Today`, `Next`, `Someday`), a tactile Focus Timer with circular progress ring and optional sound chime (respecting Zenith's Sound setting), and a 7-day Habits tracker with streaks — all saved as plain JSON in `zenithd` with one-move undo.
  - **Toolbox (`zenith://library`):** Instant offline Utilities (maths & unit converter, OKLCH/Hex colour & WCAG contrast lab, text/JSON/Base64/URL/SHA-256/UUID/timestamp bench), a searchable Snippets & Bookmarks shelf with one-click copy and undo, and a live Rust Machine Pulse monitor (CPU, memory, disk, battery, uptime and `zenithd` footprint) with zero background Python daemons.
  - **Studio (`zenith://make`):** Plain Markdown writing with live preview and pure-Rust PDF export, PDF tools, and vector Canvas.
  - **Media (`zenith://music`):** Local music player, Web Audio visualiser, local video player, and distraction-free reader & gallery.
  - **Apps (`zenith://apps`):** Zenith's consolidated app suite above the read-only Forge bridge (all 143 Forge apps untouched).
  - **Settings (`zenith://settings`):** Every look, arrangement, sound, reach, sign-in, history and safety control in one undoable place.
- **Effortless to read and discover:** Large, high-contrast typography (`Adwaita Sans`, tabular numerals for clocks and meters) and two-line floating hover help (`data-tip` + `data-tip-detail`) explaining every app card, control and shortcut in plain English.
- **Fast and honest by construction:** Everything runs in one Rust core (`~3–4 MiB` PSS) and plain web modules with zero framework bloat, zero cloud lock-in, and one-move undo.

## Where it grows next
1. **Live AI & Voice inside the bench:** Add the Assistant place (local/cloud chat + on-demand CPU voice) and wire `Change this` wishes directly to the gated change pipeline.
2. **Halo pairing & sync:** Sync Today tasks, habits, snippets, Studio notes and settings seamlessly across laptop and Halo.
3. **Lab & Play:** Drop Silicon Lab Pro into the Lab slot and build the Play launcher shelf.

*(Three alternative directions are saved beside this pick in `docs/PLANS/2026-11-28-zenith-vision-runner-ups.md`.)*
