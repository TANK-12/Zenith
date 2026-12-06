import test from "node:test";
import assert from "node:assert/strict";
import { filterPrompts } from "../src/prompts.js";

test("filterPrompts sorts favourites and custom templates ahead of starters", () => {
  const items = [
    {
      id: "1",
      title: "Starter A",
      category: "songs",
      builtin: true,
      favourite: false,
      uses: 5,
      styleTemplate: "",
      template: "",
    },
    {
      id: "2",
      title: "Custom B",
      category: "songs",
      builtin: false,
      favourite: false,
      uses: 0,
      styleTemplate: "",
      template: "",
    },
    {
      id: "3",
      title: "Fav C",
      category: "coding",
      builtin: true,
      favourite: true,
      uses: 0,
      styleTemplate: "",
      template: "",
    },
  ];
  assert.deepEqual(
    filterPrompts(items, "all", "").map((x) => x.id),
    ["3", "2", "1"],
  );
  assert.deepEqual(
    filterPrompts(items, "songs", "custom").map((x) => x.id),
    ["2"],
  );
});
