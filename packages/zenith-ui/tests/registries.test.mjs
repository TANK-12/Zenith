// The registries, the settings store rules, the showcase parameters and the README.
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import places from "../src/places.json" with { type: "json" };
import { GLYPHS, icon, ICONS, statusChip } from "../src/icons.js";
import { tipText } from "../src/tooltip.js";
import {
  coerce,
  defaultValues,
  hueReadout,
  hueTrackMarkup,
  settingEntry,
  SETTINGS,
  Settings,
  valueLabel,
  whenMatches,
} from "../src/settings.js";
import {
  appliedText,
  loadWishes,
  planFailText,
  planView,
  saveWish,
  wishesAsText,
} from "../src/change.js";
import { parseParams, settingsFromParams, WALLS } from "../showcase/params.js";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");

test("every place has a drawn icon and a zenith address; Market is planned", () => {
  for (const p of places.places) {
    assert.ok(ICONS[p.icon], `${p.id} needs icon ${p.icon}`);
    assert.match(p.address, /^zenith:\/\/[a-z]+$/);
  }
  assert.equal(places.places.find((p) => p.id === "market").status, "planned");
});

test("icons are line drawings: one grid, round caps, no emoji", () => {
  const svg = icon("home");
  assert.match(svg, /viewBox="0 0 24 24"/);
  assert.match(svg, /stroke-width="1.75"/);
  assert.match(svg, /stroke-linecap="round"/);
  assert.match(svg, /aria-hidden="true"/);
  assert.match(
    icon("mark", { label: "Zenith" }),
    /role="img" aria-label="Zenith"/,
  );
  for (const body of [...Object.values(ICONS), ...Object.values(GLYPHS)]) {
    assert.ok(!/\p{Extended_Pictographic}/u.test(body));
  }
  assert.match(statusChip("planned"), /data-status="planned".*Planned/);
  // Round 1: the split icon differs from the drawer toggles (a filled side bar), "Show one
  // pane" has its own glyph, Change this is a pencil and planned is a 2px dashed ring.
  assert.notEqual(ICONS["pane-one"], ICONS.columns);
  // Round 2: "Keep only this pane" is one plain rectangle, no bar; the gear is one
  // straight-line outline with eight teeth and a hub.
  assert.equal((ICONS["pane-one"].match(/<(rect|path)/g) ?? []).length, 1);
  assert.match(ICONS["pane-one"], /^<rect /);
  const gear = ICONS.settings.match(/d="([^"]+)"/)[1];
  assert.equal(
    gear.match(/[\d.]+ [\d.]+/g).length,
    32,
    "eight four-point teeth",
  );
  assert.doesNotMatch(gear, /A/, "no arcs");
  // Round 3: a pane strip's settings are three slider tracks with round knobs, each line
  // ending at its knob's edge (cx ± 2), so the rail keeps the only gear.
  assert.equal((ICONS.tune.match(/<circle /g) ?? []).length, 3);
  for (const [, cx, cy] of ICONS.tune.matchAll(/cx="(\d+)" cy="(\d+)"/g)) {
    const row = ICONS.tune.match(new RegExp(`M4 ${cy}h(\\d+)M(\\d+) ${cy}h`));
    assert.equal(4 + Number(row[1]), Number(cx) - 2, `line ends at knob ${cy}`);
    assert.equal(
      Number(row[2]),
      Number(cx) + 2,
      `line starts after knob ${cy}`,
    );
  }
  assert.notEqual(ICONS.tune, ICONS.settings);
  assert.match(ICONS["panel-left"], /fill="currentColor"/);
  assert.doesNotMatch(ICONS.columns, /fill="currentColor"/);
  assert.match(GLYPHS.planned, /stroke-width="1.75"/);
  assert.match(GLYPHS.planned, /stroke-dasharray="1.963 1.963"/);
  assert.ok(
    Math.abs(2 * Math.PI * 6.25 - 20 * 1.963) < 0.01,
    "ten even dashes",
  );
  assert.throws(() => icon("nope"));
  for (const name of ["timer", "wrench", "cpu", "bookmark", "spark"]) {
    assert.match(icon(name), /viewBox="0 0 24 24"/);
  }
  const rich = tipText({
    dataset: { tip: "Today", tipDetail: "Daily tasks and focus timer" },
  });
  assert.deepEqual(rich, {
    text: "Today",
    detail: "Daily tasks and focus timer",
    keys: "",
  });
});

test("settings: unique ids, defaults among the options, rules that read", () => {
  const ids = SETTINGS.map((s) => s.id);
  assert.equal(new Set(ids).size, ids.length);
  for (const s of SETTINGS.filter((x) => x.type === "choice")) {
    assert.ok(s.options.some((o) => o.value === s.default), `${s.id} default`);
  }
  const values = defaultValues();
  assert.equal(
    values["sound.level"],
    "off",
    "creed 10: sound is off by default",
  );
  assert.ok(!("sound.speech" in values), "planned settings have no value");
  assert.ok(whenMatches("look.tint", { "look.tint": true }));
  assert.ok(!whenMatches("look.tint", { "look.tint": false }));
  assert.ok(
    whenMatches("look.hueSource=fixed|!look.tint", { "look.tint": false }),
  );
  assert.ok(
    !whenMatches("look.hueSource=fixed|!look.tint", {
      "look.tint": true,
      "look.hueSource": "wallpaper",
    }),
  );
  assert.equal(coerce(settingEntry("look.hue"), "400"), 359);
  assert.throws(() => coerce(settingEntry("look.mode"), "purple"));
  assert.equal(valueLabel(settingEntry("look.hue"), 250), "250°");
  assert.equal(hueReadout(250), "250°");
  assert.equal(
    hueReadout(30),
    "Skipped, uses 2°",
    "on a guarded band the readout says Skipped and the hue used",
  );
  const track = hueTrackMarkup(0, 359);
  assert.equal(
    (track.match(/z-hue-band/g) ?? []).length,
    2,
    "two guarded bands",
  );
});

