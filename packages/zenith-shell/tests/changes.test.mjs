import test from "node:test";
import assert from "node:assert/strict";
import {
  actionsFor,
  attentionText,
  gateLine,
  healthLine,
  metaLine,
  ringLines,
  savedLine,
  stateLabel,
} from "../src/logic/changes.js";

const now = 1_795_900_000_000;

test("stateLabel counts the watch down and names every state calmly", () => {
  assert.deepEqual(
    stateLabel({ state: "watching", watchUntil: now + 24 * 60000 }, now),
    {
      text: "Watching · 24 min left",
      tone: "watch",
    },
  );
  assert.equal(
    stateLabel({ state: "watching", watchUntil: now - 1 }, now).text,
    "Watching · waits for a good start",
  );
  assert.equal(stateLabel({ state: "rolled-back" }).text, "Put back by itself");
  assert.equal(stateLabel({ state: "held" }).tone, "warn");
  assert.equal(stateLabel({ state: "nope" }).text, "Unknown");
  for (
    const s of [
      "watching",
      "settled",
      "rolled-back",
      "undone",
      "held",
      "refused",
      "replaced",
    ]
  ) {
    const t = stateLabel({ state: s, watchUntil: now }, now).text;
    assert.notEqual(t, t.toUpperCase(), `${s} is not shouted`);
  }
});

test("metaLine says the face, source, version, time and whether it is in use", () => {
  const line = metaLine(
    {
      face: "zenith-shell",
      source: "repo",
      version: 3,
      createdAt: now,
      live: true,
    },
    () => "28 Nov, 20:14",
  );
  assert.equal(
    line,
    "Shell · from the repo · version 3 · 28 Nov, 20:14 · in use now",
  );
  assert.equal(
    metaLine({ face: "x", source: "ai" }, () => ""),
    "x · from an AI builder",
  );
});

test("gateLine keeps the reason only for checks that did not pass", () => {
  assert.deepEqual(
    gateLine({ label: "Scripts parse", state: "passed", why: "" }),
    {
      label: "Scripts parse",
      state: "passed",
      icon: "verified",
      why: "",
    },
  );
  assert.equal(
    gateLine({ state: "stopped", why: "new web address" }).icon,
    "waiting",
  );
  assert.equal(gateLine({ state: "weird" }).state, "skipped");
});

test("healthLine reads counts, failures and the last problem", () => {
  assert.equal(healthLine(null), "");
  assert.equal(
    healthLine({ served: 0, ready: 0, failed: 0 }),
    "Not started yet on this computer.",
  );
  assert.equal(
    healthLine({ served: 2, ready: 2, failed: 0, errors: 0, readyMs: 420 }),
    "Started well 2 times · ready in 0.4 s.",
  );
  assert.equal(
    healthLine({
      served: 1,
      ready: 0,
      failed: 1,
      lastProblem: "SyntaxError: x",
    }),
    "1 start failed. Last: SyntaxError: x.",
  );
});

test("actionsFor offers only what can happen in one move", () => {
  assert.deepEqual(actionsFor({ state: "held" }).map((a) => a.id), [
    "allow",
    "refuse",
  ]);
  assert.deepEqual(
    actionsFor({ state: "watching", live: true, from: 1 }).map((a) => a.id),
    ["undo"],
  );
  assert.deepEqual(
    actionsFor({ state: "watching", live: true, from: null }),
    [],
  );
  assert.deepEqual(actionsFor({ state: "watching", live: false, from: 1 }), []);
  assert.deepEqual(
    actionsFor({ state: "rolled-back", from: 1, canForward: true }).map((a) =>
      a.id
    ),
    ["forward"],
  );
  assert.deepEqual(
    actionsFor({ state: "undone", from: 1, canForward: false }),
    [],
  );
  assert.deepEqual(actionsFor({ state: "refused" }), []);
});

test("ringLines say what ring 0 watches and why ring 1 waits", () => {
  const rings = [
    { id: "this-computer", label: "This computer", quietMinutes: 30 },
    {
      id: "other",
      label: "Your other computers",
      waiting: "Waits for the Halo.",
    },
  ];
  const lines = ringLines(rings, [{ state: "watching" }, { state: "settled" }]);
  assert.equal(lines[0].text, "Watching 1 change, 30 min each while new.");
  assert.equal(lines[1].waiting, true);
  assert.equal(
    ringLines(rings, [])[0].text,
    "Quiet. New changes are watched for 30 min.",
  );
});

test("savedLine and attentionText stay plain", () => {
  assert.equal(
    savedLine([{ face: "zenith-shell", version: 4 }], {
      versions: 4,
      bytes: 2 * 1024 * 1024,
    }),
    "Shell version 4 · 4 versions kept (2.0 MB)",
  );
  assert.equal(
    savedLine([{ face: "zenith-shell", version: null }]),
    "Shell served from the repo",
  );
  const rb = attentionText({
    state: "rolled-back",
    title: "The zenith-shell face changed in the repo",
    why: "Put back by itself: it did not finish starting (SyntaxError: x).",
  });
  assert.equal(rb.head, "Zenith went back to a version that works");
  assert.match(
    rb.body,
    /did not finish starting \(SyntaxError: x\), so Zenith put the last good version back by itself\./,
  );
  const held = attentionText({
    state: "held",
    title: "Weather",
    gates: [{
      state: "stopped",
      why: "it reaches new web addresses: https://w.example",
    }],
  });
  assert.equal(
    held.body,
    "“Weather”: it reaches new web addresses: https://w.example.",
  );
});
