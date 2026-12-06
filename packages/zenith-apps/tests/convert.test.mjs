import assert from "node:assert/strict";
import test from "node:test";
import { suggestTargetsForPath } from "../src/convert.js";

test("suggestTargetsForPath returns pure-Rust and optional media targets", () => {
  assert.deepEqual(suggestTargetsForPath("~/Documents/report.md", {}), [
    "html",
    "pdf",
    "txt",
  ]);
  assert.deepEqual(suggestTargetsForPath("/tmp/table.csv", {}), ["json"]);
  assert.deepEqual(suggestTargetsForPath("/tmp/data.json", {}), [
    "csv",
    "pretty.json",
    "min.json",
  ]);
  assert.deepEqual(suggestTargetsForPath("photo.png", { ffmpeg: false }), []);
  assert.deepEqual(suggestTargetsForPath("photo.png", { ffmpeg: true }), [
    "jpg",
    "webp",
    "bmp",
  ]);
});
