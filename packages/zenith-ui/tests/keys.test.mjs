// Key chords and the keymap clash gate (DESIGN.md sections 2 and 6).
import { test } from "node:test";
import assert from "node:assert/strict";
import keymap from "../src/keymap.json" with { type: "json" };
import reserved from "../src/reserved-keys.json" with { type: "json" };
import {
  chordFromEvent,
  chordLabel,
  findClashes,
  isPlainKey,
  normaliseChord,
  resolveKey,
} from "../src/logic/keys.js";

test("chords normalise to one spelling", () => {
  assert.equal(normaliseChord("alt + ctrl + b"), "Ctrl+Alt+B");
  assert.equal(normaliseChord("SUPER + SHIFT + left"), "Shift+Super+Left");
  assert.equal(
    normaliseChord("CTRL + SUPER + ALT + Page_Down"),
    "Ctrl+Alt+Super+PageDown",
  );
  assert.equal(normaliseChord("Ctrl++"), "Ctrl+Plus");
  assert.equal(normaliseChord("shift+f6"), "Shift+F6");
  assert.throws(() => normaliseChord("Ctrl+Alt"), /no key/);
});

test("events become chords from the physical key", () => {
  assert.equal(
    chordFromEvent({ key: "b", code: "KeyB", ctrlKey: true, altKey: true }),
    "Ctrl+Alt+B",
  );
  assert.equal(
    chordFromEvent({ key: "∫", code: "KeyB", altKey: true }),
    "Alt+B",
  );
  assert.equal(
    chordFromEvent({ key: "1", code: "Digit1", ctrlKey: true }),
    "Ctrl+1",
  );
  assert.equal(
    chordFromEvent({ key: "ArrowLeft", code: "ArrowLeft", altKey: true }),
    "Alt+Left",
  );
  assert.equal(
    chordFromEvent({ key: "F6", code: "F6", shiftKey: true }),
    "Shift+F6",
  );
  assert.equal(
    chordFromEvent({ key: "Control", code: "ControlLeft", ctrlKey: true }),
    null,
  );
});

test("text fields keep plain keys and the chords that yield to them", () => {
  const keys = keymap.keys;
  assert.equal(resolveKey(keys, "Ctrl+Alt+B").id, "drawer.left");
  assert.equal(
    resolveKey(keys, "Ctrl+Alt+B", { inEditor: true }).id,
    "drawer.left",
  );
  assert.equal(resolveKey(keys, "Ctrl+Z", { inEditor: true }), null);
  assert.equal(resolveKey(keys, "Ctrl+Z").id, "undo");
  assert.equal(resolveKey(keys, "Ctrl+K", { inEditor: true }), null);
  assert.equal(resolveKey(keys, "F6", { inEditor: true }).id, "region.next");
  assert.equal(
    resolveKey(keys, "Ctrl+1", { inEditor: true, keeps: ["ctrl+1"] }),
    null,
  );
  assert.ok(isPlainKey("Shift+A"));
  assert.ok(!isPlainKey("F6"));
});

test("hard gate: no keymap chord clashes with a reserved one or with itself", () => {
  const clashes = findClashes(keymap.keys, reserved);
  assert.deepEqual(clashes, [], `clashes: ${JSON.stringify(clashes)}`);
});

test("the clash check does find a clash when there is one", () => {
  const bad = [...keymap.keys, { id: "bold", keys: "Ctrl+B" }, {
    id: "twice",
    keys: "ctrl+alt+b",
  }];
  const found = findClashes(bad, reserved).map((c) => `${c.id}:${c.with}`);
  assert.deepEqual(found, ["bold:editor", "twice:keymap:drawer.left"]);
});

test("every reserved chord parses, and his Hyprland binds are in", () => {
  for (const [group, data] of Object.entries(reserved.groups)) {
    for (const chord of data.chords) {
      assert.doesNotThrow(() => normaliseChord(chord), `${group}: ${chord}`);
    }
  }
  const hypr = reserved.groups.hyprland.chords.map(normaliseChord);
  assert.ok(hypr.includes("Super+Q"));
  assert.ok(hypr.includes("Ctrl+Alt+Delete"));
  assert.ok(hypr.length > 100);
});

test("hints read plainly", () => {
  assert.equal(chordLabel("Ctrl+Alt+B"), "Ctrl Alt B");
  assert.equal(chordLabel("Ctrl+Plus"), "Ctrl +");
});
