// Tests for src/tokens-core.js, the token data and build/tokens.mjs: the contrast sweep
// over every hue, tint and mode, glass over backdrops, gamut drift, the hue guard, the
// CSS contract of DESIGN.md section 5, the schema and the --check freshness gate.

import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  mkdtempSync,
  readFileSync,
  rmSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import colourData from "../tokens/color.json" with { type: "json" };
import schema from "../tokens/schema.json" with { type: "json" };
import pairData from "../tokens/pairs.json" with { type: "json" };
import sizeData from "../tokens/size.json" with { type: "json" };
import typeData from "../tokens/type.json" with { type: "json" };
import motionData from "../tokens/motion.json" with { type: "json" };
import looksData from "../tokens/looks.json" with { type: "json" };
import { maxChroma, parseHex, srgbToOklch } from "../src/oklch.js";
import {
  cssVariables,
  DEFAULTS,
  GLASS_PAIRS,
  glassHex,
  guardHue,
  measurePairs,
  MODES,
  normaliseHue,
  resolveTheme,
  staticVariables,
  WASH_PAIRS,
  washAt,
} from "../src/tokens-core.js";
import { buildFiles } from "../build/tokens.mjs";

const PACKAGE = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);
const BUILD = path.join(PACKAGE, "build", "tokens.mjs");
const TINTS = [0, 0.25, 0.5, 0.75, 1];
const HUES = Array.from({ length: 360 }, (_, i) => i);

const COLOUR_PROPS = [
  "bg",
  "surface",
  "surface-2",
  "glass",
  "wash",
  "border",
  "edge",
  "border-strong",
  "ink",
  "ink-2",
  "ink-3",
  "accent",
  "accent-ink",
  "accent-soft",
  "focus",
  "ok",
  "warn",
  "danger",
  "scrim",
  "shadow-1",
  "shadow-2",
  "hue",
  "tint",
];
const STATIC_PROPS = [
  "rail",
  "rail-wide",
  "header",
  "strip",
  "gutter",
  "pane-min",
  "drawer-left",
  "drawer-right",
  "pill",
  "accent-bar",
  "focus-width",
  ...Array.from({ length: 9 }, (_, i) => `space-${i + 1}`),
  "radius-s",
  "radius-m",
  "radius-l",
  "radius-pill",
  "font",
  "font-mono",
  "text-xs",
  "text-s",
  "text-m",
  "text-l",
  "text-xl",
  "text-xxl",
  "text-display",
  "dur-fast",
  "dur-med",
  "dur-slow",
  "ease",
  "ease-exit",
  "glass-blur",
  "wall-blurred",
];

// Backdrops under the glass: extremes plus walls like the showcase's four.
const BACKDROPS = {
  "black and white": { lo: "#000000", hi: "#ffffff" },
  "night neon": { lo: "#05070d", hi: "#ff4fd8" },
  "bright day": { lo: "#5b7fa8", hi: "#f7f4ea" },
  "mostly grey": { lo: "#6b6b6b", hi: "#a8a8a8" },
  "saturated red": { lo: "#5a0a0a", hi: "#ff3b30" },
  "cyan neon": { lo: "#001a1f", hi: "#3ff0ff" },
};

// The showcase's four walls as theme.js measured them in headless Chrome (2026-11-24):
// mode, hue and tint from analyseWallpaper, lo and hi from the blurred copy.
const WALLS = {
  night: { mode: "dark", hue: 264.5, tint: 1, lo: "#020e3e", hi: "#4e6197" },
  day: { mode: "light", hue: 251.7, tint: 0.63, lo: "#87b3e3", hi: "#e4edf8" },
  grey: { mode: "light", hue: 85, tint: 0, lo: "#1e1e20", hi: "#e0ddd8" },
  red: { mode: "dark", hue: 2, tint: 0.74, lo: "#150706", hi: "#78280c" },
};

const label = (p) => `${p.fg} on ${p.bg}`;
const fmt = (r) => r.toFixed(3);

// Themes without a backdrop, resolved once and shared by the sweeps below.
const themes = new Map();
function themeAt(mode, hue, tint) {
  const key = `${mode} ${hue} ${tint}`;
  if (!themes.has(key)) themes.set(key, resolveTheme({ mode, hue, tint }));
  return themes.get(key);
}

function sweep(visit) {
  for (const mode of MODES) {
    for (const hue of HUES) {
      for (const tint of TINTS) {
        visit(mode, hue, tint, themeAt(mode, hue, tint));
      }
    }
  }
}

