# ADR-005: zenith-ui is the plain web platform
date: 2026-11-24

## Status
accepted (2026-11-24, Phase 0).

## Context
Zenith's faces are web pages. Frameworks and bundlers bring
`node_modules` folders of hundreds of MB, churn every year and break old
code (creed 7 and 8). The browser itself now has what a shell needs.

## Decision
- `packages/zenith-ui` uses only the web platform: ES modules (plain
  `import` between files), custom elements (`<z-rail>` and friends, built
  with the browser's own component API), and CSS custom properties
  (`--z-*` variables) for the theme.
- No framework, no bundler, no npm installs. Tests run with `node --test`.
- Packages may use other packages only (`tools/zenith-dev/registry/boundaries.json`).

## Consequences
- Locks in: no build step to run a face; nothing to download; code that
  should still load in ten years.
- Cost: no ready-made component library; state handling is written by hand.
- To undo: add a framework inside one package; the custom elements keep
  working inside it.
- Revisit when: a face needs something the platform cannot do at a
  sensible cost, measured, not guessed.
