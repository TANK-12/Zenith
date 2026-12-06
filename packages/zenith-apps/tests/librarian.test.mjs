import test from "node:test";
import assert from "node:assert/strict";
import { formatCitation, sourceBadgeLabel } from "../src/librarian.js";

test("sourceBadgeLabel maps Librarian collections to readable names", () => {
  assert.equal(sourceBadgeLabel("zenith"), "Zenith docs");
  assert.equal(sourceBadgeLabel("studio"), "Studio notes");
  assert.equal(sourceBadgeLabel("forge"), "Forge guide");
  assert.equal(sourceBadgeLabel("folders"), "Your folder");
  assert.equal(sourceBadgeLabel("other"), "Document");
});

test("formatCitation produces clean path:line references", () => {
  assert.equal(
    formatCitation("zenith/docs/CREED.md", 14),
    "zenith/docs/CREED.md:14",
  );
  assert.equal(formatCitation("", 0), "document.md:1");
});
