# zenith-apps

Zenith's native Forge app faces: plain ES modules and CSS using `zenith-ui`
tokens, with no build step and no framework. Mounted by `zenithd` at
`/ui/zenith-apps/` and loaded in-pane by `zenith-shell`.

## What it owns

- Shared app kit (`src/kit.js`) and responsive layout styles (`src/apps.css`):
  accessible inline tablists, filter bars, stat cards, empty states, clipboard
  copy and formatting helpers built strictly on `--z-*` OKLCH design tokens.
- Native app coordinator (`src/index.js`): loads each ported app module on
  demand and runs active cleanup hooks and unsaved-work guards on navigation.
- Twelve ES modules (`src/arcade.js`, `src/calendar.js`, `src/clipboard.js`,
  `src/convert.js`, `src/files.js`, `src/librarian.js`, `src/logs.js`,
  `src/mission.js`, `src/power.js`, `src/prompts.js`, `src/reps.js`,
  `src/wallpapers.js`), paired with `crates/zenith-hub` and
  `crates/zenithd/registry/hub-apps.json`.

## Public entry points

- `src/index.js`: `mountNativeApp`, `leaveNativeApp`, `mayLeaveNativeApp`,
  `hasNativeUnsaved`.
- `src/kit.js`: shared pure formatting helpers and DOM builders.

## Key files

- `src/index.js`, `src/kit.js`, `src/apps.css`: loader, primitives and token
  styles.
- `src/calendar.js`, `src/files.js`, `src/mission.js`, `src/clipboard.js`: Wave
  1a faces.
- `src/prompts.js`, `src/logs.js`, `src/wallpapers.js`, `src/librarian.js`: Wave
  1b & 2a faces.
- `src/convert.js`, `src/reps.js`, `src/power.js`, `src/arcade.js`: Wave 2b
  faces.

## Tests & checks

- `node --test`: pure logic, sorting, variable extraction, calendar grid, secret
  detection, wallpaper filtering and Librarian citation tests
  (`tests/*.test.mjs`).
- Headless Chrome screenshots via `packages/zenith-ui/build/shot.mjs`.

## Boundaries

- Uses `zenith-ui` only, by relative imports; talks to `zenithd` via `ctx.core`.
- Never stores durable state in `localStorage`; `zenithd` persists everything.
