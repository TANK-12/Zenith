import assert from "node:assert/strict";
import { test } from "node:test";
import {
  changedText,
  isDefault,
  settingEntry,
  SETTINGS,
  Settings,
} from "../src/settings.js";

test("every offered setting starts at its default, so no dot shows on a new Zenith", () => {
  const s = new Settings();
  for (const e of SETTINGS) assert.ok(isDefault(e, s.get(e.id)), e.id);
});

test("a value away from the default is changed; the same value back is not", () => {
  const mode = settingEntry("look.mode");
  assert.equal(isDefault(mode, "dark"), false);
  assert.equal(isDefault(mode, "auto"), true);
  const toggle = SETTINGS.find((e) => e.type === "toggle");
  assert.equal(isDefault(toggle, !toggle.default), false);
  const range = SETTINGS.find((e) => e.type === "range");
  const other = range.default === range.max ? range.min : range.max;
  assert.equal(isDefault(range, other), false);
  assert.equal(isDefault(range, Number(range.default)), true);
  const planned = SETTINGS.find((e) => e.type === "planned");
  if (planned) assert.equal(isDefault(planned, undefined), true);
});

test("folders compare as lists", () => {
  const folders = {
    id: "x.folders",
    label: "Folders",
    type: "folders",
    default: ["~/Music"],
  };
  assert.equal(isDefault(folders, ["~/Music"]), true);
  assert.equal(isDefault(folders, ["~/Music", "/srv/music"]), false);
  assert.equal(isDefault(folders, []), false);
});

test("the dot names the default in words", () => {
  assert.equal(
    changedText(settingEntry("look.mode")),
    "Changed from the default (Auto)",
  );
  assert.equal(
    changedText(settingEntry("look.text")),
    "Changed from the default (100%)",
  );
});

test("commit carries who asked for it in its detail, and nothing extra without", () => {
  const s = new Settings();
  const seen = [];
  s.addEventListener("commit", (e) => seen.push(e.detail));
  s.commit("look.mode", "dark", { by: "ask" });
  s.commit("look.mode", "light");
  assert.deepEqual(seen, [
    { by: "ask", id: "look.mode", before: "auto", after: "dark" },
    { id: "look.mode", before: "dark", after: "light" },
  ]);
  // Meta never overrides what the change is.
  s.commit("look.mode", "dark", { id: "other", after: "x" });
  assert.deepEqual(seen.at(-1), {
    id: "look.mode",
    before: "light",
    after: "dark",
  });
});
