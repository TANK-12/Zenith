// How a track reads in the Music place, as plain functions (tested in node): a title loses
// its leading track number, and the second line names the folder the file sits in rather
// than repeating the file name.

// A leading track number: "01 ", "1-02 ", "07. ", "12 - ", "3) ". A space must follow, and
// a number with no leading zero counts only before punctuation, so "99 Luftballons",
// "2132 dystopia sunset", "24-7", "1.5 Degrees" and "4-3-3 Formation" keep theirs.
const NUMBER = /^(?:0\d\s+|\d-\d{2}\s+|\d{1,2}\s*[-._)]\s+)(?=\S)/;

// A downloader's id at the end: " [q172866215]", " [3UJZ8CndI8Y]" (8 to 15 letters, digits,
// _ or -). "[live]" is too short to be one.
const ID = /\s+\[(?=[A-Za-z0-9_-]*(?:\d|[a-z][A-Z]))[A-Za-z0-9_-]{8,15}\]$/;

/**
 * A track's title without its leading track number or a downloader's trailing id (each
 * kept when nothing else is left).
 */
export function trackTitle(title) {
  const t = String(title ?? "").trim();
  const keep = (bare, whole) => (/[\p{L}\p{N}]/u.test(bare) ? bare : whole);
  const numbered = keep(t.replace(NUMBER, ""), t);
  return keep(numbered.replace(ID, ""), numbered);
}

/** Where a track sits: its folder inside the music folder, or the music folder itself. */
export function trackWhere(track) {
  const rel = String(track?.rel ?? "");
  const cut = Math.max(rel.lastIndexOf("/"), rel.lastIndexOf("\\"));
  return cut > 0 ? rel.slice(0, cut) : String(track?.folder ?? "");
}

/** Whether a track matches a filter: every word in its title or where it sits. */
export function trackMatches(track, query) {
  const q = String(query ?? "").trim().toLowerCase();
  if (!q) return true;
  const text = `${track?.title ?? ""} ${track?.rel ?? ""} ${trackWhere(track)}`
    .toLowerCase();
  return q.split(/\s+/).every((w) => text.includes(w));
}
