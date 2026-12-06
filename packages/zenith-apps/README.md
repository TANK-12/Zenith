# zenith-apps

Zenith's native Forge app faces: plain ES modules and CSS using `zenith-ui`
tokens, with no build step and no framework. Mounted by `zenithd` at
`/ui/zenith-apps/` and loaded in-pane by `zenith-shell`.

## What it owns

- Shared app kit (`src/kit.js`) and layout styles (`src/apps.css`): inline view
  tabs, filter bars, stat chips, empty states, keyboard helpers and safe DOM
  builders using only `--z-*` OKLCH design tokens.
- Native app registry loader (`src/index.js`): loads each ported app module on
  demand and tracks active app cleanup and unsaved-work guards.
- One ES module per ported Forge app (`src/<id>.js`), paired with its pure-Rust
  backend in `crates/zenith-hub` and entry in `crates/zenithd/registry/hub-apps.json`.

## Public entry points

- `src/index.js`: `mountNativeApp`, `leaveNativeApp`, `mayLeaveNativeApp`,
  `hasNativeUnsaved`.
- `src/kit.js`: shared pure helpers and DOM builders for app modules.

## Key files

- `src/index.js`: dynamic loader and lifecycle hooks for native apps.
- `src/kit.js`: shared UI primitives and pure formatting helpers.
- `src/apps.css`: responsive app layouts built on `--z-*` tokens.

## Tests & checks

- `node --test`: pure logic, formatting, template parsing and filtering tests.
- Headless Chrome screenshots via `packages/zenith-ui/build/shot.mjs` against a
  live scratch `zenithd`.

## Boundaries

- Uses `zenith-ui` only, by relative imports; talks to `zenithd` via `ctx.core`.
- Never stores durable state in `localStorage`; `zenithd` persists everything.