test("contrast sweep: every pair passes at every hue, tint and mode (glass solid)", (t) => {
  const minima = new Map();
  const failures = [];
  sweep((mode, hue, tint, theme) => {
    for (const p of measurePairs(theme)) {
      const key = `${mode} ${label(p)}`;
      const seen = minima.get(key);
      if (!seen || p.ratio < seen.ratio) {
        minima.set(key, { ...p, mode, hue, tint });
      }
      if (!p.pass) {
        failures.push(
          `${key} ${fmt(p.ratio)} < ${p.min} at hue ${hue} tint ${tint}`,
        );
      }
    }
  });
  for (const [key, m] of minima) {
    t.diagnostic(
      `${key}: min ${
        fmt(m.ratio)
      } (needs ${m.min}) at hue ${m.hue}, tint ${m.tint}`,
    );
  }
  assert.equal(
    minima.size,
    MODES.length * pairData.pairs.length,
    "every pair was measured",
  );
  assert.deepEqual(
    failures.slice(0, 20),
    [],
    `${failures.length} pair failures`,
  );
});

test("glass over backdrops: the computed alpha passes every glass pair with headroom, and is the lowest that does", (t) => {
  const { step, headroom } = colourData.glass;
  for (const [name, backdrop] of Object.entries(BACKDROPS)) {
    let worst = null;
    const alphas = new Set();
    for (const mode of MODES) {
      const floor = colourData.modes[mode].glassFloor;
      for (let hue = 0; hue < 360; hue += 2) {
        for (const tint of [0, 0.5, 1]) {
          const theme = resolveTheme({ mode, hue, tint, backdrop });
          const a = theme.glassAlpha;
          alphas.add(`${mode} ${a}`);
          assert.ok(
            a >= floor - 1e-9 && a <= 1,
            `${name} ${mode} alpha ${a} in range`,
          );
          const k = Math.round((a - floor) / step);
          assert.ok(
            Math.abs(floor + k * step - a) < 1e-9 || a === 1,
            `${a} is on the step grid`,
          );
          assert.equal(theme.roles.glass, glassHex(theme.roles.surface, a));
          // Solid glass is the surface, proven by the sweep; translucent glass needs headroom.
          const need = a < 1 ? headroom : 0;
          for (const p of measurePairs(theme, GLASS_PAIRS)) {
            const where = `${name} ${mode} ${label(p)} ${
              fmt(p.ratio)
            } at hue ${hue} tint ${tint}`;
            assert.ok(p.ratio >= p.min + need, where);
            if (!worst || p.ratio - p.min < worst.ratio - worst.min) {
              worst = { ...p, mode, hue, tint };
            }
          }
          if (a > floor + 1e-9) {
            const roles = {
              ...theme.roles,
              glass: glassHex(theme.roles.surface, a - step),
            };
            assert.ok(
              measurePairs({ ...theme, roles }, GLASS_PAIRS, headroom).some((
                p,
              ) => !p.pass),
              `${name} ${mode} alpha ${a} is the lowest passing step at hue ${hue} tint ${tint}`,
            );
          }
        }
      }
    }
    t.diagnostic(
      `${name}: alphas ${
        [...alphas].sort().join(", ")
      }; tightest ${worst.mode} ${label(worst)} ` +
        `${
          fmt(worst.ratio)
        } (needs ${worst.min}) at hue ${worst.hue}, tint ${worst.tint}`,
    );
  }
});

