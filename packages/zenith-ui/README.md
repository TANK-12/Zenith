# zenith-ui

Zenith's look and the shell pieces every screen shares, on the plain web
platform: ES modules, custom elements in light DOM, CSS custom properties; no
framework, no build step for the shell. Brief: `DESIGN.md`.

## What it owns

- The token data and the generated `dist/tokens.css` (`build/tokens.mjs`), and
  the bundled font `fonts/AdwaitaSans.ttf` with its licence `fonts/OFL.txt`.
- The elements `<z-shell>`, `<z-rail>`, `<z-header>`, `<z-pane>` and
  `<z-drawer side="left|right">` (`<z-rail places="...">` lists only those), styled by `src/zenith-ui.css`.
- `src/theme.js`: light, dark, auto, the tint, looks (`tokens/looks.json`, `src/looks/`;
  DESIGN.md 8) and arrangements (`tokens/layouts.json`, `src/layouts/`; DESIGN.md 9).
- The registries `src/places.json`, `src/settings.json`, `src/keymap.json` and
  `src/reserved-keys.json` (his Hyprland binds); a face may serve its own settings (`useRegistry`).
- The showcase `showcase/index.html` and its self-test.

## Public entry points

- `src/index.js`: defines the five elements; exports `Theme`, `Settings`, `renderSettings`, `useRegistry`,
  `icon`, `glyph`, `statusChip`, `openChangeThis`, `openMenu`, `roving`, `showTip`, `QuietLine`.
  `renderSettings` dots a setting changed from its default; commit meta says who asked (DESIGN.md 13).
- `src/tokens-core.js`: `resolveTheme` and `cssVariables` (what is tested is
  drawn); `src/wallpaper.js`: `analyseWallpaper(pixels, width, height, prev)`.
- Shell events: `z-focuschange`, `z-drawerchange`, `z-layout`, `z-place`, `z-navigate`,
  `z-ask`, `z-pane-action`, `z-pane-settings`, `z-change-this`, `z-devices` (cancelable), `z-sound-toggle`.

## Key files

- `src/shell.js`: layout, keys, Esc ladder, focus, undo; the rules live in
  `src/logic/drawers.js`, `src/logic/focus.js`, `src/logic/keys.js`,
  `src/logic/look.js`, `src/logic/history.js` and `src/logic/header-fit.js`.
- `src/pane.js`: strip and history per pane; `src/header.js` follows the focused
  pane and fits to the free space; `src/quiet.js`; `src/scroll.js`.
- `src/icons.js`: every icon, hand-drawn on one 24-unit grid; status glyphs.
- `showcase/showcase.js`, `showcase/params.js`, `showcase/selftest.js`.

## Tests & checks

- `node --test` here: keymap clash gate, layout and Esc rules, focus model, tint
  maths, the looks, the arrangements, registries, showcase parameters, this README.
- `node build/tokens.mjs --check`: `dist/tokens.css` is not stale.
- Serve over http (ES modules and canvas sampling fail from file://):
  `python3 -m http.server 18731 -b 127.0.0.1 -d packages/zenith-ui`, then open
  /showcase/ with parameters such as `?mode=tint&panes=2&right=open&focus=b`
  (DESIGN.md section 5).
- `showcase/selftest.html` and `showcase/layoutcheck.html` (the arrangements) end "N passed,
  0 failed"; read headless: `node build/shot.mjs URL --dom --budget 60000` (ours).
- `node build/shots.mjs --base URL` retakes the DESIGN.md section 6 shots listed
  in `showcase/shots.json` into `../../docs/shots/` (generated, not kept in git).

## Boundaries

- Uses nothing outside this folder: no packages, nothing fetched. Screenshots
  need Chrome through Flatpak (`com.google.Chrome`), or `$ZENITH_SHOT`.
- Pure logic (`src/logic/`, `src/wallpaper.js`, `src/oklch.js`,
  `src/tokens-core.js`) never touches the DOM, so node tests run it as is.
- No sound plays unless Sound is above Off; speech and the player say planned.
