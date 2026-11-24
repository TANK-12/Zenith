// Zenith's own arrangements (tokens/layouts.json, DESIGN.md section 9): the registry, the
// planner's sums at three window sizes, the generated CSS, the layout stylesheets' scope and
// motion rules, and the setting and showcase parameter that choose an arrangement.

import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import layoutsData from "../tokens/layouts.json" with { type: "json" };
import looksData from "../tokens/looks.json" with { type: "json" };
import sizeData from "../tokens/size.json" with { type: "json" };
import {
  LAYOUT_IDS,
  layoutAttributes,
  layoutById,
  layoutId,
  LAYOUTS,
  PLAIN_LAYOUT,
  PLAN_FIELDS,
  plannerSizes,
  SHARED,
} from "../src/logic/layout.js";
import { planLayout } from "../src/logic/drawers.js";
import { defaultValues, settingEntry } from "../src/settings.js";
import { parseParams, settingsFromParams } from "../showcase/params.js";
import { buildFiles } from "../build/tokens.mjs";
import { mediaSpans, splitSelectors, styleSelectors } from "./css-helpers.mjs";

const PACKAGE = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);
const GEOMETRY = new Set([
  "gutter",
  "drawer-left",
  "drawer-right",
  "strip",
  "header",
  "rail",
  "rail-wide",
]);

test("layouts registry: unique ids, a stylesheet each, geometry only, plain words", () => {
  assert.equal(layoutsData.default, PLAIN_LAYOUT);
  assert.ok(LAYOUTS.length >= 2 && LAYOUTS.length <= 4, "two to four layouts");
  assert.equal(new Set(LAYOUT_IDS).size, LAYOUT_IDS.length);
  const lookIds = [looksData.plain.id, ...looksData.looks.map((l) => l.id)];
  for (const layout of LAYOUTS) {
    assert.notEqual(layout.id, PLAIN_LAYOUT);
    assert.equal(layout.css, `src/layouts/${layout.id}.css`);
    assert.ok(existsSync(path.join(PACKAGE, layout.css)), layout.css);
    assert.ok(!lookIds.includes(layout.id) || layout.id === PLAIN_LAYOUT);
    assert.ok(layout.alien.length > 40 && layout.alien.length < 220, layout.id);
    assert.doesNotMatch(layout.alien, /\b[A-Z]{3,}\b/, "no shouting");
    assert.ok(["vertical", "horizontal"].includes(layout.railAxis), layout.id);
    for (const name of Object.keys(layout.sizes ?? {})) {
      assert.ok(name in sizeData.tokens, `${layout.id} size ${name}`);
      assert.ok(GEOMETRY.has(name), `${layout.id} sets ${name}, not geometry`);
    }
    for (const [name, value] of Object.entries(layout.plan ?? {})) {
      assert.ok(name in PLAN_FIELDS, `${layout.id} plan ${name}`);
      assert.ok(Number.isFinite(value) && value >= 0, `${layout.id} ${name}`);
    }
    assert.equal(
      "rail-x" in layout.plan,
      layout.railAxis === "horizontal",
      `${layout.id}: a rail across the top takes no width from the left`,
    );
  }
  for (const shared of SHARED) {
    assert.ok(existsSync(path.join(PACKAGE, shared.css)), shared.css);
  }
  // A look owns colour and corners, a layout geometry: they never set the same token.
  for (const look of looksData.looks) {
    for (const layout of LAYOUTS) {
      for (const name of Object.keys(look.sizes ?? {})) {
        assert.ok(
          !(name in (layout.sizes ?? {})),
          `${look.id} and ${layout.id}`,
        );
      }
    }
  }
  assert.throws(() => layoutById("nowhere"), /Unknown layout/);
  assert.equal(layoutId("nowhere"), PLAIN_LAYOUT);
});

// The width the rail takes from the left as the browser measures it: the plain rail is 48px
// at the window's edge; Stratum's stands 8px in (verified by showcase/layoutcheck.html).
const RAIL_X = { zenith: 48, stratum: 56 };
const BASE = {
  gutter: 8,
  paneMin: 480,
  drawerLeft: 13.75 * 16,
  drawerRight: 16.25 * 16,
};

function plan(id, width, wanted) {
  const sizes = plannerSizes(id, BASE);
  const railX = sizes.railX ?? RAIL_X[id];
  return planLayout({ width: width - railX, sizes, ...wanted });
}

test("planner: at 1536 every arrangement keeps two 480px panes beside both drawers", () => {
  for (const id of LAYOUT_IDS) {
    const p = plan(id, 1536, { panes: 2, left: true, right: true });
    assert.equal(p.panes, 2, id);
    assert.equal(p.left, "push", id);
    assert.equal(p.right, "push", id);
    assert.ok(p.paneWidth >= 480, `${id}: ${p.paneWidth}`);
  }
});

test("planner: at 1280 the right drawer overlays first; at 768 one pane and overlays", () => {
  for (const id of LAYOUT_IDS) {
    const mid = plan(id, 1280, { panes: 2, left: true, right: true });
    assert.equal(mid.panes, 2, id);
    assert.equal(mid.right, "overlay", id);
    assert.ok(mid.paneWidth >= 480, `${id}: ${mid.paneWidth}`);
    const narrow = plan(id, 768, { panes: 2, left: false, right: true });
    assert.equal(narrow.panes, 1, id);
    assert.equal(narrow.switcher, true, id);
    assert.ok(narrow.paneWidth >= 480, `${id}: ${narrow.paneWidth}`);
  }
});

