# zenith-shell design brief (Gemini)

date: 2026-11-24 · for: whoever builds or reviews the shell face

Written by Gemini 4 Neon (the visual designer on Zenith's panel) from
`../zenith-ui/DESIGN.md`, the creed, the Phase 1 plan and the Phase 0
screenshots; Opus builds it and checks it. Kept as Gemini wrote it, below the
line. Where the build differs, it says so here.

## Where the build differs (Opus, task 1394)

- Ask and search: Phase 0's inline ask box in the header stays (the panel scored
  it); its results come from zenithd, grouped by source, with an "Ask Zenith"
  row that records the question. The separate palette dialog is not built.
- Apps: Phase 1 shows Forge apps and opens running ones; starting a stopped app
  is left to Forge itself ("Start in Forge"), so Zenith never runs a second
  launcher beside his Forge (plan critic, finding 3).
- Wishes are never deleted (creed 1 and 7): "Delete" becomes "Withdraw", which
  can be put back.
- Recovery rolls back or forward one step; "Restore" on older rows is not
  offered because the undo store moves one step at a time.
- Quick places on Home list only places that are built.
- Built so far: Home, Settings, Change this, ask and search, Recovery. Music,
  Apps and the now-playing control come in the next slices.

---

# Zenith Phase 1 — Shell Face Design Specification

## Shared Phase 1 pieces

Every screen lives inside `<z-pane>` (`36px` strip, `24px` reading axis, `480px`
row cap, `1024px` content cap) and inherits `--z-*` tokens and radii so Light,
Dark, Tint, and Zenith's four looks (Abyss, Corona, Hive, Nacre) work without
per-screen overrides.

- **Rail (`places.json`)**: Phase 1 lists working places only: `Home`, `Apps`,
  `Music`, `Settings`. Unbuilt places remain `status: "planned"` and stay out of
  the rail.
- **Dialog (`<z-dialog>`)**: `surface` fill, `1px border`, `--z-radius-l`
  (`14px`), `shadow-2`, `--z-scrim` backdrop, `role="dialog"`,
  `aria-modal="true"`, inert background, focus trap. Closes on `Esc` or scrim
  click and returns focus to its trigger.
- **Filter bar**: `352px` wide (full width below `480px`), `32px` tall like the
  header's Ask, `1px` `--z-edge` on `surface-2` (`border-strong` on hover;
  `focus`: `3px` `--z-focus` ring), `--z-radius-s` (`8px`), `14px` `ink` input,
  `14px` leading search icon (`ink-2`), trailing `28px` clear button when
  non-empty (round 4, 2026-11-25; `packages/zenith-ui/DESIGN.md` section 11).
- **List row**: `36px` (one line) or `44px` (two lines) tall, `surface-2` hover
  pill bleeding `12px` left/right into the `24px` axis, `accent-soft` fill +
  `3px` left `accent` bar (inset `8px` top/bottom) when selected (`ink` text
  only).

---

## 1. Home (`zenith://home`)

- **Layout and sizes**: Default single pane, both drawers closed. `24px` top
  padding. Greeting block (`68ch` max), then `24px` gap to a responsive grid
  (`repeat(auto-fit, minmax(320px, 480px))`, `32px` column gap, `24px` row gap;
  single column below `768px`).
- **Hierarchy**:
  1. **Greeting**: `28/600` (`--z-text-xxl`) `ink`, `4px` above `15px` `ink-2`
     status line.
  2. **Quick places** (`20/600` heading, `12px` below): `2×2` grid of `144×64px`
     cards (`--z-radius-m`, `surface-2`, `1px border`, hover `border-strong`,
     `12px` padding): `20px` icon (`ink-2`) + `15/500` `ink` label for `Apps`,
     `Music`, `Settings`, `Recovery`.
  3. **Running apps** (`20/600` heading): `480px` list of `36px` rows — app name
     (`15/500` `ink`), port (`13px` mono `ink-2`), right-aligned quiet `"Open"`
     button.
  4. **Recent wishes** (`20/600` heading): last three wishes as `44px` rows —
     first line (`15/400` `ink`, truncated) + date and place (`14px` `ink-2`).
  5. **Now playing** (omitted completely when nothing is loaded): `480px` card
     (`10px` radius, `1px border`, `12px` padding) with title (`15/600` `ink`),
     artist (`14px` `ink-2`), `28px` Play/Pause button, quiet `"Open Music"`
     button.
