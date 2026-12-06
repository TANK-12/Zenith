import test from "node:test";
import assert from "node:assert/strict";
import { filterTasks, formatRelayCommand } from "../src/mission.js";

test("filterTasks filters by bucket and multi-word query", () => {
  const list = [
    {
      id: "1850",
      title: "Zenith Rust Hub",
      bucket: "running",
      model: "Gemini",
      folder: "~/Zenith",
      status: "running",
      summary: "",
    },
    {
      id: "1845",
      title: "Eighty Six VR",
      bucket: "done",
      model: "Neon",
      folder: "~/Games",
      status: "done",
      summary: "",
    },
  ];
  assert.equal(filterTasks(list, "running", "").length, 1);
  assert.equal(filterTasks(list, "all", "zenith gemini").length, 1);
  assert.equal(filterTasks(list, "needs_you", "").length, 0);
});

test("formatRelayCommand safely escapes single quotes and includes folder header", () => {
  const cmd = formatRelayCommand({
    folder: "~/Zenith",
    prompt: "Check Emerson's Hub",
  });
  assert.ok(cmd.startsWith("relay 'folder: ~/Zenith\n"));
  assert.ok(cmd.includes("'\\''"));
});