test("wash over backdrops: the chrome plane's alpha passes every wash pair with headroom, and is the lowest that does", (t) => {
  const { floor, step, headroom, cap } = colourData.wash;
  for (const want of ["ink", "ink-2-wash", "accent"]) {
    assert.ok(WASH_PAIRS.some((p) => p.fg === want), `${want} on wash`);
  }
  for (const [name, backdrop] of Object.entries(BACKDROPS)) {
    const alphas = new Set();
    for (const mode of MODES) {
      for (let hue = 0; hue < 360; hue += 3) {
        for (const tint of [0, 0.5, 1]) {
          const theme = resolveTheme({ mode, hue, tint, backdrop });
          const a = theme.washAlpha;
          const k = theme.washInk["ink-2-wash"];
          alphas.add(`${mode} ${a}${k ? ` (ink-2 +${k})` : ""}`);
          const where = `${name} ${mode} hue ${hue} tint ${tint}`;
          assert.ok(a >= floor - 1e-9 && a <= 1, `${where} wash ${a}`);
          const n = Math.round((a - floor) / step);
          assert.ok(Math.abs(floor + n * step - a) < 1e-9, `${a} on the grid`);
          assert.equal(theme.roles.wash, glassHex(theme.roles.bg, a));
          const need = a < 1 ? headroom : 0;
          for (const p of measurePairs(theme, WASH_PAIRS)) {
            assert.ok(
              p.ratio >= p.min + need,
              `${where} ${label(p)} ${fmt(p.ratio)}`,
            );
          }
          // Below the cap ink-2 on the wash is ink-2 itself; it is strengthened only from
          // the cap on, and the alpha passes the cap only when ink or the bar need it.
          if (a < cap - 1e-9) {
            assert.equal(
              theme.roles["ink-2-wash"],
              theme.roles["ink-2"],
              where,
            );
          }
          if (a > cap + 1e-9) {
            assert.ok(!washAt(theme, cap).pass, `${where}: ${a} past the cap`);
          }
          if (a > floor + 1e-9) {
            assert.ok(
              !washAt(theme, Math.round((a - step) * 100) / 100).pass,
              `${where} wash ${a} is the lowest passing step`,
            );
          }
        }
      }
    }
    t.diagnostic(`${name}: wash alphas ${[...alphas].sort().join(", ")}`);
  }
});

test("the showcase walls keep the chrome plane at or under the 0.70 cap", (t) => {
  const { cap } = colourData.wash;
  for (const [name, w] of Object.entries(WALLS)) {
    const theme = resolveTheme({
      mode: w.mode,
      hue: w.hue,
      tint: w.tint,
      backdrop: { lo: w.lo, hi: w.hi },
    });
    assert.ok(theme.washAlpha <= cap + 1e-9, `${name} wash ${theme.washAlpha}`);
    assert.ok(
      measurePairs(theme, WASH_PAIRS, 0.05).every((p) => p.pass),
      name,
    );
    t.diagnostic(
      `${name}: wash ${theme.washAlpha}, ink-2 on it strengthened ${
        theme.washInk["ink-2-wash"]
      } toward ink, glass ${theme.glassAlpha}`,
    );
  }
});

test("with no backdrop the glass is solid surface and the wash solid bg", () => {
  for (const mode of MODES) {
    const theme = resolveTheme({ mode });
    assert.equal(theme.glassAlpha, 1);
    assert.equal(theme.washAlpha, 1);
    assert.equal(theme.roles.glass, theme.roles.surface + "ff");
    assert.equal(theme.roles.wash, theme.roles.bg + "ff");
    assert.equal(theme.roles["ink-2-wash"], theme.roles["ink-2"]);
  }
});

test("gamut: every emitted colour keeps L within 0.005 of the request", () => {
  let worst = { d: 0 };
  sweep((mode, hue, tint, theme) => {
    for (const [name, hex] of Object.entries(theme.roles)) {
      const want = theme.requested[name];
      const { r, g, b } = parseHex(hex);
      const d = Math.abs(srgbToOklch(r, g, b).l - want.l);
      if (d > worst.d) worst = { d, mode, hue, tint, name };
      assert.ok(
        d <= 0.005,
        `${mode} ${name} drifts ${d} at hue ${hue} tint ${tint}`,
      );
    }
  });
  assert.ok(worst.d > 0, "the drift was measured");
});

test("neutral chroma: scales with tint, never above 0.02, dark hues 50-120 capped at 0.006", () => {
  sweep((mode, hue, tint, theme) => {
    const spec = colourData.modes[mode];
    for (const [name, role] of Object.entries(spec.roles)) {
      if (role.chroma !== "tint") continue;
      const c = theme.requested[name].c;
      assert.ok(
        c <= colourData.neutralMaxChroma + 1e-12,
        `${mode} ${name} C ${c}`,
      );
      const cap = spec.neutralCap;
      const capped = cap && hue >= cap.from && hue <= cap.to ? cap.c : Infinity;
      const want = Math.min(role.c * tint, colourData.neutralMaxChroma, capped);
      assert.ok(
        Math.abs(c - want) < 1e-6,
        `${mode} ${name} C ${c}, want ${want}`,
      );
      if (tint === 0) assert.equal(c, 0, `${mode} ${name} is grey at tint 0`);
      if (mode === "dark" && hue >= 50 && hue <= 120) {
        assert.ok(c <= 0.006 + 1e-12, `dark ${name} C ${c} at hue ${hue}`);
      }
    }
  });
});

