import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import {
  afterCheck,
  Batcher,
  carefulWhat,
  clickEvent,
  CODE_TO_ZONE,
  keyEvent,
  lockText,
  MAX_EVENTS,
  minutesLeft,
  pillText,
  QUEUE_CAP,
  scoreText,
  sideWords,
  sizeText,
  stageOf,
  STROKE_GAP_MS,
  summaryLine,
  Thinner,
  trustTone,
  zoneOf,
} from "../src/logic/behaviour.js";

test("keys become one of six zones, never which key", () => {
  assert.equal(zoneOf("KeyA"), 0);
  assert.equal(zoneOf("KeyJ"), 1);
  assert.equal(zoneOf("Space"), 2);
  assert.equal(zoneOf("Backspace"), 3);
  assert.equal(zoneOf("Delete"), 3);
  assert.equal(zoneOf("ShiftLeft"), 4);
  assert.equal(zoneOf("ArrowUp"), 5);
  assert.equal(zoneOf("F5"), 5);
  assert.equal(zoneOf("__proto__"), 5);
  // Every letter and digit has a hand.
  for (const c of "ABCDEFGHIJKLMNOPQRSTUVWXYZ") {
    assert.ok(CODE_TO_ZONE[`Key${c}`] <= 1, c);
  }
  for (const d of "0123456789") assert.ok(CODE_TO_ZONE[`Digit${d}`] <= 1, d);
  // A key event holds a zone and two times, nothing else.
  const e = keyEvent(zoneOf("KeyQ"), 1000.04, 1085.06);
  assert.deepEqual(e, { k: "k", z: 0, d: 1000, u: 1085.1 });
  // Held past 1.5 s as sent (to a tenth of a millisecond): stuck, not typing.
  assert.ok(keyEvent(0, 1000, 2500.04), "exactly 1.5 s once rounded");
  assert.equal(keyEvent(0, 1000, 2500.06), null);
  assert.ok(keyEvent(0, 1000, 2499.9));
  assert.equal(keyEvent(0, 1000, 999), null);
  assert.deepEqual(clickEvent("d", 12.345), { k: "p", a: "d", t: 12.3 });
});

test("pointer moves are thinned steps over the diagonal, never positions", () => {
  const t = new Thinner();
  assert.equal(
    t.move(100, 100, 0, 1000),
    null,
    "the first only sets where it starts",
  );
  assert.equal(t.move(101, 100, 20, 1000), null, "too small a step");
  assert.equal(t.move(110, 100, 5, 1000), null, "too soon after the last");
  const step = t.move(110, 100, 40, 1000);
  assert.deepEqual(Object.keys(step).sort(), ["a", "dx", "dy", "k", "t"]);
  assert.equal(step.dx, 0.01, "measured from where the last step was sent");
  assert.equal(step.dy, 0);
  const far = t.move(-5000, 100, 80, 1000);
  assert.equal(far.dx, -2, "clipped to the window's reach");
  t.reset();
  assert.equal(t.move(0, 0, 100, 1000), null);
  assert.ok(t.move(20, 0, 120, 1000), "a step soon after");
  assert.equal(
    t.move(400, 0, 120 + STROKE_GAP_MS + 1, 1000),
    null,
    "after a pause the first move only sets where the stroke starts",
  );
  assert.ok(t.move(420, 0, 120 + STROKE_GAP_MS + 20, 1000));
});

test("after the check it claims learning only when zenithd says so", () => {
  const side = (learning, canAdd = true) => ({
    canAdd,
    clusters: [{ id: 1 }, ...(learning ? [{ id: 2, learning: true }] : [])],
  });
  assert.match(
    afterCheck({ typing: side(true), pointer: side(false) }, true),
    /is learning this keyboard/,
  );
  assert.equal(
    afterCheck({ typing: side(false), pointer: side(false) }, true),
    "Thanks. Zenith trusts this typing again",
  );
  assert.equal(
    afterCheck({ typing: side(true), pointer: side(false) }, false),
    "Thanks. Zenith trusts this typing again",
    "not asked: not said",
  );
  assert.match(
    afterCheck(
      { typing: side(false, false), pointer: side(false, false) },
      true,
    ),
    /knows three keyboards already/,
  );
});

test("the passcode check names the careful action", () => {
  assert.equal(
    carefulWhat("/api/behaviour/settings", { paused: true }),
    "Pausing behaviour sign-in",
  );
  assert.equal(
    carefulWhat("/api/behaviour/settings", { enabled: false }),
    "Turning behaviour sign-in off",
  );
  assert.equal(
    carefulWhat("/api/settings", { changes: { "reach.lan": true } }),
    "Changing reach on the local network",
  );
  assert.equal(carefulWhat("/api/devices/code", {}), "Pairing a new device");
  assert.equal(carefulWhat("/api/settings/undo"), "Undoing that change");
  assert.equal(carefulWhat("/somewhere/else"), "This");
});

test("batches carry at most 64 events, numbered, and the queue is capped", () => {
  const b = new Batcher("tab1");
  assert.equal(b.take(), null);
  for (let i = 0; i < MAX_EVENTS - 1; i++) {
    assert.equal(b.push({ k: "b", r: "blur" }), false);
  }
  assert.equal(b.push({ k: "b", r: "blur" }), true);
  for (let i = 0; i < 200; i++) b.push({ k: "b", r: "paste" });
  assert.equal(b.queue.length, QUEUE_CAP);
  const one = b.take();
  assert.equal(one.seq, 1);
  assert.equal(one.sid, "tab1");
  assert.equal(one.events.length, MAX_EVENTS);
  assert.equal(b.take().seq, 2);
  assert.equal(b.take(), null);
});

