// Zenith's line icons, drawn by hand in this file: a 24-unit grid shown at 20px, 1.75
// stroke, round caps and joins, one metaphor per idea. Status glyphs sit on a 16-unit
// grid. No icon font, no emoji. Adding an icon is one entry in ICONS.

// The gear, simplified in design round 2: one outline with eight square teeth and a hub,
// all straight lines.
const GEAR =
  "M10.48 5.42 10.59 3.11 13.41 3.11 13.52 5.42 15.58 6.28 17.29 4.72 19.28 6.71 " +
  "17.72 8.42 18.58 10.48 20.89 10.59 20.89 13.41 18.58 13.52 17.72 15.58 19.28 " +
  "17.29 17.29 19.28 15.58 17.72 13.52 18.58 13.41 20.89 10.59 20.89 10.48 18.58 " +
  "8.42 17.72 6.71 19.28 4.72 17.29 6.28 15.58 5.42 13.52 3.11 13.41 3.11 10.59 " +
  "5.42 10.48 6.28 8.42 4.72 6.71 6.71 4.72 8.42 6.28Z";

const SPEAKER = '<path d="M4.25 9.25h2.9l4.6-3.9v13.3l-4.6-3.9h-2.9z"/>';

/** Icon bodies (inner SVG) on the 24-unit grid. */
export const ICONS = {
  // Zenith: the sky's dome over the horizon, with the zenith point above it.
  mark:
    '<path d="M5.25 16.5a6.75 6.75 0 0 1 13.5 0"/><path d="M3.75 16.5h16.5"/><path d="M8.25 20h7.5"/>' +
    '<circle cx="12" cy="5" r="1.75" fill="currentColor" stroke="none"/>',
  home:
    '<path d="M3.75 10.6 12 4l8.25 6.6"/><path d="M6 9v10.25h4.25V14.5h3.5v4.75H18V9"/>',
  projects:
    '<path d="M3.75 7.5c0-.97.78-1.75 1.75-1.75h3.56c.47 0 .91.18 1.24.51l1.4 1.41c.33.33.77.51 1.24.51h5.56c.97 0 1.75.78 1.75 1.75v8.32c0 .97-.78 1.75-1.75 1.75H5.5c-.97 0-1.75-.78-1.75-1.75z"/>' +
    '<path d="M3.75 10.75h16.5"/>',
  make:
    '<path d="M11.25 4.75H6.5a1.75 1.75 0 0 0-1.75 1.75v11a1.75 1.75 0 0 0 1.75 1.75h11a1.75 1.75 0 0 0 1.75-1.75v-4.75"/>' +
    '<path d="M16.9 3.85a2.05 2.05 0 0 1 2.9 2.9l-6.8 6.8-3.75 1 1-3.75z"/>',
  library:
    '<rect x="4.25" y="4.5" width="3.75" height="15" rx=".75"/><rect x="8" y="6.75" width="3.75" height="12.75" rx=".75"/>' +
    '<path d="m13.9 6.66 3.07-.82a.75.75 0 0 1 .92.53l3.3 12.3a.75.75 0 0 1-.53.92l-3.07.82a.75.75 0 0 1-.92-.53l-3.3-12.3a.75.75 0 0 1 .53-.92z"/>',
  market:
    '<path d="M5.4 8.25h13.2l-.86 10.55a1.75 1.75 0 0 1-1.75 1.6H8a1.75 1.75 0 0 1-1.74-1.6z"/>' +
    '<path d="M9 10.75V7.5a3 3 0 0 1 6 0v3.25"/>',
  settings: `<path d="${GEAR}"/><circle cx="12" cy="12" r="2.5"/>`,
  // A pane's own settings (the strip): three slider tracks, each line stopping at its knob.
  tune: '<path d="M4 6h9M17 6h3M4 12h3M11 12h9M4 18h9M17 18h3"/>' +
    '<circle cx="15" cy="6" r="2"/><circle cx="9" cy="12" r="2"/><circle cx="15" cy="18" r="2"/>',
  apps:
    '<rect x="4.5" y="4.5" width="6" height="6" rx="1.5"/><rect x="13.5" y="4.5" width="6" height="6" rx="1.5"/>' +
    '<rect x="4.5" y="13.5" width="6" height="6" rx="1.5"/><rect x="13.5" y="13.5" width="6" height="6" rx="1.5"/>',
  music:
    '<path d="M9.25 17.25V6.25l10-2.25v11.25"/><circle cx="6.75" cy="17.25" r="2.5"/><circle cx="16.75" cy="15.25" r="2.5"/>',
  play: '<path d="M8 5.75v12.5L18.25 12z"/>',
  pause: '<path d="M8.75 5.75v12.5"/><path d="M15.25 5.75v12.5"/>',
  next: '<path d="M6.5 6.25v11.5L14.75 12z"/><path d="M17.75 6.25v11.5"/>',
  back: '<path d="M19.25 12H4.75"/><path d="M10.5 6.25 4.75 12l5.75 5.75"/>',
  forward:
    '<path d="M4.75 12h14.5"/><path d="M13.5 6.25 19.25 12l-5.75 5.75"/>',
  search:
    '<circle cx="10.75" cy="10.75" r="6"/><path d="m15.25 15.25 4.5 4.5"/>',
  // Change this: a pencil (the button keeps it when it collapses to an icon).
  change:
    '<path d="M15.9 4.6a2.47 2.47 0 0 1 3.5 3.5L8.5 19l-4.75 1.25L5 15.5z"/><path d="m14 6.5 3.5 3.5"/>',
  // Drawer toggles: a 4px filled side bar (the drawer's edge), so they never read as the
  // pane split icon; pressed, the filled half shows (class z-ic-fill).
  "panel-left":
    '<path d="M6 5h2.5v14H6a2.25 2.25 0 0 1-2.25-2.25v-9.5A2.25 2.25 0 0 1 6 5z" fill="currentColor" stroke="none"/>' +
    '<path class="z-ic-fill" d="M8 5h4v14H8z" fill="currentColor" stroke="none"/>' +
    '<rect x="3.75" y="5" width="16.5" height="14" rx="2.25"/>',
  "panel-right":
    '<path d="M15.5 5H18a2.25 2.25 0 0 1 2.25 2.25v9.5A2.25 2.25 0 0 1 18 19h-2.5z" fill="currentColor" stroke="none"/>' +
    '<path class="z-ic-fill" d="M12 5h4v14h-4z" fill="currentColor" stroke="none"/>' +
    '<rect x="3.75" y="5" width="16.5" height="14" rx="2.25"/>',
  "sound-off":
    `${SPEAKER}<path d="M15.25 9.25a3.9 3.9 0 0 1 .9 4.1"/><path d="m3.75 3.75 16.5 16.5"/>`,
  "sound-touches": `${SPEAKER}<path d="M15.25 9.25a3.9 3.9 0 0 1 0 5.5"/>`,
  "sound-full":
    `${SPEAKER}<path d="M15.25 9.25a3.9 3.9 0 0 1 0 5.5"/><path d="M17.9 6.6a7.6 7.6 0 0 1 0 10.8"/>`,
  laptop:
    '<path d="M5.25 6.5c0-.69.56-1.25 1.25-1.25h11c.69 0 1.25.56 1.25 1.25V15H5.25z"/>' +
    '<path d="M3 15h18v.75c0 .97-.78 1.75-1.75 1.75H4.75C3.78 17.5 3 16.72 3 15.75z"/>',
  more:
    '<circle cx="6" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.4" fill="currentColor" stroke="none"/>' +
    '<circle cx="18" cy="12" r="1.4" fill="currentColor" stroke="none"/>',
  copy: '<rect x="8.75" y="8.75" width="11" height="11" rx="1.75"/>' +
    '<path d="M15.25 5.75v-.5c0-.83-.67-1.5-1.5-1.5h-8.5c-.83 0-1.5.67-1.5 1.5v8.5c0 .83.67 1.5 1.5 1.5h.5"/>',
  close: '<path d="m6.5 6.5 11 11M17.5 6.5l-11 11"/>',
  check: '<path d="m5 12.75 4.25 4.25L19 7.25"/>',
  "chevron-down": '<path d="m7.5 10 4.5 4.5 4.5-4.5"/>',
  "chevron-right": '<path d="m10 7.5 4.5 4.5-4.5 4.5"/>',
  // Pane split: "Show both panes" (two outlined halves) and "Keep only this pane" (one
  // plain rectangle, no bar).
  columns:
    '<rect x="3.75" y="5" width="16.5" height="14" rx="2.25"/><path d="M12 5v14"/>',
  "pane-one": '<rect x="3.75" y="5" width="16.5" height="14" rx="2.25"/>',
  undo:
    '<path d="M8.75 14.25 4.5 10l4.25-4.25"/><path d="M4.75 10h9.5a5.25 5.25 0 0 1 0 10.5H11.5"/>',
  // History: a clock whose hand winds back.
  history:
    '<path d="M4.75 12a7.25 7.25 0 1 0 2.12-5.13"/><path d="M4.75 4.5v4.25H9"/>' +
    '<path d="M12 8.5V12l2.5 1.5"/>',
  download:
    '<path d="M12 4.25v10.5"/><path d="m7.75 10.5 4.25 4.25 4.25-4.25"/><path d="M5 19.25h14"/>',
  retry:
    '<path d="M19.25 12a7.25 7.25 0 1 1-2.12-5.13"/><path d="M19.25 4.5v4.25H15"/>',
  offline:
    '<path d="M8.6 7.05A5.9 5.9 0 0 1 17.6 11a3.75 3.75 0 0 1 1.9 6.3M16 18.75H7.25a4.5 4.5 0 0 1-1.6-8.7"/>' +
    '<path d="m3.75 3.75 16.5 16.5"/>',
  plus: '<path d="M12 5.25v13.5M5.25 12h13.5"/>',
  // Open outside Zenith: an arrow leaving a box.
  external: '<path d="M13.75 4.75h5.5v5.5"/><path d="m19.25 4.75-8 8"/>' +
    '<path d="M17.25 13.5v4.25a1.5 1.5 0 0 1-1.5 1.5h-9.5a1.5 1.5 0 0 1-1.5-1.5v-9.5a1.5 1.5 0 0 1 1.5-1.5h4.25"/>',
  // Today & Focus: a calm stopwatch dial with a top stem.
  timer: '<circle cx="12" cy="13.25" r="7"/><path d="M12 9.5v3.75l2.5 1.75"/>' +
    '<path d="M9.5 3.75h5"/><path d="M12 3.75v2.5"/>',
  // Toolbox: an open-end spanner on the 45-degree axis.
  wrench:
    '<path d="M14.5 6.5a4.25 4.25 0 0 0-5.4 5.4l-4.6 4.6a1.75 1.75 0 1 0 2.5 2.5l4.6-4.6a4.25 4.25 0 0 0 5.4-5.4l-2.3 2.3-2.5-.5-.5-2.5z"/>',
  // Machine pulse: a processor package with side pins.
  cpu: '<rect x="7.5" y="7.5" width="9" height="9" rx="1.5"/>' +
    '<path d="M9.5 4.25v3.25M14.5 4.25v3.25M9.5 16.5v3.25M14.5 16.5v3.25"/>' +
    '<path d="M4.25 9.5h3.25M4.25 14.5h3.25M16.5 9.5h3.25M16.5 14.5h3.25"/>',
  // Snippets & Bookmarks: a clean ribbon mark.
  bookmark:
    '<path d="M6.5 4.75h11a1 1 0 0 1 1 1v14.5L12 16l-6.5 4.25V5.75a1 1 0 0 1 1-1z"/>',
  // Daily habits: a clean diamond spark.
  spark:
    '<path d="M12 3.75 14.3 9.7 20.25 12 14.3 14.3 12 20.25 9.7 14.3 3.75 12 9.7 9.7z"/>',
};

