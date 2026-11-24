// How the header's right cluster fits the free space right of the crumb (DESIGN.md
// section 2). Pure: header.js measures, this decides. The collapse order: the Ctrl K hint
// goes first, then Ask narrows from its full width to its minimum, then Ask becomes a
// search icon, then Change this becomes its pencil; the crumb narrows last, never under
// its minimum. The crumb's text fits its box by crumbText.

export const SCHEME = "zenith://";

/**
 * free: px right of the crumb for the right cluster (and the quiet line); ask: {full, min,
 * icon} widths; tools: {word, icons} widths of the Change this and toggles group with and
 * without the word; gap: px between Ask and the tools; quiet: px the quiet line keeps when
 * Ask can spare it; crumb: {width, min} the crumb's width now and its floor.
 * Returns {fit: "hint" | "field" | "ask-icon" | "icons", ask: px or null, crumb: px or null}
 * where crumb is set only when the crumb must narrow.
 */
export function fitHeader({ free, ask, tools, gap, quiet, crumb }) {
  const withWord = tools.word + gap;
  if (free >= ask.full + withWord + quiet) {
    return { fit: "hint", ask: ask.full, crumb: null };
  }
  if (free >= ask.min + withWord) {
    const width = Math.max(
      ask.min,
      Math.min(ask.full, free - withWord - quiet),
    );
    return { fit: "field", ask: Math.floor(width), crumb: null };
  }
  if (free >= ask.icon + withWord) {
    return { fit: "ask-icon", ask: null, crumb: null };
  }
  const need = ask.icon + tools.icons + gap;
  if (free >= need) return { fit: "icons", ask: null, crumb: null };
  const narrower = Math.max(crumb.min, Math.floor(crumb.width - (need - free)));
  return { fit: "icons", ask: null, crumb: narrower };
}

/**
 * What the crumb shows in `room` px (design round 2, F3): the whole address; else the path
 * without "zenith://"; else whole leading segments give way to "…/", so the last segment
 * stays whole. width(text) measures a string. Returns {scheme, path, cut}.
 */
export function crumbText(address, room, width) {
  const path = address.startsWith(SCHEME)
    ? address.slice(SCHEME.length)
    : address;
  if (width(SCHEME) + width(path) <= room) {
    return { scheme: true, path, cut: false };
  }
  if (width(path) <= room) return { scheme: false, path, cut: true };
  const parts = path.split("/");
  for (let i = 1; i < parts.length - 1; i++) {
    const tail = `…/${parts.slice(i).join("/")}`;
    if (width(tail) <= room) return { scheme: false, path: tail, cut: true };
  }
  const last = parts.length > 1 ? `…/${parts.at(-1)}` : path;
  return { scheme: false, path: last, cut: true };
}