const status = (over) => ({
  enabled: true,
  paused: false,
  testMode: false,
  banner: false,
  stage: "learning",
  passcodeSet: true,
  damaged: [],
  typing: { windows: 6, minWindows: 10, stage: "learning" },
  pointer: { windows: 2, minWindows: 10, stage: "learning" },
  ...over,
});

test("the pill and the line say where it stands", () => {
  assert.equal(stageOf(null), "off");
  assert.equal(pillText({ enabled: false }), "Off");
  assert.equal(pillText(status()), "Learning 6 of 10");
  assert.equal(
    pillText(status({ typing: { windows: 40 } })),
    "Learning 10 of 10",
  );
  assert.equal(pillText(status({ stage: "active" })), "On");
  assert.equal(
    pillText(status({ stage: "active", banner: true })),
    "Unfamiliar rhythm",
  );
  assert.equal(pillText(status({ paused: true, banner: true })), "Paused");
  assert.equal(pillText(status({ testMode: true })), "Test mode");
  assert.equal(
    pillText({ enabled: false, damaged: ["/x"] }),
    "Off, file set aside",
  );
  // Without a passcode the line says only that nothing is learnt; the page's own box
  // says to set one.
  assert.equal(
    summaryLine({ enabled: false, passcodeSet: false }),
    "Nothing is learnt or kept.",
  );
  assert.match(
    summaryLine({ enabled: false, passcodeSet: true }),
    /Nothing is learnt/,
  );
  const now = 1_000_000;
  assert.equal(
    summaryLine(status({ testMode: true, testModeEndsAt: now + 61_000 }), now),
    "Zenith will not lock or learn for 2 more minutes.",
  );
  assert.equal(minutesLeft(now + 10, now), 1);
  assert.equal(trustTone(0.9), "ok");
  assert.equal(trustTone(0.5), "warn");
  assert.equal(trustTone(0.2), "warn", "red is kept for errors");
  // One number for one thing: the banner says trust, as the page's meter does.
  assert.equal(scoreText({ lastScore: 0.837, trust: 0.912 }), "Trust 0.91");
  assert.equal(
    scoreText({ lastScore: 0.1, trust: 0.07, testWouldLock: true }),
    "Trust 0.07 · would lock now",
  );
  assert.equal(scoreText({ trust: 1 }), "Waiting for typing or pointing");
  assert.equal(scoreText({}), "Waiting for typing or pointing");
  assert.equal(
    lockText({ lastScore: 0.1, testWouldLock: true }),
    "Would lock now",
  );
  assert.equal(lockText({ lastScore: 0.9 }), "Would not lock");
  assert.equal(lockText({}), "Waiting for typing or pointing");
  assert.equal(sizeText(undefined), "No file stored");
  assert.equal(sizeText(820), "820 bytes");
  assert.equal(sizeText(13216), "13.2 kB");
  assert.equal(sizeText(2_400_000), "2.4 megabytes");
});

test("each side says what was learnt in plain words", () => {
  const learning = sideWords(
    { windows: 3, minWindows: 10, stage: "learning" },
    "typing",
  );
  assert.equal(learning.model, null);
  assert.equal(learning.count, "3 of 10 samples (24 keys each)");
  assert.equal(
    sideWords({ windows: 0, minWindows: 10 }, "pointer").count,
    "Needs 10 samples (12 movements each)",
  );
  const ready = sideWords({
    windows: 64,
    minWindows: 10,
    stage: "active",
    model: "neural",
    traits: ["Steady pace", "35% of keys overlap"],
    check: { distance: 0.83, neural: 0.9, heldOut: 12 },
    modelNote: "Picked over the distance profile.",
  }, "typing");
  assert.equal(ready.model, "Small neural net");
  assert.equal(ready.count, "64 samples (24 keys each)");
  assert.equal(ready.traits, "Steady pace · 35% of keys overlap");
  assert.match(
    ready.check,
    /12 newest samples .* simple model 0\.83, small neural net 0\.90/,
  );
  const pointer = sideWords({
    windows: 1,
    minWindows: 10,
    stage: "active",
    model: "distance",
  }, "pointer");
  assert.equal(pointer.model, "Simple model");
  assert.equal(pointer.count, "1 sample (12 movements each)");
});

test("no shouting and no key or position fields in what the shell sends", () => {
  const src = [
    "../src/behaviour.js",
    "../src/behaviour-page.js",
    "../src/logic/behaviour.js",
  ]
    .map((p) => readFileSync(new URL(p, import.meta.url), "utf8"))
    .join("\n");
  // Copy inside quotes or templates: no word of two or more capitals.
  const copy = src.match(/(["'`])(?:(?!\1).)*\1/g) ?? [];
  for (const s of copy) {
    if (/^["'`][a-z-]*["'`]$/.test(s) || s.includes("--z-")) continue;
    assert.ok(
      !/\b[A-Z]{2,}\b/.test(s.replace(/KeyboardEvent|HTML\w+|ArrowUp/g, "")),
      s,
    );
  }
  // The capture never reads which key or where the pointer is into an event.
  const capture = readFileSync(
    new URL("../src/behaviour.js", import.meta.url),
    "utf8",
  );
  assert.ok(!/e\.key\b/.test(capture), "reads e.key");
  assert.ok(
    !/screenX|pageX|offsetX/.test(capture),
    "reads a position other than for steps",
  );
});