/** Status glyphs on the 16-unit grid (DESIGN.md section 3). */
export const GLYPHS = {
  verified:
    '<circle cx="8" cy="8" r="6.25"/><path d="m5.4 8.2 1.8 1.8 3.4-3.7"/>',
  reasoned:
    '<path d="M3.25 6.25c1.6-1.6 3.15-1.6 4.75 0s3.15 1.6 4.75 0"/><path d="M3.25 10.25c1.6-1.6 3.15-1.6 4.75 0s3.15 1.6 4.75 0"/>',
  waiting: '<circle cx="8" cy="8" r="6.25"/><path d="M8 4.75V8l2.25 1.5"/>',
  // A dotted ring: 1.75 stroke, ten 2px dashes with 2px gaps round a 6.25 radius.
  planned:
    '<circle cx="8" cy="8" r="6.25" stroke-width="1.75" stroke-linecap="butt" stroke-dasharray="1.963 1.963"/>',
  error:
    '<circle cx="8" cy="8" r="6.25"/><path d="M8 4.9v3.6"/><circle cx="8" cy="11.1" r=".55" fill="currentColor"/>',
};

const attrs = (label) =>
  label
    ? `role="img" aria-label="${label.replace(/"/g, "&quot;")}"`
    : 'aria-hidden="true" focusable="false"';

