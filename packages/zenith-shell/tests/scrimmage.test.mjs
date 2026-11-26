import test from "node:test";
import assert from "node:assert/strict";
import {
  groupSkills,
  laneLabel,
  practiceStatus,
  statsLine,
  verdictLabel,
} from "../src/logic/scrimmage.js";

test("statsLine formats plural counts and optional quiet-alarm catches", () => {
  assert.equal(
    statsLine({ keptSkills: 1, completedDrills: 1, alarmsCaught: 0 }),
    "1 skill kept · 1 scrimmage completed",
  );
  assert.equal(
    statsLine({ keptSkills: 3, completedDrills: 5, alarmsCaught: 2 }),
    "3 skills kept · 5 scrimmages completed · 2 quiet errors caught",
  );
});

test("practiceStatus flags due keep skills and stays calm for traded ones", () => {
  const now = 1_795_700_000_000;
  const never = practiceStatus({
    lane: "keep",
    cadenceDays: 7,
    lastPractisedAt: null,
  }, now);
  assert.equal(never.due, true);
  assert.match(never.text, /Not practised yet/);

  const fresh = practiceStatus(
    { lane: "keep", cadenceDays: 7, lastPractisedAt: now - 2 * 86_400_000 },
    now,
  );
  assert.equal(fresh.due, false);
  assert.match(fresh.text, /next in 5d/);

  const overdue = practiceStatus(
    { lane: "keep", cadenceDays: 7, lastPractisedAt: now - 9 * 86_400_000 },
    now,
  );
  assert.equal(overdue.due, true);
  assert.match(overdue.text, /Due · last practised 9d ago/);

  const traded = practiceStatus({
    lane: "trade",
    cadenceDays: 7,
    lastPractisedAt: null,
  }, now);
  assert.equal(traded.due, false);
  assert.equal(traded.text, "Traded to AI");
});

test("groupSkills keeps Decide · Practise · Trade order and labels resolve", () => {
  const grouped = groupSkills([
    { id: "a", lane: "trade" },
    { id: "b", lane: "keep" },
    { id: "c", lane: "review" },
  ]);
  assert.deepEqual(grouped.map((g) => g.lane), ["keep", "review", "trade"]);
  assert.equal(grouped[0].items[0].id, "b");
  assert.equal(laneLabel("keep", []), "Keep & practise");
  assert.equal(
    verdictLabel("alarm_caught", [{
      id: "alarm_caught",
      label: "Caught a polished AI error",
    }]),
    "Caught a polished AI error",
  );
});