- **Exact copy**:
  - Greeting: `"Good morning"` / `"Good afternoon"` / `"Good evening"`. Subline:
    `"Everything is local and quiet."` (offline:
    `"Offline. Everything local is ready."`).
  - Headings: `"Quick places"`, `"Running apps"`, `"Recent wishes"`,
    `"Now playing"`.
- **Keyboard**: Standard `Tab` order top to bottom; `Enter` opens in focused
  pane; `Ctrl+Enter` opens in second pane when two fit.
- **Empty and error states**:
  - Day-one Running apps: `"No Forge apps running. Open Apps to start one."`
    (`15px` `ink-2`).
  - Day-one Recent wishes:
    `"No wishes yet. Use Change this on any screen to note what you want reshaped."`
    (`15px` `ink-2`).
  - Core unreachable: `1px danger` card (`10px` radius, `16px` padding):
    `"Could not reach Zenith's core. Try again or open Recovery."` with
    `"Try again"` and `"Open Recovery"` buttons.
- **Must not be there**: Badges, unread counts, onboarding checklists, tip
  banners, weather or news widgets, or a music card when silent.

---

## 2. Search and Ask palette (`Ctrl+K`)

- **Layout and sizes**: `<z-dialog>` anchored `88px` from top, `560px` wide
  (`calc(100vw - 32px)` below `600px`), max height `min(70vh, 560px)`.
  - Input bar: `48px` tall, `16px` side padding, bottom `1px border`. `20px`
    search icon (`ink-2`), borderless `16px` `ink` input, `Esc` kbd chip
    (`13px`, `20px` tall).
  - Results scroller: `8px 12px` padding, `40px` bottom scroll mask.
  - Ask footer: pinned below `1px border`, `12px 16px` padding, shown whenever
    query has 3+ characters.
- **Hierarchy**:
  - Groups rendered in `search-sources.json` order: `Places`, `Settings`,
    `Apps`, `Wishes`, `Music`. Group headings `14/600` `ink-2`, `16px` above,
    `4px` below. Max 5 rows per group, followed by `"Show all in <Group>"`
    (`14/500` `accent`) if truncated.
  - Rows (`36px`, `radius 8`, `12px` side padding): `18px` source icon
    (`ink-2`), title (`15/500` `ink`), right metadata (`14px` `ink-2`
    state/group, or `13px` mono `ink-2` `zenith://` address).
  - **Ask vs Search**: Typing filters local registries live. The Ask footer
    separates recording a question from local search: `"Ask Zenith: “<query>”"`
    (`15/500` `ink`), subline
    `"Answering comes later. Save this question and Zenith will keep it for then."`
    (`14px` `ink-2`), and secondary `"Record question"` button.
- **Exact copy**:
  - Placeholder: `"Ask or search places, settings, apps, wishes, music"`.
  - Saved confirmation (quiet line):
    `"Question recorded. Answering comes later."` + `Undo`.
- **Keyboard**: `Ctrl+K` opens and selects existing text; `Up`/`Down` moves
  selection across groups (wrapping); `Enter` opens highlighted result (or
  records question when zero matches); `Shift+Enter` always records as an Ask;
  `Ctrl+Enter` opens result in second pane; `Esc` closes.
- **Empty and error states**:
  - Blank input: shows `Places` (all active places) plus footer hint
    `"Type to search, or write a question to save for later."`
  - No results: `"No matches for “<query>”."` (`15px` `ink-2`, `20px` vertical
    padding), with Ask footer promoted to the selected `Enter` action.
  - Error: `"Search could not reach Zenith's core."` (`danger` glyph + `15px`
    `ink`) + `"Try again"`.
- **Must not be there**: Fake AI replies, typing dots, mic icon (hidden until
  speech works), unlabelled mixed results, or web fallback links.

---

## 3. Change this

- **Where the button lives**: Pinned in the header's right cluster (`32px` tall,
  `12px` side padding, `1px edge`, `8px` radius, `16px` pencil +
  `"Change this"`), collapsing to a `32×32` pencil button only after Ask
  collapses.