/** SVG markup for a line icon. size in px (20 by default); label makes it an image. */
export function icon(name, { size = 20, label = "", className = "" } = {}) {
  const body = ICONS[name];
  if (!body) throw new Error(`No icon named "${name}"`);
  return (
    `<svg class="z-icon ${className}" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" ` +
    `stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" ${
      attrs(label)
    }>` +
    `${body}</svg>`
  );
}

/** SVG markup for a 16px status glyph. */
export function glyph(name, { size = 16, label = "" } = {}) {
  const body = GLYPHS[name];
  if (!body) throw new Error(`No status glyph named "${name}"`);
  return (
    `<svg class="z-glyph z-glyph-${name}" width="${size}" height="${size}" viewBox="0 0 16 16" fill="none" ` +
    `stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" ${
      attrs(label)
    }>` +
    `${body}</svg>`
  );
}

/** The four honest status words and their glyphs (creed 5). */
export const STATUS = {
  verified: { glyph: "verified", word: "Verified" },
  reasoned: { glyph: "reasoned", word: "Reasoned" },
  waiting: { glyph: "waiting", word: "Waiting" },
  planned: { glyph: "planned", word: "Planned" },
};

/** Markup for a status chip: glyph plus word, the colour on the glyph only. */
export function statusChip(status, word) {
  const s = STATUS[status];
  if (!s) {
    throw new Error(
      `No status "${status}": use ${Object.keys(STATUS).join(", ")}`,
    );
  }
  return `<span class="z-chip" data-status="${status}">${glyph(s.glyph)}<span>${
    word ?? s.word
  }</span></span>`;
}
