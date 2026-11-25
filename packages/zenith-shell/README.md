# zenith-shell

Zenith's shell face: zenith-ui's rail, header, panes and drawers, with
everything kept by zenithd. Served by zenithd at /ui/zenith-shell/. Phase 1
(tasks 1394, 1435, 1445, 1456). Design brief: `DESIGN.md` (Gemini).

## What it owns
- `index.html`: the shell page (one pane, both drawers, one audio player) and
  `manifest.webmanifest` (fetched with credentials, so a paired phone can add it).
- The places it has built, the only ones in its rail: Home, Apps, Music and
  Settings. Others reached by search say plainly they are not built yet.
- Apps: Forge's apps through zenithd's bridge. A running one opens in a sandboxed
  frame speaking Forge's frame contract (ready, theme, painted, close, unsaved?;
  unsaved work gets Stay or Discard before the pane leaves; Stay also cancels a
  Start); a stopped one gets Start, which asks Forge to open it.
- Home: Running apps (up to eight), then Quick places over Recent wishes.
- Music: the tracks zenithd lists, one player, paused as soon as Sound is turned
  below Full (zenithd refuses to serve music then too).
- Devices and reach (ADR-010): the `reach.lan` switch, a pairing QR code and
  six-digit code, paired devices with Remove. On a paired device (`core.remote`)
  Recovery is not offered and Forge apps say "On main machine".
- The wiring: the settings registry comes from zenithd's version in use; each
  settings change is one change in zenithd, undone by Ctrl+Z or the quiet line;
  search, ask and Change this go through zenithd. A pane's settings button opens
  the right drawer at that place's own settings, then Sound, Look and Shell.
- Layout: one 92rem page and one column grid for Home, Apps, Music and
  Settings; at 640px and under a phone layout (bottom bar, Sound and Devices
  and reach in the left drawer's foot).
- `src/settings.json`: the settings the shell owns (music.folders, reach.lan).

## Public entry points
- `src/app.js`: the page's module; `?place=music` opens a place first,
  `?app=calendar` opens a running Forge app, `?ask=` types into Ask, `?open=`
  opens `learned`, `signin`, `behaviour` or `history`.
- `src/api.js`: `Core` (session token and `remote`, refetched on a restart or a
  refused change; get, post, plain errors; a 423 tells the page Zenith locked; a
  428 asks `onCareful` for the passcode and tries once more).
- `src/logic/` (sync, frame, music, reach, qr, signin, behaviour, history): pure
  helpers tested in node.

## Key files
- `src/places.js` (Home, Settings), `src/apps.js`, `src/music.js`, `src/devices.js`
  (Devices and reach), `src/learned.js` (What Zenith learnt), `src/history.js`
  (History: every settings change, Restore to here, Reset to defaults).
- `src/lock.js` (lock screen), `src/signin.js` (Sign-in dialog), `src/behaviour.js`
  (behaviour sign-in: zone-and-time capture, header dot, banner, passcode check),
  `src/behaviour-page.js` (its see-and-delete page).
- `src/shell.css`: layout only; every colour and size is a zenith-ui token.

## Tests & checks
- `node --test` here: search, greetings, wishes, the settings filter, value
  sync, the API client (a token that changes mid-request), the frame contract,
  apps, track titles, the Settings stacks, the QR encoder, the dialogs' words.
- Screens: headless Chrome shots of /ui/zenith-shell/?place= or ?app= with
  zenithd up; `?app=NAME --dom` reads data-frame (painted: the theme took).

## Boundaries
- Uses zenith-ui only, by relative imports; talks to zenithd over HTTP.
- No localStorage for anything that matters: zenithd keeps it all.
- Never starts a Forge app itself.
