# zenith-shell

Zenith's shell face (zenith-ui's rail, header, panes and drawers), kept by
zenithd and served at /ui/zenith-shell/ from store unit `face.zenith-shell`:
every edit is a gated, watched change. Design brief: `DESIGN.md` (Gemini).

## What it owns

- `index.html`: the shell page (one pane, both drawers, one audio player;
  zenithd puts its health script first, so it must start with a doctype and set
  no base or security policy) and `manifest.webmanifest`.
- Apps: Forge's apps through zenithd's bridge, a running one in a sandboxed
  frame speaking Forge's frame contract (ready, theme, painted, close, unsaved?
  with Stay or Discard); a stopped one gets Start, which asks Forge to open it.
- Home: a calm card when a change was put back or waits for a yes, Running apps
  (up to eight), then Quick places over Recent wishes.
- Changes (`src/changes.js`): each change's checks, ring, health, and Undo this
  change, Put it back, Let it through, Say no.
- Music: zenithd's tracks in one player, paused when Sound drops below Full.
- Devices and reach (ADR-010): `reach.lan`, a pairing QR and code, paired
  devices; on a paired device (`core.remote`) Recovery and Forge apps stay on
  the main one.
- The wiring: the registry is zenithd's version in use; each settings change is
  one undoable change in zenithd; search, ask and Change this go through
  zenithd.
- Layout: one 92rem page, a rail of built places only (search says what is not
  built); at 640px and under a phone layout (bottom bar, Sound and Devices and
  reach in the left drawer's foot).
- `src/settings.json`: the settings the shell owns (music.folders, reach.lan).

## Public entry points

- `src/app.js`: the page's module; `?place=music` opens a place first,
  `?app=calendar` opens a running Forge app, `?ask=` types into Ask, `?open=`
  opens `learned`, `signin`, `behaviour`, `history`, `changes` and more.
- `src/api.js`: `Core` (session token and `remote`, refetched on a restart or a
  refused change; get, post, plain errors; a 423 tells the page Zenith locked; a
  428 asks `onCareful` for the passcode and tries once more).
- `src/logic/` (sync, frame, music, reach, qr, signin, behaviour, history,
  changes and more): pure helpers tested in node.

## Key files

- `src/places.js` (Home, Settings), `src/apps.js`, `src/music.js`,
  `src/devices.js`, `src/learned.js`, `src/history.js`, `src/changes.js`,
  `src/lock.js`, `src/signin.js`, `src/behaviour.js`, `src/behaviour-page.js`.
- `src/shell.css`: layout only; every colour and size is a zenith-ui token.

## Tests & checks

- `node --test` here: search, wishes, settings sync, the API client, the frame
  contract, apps, the QR encoder, the dialogs' and Changes' words.
- Screens: headless shots of ?place= or ?app= with zenithd up; `--dom` reads
  data-frame (painted: the theme took).

## Boundaries

- Uses zenith-ui only, by relative imports; talks to zenithd over HTTP.
- No localStorage for anything that matters: zenithd keeps it all.
- Never starts a Forge app itself.
