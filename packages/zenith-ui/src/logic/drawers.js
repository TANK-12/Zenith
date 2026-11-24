// Drawer state, the push-or-overlay layout rule and the Esc ladder (DESIGN.md section 2).
// Pure (no DOM): the shell measures, these functions decide.

export const SIDES = ["left", "right"];

/** A fresh drawer state: both closed. `order` grows with every opening. */
export function createDrawers() {
  return {
    left: { open: false, order: 0 },
    right: { open: false, order: 0 },
    counter: 0,
  };
}

/** A new state with one drawer opened, closed or (open undefined) toggled. */
export function setDrawer(state, side, open) {
  if (!SIDES.includes(side)) throw new Error(`No drawer on side "${side}"`);
  const want = open === undefined ? !state[side].open : Boolean(open);
  if (want === state[side].open) return state;
  const counter = want ? state.counter + 1 : state.counter;
  return {
    ...state,
    counter,
    [side]: { open: want, order: want ? counter : state[side].order },
  };
}

/**
 * Which panes show and how each open drawer sits. width: the space right of the rail;
 * panes: 1 or 2 asked for; left/right: open or not; sizes: {gutter, paneMin, drawerLeft,
 * drawerRight} in px, and for an arrangement other than the plain one (tokens/layouts.json)
 * optionally outerLeft and outerRight (edge to pane with no drawer pushing), insetLeft and
 * insetRight (edge to a pushing drawer), paneGap (between panes) and paneExtra (room a
 * lone pane needs beside it, such as a spine); each defaults to the gutter (paneExtra to 0), which
 * is the plain layout. Drawers push while every pane keeps paneMin; otherwise the right
 * drawer overlays first, then the left. If two panes cannot both keep paneMin, one pane
 * shows with an A/B switcher. twoFit says whether two panes fit at all (drawers closed),
 * so a "Show both panes" action can hide where it could never work.
 */
export function planLayout(
  { width, panes = 1, left = false, right = false, sizes },
) {
  const { gutter, paneMin, drawerLeft, drawerRight } = sizes;
  const outerLeft = sizes.outerLeft ?? gutter;
  const outerRight = sizes.outerRight ?? gutter;
  const insetLeft = sizes.insetLeft ?? gutter;
  const insetRight = sizes.insetRight ?? gutter;
  const paneGap = sizes.paneGap ?? gutter;
  const paneExtra = sizes.paneExtra ?? 0;
  const free = (count, pushLeft, pushRight) =>
    width -
    (pushLeft ? insetLeft + drawerLeft + gutter : outerLeft) -
    (pushRight ? insetRight + drawerRight + gutter : outerRight) -
    paneGap * (count - 1) - (count === 1 ? paneExtra : 0);
  const fits = (count, l, r) => free(count, l, r) >= count * paneMin;
  const count = panes >= 2 && fits(2, false, false) ? 2 : 1;
  let leftMode = left ? "push" : "closed";
  let rightMode = right ? "push" : "closed";
  if (
    !fits(count, leftMode === "push", rightMode === "push") &&
    rightMode === "push"
  ) {
    rightMode = "overlay";
  }
  if (
    !fits(count, leftMode === "push", rightMode === "push") &&
    leftMode === "push"
  ) {
    leftMode = "overlay";
  }
  const paneWidth = free(count, leftMode === "push", rightMode === "push") /
    count;
  return {
    panes: count,
    twoFit: fits(2, false, false),
    switcher: panes >= 2 && count === 1,
    left: leftMode,
    right: rightMode,
    paneWidth,
  };
}

/**
 * The drawer Esc should close, or null to let the key pass. A drawer is a candidate when
 * it overlays or holds the focus; the most recently opened candidate closes first.
 * state: from createDrawers; modes: {left, right} from planLayout; focusIn: a side or null.
 */
export function escTarget(state, modes, focusIn = null) {
  const candidates = SIDES.filter(
    (side) =>
      state[side].open && (modes[side] === "overlay" || focusIn === side),
  );
  if (!candidates.length) return null;
  return candidates.sort((a, b) => state[b].order - state[a].order)[0];
}

/** Open drawers that overlay, most recent last (their stacking order). */
export function overlayStack(state, modes) {
  return SIDES.filter((side) => state[side].open && modes[side] === "overlay")
    .sort(
      (a, b) => state[a].order - state[b].order,
    );
}
