// Zenith's own looks (tokens/looks.json, DESIGN.md section 8): the registry, the contrast
// of every look, the backdrop maths, the generated CSS, the look stylesheets' scoping and
// motion rules, and the setting and showcase parameter that choose a look.

import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import looksData from "../tokens/looks.json" with { type: "json" };
import colourData from "../tokens/color.json" with { type: "json" };
import sizeData from "../tokens/size.json" with { type: "json" };
import { contrast, relativeLuminance } from "../src/oklch.js";
import {
  backdropCss,
  backdropRange,
  cssVariables,
  guardHue,
  LOOK_IDS,
  lookById,
  LOOKS,
  measurePairs,
  PLAIN_LOOK,
  resolveTheme,
  sheenSoftStops,
} from "../src/tokens-core.js";
import { resolveLook } from "../src/logic/look.js";
import {
  defaultValues,
  settingEntry,
  SETTINGS,
  whenMatches,
} from "../src/settings.js";
import { parseParams, settingsFromParams } from "../showcase/params.js";
import { buildFiles } from "../build/tokens.mjs";
import { mediaSpans, styleSelectors } from "./css-helpers.mjs";

const PACKAGE = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);

test("looks registry: unique ids, a stylesheet each, known roles and sizes, hues the guard keeps", () => {
  assert.equal(looksData.default, PLAIN_LOOK);
  assert.ok(LOOKS.length >= 3, "a few looks of its own");
  assert.equal(new Set(LOOK_IDS).size, LOOK_IDS.length);
  const roles = Object.keys(colourData.modes.light.roles);
  for (const look of LOOKS) {
    assert.notEqual(look.id, PLAIN_LOOK);
    assert.ok(existsSync(path.join(PACKAGE, look.css)), look.css);
    assert.equal(look.css, `src/looks/${look.id}.css`);
    assert.ok(look.alien.length > 40 && look.alien.length < 220, look.id);
    assert.doesNotMatch(look.alien, /\b[A-Z]{3,}\b/, "no shouting");
    for (const name of Object.keys(look.roles)) {
      assert.ok(roles.includes(name), `${look.id} overrides a real role`);
    }
    for (const name of Object.keys(look.sizes ?? {})) {
      assert.ok(name in sizeData.tokens, `${look.id} size ${name}`);
    }
    assert.equal(
      guardHue(look.accentHue),
      look.accentHue,
      `${look.id}'s accent hue is not moved by the hue guard`,
    );
    assert.equal(lookById(look.id), look);
  }
  assert.throws(() => lookById("nope"), /Unknown look "nope"/);
});

