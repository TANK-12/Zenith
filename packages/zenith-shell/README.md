# zenith-shell

Zenith's shell face: zenith-ui's rail, header, panes and drawers, with
everything kept by zenithd. Served by zenithd at /ui/zenith-shell/.
Phase 1, slices 2 and 3 (tasks 1394, 1435). Design brief: `DESIGN.md` (Gemini).

## What it owns
- `index.html`: the shell page (one pane, both drawers, one audio player).
- The places it has built, the only ones in its rail: Home, Apps, Music and
  Settings. Others reached by search say plainly they are not built yet.
- Apps: Forge's apps through zenithd's bridge. A running one opens in the
  pane in a sandboxed frame that speaks Forge's frame contract (ready, theme,
  painted, close; only the frame's own window and origin are heard); a
  stopped one gets Start in Forge, which asks Forge to open it.
- Music: the tracks zenithd lists, one player, paused as soon as Sound is
  turned below Full (zenithd refuses to serve music then too).
- The wiring: the settings registry comes from zenithd's version in use;
  each settings change is one change in zenithd, undone by Ctrl+Z, the quiet
  line or the strip's labelled Undo; search and ask go through zenithd;
  Change this saves wishes into zenithd.
- `src/settings.json`: the settings the shell owns (music.folders).

## Public entry points
- `src/app.js`: the page's module; `?place=music` opens a place first,
  `?app=calendar` opens a running Forge app.
- `src/api.js`: `Core` (session token, get, post, plain errors).
- `src/logic/sync.js`, `src/logic/frame.js`: pure helpers (tested in node).

## Key files
- `src/places.js` (Home, Settings), `src/apps.js`, `src/music.js`.
- `src/shell.css`: layout only; every colour and size is a zenith-ui token.

## Tests & checks
- `node --test` here: search mapping, greetings, wishes, the settings
  filter, value sync, the API client, the frame contract (origins, messages,
  the theme from tokens), app sorting and filtering.
- Screens: run zenithd, then headless Chrome shots of /ui/zenith-shell/
  with ?place= or ?app=; the frame check loads ?app=NAME --dom and reads
  data-frame (painted means the app took Zenith's theme).

## Boundaries
- Uses zenith-ui only, by relative imports; talks to zenithd over HTTP.
- No localStorage for anything that matters: zenithd keeps it all.
- Never starts a Forge app itself. Not built yet: the window host.
