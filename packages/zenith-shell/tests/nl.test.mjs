import test from "node:test";
import assert from "node:assert/strict";
import { nlContextText, toHeaderResults } from "../src/logic/sync.js";

test("toHeaderResults maps NL direct actions, undo, confirm guard and files", () => {
  const answer = {
    query: "make the screen dimmer",
    near: false,
    groups: [
      {
        id: "nl-do",
        label: "Do now",
        items: [
          {
            title: "Lower brightness",
            detail: "Runs straight away · Undoable",
            open: { nl_run: "make the screen dimmer", action_id: "brightness" },
            verb: "Do",
            target: "",
          },
          {
            title: "Undo Brightness",
            detail: "Undo: Brightness 70% → 55%",
            open: { nl_undo: true, undoes: "brightness" },
            verb: "Undo",
            target: "",
          },
        ],
      },
      {
        id: "nl-confirm",
        label: "Safety check",
        items: [
          {
            title: "File delete or move always asks you first",
            detail: "Nothing was changed.",
            open: { nl_confirm: "delete my old videos", count: 2 },
            verb: "Review",
            target: "",
          },
        ],
      },
      {
        id: "files",
        label: "Files",
        items: [
          {
            title: "sunset-city-v2.mp4",
            detail: "Videos · 148.0 MB · 5d ago",
            open: {
              file: "/tmp/videos/sunset-city-v2.mp4",
              folder: "Videos",
            },
            verb: "Open",
            target: "",
          },
        ],
      },
    ],
  };

  const flat = toHeaderResults(answer);
  assert.equal(flat.length, 4);
  assert.equal(flat[0].kind, "nl-run");
  assert.equal(flat[0].id, "brightness");
  assert.equal(flat[0].query, "make the screen dimmer");
  assert.equal(flat[1].kind, "nl-undo");
  assert.equal(flat[1].id, "brightness");
  assert.equal(flat[2].kind, "nl-confirm");
  assert.equal(flat[2].count, 2);
  assert.equal(flat[3].kind, "file");
  assert.equal(flat[3].folder, "Videos");
});

test("nlContextText formats active context chip and clears when inactive", () => {
  assert.equal(nlContextText({ active: false }), "");
  assert.equal(nlContextText(null), "");
  assert.equal(
    nlContextText({
      active: true,
      summary: "Brightness 70% → 55%",
      hint: "more, less or undo",
    }),
    "Brightness 70% → 55% · more, less or undo",
  );
});
