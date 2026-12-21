import test from "node:test";
import assert from "node:assert/strict";
import {
  calendarApiPath,
  filterCalendar,
  monthGridDates,
  stepDays,
  stepMonths,
  weekDates,
} from "../src/calendar.js";

test("monthGridDates builds Monday-first 35 or 42 cell grids", () => {
  const grid = monthGridDates("2026-12-06");
  assert.ok(grid.length === 35 || grid.length === 42);
  // Dec 1, 2026 is a Tuesday, so Monday Nov 30 is cell 0.
  assert.equal(grid[0].iso, "2026-11-30");
  assert.equal(grid[0].inMonth, false);
  assert.equal(grid[1].iso, "2026-12-01");
  assert.equal(grid[1].inMonth, true);
});

test("stepDays, stepMonths and weekDates handle month boundaries cleanly", () => {
  assert.equal(stepDays("2026-12-31", 1), "2027-01-01");
  assert.equal(stepMonths("2026-01-31", 1), "2026-02-28");
  const wk = weekDates("2026-12-06"); // Sunday -> Mon Nov 30 .. Sun Dec 6
  assert.equal(wk.length, 7);
  assert.equal(wk[0], "2026-11-30");
  assert.equal(wk[6], "2026-12-06");
});

test("filterCalendar matches events and mood words in journals", () => {
  const res = filterCalendar(
    [
      {
        title: "Morning shift",
        notes: "Welshpool",
        date: "2026-12-06",
        kind: "event",
      },
      { title: "Dentist", notes: "", date: "2026-12-08", kind: "reminder" },
    ],
    [{ date: "2026-12-06", mood: 5, text: "Finished Rust hub" }],
    "great",
  );
  assert.equal(res.events.length, 0);
  assert.equal(res.journals.length, 1);
});

test("calendarApiPath appends local today query for GET and POST", () => {
  assert.equal(
    calendarApiPath("", "2026-12-21"),
    "/api/app/calendar?today=2026-12-21",
  );
  assert.equal(
    calendarApiPath("event", "2026-12-21"),
    "/api/app/calendar/event?today=2026-12-21",
  );
});
