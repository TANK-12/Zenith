// Small menus and popovers (the crumb's Copy address, the device list, a strip's More):
// one open at a time, arrow keys inside, Esc or a click outside closes and hands focus
// back to the button that opened it.

import { icon } from "./icons.js";

let open = null;

/** Close the open menu, if any. Returns true when one was open. */
export function closeMenu({ restore = true } = {}) {
  if (!open) return false;
  const { el, anchor } = open;
  open = null;
  el.remove();
  anchor.setAttribute("aria-expanded", "false");
  if (restore) anchor.focus();
  return true;
}

/**
 * Open a menu under (or beside) `anchor`. items: [{label, icon, detail, status,
 * disabled, run}] or {separator: true}; a heading item is {heading: "text"}. side:
 * "below" or "right". Returns the menu element.
 */
export function openMenu(anchor, items, { side = "below", label = "" } = {}) {
  if (open?.anchor === anchor) {
    closeMenu();
    return null;
  }
  closeMenu({ restore: false });
  const el = document.createElement("div");
  el.className = "z-menu";
  el.setAttribute("role", "menu");
  if (label) el.setAttribute("aria-label", label);
  for (const item of items) {
    if (item.separator) {
      el.insertAdjacentHTML(
        "beforeend",
        '<div class="z-menu-sep" role="separator"></div>',
      );
      continue;
    }
    if (item.heading) {
      const h = document.createElement("div");
      h.className = "z-menu-heading";
      h.textContent = item.heading;
      el.append(h);
      continue;
    }
    const b = document.createElement("button");
    b.type = "button";
    b.className = "z-menu-item";
    b.setAttribute("role", "menuitem");
    b.tabIndex = -1;
    if (item.disabled) b.setAttribute("aria-disabled", "true");
    b.innerHTML = `${
      item.icon ? icon(item.icon) : '<span class="z-menu-gap"></span>'
    }<span class="z-menu-label"></span>`;
    b.querySelector(".z-menu-label").textContent = item.label;
    if (item.detail) {
      const d = document.createElement("span");
      d.className = "z-menu-detail";
      d.textContent = item.detail;
      b.append(d);
    }
    b.addEventListener("click", () => {
      if (item.disabled) return;
      closeMenu();
      item.run?.();
    });
    el.append(b);
  }
  el.addEventListener("keydown", (e) => {
    const list = [...el.querySelectorAll(".z-menu-item")];
    const at = list.indexOf(document.activeElement);
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const step = e.key === "ArrowDown" ? 1 : -1;
      list[(at + step + list.length) % list.length]?.focus();
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      closeMenu();
    } else if (e.key === "Tab") {
      closeMenu({ restore: false });
    }
  });
  document.body.append(el);
  const box = anchor.getBoundingClientRect();
  // An arrangement or style may turn a region (--z-tip-side: below, above, left).
  const turned = getComputedStyle(anchor).getPropertyValue("--z-tip-side")
    .trim();
  let x;
  let y;
  if (turned === "left") {
    const railLeft = anchor.closest("z-rail")?.getBoundingClientRect().left ??
      box.left;
    x = Math.min(box.left, railLeft) - el.offsetWidth - 8;
    y = box.bottom - el.offsetHeight;
  } else if (turned === "above") {
    const barTop =
      anchor.closest("z-rail, z-header")?.getBoundingClientRect().top ??
        box.top;
    x = box.left;
    y = Math.min(box.top, barTop) - el.offsetHeight - 8;
  } else {
    const beside = side === "right" && turned !== "below";
    x = beside ? box.right + 8 : box.left;
    // Turned below, a menu clears the whole rail, not only its button.
    const floor = turned === "below"
      ? (anchor.closest("z-rail")?.getBoundingClientRect().bottom ?? 0) + 4
      : 0;
    y = beside ? box.bottom - el.offsetHeight : Math.max(box.bottom + 6, floor);
  }
  el.style.left = `${
    Math.round(Math.max(8, Math.min(x, innerWidth - el.offsetWidth - 8)))
  }px`;
  el.style.top = `${
    Math.round(Math.max(8, Math.min(y, innerHeight - el.offsetHeight - 8)))
  }px`;
  anchor.setAttribute("aria-expanded", "true");
  open = { el, anchor };
  el.querySelector(".z-menu-item:not([aria-disabled])")?.focus();
  return el;
}

document.addEventListener(
  "pointerdown",
  (e) => {
    if (
      open && !open.el.contains(e.target) && !open.anchor.contains(e.target)
    ) {
      closeMenu({ restore: false });
    }
  },
  true,
);
