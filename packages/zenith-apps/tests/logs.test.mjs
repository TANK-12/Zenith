import test from "node:test";
import assert from "node:assert/strict";
import { filterLogLines } from "../src/logs.js";

test("filterLogLines matches case-insensitive text", () => {
  const lines = [
    { line: 1, severity: "info", text: "Server bound 127.0.0.1" },
    { line: 2, severity: "error", text: "ERROR timeout on socket" },
  ];
  assert.equal(filterLogLines(lines, "timeout").length, 1);
  assert.equal(filterLogLines(lines, "").length, 2);
});
