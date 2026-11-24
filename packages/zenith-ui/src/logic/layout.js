// Zenith's own arrangements (tokens/layouts.json, DESIGN.md section 9): the registry, the
// CSS variables each layout sets, and the sizes the push-or-overlay planner reads. Pure, so
// tests/layouts.test.mjs checks the maths without a browser.

import layoutsData from "../../tokens/layouts.json" with { type: "json" };
import { lookSizeVariables } from "../tokens-core.js";

export const PLAIN_LAYOUT = layoutsData.plain.id;
export const LAYOUTS = layoutsData.layouts;
export const LAYOUT_IDS = [PLAIN_LAYOUT, ...LAYOUTS.map((l) => l.id)];
/** Stylesheets several layouts share (the rail laid across the top). */
export const SHARED = layoutsData.shared ?? [];

/** The root attributes a layout id asks for: {layout, railAxis}; null for the plain one. */
export function layoutAttributes(value) {
  const id = layoutId(value);
  if (id === PLAIN_LAYOUT) return { layout: null, railAxis: null };
  const { railAxis } = layoutById(id);
  return { layout: id, railAxis: railAxis === "horizontal" ? railAxis : null };
}

/** The planner fields a layout's plan sets, by their registry name. */
export const PLAN_FIELDS = {
  "rail-x": "railX",
  "outer-left": "outerLeft",
  "outer-right": "outerRight",
  "inset-left": "insetLeft",
  "inset-right": "insetRight",
  "pane-gap": "paneGap",
  "pane-extra": "paneExtra",
};

/** The registry entry for a layout id (throws on an unknown id; the plain one has none). */
export function layoutById(id) {
  const layout = LAYOUTS.find((l) => l.id === id);
  if (!layout) {
    throw new Error(`Unknown layout "${id}": use ${LAYOUT_IDS.join(", ")}`);
  }
  return layout;
}

/** A known layout id, or the plain one for anything else (a stale saved value). */
export function layoutId(value) {
  return LAYOUT_IDS.includes(value) ? value : PLAIN_LAYOUT;
}

/**
 * The declarations dist/tokens.css carries for a layout: its size tokens, then its plan as
 * --z-lo-* lengths, which the shell reads back from z-shell (so a stylesheet's @media rule
 * on z-shell can change them and the planner follows).
 */
export function layoutVariables(layout) {
  const sizes = lookSizeVariables({ sizes: layout.sizes ?? {} });
  const plan = Object.entries(layout.plan ?? {}).map(([name, px]) =>
    `--z-lo-${name}: ${px}px;`
  );
  return [sizes, ...plan].filter(Boolean).join("\n");
}

/**
 * The planner's sizes under a layout at a root font size (px): the size tokens it sets
 * over the base ones (rem tokens scale with the text size), plus its plan.
 * base: {gutter, paneMin, drawerLeft, drawerRight} as the plain layout has them.
 */
export function plannerSizes(id, base, rootPx = 16) {
  if (id === PLAIN_LAYOUT) return { ...base };
  const layout = layoutById(id);
  const px = (token) => ("rem" in token ? token.rem * rootPx : token.px);
  const out = { ...base };
  const names = {
    gutter: "gutter",
    "drawer-left": "drawerLeft",
    "drawer-right": "drawerRight",
    "pane-min": "paneMin",
  };
  for (const [name, token] of Object.entries(layout.sizes ?? {})) {
    if (names[name]) out[names[name]] = px(token);
  }
  for (const [name, value] of Object.entries(layout.plan ?? {})) {
    out[PLAN_FIELDS[name]] = value;
  }
  return out;
}