test("every look passes every pair in pairs.json, on surface-lit too, glass and wash over its backdrop", () => {
  for (const look of LOOKS) {
    const theme = resolveTheme({ look: look.id });
    assert.equal(theme.look, look.id);
    assert.equal(theme.mode, look.mode);
    assert.ok(theme.backdrop, `${look.id} has a backdrop range`);
    const failing = measurePairs(theme).filter((p) => !p.pass);
    assert.deepEqual(
      failing.map((p) => `${p.fg} on ${p.bg} ${p.ratio.toFixed(2)}`),
      [],
      look.id,
    );
    assert.ok(theme.glassAlpha < 1, `${look.id}: the backdrop shows through`);
    assert.ok(theme.washAlpha < 1, `${look.id}: the plane shows the backdrop`);
    if (look.lift) {
      const lit = theme.roles["surface-lit"];
      assert.match(lit, /^#[0-9a-f]{6}$/);
      const probe = { ...theme, roles: { ...theme.roles, surface: lit } };
      const onLit = measurePairs(probe).filter((p) =>
        p.bg === "surface" && p.kind !== "step" && !p.pass
      );
      assert.deepEqual(onLit.map((p) => p.fg), [], `${look.id} surface-lit`);
    } else {
      assert.ok(!("surface-lit" in theme.roles));
    }
  }
});

test("a sheen colour reaches 1.3:1 on bg and surface, like a border", () => {
  for (const look of LOOKS.filter((l) => l.sheen)) {
    const theme = resolveTheme({ look: look.id });
    const sheen = cssVariables(theme).match(/--z-sheen-stops: ([^;]+);/)[1];
    const stops = sheen.match(/#[0-9a-f]{6}/g);
    assert.equal(stops.length, look.sheen.length + 1, "the ring closes");
    for (const hex of stops) {
      assert.ok(contrast(hex, theme.roles.bg) >= 1.3, `${look.id} ${hex}`);
      assert.ok(contrast(hex, theme.roles.surface) >= 1.3, `${look.id} ${hex}`);
    }
  }
});

test("a soft sheen keeps ink and ink-2 at 4.8:1 and accent marks at 3:1 on every stop", () => {
  const looks = LOOKS.filter((l) => l.sheenSoft);
  assert.ok(looks.length > 0);
  for (const look of looks) {
    const theme = resolveTheme({ look: look.id });
    const stops = sheenSoftStops(look.sheen, look.sheenSoft);
    assert.equal(stops.length, look.sheen.length);
    assert.match(theme.lookVars["sheen-soft"], /^linear-gradient\(100deg, /);
    for (const hex of stops) {
      assert.ok(contrast(theme.roles.ink, hex) >= 4.8, `${look.id} ink ${hex}`);
      assert.ok(contrast(theme.roles["ink-2"], hex) >= 4.8, `ink-2 ${hex}`);
      assert.ok(contrast(theme.roles.accent, hex) >= 3, `accent ${hex}`);
    }
  }
});

test("backdrop range: lo and hi bound bg, each layer and all layers together", () => {
  const bg = "#101418";
  const layers = [
    {
      kind: "radial",
      at: "0 0",
      size: "50% 50%",
      colour: { l: 0.8, c: 0.1, h: 200 },
      alpha: 0.5,
    },
    {
      kind: "dots",
      spacing: 20,
      radius: 1,
      colour: { l: 0.95, c: 0, h: 0 },
      alpha: 0.4,
    },
  ];
  const { lo, hi } = backdropRange(layers, bg);
  assert.equal(lo, bg, "light layers never go below bg");
  assert.ok(relativeLuminance(hi) > relativeLuminance(bg));
  const one = backdropRange([layers[0]], bg);
  assert.ok(relativeLuminance(hi) >= relativeLuminance(one.hi));
  // A darker layer over a lighter one: the lightest spot is the lighter layer alone, where
  // the darker one has faded, not both at once.
  const glow = { ...layers[0], alpha: 0.8 };
  const shade = { ...layers[0], colour: { l: 0.2, c: 0, h: 0 }, alpha: 0.6 };
  const stacked = backdropRange([shade, glow], bg);
  assert.equal(stacked.hi, backdropRange([glow], bg).hi);
  const dark = backdropRange(
    [{ ...layers[0], colour: { l: 0, c: 0, h: 0 } }],
    "#f0f0f0",
  );
  assert.equal(dark.hi, "#f0f0f0", "dark layers never go above bg");
  assert.ok(relativeLuminance(dark.lo) < relativeLuminance("#f0f0f0"));
});

test("backdrop CSS: one layer per entry, over the bg colour, hex only", () => {
  for (const look of LOOKS) {
    const theme = resolveTheme({ look: look.id });
    const css = backdropCss(look.backdrop, theme.roles.bg);
    assert.ok(css.endsWith(`, ${theme.roles.bg}`));
    assert.equal(
      (css.match(/gradient\(/g) ?? []).length,
      look.backdrop.length,
      look.id,
    );
    assert.doesNotMatch(css, /oklch|rgb\(|hsl\(|;/);
    assert.equal(theme.lookVars.backdrop, css);
    const vars = cssVariables(theme);
    for (const line of vars.split("\n")) {
      assert.match(line, /^--z-[a-z0-9-]+: [^;]+;$/, line);
    }
    assert.match(vars, /^--z-backdrop: /m);
  }
  assert.throws(
    () =>
      backdropCss(
        [{ kind: "wiggle", colour: { l: 0, c: 0, h: 0 } }],
        "#000000",
      ),
    /Unknown backdrop layer kind "wiggle"/,
  );
});

test("the plain look is the theme as before: no look, no backdrop vars", () => {
  for (const mode of ["light", "dark"]) {
    assert.deepEqual(
      resolveTheme({ mode, hue: 140, tint: 0.4, look: PLAIN_LOOK }),
      resolveTheme({ mode, hue: 140, tint: 0.4 }),
    );
    const theme = resolveTheme({ mode });
    assert.equal(theme.look, null);
    assert.equal(theme.lookVars, null);
    assert.doesNotMatch(cssVariables(theme), /--z-backdrop|surface-lit/);
  }
  assert.throws(() => resolveTheme({ look: "nope" }), /Unknown look/);
});

test("a look ignores the mode, hue, tint and wallpaper it is handed", () => {
  const look = LOOKS[0];
  const handed = resolveTheme({
    look: look.id,
    mode: look.mode === "dark" ? "light" : "dark",
    hue: 10,
    tint: 0,
    backdrop: { lo: "#000000", hi: "#ffffff" },
  });
  assert.deepEqual(handed, resolveTheme({ look: look.id }));
});

test("resolveLook: a look passes straight through, the plain look keeps its rules", () => {
  const defaults = { hue: 250, tint: 1, look: PLAIN_LOOK };
  const wall = {
    mode: "dark",
    hue: 30,
    tint: 0.5,
    lo: "#000000",
    hi: "#ffffff",
  };
  assert.deepEqual(
    resolveLook({ style: "hive", mode: "light", tint: true }, {
      wall,
      defaults,
    }),
    { look: "hive", glass: "on", tinted: false },
  );
  const plain = resolveLook(
    { style: PLAIN_LOOK, mode: "auto", tint: true, glass: "on" },
    { wall, defaults },
  );
  assert.equal(plain.tinted, true);
  assert.equal(plain.mode, "dark");
  assert.equal(plain.look, undefined);
});

test("Glass: solid keeps a look's drawers solid; on shows the backdrop through them", () => {
  for (const look of LOOKS) {
    const solid = resolveTheme({ look: look.id, glass: "solid" });
    assert.equal(solid.glassAlpha, 1, look.id);
    assert.ok(resolveTheme({ look: look.id, glass: "on" }).glassAlpha < 1);
    assert.ok(measurePairs(solid).every((p) => p.pass), look.id);
  }
  assert.deepEqual(
    resolveLook({ style: "nacre", glass: "solid" }, {
      defaults: { hue: 250, tint: 1, look: PLAIN_LOOK },
    }),
    { look: "nacre", glass: "solid", tinted: false },
  );
});

test("dist CSS imports every look's stylesheet first and carries its sizes", () => {
  const css = buildFiles()["tokens.css"];
  const firstRule = css.indexOf(":root");
  for (const look of LOOKS) {
    const at = css.indexOf(`@import url("../${look.css}");`);
    assert.ok(at > 0 && at < firstRule, `${look.id} imported before any rule`);
    if (look.sizes) {
      assert.match(css, new RegExp(`:root\\[data-z-look="${look.id}"\\] \\{`));
    }
  }
  const json = JSON.parse(buildFiles()["tokens.json"]);
  assert.deepEqual(Object.keys(json.looks), LOOKS.map((l) => l.id));
});

test("mediaSpans finds the whole block, not just a head somewhere before", () => {
  const css = "@media (x) { a { b: c; } }\nd { animation: e; }";
  const spans = mediaSpans(css, "@media (x)");
  assert.equal(spans.length, 1);
  assert.ok(css.indexOf("animation") > spans[0][1]);
});

test("look stylesheets: every rule is scoped to its look; loops and moves only with motion on", () => {
  for (const look of LOOKS) {
    const css = readFileSync(path.join(PACKAGE, look.css), "utf8");
    for (const selector of styleSelectors(css)) {
      assert.ok(
        selector.startsWith(`:root[data-z-look="${look.id}"]`),
        `${look.id}: ${selector}`,
      );
    }
    const text = css.replace(/\/\*[\s\S]*?\*\//g, "");
    const media = "@media (prefers-reduced-motion: no-preference)";
    const inside = mediaSpans(text, media);
    for (const kind of ["animation:", "transition: --"]) {
      let at = text.indexOf(kind);
      while (at >= 0) {
        assert.ok(
          inside.some(([from, to]) => at > from && at < to),
          `${look.id}: ${kind} outside ${media}`,
        );
        const rule = text.slice(text.lastIndexOf("}", at) + 1, at);
        assert.match(rule, /:not\(\[data-z-motion\]\)/, `${look.id} ${kind}`);
        at = text.indexOf(kind, at + 1);
      }
    }
    assert.doesNotMatch(text, /backdrop-filter/, "no live blur (creed 8)");
  }
});

test("the Look setting lists the plain look and every look; the old Look rows hide for a look", () => {
  const entry = settingEntry("look.style");
  assert.deepEqual(entry.options.map((o) => o.value), LOOK_IDS);
  assert.equal(defaultValues()["look.style"], PLAIN_LOOK);
  assert.equal(entry.display, "wrap");
  const values = {
    ...defaultValues(),
    "look.tint": true,
    "look.style": "abyss",
  };
  for (
    const id of [
      "look.mode",
      "look.tint",
      "look.hueSource",
      "look.hue",
    ]
  ) {
    assert.ok(!whenMatches(settingEntry(id).when, values), `${id} hides`);
    assert.ok(
      whenMatches(settingEntry(id).when, {
        ...values,
        "look.style": PLAIN_LOOK,
        "look.hueSource": "fixed",
      }),
      `${id} shows on the plain look`,
    );
  }
  assert.ok(
    whenMatches(settingEntry("look.glass").when, values),
    "Glass shows",
  );
  assert.ok(SETTINGS.every((s) => s.type !== "choice" || s.options?.length));
  // Every look named in a when rule is a real one, so renaming a look cannot strand a rule.
  for (const s of SETTINGS) {
    for (const [, id] of (s.when ?? "").matchAll(/look\.style!?=([a-z]+)/g)) {
      assert.ok(LOOK_IDS.includes(id), `${s.id} names look ${id}`);
    }
  }
});

test("when rules: & binds before |", () => {
  const v = { a: true, b: false, c: "x" };
  assert.ok(whenMatches("a&c=x", v));
  assert.ok(!whenMatches("a&b", v));
  assert.ok(whenMatches("a&b|c=x", v));
  assert.ok(!whenMatches("b|a&!c", v));
  assert.ok(whenMatches("!b&a", v));
  assert.ok(whenMatches("c!=y", v));
  assert.ok(!whenMatches("c!=x", v));
  assert.ok(whenMatches("b|c!=y", v));
});

test("showcase look parameter: known looks pass, others are ignored", () => {
  const p = parseParams("?look=corona");
  assert.equal(p.look, "corona");
  assert.equal(settingsFromParams(p)["look.style"], "corona");
  for (const id of ["khora", "solis", "chiral"]) {
    const picked = parseParams(`?look=${id}`);
    assert.equal(picked.look, id);
    assert.equal(settingsFromParams(picked)["look.style"], id);
  }
  const bad = parseParams("?look=shiny");
  assert.equal(bad.look, PLAIN_LOOK);
  assert.deepEqual(bad.ignored, ["look=shiny"]);
});

test("alien UI versions (Khora, Solis, Chiral) keep desktop layout rules above phone width", () => {
  for (const id of ["khora", "solis", "chiral"]) {
    const look = lookById(id);
    const css = readFileSync(path.join(PACKAGE, look.css), "utf8");
    assert.match(
      css,
      /@media \(min-width: 641px\)/,
      `${id} guards desktop spatial rules above phone width`,
    );
    assert.match(
      css,
      /:not\(\[data-z-layout\]\)/,
      `${id} yields spatial placement when an Arrangement is chosen`,
    );
    assert.match(
      css,
      /\[data-z-motion="calm"\]/,
      `${id} stills motion under Motion: calm`,
    );
    assert.doesNotMatch(
      css,
      /--z-lo-[a-z-]+:\s*calc\(/,
      `${id} uses plain rem/px lengths on --z-lo-* so cssNumber parses them`,
    );
    assert.doesNotMatch(
      css,
      /font-size:\s*[0-9.]+px/,
      `${id} scales font sizes in rem (never hardcoded px)`,
    );
    assert.match(
      css,
      /:not\(\[data-z-layout="meridian"\]\)/,
      `${id} yields blade pane corners to Arrangement: Meridian`,
    );
  }
});