- **Layout and sizes**: Centred `<z-dialog>`, `480px` wide (`calc(100vw - 32px)`
  below `512px`), `24px` padding.
- **Hierarchy**:
  1. Title: `18/600` `ink`.
  2. Context line (`4px` below): `14px` `ink-2` focused pane title + `13px` mono
     `ink-2` address.
  3. Textarea (`12px` below): full width, `112px` min height,
     `1px border-strong`, `8px` radius, `12px` padding, `16px` `ink`.
  4. Honest note (`12px` below): `15px` `ink-2`.
  5. Actions (`20px` below, `16px` gap): primary `"Save wish"`, quiet
     `"Cancel"`, and right-aligned quiet `"Past wishes"` disclosure (`<details>`
     below listing recorded wishes with `"Save as file"` plain-text download and
     `"Delete"` danger quiet button with undo).
- **Exact copy**:
  - Title: `"Say how this screen should change"`.
  - Context: `"About <Pane title> · <zenith://address>"`.
  - Placeholder: `"Describe what feels wrong or what you want instead"`.
  - Honest note:
    `"Zenith saves this as a plain file. It cannot build changes yet and will read your wishes when it can."`
  - Quiet line on save: `"Wish saved for <Pane title>."` + `Undo`.
- **Keyboard**: Focus lands in textarea; `Ctrl+Enter` saves; `Esc` closes
  (unsent draft stays in session memory so reopening restores it); `Tab` cycles
  form and disclosure.
- **Empty and error states**: `"Save wish"` is `aria-disabled="true"` when
  blank. Past wishes empty: `"No wishes saved yet."` Save error (inline, `14px`
  `danger`): `"Could not save wish to Zenith's core."` beside `"Save as file"`
  fallback so text is never lost.
- **Must not be there**: Severity/category forms, priority pickers, count badges
  on `"Past wishes"`, or copy implying the change will apply immediately.

---

## 4. Settings place (`zenith://settings`)

- **Layout and sizes**:
  `<z-pane data-title="Settings" data-address="zenith://settings">`.
  - Strip (`36px`): `"Settings"`, own action `"Undo last change"` (`28px`
    button, `aria-disabled="true"` when no prior version), then split action
    (omit gear on Settings itself).
  - Left drawer (`220px`, when open): group jump links from `settings.json`
    (`Look`, `Shell`, `Sound`, etc.), `15px` `ink`, `3px` left bar on active
    group (`aria-current="true"`).
  - Body (`24px` inset, controls capped at `480px`): top row has Filter bar
    (`352px`) and quiet `"Open Recovery"` link (`16px` gap). Groups sit `32px`
    apart (`20/600` heading, `12px` below), settings `16px` apart.
- **Hierarchy & control mapping** (rendered strictly from `settings.json`;
  `when` rules hide inapplicable entries cleanly):
  - `choice`: `14/500` `ink` label above `32px` segmented control
    (`display: wrap` uses 3-up rows).
  - `toggle`: `36px` row, `15/500` `ink` label left, switch right at `480px`,
    `15px` `ink-2` help below.
  - `range`: existing `6px` hue track with guarded bands, `20px` knob, `16px`
    swatch, readout.
  - `planned`: `15/500` `ink` label left, non-interactive **Planned** chip
    (`16px` dotted ring + `14px` `ink-2` `"Planned"`, `999px` radius,
    `1px border`) right, `15px` `ink-2` help below.
- **Exact copy**:
  - Filter placeholder: `"Filter settings"`. Strip tooltip:
    `"Undo last change (Ctrl+Z)"`.
  - Quiet line on edit: `"<Label> set to <Value>."` + `Undo`. On undo:
    `"Restored previous settings."` + `Redo`.
- **Keyboard**: `/` focuses Filter when outside inputs; `Esc` clears filter;
  arrows adjust segmented controls and sliders; `Ctrl+Z` undoes one store
  version.
- **Empty and error states**: Filter empty: `"No settings match “<query>”."` +
  quiet `"Clear filter"`. Save error: quiet line
  `"Could not save <Label>. Previous value kept."` (`danger`) and control
  reverts to the confirmed value.
