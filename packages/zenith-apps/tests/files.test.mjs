import test from "node:test";
import assert from "node:assert/strict";
import { filterAndSortEntries } from "../src/files.js";

test("filterAndSortEntries keeps folders first and sorts by size, modified or name", () => {
  const raw = [
    { name: "b.txt", kind: "file", size: 100, modifiedAt: 10 },
    { name: "Docs", kind: "dir", size: 0, modifiedAt: 5 },
    { name: "a.txt", kind: "file", size: 900, modifiedAt: 50 },
  ];
  assert.deepEqual(
    filterAndSortEntries(raw, "", "name").map((x) => x.name),
    ["Docs", "a.txt", "b.txt"],
  );
  assert.deepEqual(
    filterAndSortEntries(raw, "", "size").map((x) => x.name),
    ["Docs", "a.txt", "b.txt"],
  );
  assert.deepEqual(
    filterAndSortEntries(raw, "b.txt", "name").map((x) => x.name),
    ["b.txt"],
  );
});
