# zenith-shell

Zenith's shell face: zenith-ui's rail, header, panes and drawers, with
everything kept by zenithd. Served by zenithd at /ui/zenith-shell/. Phase 1,
slices 2 and 3 (tasks 1394, 1435). Design brief: `DESIGN.md` (Gemini).

## What it owns

- `index.html`: the shell page (one pane, both drawers, one audio player).
- The places it has built, the only ones in its rail: Home, Apps, Music and
  Settings. Others reached by search say plainly they are not built yet.
- Apps: Forge's apps through zenithd's bridge. A running one opens in the pane
  in a sandboxed frame that speaks Forge's frame contract (ready, theme,
  painted, close; only the frame's own window and origin are heard); a stopped
  one gets Start (tooltip Start in Forge), which asks Forge to open it. A framed
  app's strip keeps the shared `tune` button after its three actions.
- Home: Running apps (up to eight), then Quick places over Recent wishes, in the
  same order for the eye and for Tab at every width.
- Music: the tracks zenithd lists, one player, paused as soon as Sound is turned
  below Full (zenithd refuses to serve music then too; a track picked in Ask
  then says so instead of trying). Titles lose a leading track number and a
  downloader's trailing id.
- The wiring: the settings registry comes from zenithd's version in use; each
  settings change is one change in zenithd, undone by Ctrl+Z or the quiet line;
  search and ask go through zenithd; Change this saves wishes into zenithd. A
  pane's settings button opens the right drawer: that place's own settings
  (Music: folders), then Sound, Look and Shell.
- Layout: one 84rem page and one column grid (24rem columns, at most 30rem each
  below three) for Home, Apps, Music and Settings. The left drawer lists the
  sections the page shows now, filters included.
- `src/settings.json`: the settings the shell owns (music.folders).

## Public entry points

- `src/app.js`: the page's module; `?place=music` opens a place first,
  `?app=calendar` opens a running Forge app.
- `src/api.js`: `Core` (session token, get, post, plain errors).
- `src/logic/sync.js`, `src/logic/frame.js`: pure helpers (tested in node),
  among them `balanceGroups` (Settings stacks) and `appMonogram` (app tiles).

## Key files

- `src/places.js` (Home, Settings), `src/apps.js`, `src/music.js`.
- `src/shell.css`: layout only; every colour and size is a zenith-ui token.

## Tests & checks

- `node --test` here: search (showcase settings left out), greetings, wishes,
  the settings filter, value sync, the API client, the frame contract, app
  sorting, filters and monograms, track titles, the Settings stacks and weights.
- Round 3 measured 1536/1400/1280/768/1920 wide, one pane, drawers closed
  (DESIGN.md section 10); open drawers and race fixes are reasoned only.
- Screens: headless Chrome shots of /ui/zenith-shell/?place= or ?app= with
  zenithd up; `?app=NAME --dom` reads data-frame (painted: the theme took).

## Boundaries

- Uses zenith-ui only, by relative imports; talks to zenithd over HTTP.
- No localStorage for anything that matters: zenithd keeps it all.
- Never starts a Forge app itself.
