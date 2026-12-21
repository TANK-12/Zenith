// How the header's right cluster fits the free space right of the crumb (DESIGN.md
// section 2). Pure: header.js measures, this decides. The collapse order: the Ctrl K hint
// goes first, then Ask narrows from its full width to its minimum, then Ask becomes a
// search icon, then Change this becomes its pencil; the crumb narrows last, never under
// its minimum. The crumb's text fits its box by crumbText.

export const SCHEME = "zenith://";
// At this window width and under, the phone layout (zenith-ui.css): Ask is its search icon
// and Change this its pencil whatever the free space, and the crumb fills what is left.
export const PHONE_MAX = 640;

/**
 * free: px right of the crumb for the right cluster (and the quiet line); ask: {full, min,
 * icon} widths; tools: {word, icons} widths of the Change this and toggles group with and
 * without the word; gap: px between Ask and the tools; quiet: px the quiet line keeps when
 * Ask can spare it; crumb: {width, min} the crumb's width now and its floor.
 * Returns {fit: "hint" | "field" | "ask-icon" | "icons", ask: px or null, crumb: px or null}
 * where crumb is set only when the crumb must narrow. phone: the window is PHONE_MAX wide or
 * less, so the answer is always the icons, with the crumb left to the CSS.
 */
export function fitHeader({ free, ask, tools, gap, quiet, crumb, phone }) {
  if (phone) return { fit: "icons", ask: null, crumb: null };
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
 * The crumb's width once the right cluster has its fit, or null for its natural width.
 * width: its natural width; spare: the quiet line's column now. It grows into that column
 * past the `keep` px the quiet line holds for a message and its Undo, up to `cap`; where the
 * column is under `floor` px (no room for Undo), it gives the difference back, never going
 * under `min`.
 */
export function crumbWidth({ width, spare, keep, floor, cap, min }) {
  if (spare > keep) {
    const grown = Math.floor(Math.min(cap, width + spare - keep));
    return grown > width ? grown : null;
  }
  if (spare < floor) {
    const narrower = Math.max(min, Math.floor(width - (floor - spare)));
    return narrower < width ? narrower : null;
  }
  return null;
}

/**
 * Replaces a leading place id with its friendly label for the compact phone header
 * (e.g. "zenith://projects" -> "Today", "zenith://make/pdf" -> "Studio/pdf") while
 * leaving canonical addresses untouched in aria-label, tooltips and Copy address.
 */
export function phoneAddressLabel(address, places = []) {
  const raw = String(address ?? "");
  const path = raw.startsWith(SCHEME) ? raw.slice(SCHEME.length) : raw;
  if (!path) return "";
  const parts = path.split("/");
  const match = Array.isArray(places)
    ? places.find((p) => p && p.id === parts[0] && p.label)
    : null;
  if (!match) return path;
  parts[0] = match.label;
  return parts.join("/");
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