test("planner: a lone pane keeps room for Meridian's spine; two panes do not pay for it", () => {
  const sizes = plannerSizes("meridian", BASE);
  const one = planLayout({ width: 1100, panes: 1, sizes });
  const two = planLayout({ width: 1100, panes: 2, sizes });
  assert.equal(one.paneWidth, 1100 - 12 - 12 - 12);
  assert.equal(two.panes, 2);
  assert.equal(two.paneWidth, (1100 - 12 - 12 - 32) / 2);
});

test("generated CSS: each layout's stylesheet is imported after the looks, its sizes and plan set", () => {
  const css = buildFiles()["tokens.css"];
  const firstRule = css.indexOf(":root {");
  let last = -1;
  for (const look of looksData.looks) {
    last = Math.max(last, css.indexOf(`@import url("../${look.css}");`));
  }
  for (const entry of [...SHARED, ...LAYOUTS]) {
    const at = css.indexOf(`@import url("../${entry.css}");`);
    assert.ok(at > last && at < firstRule, `${entry.css} after the looks`);
  }
  for (const layout of LAYOUTS) {
    const head = `:root[data-z-layout="${layout.id}"] {`;
    const block = css.slice(
      css.indexOf(head),
      css.indexOf("}", css.indexOf(head)),
    );
    assert.ok(block.length > head.length, layout.id);
    for (const [name, value] of Object.entries(layout.plan)) {
      assert.match(block, new RegExp(`--z-lo-${name}: ${value}px;`), layout.id);
    }
  }
});

const COLOUR =
  /#[0-9a-f]{3,8}\b|\b(rgba?|hsla?|oklch|oklab|lab|lch|color)\(|\b(white|black|red|green|blue|gray|grey)\b/i;

test("layout stylesheets: scoped, no colour of their own, no loops, moves only through motion tokens", () => {
  const files = [
    ...SHARED.map((s) => [s.css, ':root[data-z-rail-axis="horizontal"]']),
    ...LAYOUTS.map((l) => [l.css, `:root[data-z-layout="${l.id}"]`]),
  ];
  for (const [file, scope] of files) {
    const css = readFileSync(path.join(PACKAGE, file), "utf8");
    const text = css.replace(/\/\*[\s\S]*?\*\//g, "");
    for (const list of styleSelectors(text)) {
      for (const selector of splitSelectors(list)) {
        assert.ok(selector.startsWith(scope), `${file}: ${selector}`);
      }
    }
    assert.doesNotMatch(text, COLOUR, `${file}: colour belongs to the look`);
    assert.doesNotMatch(text, /backdrop-filter/, `${file}: no live blur`);
    assert.doesNotMatch(
      text,
      /infinite|@keyframes|animation\s*:/,
      `${file}: no loops`,
    );
    for (const m of text.matchAll(/transition:([^;]+);/g)) {
      for (const part of m[1].split(/,(?![^(]*\))/)) {
        const [property] = part.trim().split(/\s+/);
        assert.ok(
          ["transform", "opacity", "visibility"].includes(property),
          `${file}: moves only transform and opacity, not ${property}`,
        );
        if (property !== "visibility") {
          // A token duration collapses under reduced motion and Motion: off.
          assert.match(
            part,
            /var\(--z-dur-(fast|med|slow)\)/,
            `${file}: ${part.trim()}`,
          );
        }
      }
    }
    // No text turned at rest: a turn may only be a closed drawer's starting pose.
    for (const m of text.matchAll(/rotate[XYZ]?\(/g)) {
      const rule = text.slice(text.lastIndexOf("}", m.index) + 1, m.index);
      assert.match(
        rule,
        /z-drawer\[side="(left|right)"\]\s*\{/,
        `${file}: a turn at rest`,
      );
    }
    // Calm takes the moves out (a calm rule that sets transform: none).
    if (
      /transform:\s*(?!none)/.test(text) && file.includes("/layouts/") &&
      !file.endsWith("across.css")
    ) {
      assert.match(
        text,
        /\[data-z-motion="calm"\][^{]*\{\s*transform: none;/,
        `${file}: calm`,
      );
    }
  }
  assert.equal(
    mediaSpans("@media (x) { a { b: c; } }", "@media (x)").length,
    1,
  );
});

test("the Arrangement setting lists every layout; the root attributes follow it", () => {
  const entry = settingEntry("look.arrangement");
  assert.equal(entry.group, "Shell");
  assert.deepEqual(entry.options.map((o) => o.value), LAYOUT_IDS);
  assert.equal(defaultValues()["look.arrangement"], PLAIN_LAYOUT);
  assert.deepEqual(layoutAttributes(PLAIN_LAYOUT), {
    layout: null,
    railAxis: null,
  });
  assert.deepEqual(layoutAttributes("stratum"), {
    layout: "stratum",
    railAxis: null,
  });
  assert.deepEqual(layoutAttributes("meridian"), {
    layout: "meridian",
    railAxis: "horizontal",
  });
  assert.deepEqual(layoutAttributes("gone"), { layout: null, railAxis: null });
});

test("showcase parameter: ?layout= picks an arrangement; an unknown one is ignored", () => {
  const p = parseParams("?layout=oculus&look=hive");
  assert.equal(p.layout, "oculus");
  assert.equal(settingsFromParams(p)["look.arrangement"], "oculus");
  const bad = parseParams("?layout=cube");
  assert.equal(bad.layout, PLAIN_LAYOUT);
  assert.deepEqual(bad.ignored, ["layout=cube"]);
});
