// Showcase URL parameters (DESIGN.md section 5). Pure, so tests/registries.test.mjs checks
// the defaults and the fallbacks without a browser.

import looksData from "../tokens/looks.json" with { type: "json" };
import layoutsData from "../tokens/layouts.json" with { type: "json" };

export const WALLS = {
  night: "assets/daymoon-night.jpg",
  day: "walls/day.jpg",
  grey: "walls/grey.jpg",
  red: "walls/red.jpg",
};

const CHOICES = {
  mode: ["auto", "light", "dark", "tint"],
  panes: ["1", "2"],
  left: ["open", "closed"],
  right: ["open", "closed"],
  focus: ["a", "b"],
  text: ["100", "112", "125", "150"],
  wall: Object.keys(WALLS),
  kfocus: ["ask", "tab", "row", "rail"],
  hover: ["rail", "tab", "row"],
  quiet: ["undo"],
  view: ["shell", "hues"],
  look: [looksData.plain.id, ...looksData.looks.map((l) => l.id)],
  layout: [layoutsData.plain.id, ...layoutsData.layouts.map((l) => l.id)],
};

export const DEFAULTS = {
  mode: "auto",
  panes: "1",
  left: "closed",
  right: "closed",
  focus: "a",
  text: "100",
  hue: null,
  wall: "night",
  kfocus: null,
  hover: null,
  quiet: null,
  view: "shell",
  look: looksData.plain.id,
  layout: layoutsData.plain.id,
};

/**
 * Read the showcase parameters from a query string. Unknown or out-of-range values fall
 * back to the defaults and are listed in `ignored`, so the page can say so plainly.
 */
export function parseParams(search) {
  const query = new URLSearchParams(search);
  const out = { ...DEFAULTS, ignored: [] };
  for (const [name, allowed] of Object.entries(CHOICES)) {
    const value = query.get(name);
    if (value === null) continue;
    if (allowed.includes(value)) out[name] = value;
    else out.ignored.push(`${name}=${value}`);
  }
  const hue = query.get("hue");
  if (hue !== null) {
    const n = Number(hue);
    if (Number.isInteger(n) && n >= 0 && n <= 359) out.hue = n;
    else out.ignored.push(`hue=${hue}`);
  }
  return out;
}

/** The settings registry values a parameter set asks for. */
export function settingsFromParams(p) {
  return {
    "look.mode": p.mode === "light" || p.mode === "dark" ? p.mode : "auto",
    "look.tint": p.mode === "tint",
    "look.hueSource": p.hue === null ? "wallpaper" : "fixed",
    "look.hue": p.hue ?? 250,
    "look.text": p.text,
    "look.style": p.look,
    "look.arrangement": p.layout,
  };
}
