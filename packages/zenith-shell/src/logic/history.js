// History's small rules and words, kept pure so node tests them. zenithd keeps the
// changes (its settings undo log, GET /api/settings/history) and decides what Restore to
// here and Reset to defaults change; this only puts them in words and groups them by day.

/** Who made a change, by zenithd's "by" names. */
const WHO = {
  you: "You",
  phone: "Another device",
  ask: "Ask",
  wish: "A wish",
  restore: "A restore",
  reset: "A reset to defaults",
};

/** "You", "Ask", "A restore": who made a change. A missing or unknown name counts as you. */
export function whoText(by) {
  return Object.hasOwn(WHO, by) ? WHO[by] : WHO.you;
}

const DAY_MS = 86_400_000;

/** Local midnight before `at`. */
function dayStart(at) {
  const d = new Date(at);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** Whole local days from `at` to `now` (a clock set back counts as today). */
function daysAgo(at, now) {
  return Math.max(0, Math.round((dayStart(now) - dayStart(at)) / DAY_MS));
}

/** "Today", "Yesterday" or "Mon 23 Nov" (with the year when it is another year's). */
export function dayText(at, now = Date.now()) {
  const days = daysAgo(at, now);
  if (days === 0) return "Today";
  if (days === 1) return "Yesterday";
  const d = new Date(at);
  const opts = { weekday: "short", day: "numeric", month: "short" };
  if (d.getFullYear() !== new Date(now).getFullYear()) opts.year = "numeric";
  return d.toLocaleDateString("en-GB", opts).replace(",", "");
}

/** "18:16": a change's time of day, 24-hour. */
export function timeText(at) {
  const d = new Date(at);
  const two = (n) => String(n).padStart(2, "0");
  return `${two(d.getHours())}:${two(d.getMinutes())}`;
}

/** "at 18:16", "at 18:16 yesterday" or "on Mon 23 Nov at 18:16". */
export function whenText(at, now = Date.now()) {
  const days = daysAgo(at, now);
  if (days === 0) return `at ${timeText(at)}`;
  if (days === 1) return `at ${timeText(at)} yesterday`;
  return `on ${dayText(at, now)} at ${timeText(at)}`;
}

/** One setting's part of a change, as Change this shows a plan: "Mode: Auto → Dark". */
export function partText(part) {
  return `${part.label}: ${part.before} → ${part.after}`;
}

/** Changes (newest first) under the day each was made: [{day, changes}]. */
export function byDay(changes, now = Date.now()) {
  const out = [];
  for (const c of changes) {
    const day = dayText(c.at, now);
    if (out.at(-1)?.day !== day) out.push({ day, changes: [] });
    out.at(-1).changes.push(c);
  }
  return out;
}

/** What a row offers: "undone" (Redo brings it back), "now" (as things are) or "restore". */
export function rowState(change) {
  if (change.undone) return "undone";
  return change.now ? "now" : "restore";
}

/** The row's who line: "Ask", or "Ask · Undone" once undone. */
export function whoLine(change) {
  const who = whoText(change.by);
  return change.undone ? `${who} · Undone` : who;
}

/** How many parts a row lists before "and N more" (that many, or one fewer and the rest). */
export const PARTS_SHOWN = 4;

/** The parts a row shows at first, and how many wait behind "and N more". */
export function shownParts(parts, most = PARTS_SHOWN) {
  if (parts.length <= most) return { shown: parts, more: 0 };
  return { shown: parts.slice(0, most - 1), more: parts.length - most + 1 };
}

/** "Mode", "Mode and Text size", "Mode, Text size and 2 more". */
export function listText(labels, most = 3) {
  if (labels.length <= 1) return labels.join("");
  if (labels.length <= most) {
    return `${labels.slice(0, -1).join(", ")} and ${labels.at(-1)}`;
  }
  return `${labels.slice(0, most - 1).join(", ")} and ${
    labels.length - most + 1
  } more`;
}

/** The line at the top: what History holds, and what Restore to here does. */
export function helpText(limit) {
  return `Your settings changes, newest first; Zenith keeps the last ${limit}. ` +
    "Restore to here puts settings back as they were then; Undo takes that back.";
}

/** The Defaults card's line: what differs from the defaults now. */
export function resetLine(changed) {
  const n = changed.length;
  if (!n) return "Every setting follows its default.";
  const what = listText(changed.map((c) => c.label));
  return n === 1
    ? `${what} differs from its default.`
    : `${n} settings differ from their defaults: ${what}.`;
}

/** The question Reset to defaults asks first, from zenithd's list of changed settings. */
export function resetAsk(changed) {
  const n = changed.length;
  if (!n) return "Every setting already follows its default.";
  const what = listText(changed.map((c) => c.label));
  return n === 1
    ? `Put ${what} back to its default? Undo takes it back.`
    : `Put ${n} settings back to their defaults (${what})? Undo takes it back.`;
}

/** The line after Restore to here. */
export function restoredText(change, answer, now = Date.now()) {
  const when = whenText(change.at, now);
  return answer?.what
    ? `Settings are back to how they were ${when}`
    : `Settings are already as they were ${when}`;
}

/** The line after Reset to defaults. */
export function resetText(answer) {
  return answer?.what
    ? "Settings are back to their defaults"
    : "Every setting already follows its default";
}

/**
 * The foot after Undo or Redo in History, in the rows' words: "Undid Mode: Dark → Auto".
 * The change is the one the step moved over: for undo the undone row next to the kept
 * ones, for redo the newest kept row. Null when the list says nothing (the quiet line's
 * words stand then).
 */
export function steppedText(changes, redo) {
  const c = redo
    ? changes.find((x) => !x.undone)
    : changes.filter((x) => x.undone).at(-1);
  if (!c?.parts?.length) return null;
  return `${redo ? "Redid" : "Undid"} ${c.parts.map(partText).join("; ")}`;
}

/** An empty History says where changes come from. */
export const EMPTY_TEXT =
  "No changes yet. Changes made in Settings, by Ask or by a wish show here.";