- **Must not be there**: Save/Apply buttons, disabled controls posing as planned
  features, duplicate settings outside `settings.json`, or unguarded "Reset all"
  buttons.
- **History** (2026-11-25, task 1462): a quiet `History` button (16px clock and
  the word) at the foot of the right Settings drawer, Ask's `Settings history`
  and `/?open=history` open one 560px modal under the Ask box. Head (`History`,
  ×) and foot stay put; between them: the help line, a Defaults card (what
  differs from the defaults now; `Reset to defaults` asks inline, `Keep`
  focused, `Reset` one undoable change), then changes by day (`Today`,
  `Yesterday`, `Mon 23 Nov`): a 3rem time column (14px ink-2, tabular),
  `Label: before → after` (15px ink), who (13px ink-2: You, Ask, A wish, A
  phone, Restore to here, Reset to defaults), and at the end `Restore to here`
  (quiet button) or a `Now` pill; undone rows keep their words in ink-2 with
  `· Undone`. Four parts or more show three and `and N more`. The foot says what
  just happened, with `Undo`; Ctrl+Z works inside. Phone: the button or pill
  goes under the words.
- **Changed from the default**: a 6px ink-2 dot after the label while a value
  differs from its default (zenith-ui DESIGN.md 13), drawer and Settings page
  alike.

---

## 5. Recovery (`/recovery`)

- **Layout and sizes**: Plain HTML rendered by `zenithd`, **zero JavaScript**,
  inline `<style>` only (light default `#fbfdff`/`#141b24`, dark via
  `prefers-color-scheme` `#141a21`/`#e1e5ea`,
  `Adwaita Sans, system-ui, sans-serif`). Single centred column, `680px` max
  width, `48px 24px` padding.
- **Hierarchy**:
  1. Top bar: `"Zenith recovery"` (`28/600`) + `"Return to Zenith"` link (`/`).
  2. Calm intro (`16px`, `1.5` line height) explaining rollback safety.
  3. Optional result banner after POST (`10px` radius, `12px 16px` padding,
     `1px` `ok` or `danger` border).
  4. One card per store unit (`settings`, `wishes`, etc.; `10px` radius,
     `1px border`, `20px` padding, `20px` gap): unit name (`18/600`), current
     version and timestamp (`14px` muted, tabular), POST `<form>` buttons
     (`36px` tall, `8px` radius, `12px` gap) for `"Roll back one step"` and
     `"Roll forward one step"`, plus `<details>` `"Version history"` table
     (`14px`, tabular: version, time, summary, `"Current"` marker with `3px`
     left border, `"Restore"` button on older rows).
- **Exact copy**:
  - Intro:
    `"This page works without scripts so you can always get back to a steady state. Rolling back never deletes anything; every version stays in history."`
  - Post-rollback banner:
    `"<Unit> rolled back to version <N>. You can roll forward again at any time."`
  - Post-rollforward banner: `"<Unit> rolled forward to version <N>."`
- **Keyboard**: Native HTML tab order; `3px` solid `:focus-visible` outline
  (`2px` offset) on every link, summary, and button.
- **Empty and error states**: Single version:
  `"Only the first version exists. Roll back becomes available after a change."`
  Corrupt unit (`1px danger` card):
  `"Could not read <Unit>. Its files were left untouched in <path>."`
- **Must not be there**: JavaScript, external assets, red alarm headers, stack
  traces, or "Erase everything" actions.

---

## 6. Music place (`zenith://music`) and Sound level

