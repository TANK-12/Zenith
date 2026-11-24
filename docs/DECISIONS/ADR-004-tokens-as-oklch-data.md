# ADR-004: Design tokens as OKLCH data with one resolve function
date: 2026-11-24

## Status
accepted (2026-11-24, Phase 0).

## Context
Zenith's look has light, dark and wallpaper-tinted modes, and the tint can
be any hue. A colour that reads well at one hue can fail at another.
OKLCH is a colour space where lightness means what the eye sees, so
changing the hue keeps contrast steady. Colours written straight into CSS
cannot be tested, and a test that recomputes colours its own way may not
match what is drawn.

## Decision
- Tokens are data in `packages/zenith-ui/tokens/`, colours in OKLCH.
- One function, `resolveTheme({mode, hue, tint, backdrop})`, turns them into
  colours. It lives in `packages/zenith-ui/src/tokens-core.js`. The build
  (`packages/zenith-ui/build/tokens.mjs`) writes
  `packages/zenith-ui/dist/tokens.css` from it, and its `--check` fails when
  that file is stale. The runtime theme and the tests call the same
  function, so what is tested is what is drawn.
- The tests prove the contrast pairs listed in
  `packages/zenith-ui/DESIGN.md` (data: `packages/zenith-ui/tokens/pairs.json`)
  in both modes: solid pairs for every hue 0 to 359 at tints 0, 0.25, 0.5,
  0.75 and 1; glass and wash pairs at every 2nd and 3rd hue, tints 0, 0.5
  and 1, over six test backdrops. The Ask edge on the wash is not tested yet
  (DESIGN.md section 7).

## Consequences
- Locks in: contrast is proven, not eyeballed; a theme change is a data change.
- Cost: an OKLCH to sRGB conversion with gamut mapping has to be written
  and kept correct.
- To undo: write the resolved colours out as fixed CSS and drop the resolver.
- Revisit when: CSS colour functions alone can do the gamut mapping and the
  contrast proof is no longer needed at runtime.
