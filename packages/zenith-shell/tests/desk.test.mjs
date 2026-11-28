// Unit tests for Today & Focus (logic/desk.js) and Toolbox (logic/toolbox.js).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  filterSnippets,
  filterTasks,
  formatClock,
  formatCountdown,
  habitStreak,
  lastNDays,
  todayFocusMinutes,
  todayIso,
} from "../src/logic/desk.js";
import {
  contrastRatio,
  convertUnit,
  evalExpression,
  formatBytes,
  formatUptime,
  generatePassphrase,
  generateUuid,
  hexToRgb,
  parseTimestamp,
  rgbToHex,
  rgbToHsl,
  sha256Fallback,
  textStats,
  wcagBadge,
} from "../src/logic/toolbox.js";
import { toHeaderResults } from "../src/logic/sync.js";

test("desk logic: clock, 7-day window, habit streaks and focus countdown", () => {
  const now = new Date(2026, 10, 28, 22, 5, 0);
  assert.equal(todayIso(now), "2026-11-28");
  assert.deepEqual(formatClock(now), {
    time: "22:05",
    date: "Saturday 28 November",
  });
  const days = lastNDays(7, now);
  assert.equal(days.length, 7);
  assert.equal(days[6].iso, "2026-11-28");
  assert.equal(days[6].isToday, true);
  assert.equal(days[0].iso, "2026-11-22");

  assert.equal(
    habitStreak(["2026-11-26", "2026-11-27", "2026-11-28"], now),
    3,
  );
  // Still counts yesterday's live streak before today is ticked.
  assert.equal(habitStreak(["2026-11-26", "2026-11-27"], now), 2);
  assert.equal(habitStreak(["2026-11-20"], now), 0);

  assert.equal(formatCountdown(1500), "25:00");
  assert.equal(formatCountdown(3661), "1:01:01");
  assert.equal(
    todayFocusMinutes(
      [
        { minutes: 25, completedAt: now.getTime() },
        { minutes: 50, completedAt: now.getTime() - 60000 },
        { minutes: 30, completedAt: new Date(2026, 10, 20, 10, 0).getTime() },
      ],
      now,
    ),
    75,
  );
});

test("desk logic: task and snippet filters keep active and pinned items first", () => {
  const tasks = [
    { id: "1", title: "Done one", done: true, lane: "today", tag: "a" },
    { id: "2", title: "Active next", done: false, lane: "next", tag: "b" },
    { id: "3", title: "Active today", done: false, lane: "today", tag: "zen" },
  ];
  const all = filterTasks(tasks, "", "all");
  assert.equal(all[2].id, "1");
  assert.equal(filterTasks(tasks, "zen", "today").length, 1);

  const snips = [
    {
      id: "a",
      title: "Old",
      kind: "note",
      body: "x",
      tags: [],
      pinned: false,
      updatedAt: 10,
    },
    {
      id: "b",
      title: "Pinned",
      kind: "command",
      body: "ls",
      tags: ["sh"],
      pinned: true,
      updatedAt: 5,
    },
  ];
  const res = filterSnippets(snips, "", "all");
  assert.equal(res[0].id, "b");
  assert.equal(filterSnippets(snips, "sh", "command").length, 1);
});

test("toolbox logic: safe maths, units, WCAG contrast, text stats and timestamps", () => {
  assert.equal(evalExpression("18% * 240 + 42"), 85.2);
  assert.equal(evalExpression("sqrt(144) + 2^3"), 20);
  assert.equal(evalExpression("10 / 0"), null);
  assert.equal(evalExpression("alert(1)"), null);

  assert.equal(convertUnit(100, "temp", "c", "f"), 212);
  assert.equal(convertUnit(-300, "temp", "c", "k"), null);
  assert.equal(convertUnit(1, "data", "gb", "mb"), 1024);

  assert.deepEqual(hexToRgb("#141a21"), { r: 20, g: 26, b: 33 });
  assert.equal(rgbToHsl({ r: 255, g: 0, b: 0 }).h, 0);
  const ratio = contrastRatio("#ffffff", "#000000");
  assert.equal(ratio, 21);
  assert.match(wcagBadge(ratio), /AAA/);

  const st = textStats("Hello Zenith\nsecond line");
  assert.equal(st.words, 4);
  assert.equal(st.lines, 2);

  assert.equal(formatUptime(90061), "1d 1h");
  assert.equal(formatBytes(3 * 1024 * 1024), "3.0 MiB");
  assert.equal(parseTimestamp("1700000000").unixSecs, 1700000000);
  assert.match(generatePassphrase(4), /^[a-z]+-[a-z]+-[a-z]+-[a-z]+-\d{2}$/);
  assert.equal(rgbToHex(hexToRgb("#fff")), "#ffffff");
  assert.match(
    generateUuid(),
    /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/,
  );
  assert.equal(
    sha256Fallback("abc"),
    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
  );
});

test("search results map desk and toolbox items cleanly", () => {
  const mapped = toHeaderResults({
    groups: [
      {
        label: "Today & Snippets",
        items: [
          {
            title: "Buy milk",
            detail: "Task",
            open: { desk: "t-1", view: "tasks" },
          },
          {
            title: "Check build",
            detail: "Snippet",
            open: { toolbox: "s-1", view: "snippets" },
          },
        ],
      },
    ],
  });
  assert.equal(mapped[0].kind, "desk");
  assert.equal(mapped[1].kind, "toolbox");
});
