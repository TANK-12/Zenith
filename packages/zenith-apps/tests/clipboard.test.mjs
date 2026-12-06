import test from "node:test";
import assert from "node:assert/strict";
import { filterClips } from "../src/clipboard.js";

test("filterClips filters by pinned, links/paths, code/colours and search terms", () => {
  const clips = [
    {
      title: "Site",
      text: "https://openzenith.app",
      kind: "link",
      pinned: true,
    },
    { title: "Brand", text: "#18609f", kind: "colour", pinned: false },
    { title: "Note", text: "buy oats", kind: "text", pinned: false },
  ];
  assert.equal(filterClips(clips, "pinned", "").length, 1);
  assert.equal(filterClips(clips, "links", "").length, 1);
  assert.equal(filterClips(clips, "code", "").length, 1);
  assert.equal(filterClips(clips, "all", "oats").length, 1);
});
