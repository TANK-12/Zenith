// The focus model: which pane the shell treats as focused, the F6 region cycle and the
// words the live region says (DESIGN.md section 2). Pure (no DOM).

/** Regions in visual order; F6 walks them forwards, Shift+F6 backwards. */
export const REGION_ORDER = [
  "rail",
  "header",
  "left",
  "pane-a",
  "pane-b",
  "right",
];

/** The regions that exist right now, in order. */
export function regionsAvailable(
  { panes = 1, left = false, right = false } = {},
) {
  return REGION_ORDER.filter((region) => {
    if (region === "left") return left;
    if (region === "right") return right;
    if (region === "pane-b") return panes >= 2;
    return true;
  });
}

/** The next region from `current` (step 1 or -1), wrapping round. */
export function cycleRegion(regions, current, step = 1) {
  if (!regions.length) return null;
  const at = regions.indexOf(current);
  if (at === -1) return step > 0 ? regions[0] : regions[regions.length - 1];
  return regions[(at + step + regions.length) % regions.length];
}

/** A fresh focus state: pane `first` focused. */
export function createFocus(first = "a") {
  return { pane: first, changed: false };
}

/**
 * Focus entering a region. Only panes move pane focus: the rail, the header and the
 * drawers leave it where it was, so the drawers go on describing the last focused pane.
 */
export function enterRegion(state, region) {
  const match = /^pane-(.+)$/.exec(region ?? "");
  if (!match || match[1] === state.pane) return { ...state, changed: false };
  return { pane: match[1], changed: true };
}

/** The live region's words for a pane: "Pane B: Components". */
export function liveMessage(paneId, title) {
  return `Pane ${String(paneId).toUpperCase()}: ${title}`;
}
