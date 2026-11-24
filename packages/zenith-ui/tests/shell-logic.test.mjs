// The shell's pure rules: drawer layout, the Esc ladder, the focus model, undo and Ask.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  createDrawers,
  escTarget,
  overlayStack,
  planLayout,
  setDrawer,
} from "../src/logic/drawers.js";
import {
  createFocus,
  cycleRegion,
  enterRegion,
  liveMessage,
  regionsAvailable,
} from "../src/logic/focus.js";
import { UndoStack } from "../src/logic/undo.js";
import { searchRegistries } from "../src/logic/ask.js";
import places from "../src/places.json" with { type: "json" };
import keymap from "../src/keymap.json" with { type: "json" };
import { SETTINGS } from "../src/settings.js";

const SIZES = { gutter: 8, paneMin: 480, drawerLeft: 220, drawerRight: 260 };
const RAIL = 48;

test("1536 wide: two panes and both drawers push, about 484px a pane", () => {
  const plan = planLayout({
    width: 1536 - RAIL,
    panes: 2,
    left: true,
    right: true,
    sizes: SIZES,
  });
  assert.deepEqual([plan.panes, plan.left, plan.right, plan.switcher], [
    2,
    "push",
    "push",
    false,
  ]);
  assert.equal(plan.paneWidth, 484);
});

test("1280 wide: the right drawer overlays first, two panes stay", () => {
  const plan = planLayout({
    width: 1280 - RAIL,
    panes: 2,
    left: false,
    right: true,
    sizes: SIZES,
  });
  assert.deepEqual([plan.panes, plan.right], [2, "overlay"]);
  const both = planLayout({
    width: 1280 - RAIL,
    panes: 2,
    left: true,
    right: true,
    sizes: SIZES,
  });
  assert.deepEqual(
    [both.left, both.right],
    ["push", "overlay"],
    "the left still fits once the right overlays",
  );
  const tight = planLayout({
    width: 1200 - RAIL,
    panes: 2,
    left: true,
    right: true,
    sizes: SIZES,
  });
  assert.deepEqual([tight.left, tight.right], ["overlay", "overlay"]);
});

test("1280 wide, one pane: both drawers can push", () => {
  const plan = planLayout({
    width: 1280 - RAIL,
    panes: 1,
    left: true,
    right: true,
    sizes: SIZES,
  });
  assert.deepEqual([plan.left, plan.right], ["push", "push"]);
});

test("768 wide: one pane with a switcher, drawers overlay", () => {
  const plan = planLayout({
    width: 768 - RAIL,
    panes: 2,
    left: true,
    right: false,
    sizes: SIZES,
  });
  assert.deepEqual([plan.panes, plan.switcher, plan.left], [
    1,
    true,
    "overlay",
  ]);
});

test("text at 125%: rem sizes grow, so 1536 overlays both drawers with two panes", () => {
  const big = { gutter: 8, paneMin: 600, drawerLeft: 275, drawerRight: 325 };
  const plan = planLayout({
    width: 1536 - RAIL,
    panes: 2,
    left: true,
    right: true,
    sizes: big,
  });
  assert.deepEqual([plan.panes, plan.left, plan.right], [
    2,
    "overlay",
    "overlay",
  ]);
});

test("drawer state counts openings so the newest is known", () => {
  let s = createDrawers();
  s = setDrawer(s, "left", true);
  s = setDrawer(s, "right", true);
  assert.ok(s.right.order > s.left.order);
  assert.equal(
    setDrawer(s, "left", true),
    s,
    "opening an open drawer changes nothing",
  );
  s = setDrawer(s, "left");
  assert.equal(s.left.open, false);
  assert.throws(() => setDrawer(s, "top", true));
});

test("Esc ladder: overlays close newest first; a pushing drawer only with focus inside", () => {
  let s = setDrawer(setDrawer(createDrawers(), "right", true), "left", true);
  const overlays = { left: "overlay", right: "overlay" };
  assert.equal(escTarget(s, overlays), "left");
  assert.deepEqual(overlayStack(s, overlays), ["right", "left"]);
  s = setDrawer(s, "left", false);
  assert.equal(escTarget(s, overlays), "right");
  const push = { left: "push", right: "push" };
  const both = setDrawer(
    setDrawer(createDrawers(), "left", true),
    "right",
    true,
  );
  assert.equal(
    escTarget(both, push, null),
    null,
    "Esc in a pane leaves pushing drawers open",
  );
  assert.equal(escTarget(both, push, "left"), "left");
  assert.equal(
    escTarget(both, { left: "push", right: "overlay" }, "left"),
    "right",
  );
});

test("focus model: only panes move pane focus; the live region names the pane", () => {
  let f = createFocus("a");
  f = enterRegion(f, "header");
  assert.deepEqual(f, { pane: "a", changed: false });
  f = enterRegion(f, "right");
  assert.equal(f.pane, "a");
  f = enterRegion(f, "pane-b");
  assert.deepEqual(f, { pane: "b", changed: true });
  assert.equal(enterRegion(f, "pane-b").changed, false);
  assert.equal(liveMessage("b", "Components"), "Pane B: Components");
});

test("F6 walks the regions that exist, in visual order, and wraps", () => {
  const all = regionsAvailable({ panes: 2, left: true, right: true });
  assert.deepEqual(all, [
    "rail",
    "header",
    "left",
    "pane-a",
    "pane-b",
    "right",
  ]);
  const few = regionsAvailable({ panes: 1 });
  assert.deepEqual(few, ["rail", "header", "pane-a"]);
  assert.equal(cycleRegion(few, "pane-a", 1), "rail");
  assert.equal(cycleRegion(few, "rail", -1), "pane-a");
  assert.equal(cycleRegion(few, null, 1), "rail");
  assert.equal(cycleRegion(few, null, -1), "pane-a");
});

test("undo walks back and forward, and a new change clears redo", () => {
  const u = new UndoStack(3);
  assert.equal(
    u.record({ key: "x", before: 1, after: 1 }),
    null,
    "no-op changes are not kept",
  );
  for (let i = 0; i < 5; i++) u.record({ key: "n", before: i, after: i + 1 });
  assert.equal(u.past.length, 3);
  assert.equal(u.undo().before, 4);
  assert.equal(u.redo().after, 5);
  u.undo();
  u.record({ key: "m", before: 0, after: 9 });
  assert.equal(u.redo(), null);
});

test("Ask finds places, settings and keys locally; planned things say so", () => {
  const reg = {
    places: places.places,
    settings: SETTINGS,
    keymap: keymap.keys,
  };
  assert.deepEqual(searchRegistries("", reg), []);
  const lib = searchRegistries("lib", reg);
  assert.equal(lib[0].kind, "place");
  assert.equal(lib[0].id, "library");
  assert.match(searchRegistries("market", reg)[0].detail, /planned/);
  assert.equal(searchRegistries("drawer", reg)[0].kind, "key");
  assert.ok(searchRegistries("sound", reg).some((r) => r.id === "sound.level"));
  assert.match(searchRegistries("speech", reg)[0].detail, /planned/);
});