test("accent and status chroma: min(value, 0.9 x the gamut edge)", () => {
  for (const mode of MODES) {
    for (const hue of HUES) {
      const theme = themeAt(mode, hue, 1);
      for (const name of ["accent", "accent-soft", "ok", "warn", "danger"]) {
        const spec = colourData.modes[mode].roles[name];
        const q = theme.requested[name];
        const want = Math.min(
          spec.c,
          colourData.capFraction * maxChroma(q.l, q.h),
        );
        assert.ok(
          Math.abs(q.c - want) < 1e-6,
          `${mode} ${name} C ${q.c} vs ${want} at hue ${hue}`,
        );
      }
    }
  }
});

test("hue guard: accent hues inside a status band move to the nearest edge", () => {
  const cases = [
    [0, 0],
    [2, 2],
    [3, 2],
    [43, 2],
    [44, 85],
    [70, 85],
    [85, 85],
    [100, 100],
    [125, 125],
    [140, 125],
    [150, 175],
    [160, 175],
    [175, 175],
    [250, 250],
    [359, 359],
  ];
  for (const [given, want] of cases) {
    assert.equal(guardHue(given), want, `hue ${given}`);
  }
  assert.equal(normaliseHue(-10), 350);
  assert.equal(normaliseHue(370), 10);
  assert.equal(normaliseHue(720), 0);
  const theme = resolveTheme({ mode: "light", hue: 30, tint: 1 });
  assert.equal(theme.hue, 2);
  assert.equal(theme.requestedHue, 30);
  assert.equal(theme.requested.accent.h, 2, "the accent uses the guarded hue");
  assert.equal(theme.requested.bg.h, 30, "neutrals keep the requested hue");
  sweep((mode, hue, tint, th) => {
    if (tint !== 1) return;
    for (const [lo, hi] of colourData.hueGuard.bands) {
      assert.ok(
        !(th.hue > lo && th.hue < hi),
        `${mode} hue ${hue} guarded to ${th.hue}`,
      );
    }
    assert.equal(th.requested.ok.h, 150, "status hues never move");
    assert.equal(th.requested.warn.h, 70);
    assert.equal(th.requested.danger.h, 27);
  });
});

test("resolveTheme: shape, defaults, clamping and errors", () => {
  const theme = resolveTheme();
  assert.equal(theme.mode, "light");
  assert.equal(theme.requestedHue, DEFAULTS.hue);
  assert.equal(theme.tint, DEFAULTS.tint);
  assert.deepEqual(
    Object.keys(theme.roles),
    Object.keys(colourData.modes.light.roles),
  );
  for (const [name, hex] of Object.entries(theme.roles)) {
    const re = ["glass", "wash", "scrim"].includes(name)
      ? /^#[0-9a-f]{8}$/
      : /^#[0-9a-f]{6}$/;
    assert.match(hex, re, name);
  }
  assert.equal(resolveTheme({ tint: 3 }).tint, 1);
  assert.equal(resolveTheme({ tint: -1 }).tint, 0);
  assert.equal(resolveTheme({ hue: 610 }).requestedHue, 250);
  assert.throws(() => resolveTheme({ mode: "tint" }), /Unknown mode "tint"/);
  assert.throws(() => resolveTheme({ hue: "blue" }), /Hue must be a number/);
  assert.throws(
    () => resolveTheme({ backdrop: { lo: "#000", hi: "#fff" } }),
    /Not a #rrggbb/,
  );
  const a = JSON.stringify(
    resolveTheme({ mode: "dark", hue: 123.5, tint: 0.4 }),
  );
  const b = JSON.stringify(
    resolveTheme({ mode: "dark", hue: 123.5, tint: 0.4 }),
  );
  assert.equal(a, b, "resolving is deterministic");
});

