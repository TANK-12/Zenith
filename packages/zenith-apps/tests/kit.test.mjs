import test from "node:test";
import assert from "node:assert/strict";
import {
  extractTemplateVars,
  formatBytes,
  formatRelativeTime,
  localIsoDate,
  renderTemplate,
} from "../src/kit.js";

test("formatBytes renders IEC byte units cleanly", () => {
  assert.equal(formatBytes(0), "0 B");
  assert.equal(formatBytes(512), "512 B");
  assert.equal(formatBytes(2048), "2.00 KiB");
  assert.equal(formatBytes(15 * 1024 * 1024), "15.0 MiB");
});

test("formatRelativeTime describes recent and older timestamps", () => {
  const now = 1_800_000_000_000;
  assert.equal(formatRelativeTime(0, now), "never");
  assert.equal(formatRelativeTime(now - 10_000, now), "just now");
  assert.equal(formatRelativeTime(now - 5 * 60_000, now), "5m ago");
  assert.equal(formatRelativeTime(now - 3 * 3_600_000, now), "3h ago");
});

test("extractTemplateVars and renderTemplate parse fill-in prompt variables", () => {
  const tpl = "Write a {{genre}} song about {{topic}} in {{genre}} style.";
  assert.deepEqual(extractTemplateVars(tpl), ["genre", "topic"]);
  assert.equal(
    renderTemplate(tpl, { genre: "synthwave" }),
    "Write a synthwave song about [topic] in synthwave style.",
  );
  assert.equal(
    renderTemplate(tpl, { genre: "synthwave", topic: "rainy neon streets" }),
    "Write a synthwave song about rainy neon streets in synthwave style.",
  );
});

test("localIsoDate returns YYYY-MM-DD", () => {
  const iso = localIsoDate(new Date(2026, 11, 6));
  assert.equal(iso, "2026-12-06");
});
