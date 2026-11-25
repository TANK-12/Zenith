import assert from "node:assert/strict";
import { test } from "node:test";
import {
  byDay,
  dayText,
  EMPTY_TEXT,
  helpText,
  listText,
  partText,
  resetAsk,
  resetLine,
  resetText,
  restoredText,
  rowState,
  shownParts,
  steppedText,
  timeText,
  whenText,
  whoLine,
  whoText,
} from "../src/logic/history.js";

// Local times, so the day words hold in any time zone.
const NOW = new Date(2026, 10, 25, 19, 30).getTime();
const at = (day, h, m) => new Date(2026, 10, day, h, m).getTime();

test("who made a change, by zenithd's names; unknown or missing counts as you", () => {
  assert.deepEqual(
    ["you", "phone", "ask", "wish", "restore", "reset"].map(whoText),
    [
      "You",
      "Another device",
      "Ask",
      "A wish",
      "A restore",
      "A reset to defaults",
    ],
  );
  assert.equal(whoText(undefined), "You");
  assert.equal(whoText("toString"), "You");
  assert.equal(whoLine({ by: "ask", undone: false }), "Ask");
  assert.equal(whoLine({ by: "wish", undone: true }), "A wish · Undone");
});

test("days and times read plainly, 24-hour", () => {
  assert.equal(dayText(at(25, 8, 0), NOW), "Today");
  assert.equal(dayText(at(24, 23, 59), NOW), "Yesterday");
  assert.equal(dayText(at(23, 12, 0), NOW), "Mon 23 Nov");
  assert.equal(
    dayText(new Date(2025, 11, 31, 9).getTime(), NOW),
    "Wed 31 Dec 2025",
  );
  // A clock set back (a change "after" now) still counts as today.
  assert.equal(dayText(at(26, 9, 0), NOW), "Today");
  assert.equal(timeText(at(25, 8, 5)), "08:05");
  assert.equal(whenText(at(25, 18, 16), NOW), "at 18:16");
  assert.equal(whenText(at(24, 7, 0), NOW), "at 07:00 yesterday");
  assert.equal(whenText(at(23, 12, 0), NOW), "on Mon 23 Nov at 12:00");
});

test("a part reads as Change this shows a plan", () => {
  assert.equal(
    partText({ label: "Mode", before: "Auto", after: "Dark" }),
    "Mode: Auto → Dark",
  );
});

test("changes group under their day, newest first, in order", () => {
  const changes = [
    { seq: 4, at: at(25, 18, 0) },
    { seq: 3, at: at(25, 9, 0) },
    { seq: 2, at: at(24, 22, 0) },
    { seq: 1, at: at(20, 10, 0) },
  ];
  const days = byDay(changes, NOW);
  assert.deepEqual(days.map((d) => d.day), [
    "Today",
    "Yesterday",
    "Fri 20 Nov",
  ]);
  assert.deepEqual(days.map((d) => d.changes.map((c) => c.seq)), [[4, 3], [2], [
    1,
  ]]);
  assert.deepEqual(byDay([], NOW), []);
});

test("a row offers Restore to here, shows Now, or shows Undone", () => {
  assert.equal(rowState({ undone: true, now: false }), "undone");
  assert.equal(rowState({ undone: false, now: true }), "now");
  assert.equal(rowState({ undone: false, now: false }), "restore");
});

test("a big change shows three parts and 'and N more'; four or fewer show whole", () => {
  const parts = (n) => Array.from({ length: n }, (_, i) => i);
  assert.deepEqual(shownParts(parts(4)), { shown: [0, 1, 2, 3], more: 0 });
  assert.deepEqual(shownParts(parts(5)), { shown: [0, 1, 2], more: 2 });
  assert.deepEqual(shownParts([]), { shown: [], more: 0 });
});

test("lists of settings read as English", () => {
  assert.equal(listText([]), "");
  assert.equal(listText(["Mode"]), "Mode");
  assert.equal(listText(["Mode", "Text size"]), "Mode and Text size");
  assert.equal(
    listText(["Mode", "Text size", "Motion"]),
    "Mode, Text size and Motion",
  );
  assert.equal(listText(["A", "B", "C", "D", "E"]), "A, B and 3 more");
});

test("the help line says how much History keeps", () => {
  assert.match(
    helpText(200),
    /^Your settings changes, newest first; Zenith keeps the last 200\./,
  );
  assert.match(helpText(200), /Undo takes that back\.$/);
});

test("Defaults says what differs, and Reset asks before it acts", () => {
  const one = [{ label: "Mode" }];
  const three = [{ label: "Mode" }, { label: "Text size" }, {
    label: "Motion",
  }];
  assert.equal(resetLine([]), "Every setting follows its default.");
  assert.equal(resetLine(one), "Mode differs from its default.");
  assert.equal(
    resetLine(three),
    "3 settings differ from their defaults: Mode, Text size and Motion.",
  );
  assert.equal(resetAsk([]), "Every setting already follows its default.");
  assert.equal(
    resetAsk(one),
    "Put Mode back to its default? Undo takes it back.",
  );
  assert.equal(
    resetAsk(three),
    "Put 3 settings back to their defaults (Mode, Text size and Motion)? Undo takes it back.",
  );
});

test("after Restore and Reset, the line says what happened, or that nothing had to", () => {
  const change = { at: at(25, 18, 16) };
  assert.equal(
    restoredText(change, { what: "Mode" }, NOW),
    "Settings are back to how they were at 18:16",
  );
  assert.equal(
    restoredText(change, { what: null }, NOW),
    "Settings are already as they were at 18:16",
  );
  assert.equal(
    resetText({ what: "Mode" }),
    "Settings are back to their defaults",
  );
  assert.equal(
    resetText({ what: null }),
    "Every setting already follows its default",
  );
  assert.match(EMPTY_TEXT, /^No changes yet\./);
});

test("after Undo or Redo in History, the foot names the change in the rows' words", () => {
  const changes = [
    {
      seq: 3,
      undone: true,
      parts: [{ label: "Motion", before: "Calm", after: "Off" }],
    },
    {
      seq: 2,
      undone: true,
      parts: [
        { label: "Mode", before: "Dark", after: "Auto" },
        { label: "Text size", before: "112%", after: "100%" },
      ],
    },
    {
      seq: 1,
      undone: false,
      parts: [{ label: "Mode", before: "Auto", after: "Dark" }],
    },
  ];
  assert.equal(
    steppedText(changes, false),
    "Undid Mode: Dark → Auto; Text size: 112% → 100%",
  );
  assert.equal(steppedText(changes, true), "Redid Mode: Auto → Dark");
  assert.equal(steppedText([], false), null);
  assert.equal(steppedText([{ seq: 1, undone: false, parts: [] }], true), null);
});