test("cssVariables: every contract colour property, hex only, never oklch()", () => {
  for (const mode of MODES) {
    for (const backdrop of [undefined, BACKDROPS["night neon"]]) {
      const css = cssVariables(
        resolveTheme({ mode, hue: 200, tint: 0.5, backdrop }),
      );
      assert.doesNotMatch(css, /oklch|rgb\(|hsl\(/i);
      for (const prop of COLOUR_PROPS) {
        assert.match(css, new RegExp(`^--z-${prop}: `, "m"), prop);
      }
      for (const line of css.split("\n")) {
        assert.match(line, /^--z-[a-z0-9-]+: [^;]+;$/, line);
      }
      const colours = css.match(/#[0-9a-fA-F]+/g);
      for (const c of colours) {
        assert.match(c, /^#[0-9a-f]{6}([0-9a-f]{2})?$/, c);
      }
    }
  }
});

function block(css, selector) {
  const at = css.indexOf(`${selector} {`);
  assert.ok(at >= 0, `the CSS has a ${selector} block`);
  return css.slice(at, css.indexOf("}", at));
}

test("dist CSS follows the section 5 contract", () => {
  const css = buildFiles()["tokens.css"];
  assert.match(css, /^\/\*\n \* Generated by build\/tokens\.mjs/);
  assert.doesNotMatch(css, /oklch\(/i);
  const root = block(css, ":root");
  for (const prop of STATIC_PROPS) {
    assert.match(root, new RegExp(`--z-${prop}: `), prop);
  }
  const light = block(css, ':root,\n:root[data-z-mode="light"]');
  const auto = block(css, "  :root:not([data-z-mode])");
  const dark = block(css, ':root[data-z-mode="dark"]');
  for (
    const [name, b] of [["light", light], ["auto dark", auto], ["dark", dark]]
  ) {
    for (const prop of COLOUR_PROPS) {
      assert.match(b, new RegExp(`--z-${prop}: `), `${name} ${prop}`);
    }
  }
  assert.match(
    css,
    /@media \(prefers-color-scheme: dark\) \{\n {2}:root:not\(\[data-z-mode\]\) \{/,
  );
  assert.match(css, /@media \(prefers-reduced-motion: reduce\)/);
  assert.match(
    css,
    /:root\[data-z-motion="off"\] \{\n {2}--z-dur-fast: 0\.01ms;/,
  );
  assert.match(root, /--z-text-xs: 0\.8125rem;/);
  assert.match(root, /--z-text-display: 2\.25rem;/);
  assert.match(root, /--z-gutter: 8px;/);
  assert.match(root, /--z-pane-min: 30rem;/);
  assert.equal(
    light.split("\n").filter((l) => l.includes("--z-")).join("\n"),
    cssVariables(resolveTheme({ mode: "light" })).split("\n").map((l) =>
      "  " + l
    ).join("\n"),
    "the light block is exactly cssVariables of the default light theme",
  );
  assert.ok(staticVariables().split("\n").every((l) => root.includes(l)));
});

test("the build is deterministic", () => {
  const a = buildFiles();
  const b = buildFiles();
  assert.deepEqual(a, b);
  assert.doesNotMatch(
    a["tokens.css"],
    /20\d\d-\d\d-\d\d/,
    "no dates in the output",
  );
  const json = JSON.parse(a["tokens.json"]);
  assert.deepEqual(Object.keys(json.themes), MODES);
  assert.equal(
    json.themes.dark.roles.bg,
    resolveTheme({ mode: "dark" }).roles.bg,
  );
});

function run(...args) {
  return spawnSync(process.execPath, [BUILD, ...args], { encoding: "utf8" });
}

test("--check passes on a fresh copy and fails on a stale or missing one", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "zenith-tokens-"));
  try {
    const built = run("--out", dir);
    assert.equal(built.status, 0, built.stderr);
    let r = run("--check", "--out", dir);
    assert.equal(r.status, 0, r.stderr);
    assert.match(r.stdout, /Tokens are fresh/);
    const cssFile = path.join(dir, "tokens.css");
    writeFileSync(
      cssFile,
      readFileSync(cssFile, "utf8").replace("--z-bg: #", "--z-bg: #0"),
    );
    r = run("--check", "--out", dir);
    assert.equal(r.status, 1);
    assert.match(
      r.stderr,
      /Tokens are stale in .*: tokens\.css differ from a fresh build/,
    );
    assert.match(r.stderr, /Run node build\/tokens\.mjs/);
    assert.equal(run("--out", dir).status, 0);
    assert.equal(
      run("--check", "--out", dir).status,
      0,
      "rebuilding makes it fresh again",
    );
    unlinkSync(path.join(dir, "tokens.json"));
    r = run("--check", "--out", dir);
    assert.equal(r.status, 1);
    assert.match(r.stderr, /tokens\.json \(missing\)/);
    assert.equal(run("--out").status, 2, "--out without a folder is refused");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// A small JSON Schema checker covering the keywords tokens/schema.json uses.
function validate(value, sch, at = "$", root = schema) {
  if (sch.$ref) {
    return validate(value, root.$defs[sch.$ref.split("/").pop()], at, root);
  }
  const errors = [];
  const type = Array.isArray(value)
    ? "array"
    : value === null
    ? "null"
    : typeof value;
  if (
    sch.type && sch.type !== type &&
    !(sch.type === "integer" && Number.isInteger(value))
  ) {
    return [`${at}: expected ${sch.type}, got ${type}`];
  }
  if (sch.enum && !sch.enum.includes(value)) {
    errors.push(`${at}: ${value} not in ${sch.enum}`);
  }
  if ("const" in sch && sch.const !== value) {
    errors.push(`${at}: not ${sch.const}`);
  }
  if (sch.minimum !== undefined && value < sch.minimum) {
    errors.push(`${at}: below ${sch.minimum}`);
  }
  if (sch.maximum !== undefined && value > sch.maximum) {
    errors.push(`${at}: above ${sch.maximum}`);
  }
  if (sch.pattern && !new RegExp(sch.pattern).test(value)) {
    errors.push(`${at}: ${value} !~ ${sch.pattern}`);
  }
  for (const sub of sch.allOf ?? []) {
    errors.push(...validate(value, sub, at, root));
  }
  if (
    sch.anyOf &&
    !sch.anyOf.some((sub) => validate(value, sub, at, root).length === 0)
  ) {
    errors.push(`${at}: matches none of anyOf`);
  }
  if (type === "object") {
    for (const key of sch.required ?? []) {
      if (!(key in value)) errors.push(`${at}: missing ${key}`);
    }
    for (const [key, v] of Object.entries(value)) {
      if (sch.properties && key in sch.properties) {
        errors.push(...validate(v, sch.properties[key], `${at}.${key}`, root));
      } else if (sch.additionalProperties === false) {
        errors.push(`${at}: unexpected ${key}`);
      } else if (typeof sch.additionalProperties === "object") {
        errors.push(
          ...validate(v, sch.additionalProperties, `${at}.${key}`, root),
        );
      }
    }
  }
  if (type === "array") {
    if (sch.minItems !== undefined && value.length < sch.minItems) {
      errors.push(`${at}: too short`);
    }
    if (sch.maxItems !== undefined && value.length > sch.maxItems) {
      errors.push(`${at}: too long`);
    }
    value.forEach((v, i) => {
      const sub = sch.prefixItems?.[i] ?? sch.items;
      if (sub) errors.push(...validate(v, sub, `${at}[${i}]`, root));
    });
  }
  return errors;
}

test("token files and resolved themes match tokens/schema.json", () => {
  const files = {
    colourFile: colourData,
    pairsFile: pairData,
    looksFile: looksData,
  };
  Object.assign(files, { size: sizeData, type: typeData, motion: motionData });
  for (const [name, data] of Object.entries(files)) {
    const def = name.endsWith("File") ? name : "staticFile";
    assert.deepEqual(validate(data, { $ref: `#/$defs/${def}` }), [], name);
    assert.deepEqual(
      validate(data, schema),
      [],
      `${name} against the top-level schema`,
    );
  }
  for (const mode of MODES) {
    for (const backdrop of [undefined, BACKDROPS["bright day"]]) {
      const theme = resolveTheme({ mode, hue: 77, tint: 0.6, backdrop });
      assert.deepEqual(
        validate(theme, { $ref: "#/$defs/resolvedTheme" }),
        [],
        mode,
      );
    }
  }
  for (const look of looksData.looks) {
    assert.deepEqual(
      validate(resolveTheme({ look: look.id }), {
        $ref: "#/$defs/resolvedTheme",
      }),
      [],
      look.id,
    );
  }
  const broken = structuredClone(colourData);
  delete broken.modes.dark.roles.ink;
  broken.modes.light.roles.bg.chroma = "loud";
  const errors = validate(broken, { $ref: "#/$defs/colourFile" });
  assert.ok(
    errors.some((e) => e.includes("missing ink")),
    "the checker catches a missing role",
  );
  assert.ok(
    errors.some((e) => e.includes("bg")),
    "the checker catches a bad chroma kind",
  );
});

test("every pair names roles both modes define", () => {
  for (const mode of MODES) {
    const roles = colourData.modes[mode].roles;
    for (const p of pairData.pairs) {
      assert.ok(p.fg in roles && p.bg in roles, `${mode} ${label(p)}`);
    }
  }
});