- **Layout and sizes**:
  `<z-pane data-title="Music" data-address="zenith://music">`. Left drawer
  (`220px`, when open) lists folders and albums under `music.folders` (replaces
  Phase 0's `planned` `sound.player` entry in `settings.json`). Body (`24px`
  inset, max `680px`):
  1. **Sound level row** (`480px` max): live `sound.level` segmented control
     (`Off` / `Touches` / `Full`, `32px` tall) + `15px` `ink-2` helper line.
  2. **Player card** (`680px` max, `10px` radius, `1px border`, `16px` padding):
     track title (`18/600` `ink`), artist/folder (`14px` `ink-2`), tabular
     elapsed/total (`14px` `ink-2`); calm `32px` bar visualiser (`bg` inset,
     `8px` radius, `accent` bars — **hidden when paused, `sound.level=off`, or
     `look.motion=off`**); `6px` scrub range slider (`16px` knob); transport row
     (`12px` gap): `32px` Previous, primary `36px` Play/Pause, `32px` Next,
     `96px` volume slider.
  3. **Track list** (`24px` below): Filter bar (`352px`) when >12 tracks; `36px`
     rows (`680px` max) with `16px` glyph, title (`15/500` `ink`), artist
     (`14px` `ink-2`), right-aligned tabular duration (`14px` `ink-2`). Active
     track carries `accent-soft` fill + `3px` left `accent` bar.
- **Shell now-playing control**: Lives in the **rail foot**, directly above the
  Sound icon (`40×40` cell in icon rail; `160×44` row showing title and
  Play/Pause in wide rail). **Hidden completely until a track is loaded.**
  Clicking toggles play/pause; clicking the Sound icon opens a `260px` `surface`
  popover (`14px` radius, `shadow-2`) with track title (link to
  `zenith://music`), Previous / Play-Pause / Next (`28px`), scrub bar, and
  `Sound` (`Off` / `Touches` / `Full`).
- **Exact copy**:
  - Sound help: Off -> `"Sound is off. Nothing plays until you choose it."`;
    Touches -> `"Quiet shell sounds, and music when you press play."`; Full ->
    `"All shell sounds, and music when you press play."`
  - Pressing Play while Off (quiet line): `"Sound is off."` + `"Turn sound on"`
    button (sets `Full`, undoable).
  - Switching Sound to Off while playing (quiet line):
    `"Sound off. Playback paused."` + `Undo`.
  - Idle player title: `"Nothing playing"`.
- **Keyboard**: `Space` toggles play/pause when focus is in Music outside
  inputs; `Up`/`Down` and `Enter` pick tracks; `Left`/`Right` seek 5 seconds on
  scrub slider.
- **Empty and error states**: No audio files:
  `"No audio files found in ~/Music."` +
  `"Add audio files there, or pick another folder in Settings."` +
  `"Open folder settings"` button. Bad file: quiet line
  `"Could not play <filename>. Moved to the next track."` (`danger`).
- **Must not be there**: Autoplay, streaming logins, animated rail badges, or
  header media bars that crowd the quiet line.
- **As built, round 5 (2026-11-25)**: the first heading reads `Player` until a
  track plays, then `Now playing`. The Sound notice reads
  `Sound is Off. Music plays only at Full.` (one line at 1536px, reasoned), and
  each disabled track says `Sound is Off — set Sound level to
  Full to play` on
  hover. Track titles show downloader stand-ins as plain punctuation (`？` as
  `?`, `：` as `:`, `｜` as `|`); the filter matches the stored and the shown
  title. The play glyph rests at `ink-2` (0.85), and its triangle's left edge
  sits on the 24px reading axis. From a 50rem page the tracks read down each
  column, so column 2 starts under `Folders`; below 50rem single-column lists
  fill the pane, actions on its right edge. Framed Forge apps (ADR-008) keep
  their own DOM and controls in the iframe and get only Zenith's theme tokens.

---

## 7. Apps place (`zenith://apps`)

