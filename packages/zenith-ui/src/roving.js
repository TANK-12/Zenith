// Roving tabindex: one Tab stop per group (rail, toolbars, tablists, segmented
// controls); arrow keys, Home and End move inside it (DESIGN.md section 2).

/**
 * Make `container` a roving group over the items matching `selector`. orientation:
 * "horizontal", "vertical" or "both". onMove(item) runs after focus moves (tablists and
 * radio groups select on move). prefer: a selector whose match takes the Tab stop on
 * refresh (the rail's current place). Returns a refresh function to call after items
 * change.
 */
export function roving(
  container,
  selector,
  { orientation = "horizontal", onMove, prefer } = {},
) {
  const items = () =>
    [...container.querySelectorAll(selector)].filter((el) =>
      !el.hidden && !el.disabled &&
      (el.checkVisibility ? el.checkVisibility() : el.offsetParent !== null)
    );
  const refresh = () => {
    const list = items();
    if (!list.length) return;
    const current = (prefer && list.find((el) => el.matches(prefer))) ??
      list.find((el) => el.getAttribute("tabindex") === "0") ??
      list.find((el) =>
        el.matches(
          '[aria-selected="true"], [aria-checked="true"], [aria-current]',
        )
      ) ??
      list[0];
    for (const el of list) {
      el.setAttribute("tabindex", el === current ? "0" : "-1");
    }
  };
  const KEYS = {
    horizontal: { ArrowLeft: -1, ArrowRight: 1 },
    vertical: { ArrowUp: -1, ArrowDown: 1 },
    both: { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -1, ArrowDown: 1 },
  };
  // orientation may be a function, asked at each key (a rail an arrangement turns).
  const keysNow = () =>
    KEYS[typeof orientation === "function" ? orientation() : orientation];
  container.addEventListener("keydown", (event) => {
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    const list = items();
    const at = list.indexOf(event.target.closest(selector));
    if (at === -1) return;
    let next = null;
    const keys = keysNow();
    if (event.key in keys) {
      next = (at + keys[event.key] + list.length) % list.length;
    } else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = list.length - 1;
    if (next === null) return;
    event.preventDefault();
    for (const el of list) el.setAttribute("tabindex", "-1");
    list[next].setAttribute("tabindex", "0");
    list[next].focus();
    onMove?.(list[next]);
  });
  container.addEventListener("focusin", (event) => {
    const item = event.target.closest(selector);
    if (!item || !container.contains(item)) return;
    for (const el of items()) {
      el.setAttribute("tabindex", el === item ? "0" : "-1");
    }
  });
  refresh();
  return refresh;
}
