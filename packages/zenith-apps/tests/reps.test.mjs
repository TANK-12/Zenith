import assert from "node:assert/strict";
import test from "node:test";
import { formatWorkoutChip, sortTrackersForToday } from "../src/reps.js";

test("formatWorkoutChip formats strength, cardio and plain habits cleanly", () => {
  assert.equal(
    formatWorkoutChip({ reps: 5, weightKg: 82.5 }, "strength", "kg"),
    "5 × 82.5 kg",
  );
  assert.equal(
    formatWorkoutChip({ distanceKm: 5.2, minutes: 26 }, "cardio", "km"),
    "5.2 km · 26 min",
  );
  assert.equal(formatWorkoutChip({ amount: 1 }, "habit", "done"), "Done");
});

test("sortTrackersForToday puts at-risk streaks ahead of unlogged and completed", () => {
  const sorted = sortTrackersForToday([
    { id: "done", atRisk: false, loggedToday: true, currentStreak: 10 },
    { id: "risk", atRisk: true, loggedToday: false, currentStreak: 4 },
    { id: "fresh", atRisk: false, loggedToday: false, currentStreak: 0 },
  ]);
  assert.deepEqual(
    sorted.map((t) => t.id),
    ["risk", "fresh", "done"],
  );
});