- **Layout and sizes**:
  `<z-pane data-title="Apps" data-address="zenith://apps">`.
  - Strip (`36px`): `"Apps"`, `16px` divider, two tabs: `All` and `Running`
    (`2px` `accent` underline on active tab), then split and gear.
  - Controls bar (`24px` below strip, `12px` gap, wraps cleanly): Filter bar
    (`352px`), `List` / `Grid` segmented control (`32px` tall, default `List`),
    and plain tabular summary (`14px` `ink-2`, e.g. `"112 apps · 4 running"`).
  - **List view** (`680px` max): `44px` rows — name (`15/500` `ink`) + one-line
    summary (`14px` `ink-2`, truncated with tooltip) left; status chip (`16px`
    glyph + `14px` word: `Running` in `ok`, `Stopped` in `ink-2`, `Starting` in
    `warn`), running port (`13px` mono `ink-2`), and `"Open"` (quiet) or
    `"Start"` (secondary) button right.
  - **Grid view** (`1024px` max): `repeat(auto-fill, minmax(220px, 1fr))`,
    `12px` gap, `10px` radius `surface` cards (`1px border`, `16px` padding):
    name (`16/600`), 2-line summary (`14px` `ink-2`), status left, action right.
  - **Running app in a pane (`zenith://apps/<id>`)**: `<z-pane>` strip shows app
    name, own actions `"Reload"`, `"Stop app"`, `"Open in browser"` (overflow
    beyond three), then split and gear; full-bleed `<iframe>` (`border: 0`,
    `surface` background) fills the card below the strip hairline.
  - **Stopped app view (`zenith://apps/<id>`)**: `48px` top padding, `480px` max
    on `24px` axis: `Stopped` chip, `20/600` app name, `16px` `ink-2` manifest
    summary, `14px` `ink-2` metadata
    (`"Forge app · port <port> · not running"`), button row (`20px` below,
    `16px` gap): primary `"Start <App>"` and quiet `"Back to Apps"`. While
    starting, chip switches to `Starting` (`warn` clock) and button sets
    `aria-busy="true"` until the port responds.
- **Exact copy**:
  - Tabs: `"All"`, `"Running"`. Filter placeholder:
    `"Filter apps by name or purpose"`.
  - Stop quiet line: `"<App> stopped."` + `"Start again"`.
- **Keyboard**: `/` focuses filter; arrows walk list or grid; `Enter` opens
  running app (or stopped-app pane); `Ctrl+Enter` opens in second pane;
  `Alt+Left` returns to Apps via pane history.
- **Empty and error states**:
  - `Running` tab empty: `"No Forge apps are running."` +
    `"Switch to All to start one."`
  - Filter empty: `"No apps match “<query>”."` + `"Clear filter"`.
  - No manifests: `"No Forge apps found in ~/Forge/apps."`
  - Start failure (`1px danger` card): `"<App> did not start."` + last error
    line + `<details>` `"Show log"` + primary `"Try again"` and quiet
    `"Back to Apps"`.
- **Must not be there**: Unlabelled green/red dots, tab count badges,
  auto-starting stopped apps on boot, or nested app chrome duplicating
  `<z-pane>`'s strip.

---

## Five most important rules for the builder

1. **Keep the Phase 0 grammar exact.** Every screen uses `<z-pane>`, `24px`
   reading axis, `480px` row cap, `3px` top bar for pane focus only, and zero
   badges, counters, or accent text on `accent-soft`.
2. **Stay honest at every edge.** Mark unbuilt features `Planned`
   (non-interactive), never fake AI replies in Ask, never play sound when
   `sound.level` is `off`, and revert any setting whose save fails.
3. **One-move undo and script-free recovery.** Every write (settings, wishes,
   asks) versions through `zenithd`'s store with `Ctrl+Z` + quiet-line `Undo`.
   `/recovery` must work with JavaScript disabled and external assets missing.
4. **Drive every list from its registry.** Places (`places.json`), search groups
   (`search-sources.json`), settings (`settings.json`), and Forge apps
   (`forge_app.json`) render from data — never hardcoded arrays.
5. **Prove contrast and keyboard behaviour across all looks.** Every new screen
   and `<z-dialog>` must pass `tokens.test.mjs` (`4.8:1` text, `3:1` marks) in
   Light, Dark, Tint, and Abyss/Corona/Hive/Nacre, with focus traps and focus
   return verified.

## Open questions for Emerson

1. **Phase 1 rail places:** Should `Projects`, `Make`, and `Library` be marked
   `planned` (out of the rail) until Phase 2 so the rail holds only the four
   working places (`Home`, `Apps`, `Music`, `Settings`), or stay in the rail as
   empty placeholders?
2. **Sound level `Touches` and Music:** Should `Touches` allow manual music
   playback (leaving `Off` as total silence), or should Music require `Full`?
3. **Opening a stopped Forge app:** When you pick a stopped app from `Apps` or
   `Ctrl+K`, do you prefer landing on the calm stopped-app pane with a
   `"Start <App>"` button, or starting the process immediately on click?
