// One shared tooltip for every [data-tip] element: shown on hover (after a short wait)
// and at once on keyboard focus, with the live key hint from the keymap.

import keymapData from "./keymap.json" with { type: "json" };
import { chordLabel } from "./logic/keys.js";

const keyFor = new Map(keymapData.keys.map((k) => [k.id, [k.keys].flat()[0]]));
let tip = null;
let owner = null;
let timer = 0;

/** How long the pointer rests before a tip shows: the rail's 300ms matches selftest. */
export const TIP_DELAY_MS = 260;
export const RAIL_TIP_DELAY_MS = 300;

/** The hint text for an element: its data-tip, optional detail line, plus shortcut chord. */
export function tipText(el) {
  const text = el.dataset.tip ?? "";
  const detail = el.dataset.tipDetail ?? "";
  const chord = el.dataset.key ? keyFor.get(el.dataset.key) : null;
  return { text, detail, keys: chord ? chordLabel(chord) : "" };
}

function ensure() {
  if (tip) return tip;
  tip = document.createElement("div");
  tip.className = "z-tooltip";
  tip.setAttribute("role", "tooltip");
  tip.id = "z-tooltip";
  tip.hidden = true;
  document.body.append(tip);
  return tip;
}

function place(el) {
  const box = el.getBoundingClientRect();
  // An arrangement may turn a region (the rail laid across the top) with --z-tip-side.
  const turned = getComputedStyle(el).getPropertyValue("--z-tip-side").trim();
  const side = turned || (el.dataset.tipSide ?? "below");
  const t = ensure();
  const w = t.offsetWidth;
  const h = t.offsetHeight;
  let x;
  let y;
  if (side === "right") {
    x = box.right + 8;
    y = box.top + box.height / 2 - h / 2;
  } else if (side === "left") {
    const rail = el.closest("z-rail");
    const edge = rail
      ? Math.min(box.left, rail.getBoundingClientRect().left)
      : box.left;
    x = edge - w - 8;
    y = box.top + box.height / 2 - h / 2;
  } else if (side === "above") {
    x = box.left + box.width / 2 - w / 2;
    y = box.top - h - 8;
  } else {
    x = box.left + box.width / 2 - w / 2;
    y = box.bottom + 6;
  }
  x = Math.max(8, Math.min(x, innerWidth - w - 8));
  y = Math.max(8, Math.min(y, innerHeight - h - 8));
  t.style.transform = `translate(${Math.round(x)}px, ${Math.round(y)}px)`;
}

function show(el) {
  const { text, detail, keys } = tipText(el);
  if (!text) return;
  // A tip that only repeats truncated text shows when the text is cut: by CSS, measured
  // on [data-truncates] (the crumb's path) or the element itself, or by script (data-cut).
  const measured = el.querySelector("[data-truncates]") ?? el;
  if (
    el.dataset.tipOnlyTruncated !== undefined &&
    el.dataset.cut === undefined &&
    measured.scrollWidth <= measured.clientWidth
  ) return;
  const t = ensure();
  t.replaceChildren();
  t.classList.toggle("is-rich", Boolean(detail));
  if (detail) {
    const head = document.createElement("span");
    head.className = "z-tooltip-head";
    head.textContent = text;
    if (keys) {
      const k = document.createElement("kbd");
      k.textContent = keys;
      head.append(k);
    }
    const sub = document.createElement("span");
    sub.className = "z-tooltip-detail";
    sub.textContent = detail;
    t.append(head, sub);
  } else {
    t.textContent = text;
    if (keys) {
      const k = document.createElement("kbd");
      k.textContent = keys;
      t.append(k);
    }
  }
  t.hidden = false;
  owner = el;
  place(el);
}

/** Show an element's tip now (the showcase's hover key draws a hovered rail item). */
export function showTip(el) {
  if (el) show(el);
}

/** Hide the tooltip (Esc, scrolling, a click). */
export function hideTip() {
  clearTimeout(timer);
  if (tip) tip.hidden = true;
  owner = null;
}

/** Start listening on a root (the document by default). Safe to call twice. */
export function installTooltips(root = document) {
  if (root.__zTips) return;
  root.__zTips = true;
  root.addEventListener("pointerover", (e) => {
    const el = e.target.closest?.("[data-tip]");
    if (!el || el === owner) return;
    clearTimeout(timer);
    const delay = el.closest("z-rail") ? RAIL_TIP_DELAY_MS : TIP_DELAY_MS;
    timer = setTimeout(() => show(el), owner ? 0 : delay);
  });
  root.addEventListener("pointerout", (e) => {
    const el = e.target.closest?.("[data-tip]");
    if (el && !el.contains(e.relatedTarget)) hideTip();
  });
  root.addEventListener("focusin", (e) => {
    const el = e.target.closest?.("[data-tip]");
    if (el && el.matches(":focus-visible")) show(el);
    else hideTip();
  });
  root.addEventListener("focusout", hideTip);
  root.addEventListener("pointerdown", hideTip);
  root.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && owner) hideTip();
  });
  addEventListener("scroll", hideTip, true);
}
