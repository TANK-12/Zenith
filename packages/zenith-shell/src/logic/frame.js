// The Forge frame contract, as plain functions (tested in node): what a Forge app in a
// Zenith pane says (ready, painted, close) and the theme Zenith sends back, made from
// Zenith's own tokens in the shape Forge's shared/forge_chrome.js reads.

import { oklchToSrgb, toHex } from "../../../zenith-ui/src/oklch.js";

/** Forge's theme surfaces, each from one Zenith token. */
export const SURFACES = {
  bg: "--z-bg",
  panel: "--z-surface",
  panel_2: "--z-surface-2",
  surface: "--z-surface",
  raise: "--z-surface-2",
  raise_2: "--z-surface-2",
  // The plain border, not the 3:1 input one: a calendar's 35 day cells stay calm.
  border: "--z-border",
  text: "--z-ink",
  muted: "--z-ink-2",
  faint: "--z-ink-3",
  good: "--z-ok",
  warn: "--z-warn",
  bad: "--z-danger",
};

const clamp = (n) => Math.max(0, Math.min(255, Math.round(n)));
const hex2 = (n) => clamp(n).toString(16).padStart(2, "0");

/** A CSS colour as #rrggbb: #rgb, #rrggbb, rgb()/rgba() and oklch(); null otherwise. */
export function hexOf(text) {
  const t = String(text ?? "").trim().toLowerCase();
  let m = t.match(/^#([0-9a-f]{3})$/);
  if (m) return "#" + [...m[1]].map((c) => c + c).join("");
  m = t.match(/^#([0-9a-f]{6})([0-9a-f]{2})?$/);
  if (m) return `#${m[1]}`;
  m = t.match(/^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)/);
  if (m) return `#${hex2(m[1])}${hex2(m[2])}${hex2(m[3])}`;
  m = t.match(/^oklch\(\s*([\d.]+)(%?)\s+([\d.]+)\s+([\d.]+)/);
  if (m) {
    const l = Number(m[1]) / (m[2] ? 100 : 1);
    return toHex(oklchToSrgb(l, Number(m[3]), Number(m[4])));
  }
  return null;
}

/** Relative lightness of #rrggbb from 0 to 1 (enough to call a page light or dark). */
function lightness(hex) {
  const n = parseInt(hex.slice(1), 16);
  return (0.2126 * ((n >> 16) & 255) + 0.7152 * ((n >> 8) & 255) +
    0.0722 * (n & 255)) / 255;
}

/** The theme message's body, read through `read(token)` (a CSS custom property's value). */
export function forgeTheme(read) {
  const surfaces = {};
  for (const [key, token] of Object.entries(SURFACES)) {
    const h = hexOf(read(token));
    if (h) surfaces[key] = h;
  }
  const accent = hexOf(read("--z-accent"));
  const onAccent = hexOf(read("--z-accent-ink"));
  const light = surfaces.bg ? lightness(surfaces.bg) > 0.5 : false;
  return {
    theme_mode: light ? "light" : "dark",
    surfaces,
    accent,
    accent_2: accent,
    // Forge's chrome keeps an app's own accent unless the theme asks it to take this one.
    unify_accent: Boolean(accent),
    ...(onAccent ? { on_accent: onAccent } : {}),
    glass: 1,
    text_scale: 1,
    app_text: "original",
    key_modifier: "alt",
  };
}

/**
 * What a message from a framed app means, or null to ignore it. Only the frame's own window
 * at the app's own origin counts, so no other page or sub-frame can close a pane.
 */
export function frameMessage(event, frameWindow, appOrigin) {
  if (!event || event.source !== frameWindow || event.origin !== appOrigin) {
    return null;
  }
  const what = event.data?.forge;
  return ["ready", "painted", "close", "chrome"].includes(what) ? what : null;
}

/**
 * Forge's "bar" message: the host's bar is up, so the app hides its own Full screen and Close
 * app (Zenith's strip has All apps) and may fold its tab row into its header, as in Forge's
 * hub. Unlike a framed name it hides none of the app's tabs or actions.
 */
export const BAR = Object.freeze({ forge: "bar", shown: true, peek: false });

/** An app's page address with a tab's hash (Forge tab ids are hashes). */
export function withTab(url, tab) {
  const base = String(url).split("#")[0];
  return tab ? `${base}#${encodeURIComponent(tab).replace(/%2F/g, "/")}` : base;
}

/** The origin of an app's page: only plain http on 127.0.0.1 or localhost is framed. */
export function appOrigin(url) {
  try {
    const u = new URL(url);
    const local = u.hostname === "127.0.0.1" || u.hostname === "localhost";
    return u.protocol === "http:" && local && u.port ? u.origin : null;
  } catch {
    return null;
  }
}

/**
 * An app's two-character tile: a two-character initialism as it is (AI), else the first
 * letters of the first two words (Habit Net, HN), else a word's first two (Parley, Pa).
 */
export function appMonogram(label) {
  // camelCase splits into words (BentoPDF: Bento PDF), and letters count by code point,
  // so an astral letter is never cut in half.
  const words = String(label ?? "").trim()
    .replace(/(\p{Ll})(\p{Lu})/gu, "$1 $2")
    .split(/[\s-]+/)
    .map((w) => w.replace(/[^\p{L}\p{N}]/gu, ""))
    .filter(Boolean);
  const [w0, w1] = words.map((w) => [...w]);
  if (!w0) return "";
  const two = (s) => [...s].slice(0, 2).join("");
  if (w0.length === 2 && w0.every((c) => /[\p{Lu}\p{N}]/u.test(c))) {
    return w0.join("");
  }
  if (w1) return two((w0[0] + w1[0]).toUpperCase());
  return two(w0[0].toUpperCase() + (w0[1] ?? "").toLowerCase());
}

/** Apps in the order the Apps place shows them: running first, then by label. */
export function sortApps(apps) {
  const rank = { running: 0, asleep: 1, stopped: 2, "put away": 3 };
  return [...(apps ?? [])].sort((a, b) =>
    (rank[a.state] ?? 4) - (rank[b.state] ?? 4) ||
    String(a.label).localeCompare(String(b.label))
  );
}

/** Whether an app matches a filter (label, tagline, name or section). */
export function appMatches(app, query) {
  const q = String(query ?? "").trim().toLowerCase();
  if (!q) return true;
  const text = [app.label, app.tagline, app.name, app.section].join(" ")
    .toLowerCase();
  return q.split(/\s+/).every((t) => text.includes(t));
}

/** The next track index after `i` in a list of `n`, wrapping; -1 for an empty list. */
export function nextIndex(i, n) {
  if (!n) return -1;
  return (i + 1 + n) % n;
}
