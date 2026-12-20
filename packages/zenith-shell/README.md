# zenith-shell

Zenith's shell face (`zenith-ui`'s rail, header, panes and drawers), kept by
`zenithd` and served at `/ui/zenith-shell/` from store unit `face.zenith-shell`:
every edit is a gated, watched change. Design brief: `DESIGN.md`.

## What it owns

- `index.html` and `manifest.webmanifest`: the single-page desktop and phone
  shell (`zenithd` injects `/core/health.js` right after `<!doctype html>`).
- `Apps` hub (`src/apps.js`): unified Rust Hub launcher with `Alt+1..9` pinned
  dock (`Alt+0` Home), recents, section/runtime filters, in-pane mounting of
  native Rust apps from `zenith-apps`, and sandboxed framing of running Python
  Forge apps (`unsaved?` handshake with Stay or Discard).
- Built-in places: `Home` (`src/places.js`), `Today` (`src/desk.js`), `Studio`
  (`src/studio.js`), `Toolbox & Machine Pulse` (`src/toolbox.js`), `Media`
  (`src/music.js`), and `Settings` (with live wallpaper glass tint).
- Dialogs and trust: `Updates` (`src/updates.js`), `Changes` (`src/changes.js`),
  `Mods & SEED` (`src/mods.js`), `Scrimmage` (`src/scrimmage.js`), `History`
  (`src/history.js`), `Devices and reach` (`src/devices.js`), `Sign-in`
  (`src/signin.js`, `src/lock.js`), and `Behaviour` (`src/behaviour.js`,
  `src/behaviour-page.js`).

## Public entry points

- `src/app.js`: main shell module (`?place=`, `?app=`, `?ask=`, `?open=`).
- `src/api.js`: `Core` HTTP client (session token, 423 lock event, 428
  passcode).
- `src/logic/`: pure state, search, sync, media, studio, desk, toolbox, QR and
  frame helpers tested under Node.

## Key files

- `src/app.js`, `src/places.js`, `src/apps.js`, `src/desk.js`, `src/studio.js`,
  `src/toolbox.js`, `src/music.js`: shell coordinator and built-in places.
- `src/changes.js`, `src/mods.js`, `src/scrimmage.js`, `src/history.js`,
  `src/devices.js`, `src/signin.js`, `src/behaviour.js`: dialogs and security.
- `src/shell.css`: layout stylesheet using `--z-*` tokens only.

## Tests & checks

- `node --test`: settings sync, hub search routing, NL chips, frame handshake,
  QR Reed-Solomon, Studio, Media, Today, Toolbox and Changes
  (`tests/*.test.mjs`).
- Headless Chrome: `packages/zenith-ui/build/shot.mjs` against a scratch
  `zenithd`.

## Boundaries

- Uses `zenith-ui` and `zenith-apps` only, via relative ES module imports.
- Holds no durable state in `localStorage`; `zenithd` persists everything.
