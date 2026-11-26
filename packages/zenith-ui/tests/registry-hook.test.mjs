import assert from "node:assert/strict";
import { test } from "node:test";
import {
  coerce,
  defaultValues,
  settingEntry,
  SETTINGS,
  Settings,
  useRegistry,
  valueLabel,
} from "../src/settings.js";

test("folders: trimmed, unique, absolute or under ~/, at most max", () => {
  const entry = {
    id: "music.folders",
    label: "Music folders",
    type: "folders",
    max: 2,
  };
  assert.deepEqual(coerce(entry, " /a \n~/b\n\n/a"), ["/a", "~/b"]);
  assert.deepEqual(coerce(entry, ["~"]), ["~"]);
  assert.deepEqual(coerce(entry, "D:\\Music\\\n~\\Songs\\"), [
    "D:\\Music",
    "~\\Songs",
  ]);
  assert.deepEqual(coerce(entry, ["D:\\", "C:/Music/"]), ["D:\\", "C:/Music"]);
  assert.throws(() => coerce(entry, "music"), /not a folder path/);
  assert.throws(() => coerce(entry, "D:music"), /not a folder path/);
  assert.throws(() => coerce(entry, "/a\n/b\n/c"), /at most 2/);
  assert.equal(valueLabel(entry, ["/a", "~/b"]), "/a, ~/b");
  assert.equal(valueLabel(entry, []), "No folders");
});

test("a served registry replaces the built-in one in place", () => {
  const before = SETTINGS.length;
  const saved = [...SETTINGS];
  const list = SETTINGS;
  try {
    assert.throws(() => useRegistry([]), /at least one/);
    assert.throws(() => useRegistry([{ id: "x", type: "colour" }]), /can draw/);
    assert.throws(
      () => useRegistry([{ id: "x", type: "choice" }]),
      /no options/,
    );
    useRegistry([
      {
        id: "sound.level",
        label: "Sound",
        type: "choice",
        default: "off",
        options: [{ value: "off", label: "Off" }, {
          value: "full",
          label: "Full",
        }],
      },
      {
        id: "music.folders",
        label: "Music folders",
        type: "folders",
        default: ["~/Music"],
      },
    ]);
    assert.equal(SETTINGS, list, "the same array, so importers see the change");
    assert.equal(SETTINGS.length, 2);
    assert.deepEqual(defaultValues(), {
      "sound.level": "off",
      "music.folders": ["~/Music"],
    });
    const s = new Settings({ "music.folders": ["/x"] });
    assert.deepEqual(s.get("music.folders"), ["/x"]);
    assert.equal(
      s.set("music.folders", ["/x"]),
      false,
      "an equal list is no change",
    );
    assert.equal(s.set("music.folders", "/x\n/y"), true);
    assert.throws(() => settingEntry("look.mode"));
  } finally {
    useRegistry(saved);
  }
  assert.equal(SETTINGS.length, before);
  assert.ok(settingEntry("look.mode"));
});
