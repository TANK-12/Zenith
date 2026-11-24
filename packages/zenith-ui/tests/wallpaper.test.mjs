// Wallpaper tint maths (DESIGN.md section 4) and the Look to theme request.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  analyseWallpaper,
  boxBlur,
  dominantHue,
  FALLBACK_HUE,
  hueDistance,
  modeFromLightness,
  tintFromChroma,
} from "../src/wallpaper.js";
import { resolveLook } from "../src/logic/look.js";
import { oklchToSrgb, srgbToOklch } from "../src/oklch.js";
import { DEFAULTS, resolveTheme } from "../src/tokens-core.js";

/** RGBA bytes for a list of [count, l, c, h] runs. */
function image(runs) {
  const px = [];
  for (const [count, l, c, h] of runs) {
    const { r, g, b } = oklchToSrgb(l, c, h);
    for (let i = 0; i < count; i++) {
      px.push(
        Math.round(r * 255),
        Math.round(g * 255),
        Math.round(b * 255),
        255,
      );
    }
  }
  return new Uint8ClampedArray(px);
}

test("a mostly blue night picks blue, dark mode and a strong tint", () => {
  const px = image([[900, 0.25, 0.08, 265], [300, 0.15, 0.01, 0], [
    96,
    0.7,
    0.15,
    330,
  ]]);
  const a = analyseWallpaper(px, 48, 27);
  assert.ok(hueDistance(a.hue, 265) < 6, `hue ${a.hue}`);
  assert.equal(a.mode, "dark");
  assert.ok(a.tint > 0.6, `tint ${a.tint}`);
  assert.ok(a.hueFound);
});

test("chroma weighting: a small vivid patch beats a large dull one only by weight", () => {
  const samples = [
    ...Array(100).fill({ l: 0.5, c: 0.02, h: 120 }),
    ...Array(30).fill({ l: 0.5, c: 0.2, h: 20 }),
  ];
  // 100 x 0.02 = 2.0 against 30 x min(0.2, 0.12) = 3.6: the vivid red wins.
  assert.ok(hueDistance(dominantHue(samples).hue, 20) < 1);
});

test("no clear winner, or only grey, falls back to hue 250", () => {
  const spread = [];
  for (let h = 0; h < 360; h += 10) {
    for (let i = 0; i < 5; i++) spread.push({ l: 0.5, c: 0.1, h });
  }
  const d = dominantHue(spread);
  assert.equal(d.hue, FALLBACK_HUE);
  assert.ok(d.share < 0.15);
  const grey = analyseWallpaper(image([[1296, 0.6, 0, 0]]), 48, 27);
  assert.equal(grey.hue, FALLBACK_HUE);
  assert.equal(grey.tint, 0);
  assert.equal(grey.hueFound, false);
});

test("very light and very dark pixels do not vote for the hue", () => {
  const px = image([[1000, 0.95, 0.05, 90], [200, 0.5, 0.06, 200], [
    96,
    0.05,
    0.05,
    30,
  ]]);
  assert.ok(hueDistance(analyseWallpaper(px, 48, 27).hue, 200) < 6);
});

test("mode has hysteresis: dark below 0.50, light again only above 0.60", () => {
  assert.equal(modeFromLightness(0.45), "dark");
  assert.equal(modeFromLightness(0.55), "light");
  assert.equal(modeFromLightness(0.55, "dark"), "dark");
  assert.equal(modeFromLightness(0.62, "dark"), "light");
  assert.equal(modeFromLightness(0.52, "light"), "light");
  assert.equal(modeFromLightness(0.49, "light"), "dark");
});

test("a hue move under 20 degrees keeps the previous hue", () => {
  const px = image([[1296, 0.4, 0.1, 210]]);
  const first = analyseWallpaper(px, 48, 27);
  const near = analyseWallpaper(image([[1296, 0.4, 0.1, 222]]), 48, 27, first);
  assert.equal(near.hue, first.hue);
  const far = analyseWallpaper(image([[1296, 0.4, 0.1, 250]]), 48, 27, first);
  assert.notEqual(far.hue, first.hue);
});

