# zenith-shell

Zenith's shell face: zenith-ui's rail, header, panes and drawers, with
everything kept by zenithd. Served by zenithd at /ui/zenith-shell/.
Phase 1, slice 2 (task 1394). Design brief: `DESIGN.md` (Gemini).

## What it owns
- `index.html`: the shell page (one pane, both drawers).
- The places it has built: Home and Settings. Other places say plainly that
  they are not built yet; Recovery links to zenithd's /recovery page.
- The wiring: settings changes go to zenithd as one change each; Ctrl+Z,
  the quiet line's Undo and the Settings strip's undo all use zenithd's undo;
  the header's ask box searches through zenithd and records questions;
  Change this saves wishes into zenithd.

## Public entry points
- `src/app.js`: the page's module; `?place=settings` opens a place first.
- `src/api.js`: `Core` (session token, get, post, plain errors).
- `src/logic/sync.js`: pure helpers between zenithd and zenith-ui.

## Key files
- `src/places.js`: Home, Settings, the not-built page and the
  core-unreachable card.
- `src/shell.css`: layout only; every colour and size is a zenith-ui token.

## Tests & checks
- `node --test` here: search mapping, greetings, wishes, the settings
  filter, value sync and the API client (token on changes, plain errors).
- Screens: run zenithd, then take headless Chrome shots of
  http://127.0.0.1:PORT/ and /ui/zenith-shell/?place=settings.

## Boundaries
- Uses zenith-ui only, by relative imports; talks to zenithd over HTTP.
- No localStorage for anything that matters: zenithd keeps it all.
- Not built yet: Apps (Forge bridge), Music, the window host.