test("the store fires change on set and commit only on commit", () => {
  const s = new Settings({ "look.mode": "dark" });
  const seen = [];
  s.addEventListener("change", (e) => seen.push(`change:${e.detail.id}`));
  s.addEventListener(
    "commit",
    (e) => seen.push(`commit:${e.detail.before}>${e.detail.after}`),
  );
  assert.equal(s.set("look.mode", "dark"), false);
  s.set("look.mode", "light");
  s.commit("look.mode", "auto");
  assert.deepEqual(seen, [
    "change:look.mode",
    "change:look.mode",
    "commit:light>auto",
  ]);
});

test("Change this keeps wishes and writes them as plain text", () => {
  const store = new Map();
  const storage = {
    getItem: (k) => store.get(k) ?? null,
    setItem: (k, v) => store.set(k, v),
  };
  saveWish("  ", "zenith://home", storage);
  assert.deepEqual(loadWishes(storage), []);
  saveWish(
    "Move sound next to the clock",
    "zenith://home",
    storage,
    new Date("2026-11-24T19:00:00Z"),
  );
  const list = loadWishes(storage);
  assert.equal(list.length, 1);
  assert.match(
    wishesAsText(list),
    /2026-11-24 19:00 · zenith:\/\/home\nMove sound next to the clock/,
  );
});

test("showcase parameters: defaults, choices and plain fallbacks", () => {
  const d = parseParams("");
  assert.deepEqual([
    d.mode,
    d.panes,
    d.left,
    d.right,
    d.focus,
    d.text,
    d.wall,
    d.view,
  ], [
    "auto",
    "1",
    "closed",
    "closed",
    "a",
    "100",
    "night",
    "shell",
  ]);
  const p = parseParams(
    "?mode=tint&panes=2&left=open&focus=b&hue=30&text=125&kfocus=row",
  );
  assert.deepEqual(
    [p.mode, p.panes, p.left, p.focus, p.hue, p.text, p.kfocus],
    ["tint", "2", "open", "b", 30, "125", "row"],
  );
  const s = settingsFromParams(p);
  assert.deepEqual([
    s["look.tint"],
    s["look.mode"],
    s["look.hueSource"],
    s["look.hue"],
  ], [true, "auto", "fixed", 30]);
  const keys = parseParams("?hover=rail&quiet=undo&kfocus=rail");
  assert.deepEqual([keys.hover, keys.quiet, keys.kfocus], [
    "rail",
    "undo",
    "rail",
  ]);
  assert.deepEqual([d.hover, d.quiet], [null, null]);
  assert.deepEqual(parseParams("?mode=pink&hue=400").ignored, [
    "mode=pink",
    "hue=400",
  ]);
  for (const file of Object.values(WALLS)) {
    assert.ok(existsSync(join(root, "showcase", file)), file);
  }
});

test("README: the five headings in order, at most 60 lines, every backticked path exists", () => {
  const text = readFileSync(join(root, "README.md"), "utf8");
  assert.ok(text.split("\n").length <= 60);
  const headings = [...text.matchAll(/^## (.+)$/gm)].map((m) => m[1]);
  assert.deepEqual(headings, [
    "What it owns",
    "Public entry points",
    "Key files",
    "Tests & checks",
    "Boundaries",
  ]);
  for (
    const [, path] of text.matchAll(
      /`((?:src|showcase|tests|dist|tokens|build)\/[^`\s]*)`/g,
    )
  ) {
    assert.ok(existsSync(join(root, path)), `missing ${path}`);
  }
});

test("a wish's plan reads as Ready now, Kept as a wish and the Apply words", () => {
  const plan = {
    ready: [
      { label: "Mode", from: "Auto", to: "Dark" },
      { label: "Text size", from: "100%", to: "112%" },
    ],
    later: ["add a weather card"],
    already: [],
    conflicts: [],
    canApply: true,
  };
  const v = planView(plan);
  assert.deepEqual(v.ready, ["Mode: Auto → Dark", "Text size: 100% → 112%"]);
  assert.deepEqual(v.later, ["add a weather card"]);
  assert.equal(v.apply, "Apply and keep the rest");
  assert.equal(v.canApply, true);
  assert.equal(planView({ ...plan, later: [] }).apply, "Apply 2 changes");
  assert.equal(
    planView({ ...plan, ready: plan.ready.slice(0, 1), later: [] }).apply,
    "Apply 1 change",
  );
  // A clash: Apply shows but cannot be pressed; nothing named: no Apply at all.
  const clash = planView({ ...plan, conflicts: ["x"], canApply: false });
  assert.equal(clash.canApply, false);
  assert.equal(planView({ later: ["a weather card"] }).apply, "");
  assert.deepEqual(planView(null).ready, []);
  // The line after Apply stays short enough for the header; the tooltip has it all.
  assert.equal(appliedText(plan.ready.slice(0, 1)), "Mode: Dark");
  assert.equal(appliedText(plan.ready, true), "2 settings changed");
  assert.equal(
    appliedText([{ label: "Phone and browser reach", to: "On" }]),
    "1 setting changed",
  );
  assert.equal(appliedText([], true), "Kept as a wish");
  assert.equal(appliedText([]), "");
  // A plan zenithd cannot make says so, with the next step.
  assert.match(planFailText({ status: 413 }), /too long.*Save wish keeps it/);
  assert.match(planFailText({ message: "offline" }), /\(offline\)\. Save wish/);
});