test("lo and hi are the 5th and 95th luminance percentiles", () => {
  const px = image([[1000, 0.5, 0, 0], [148, 0.1, 0, 0], [148, 0.95, 0, 0]]);
  const a = analyseWallpaper(px, 48, 27);
  assert.ok(srgbToOklch(...Object.values(hex(a.lo))).l < 0.15);
  assert.ok(srgbToOklch(...Object.values(hex(a.hi))).l > 0.9);
  assert.throws(
    () => analyseWallpaper(new Uint8ClampedArray(10), 48, 27),
    /RGBA bytes/,
  );
});

function hex(h) {
  const n = (i) => parseInt(h.slice(1 + i, 3 + i), 16) / 255;
  return { r: n(0), g: n(2), b: n(4) };
}

test("tint strength follows the mean chroma", () => {
  assert.equal(tintFromChroma(0.005), 0);
  assert.equal(tintFromChroma(0.035), 0.5);
  assert.equal(tintFromChroma(0.2), 1);
});

test("box blur keeps a flat image flat and spreads a spike", () => {
  const flat = new Uint8ClampedArray(10 * 10 * 4).fill(100);
  assert.ok(boxBlur(flat, 10, 10, 2).every((v) => v === 100));
  const spike = new Uint8ClampedArray(9 * 9 * 4);
  spike[(4 * 9 + 4) * 4] = 255;
  const out = boxBlur(spike, 9, 9, 1, 1);
  assert.ok(out[(4 * 9 + 4) * 4] < 255 && out[(4 * 9 + 3) * 4] > 0);
});

test("the Look resolves: auto follows the wallpaper when tinted, else the system", () => {
  const wall = {
    hue: 265,
    tint: 0.7,
    mode: "dark",
    lo: "#05070d",
    hi: "#8090c0",
  };
  const base = {
    mode: "auto",
    tint: true,
    hueSource: "wallpaper",
    hue: 250,
    glass: "on",
  };
  let r = resolveLook(base, { wall, defaults: DEFAULTS });
  assert.deepEqual([r.mode, r.hue, r.tint, r.tinted], ["dark", 265, 0.7, true]);
  assert.deepEqual(r.backdrop, { lo: "#05070d", hi: "#8090c0" });
  r = resolveLook({ ...base, tint: false }, {
    wall,
    systemDark: false,
    defaults: DEFAULTS,
  });
  assert.deepEqual([r.mode, r.hue, r.tint, r.backdrop], [
    "light",
    250,
    DEFAULTS.tint,
    undefined,
  ]);
  r = resolveLook({
    ...base,
    hueSource: "fixed",
    hue: 40,
    glass: "solid",
    mode: "light",
  }, { wall, defaults: DEFAULTS });
  assert.deepEqual([r.mode, r.hue, r.backdrop], ["light", 40, undefined]);
  assert.equal(
    resolveLook({ ...base, mode: "auto", tint: false }, {
      systemDark: true,
      defaults: DEFAULTS,
    }).mode,
    "dark",
  );
});

test("a tinted look over a real backdrop resolves to glass that passes", () => {
  const wall = {
    hue: 265,
    tint: 0.8,
    mode: "dark",
    lo: "#03050a",
    hi: "#d0c8ff",
  };
  const req = resolveLook({
    mode: "auto",
    tint: true,
    hueSource: "wallpaper",
    hue: 250,
    glass: "on",
  }, {
    wall,
    defaults: DEFAULTS,
  });
  const theme = resolveTheme(req);
  assert.ok(theme.glassAlpha >= 0.88 && theme.glassAlpha <= 1);
  assert.match(theme.roles.glass, /^#[0-9a-f]{8}$/);
});
