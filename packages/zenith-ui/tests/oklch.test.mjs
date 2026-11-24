// Tests for src/oklch.js against published reference values and round trips.
// Reference OKLCH values for the sRGB primaries and secondaries are the ones CSS Color 4
// implementations (color.js, culori) give; Ottosson's original matrices agree to about 1e-4.

import { test } from "node:test";
import assert from "node:assert/strict";
import {
  clip,
  composite,
  contrast,
  deltaEOK,
  inGamut,
  linearSrgbToOklab,
  linearToSrgb,
  maxChroma,
  oklabToLinearSrgb,
  oklabToOklch,
  oklchToOklab,
  oklchToSrgb,
  oklchToSrgbUnmapped,
  parseHex,
  relativeLuminance,
  srgbToLinear,
  srgbToOklch,
  toHex,
} from "../src/oklch.js";

const near = (actual, expected, tol, label) =>
  assert.ok(
    Math.abs(actual - expected) <= tol,
    `${label}: ${actual} is not within ${tol} of ${expected}`,
  );

const hueNear = (actual, expected, tol, label) => {
  const d = Math.abs(((actual - expected + 540) % 360) - 180);
  assert.ok(
    d <= tol,
    `${label}: hue ${actual} is not within ${tol} of ${expected}`,
  );
};

// A small seeded generator, so the random round trips are the same on every run.
function seeded(seed) {
  let s = seed >>> 0;
  return () => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s / 4294967296;
  };
}

const REFERENCE = [
  ["red", { r: 1, g: 0, b: 0 }, { l: 0.627955, c: 0.257683, h: 29.2339 }],
  ["green", { r: 0, g: 1, b: 0 }, { l: 0.86644, c: 0.294827, h: 142.4953 }],
  ["blue", { r: 0, g: 0, b: 1 }, { l: 0.452014, c: 0.313214, h: 264.052 }],
  ["yellow", { r: 1, g: 1, b: 0 }, { l: 0.967983, c: 0.211006, h: 109.7692 }],
  ["cyan", { r: 0, g: 1, b: 1 }, { l: 0.905399, c: 0.15455, h: 194.769 }],
  ["magenta", { r: 1, g: 0, b: 1 }, { l: 0.701674, c: 0.322491, h: 328.3634 }],
];

test("white, black and mid grey have the known OKLCH values", () => {
  const white = srgbToOklch(1, 1, 1);
  near(white.l, 1, 1e-6, "white L");
  near(white.c, 0, 1e-6, "white C");
  const black = srgbToOklch(0, 0, 0);
  near(black.l, 0, 1e-12, "black L");
  near(black.c, 0, 1e-12, "black C");
  // #808080: linear 0.2158605, and for greys OKLab L is the cube root of luminance.
  const grey = srgbToOklch(128 / 255, 128 / 255, 128 / 255);
  near(grey.l, 0.5998708, 1e-5, "#808080 L");
  near(grey.c, 0, 1e-6, "#808080 C");
  assert.equal(grey.h, 0, "an achromatic colour reports hue 0");
});

test("the sRGB primaries and secondaries have the published OKLCH values", () => {
  for (const [name, rgb, ref] of REFERENCE) {
    const got = srgbToOklch(rgb.r, rgb.g, rgb.b);
    near(got.l, ref.l, 5e-4, `${name} L`);
    near(got.c, ref.c, 5e-4, `${name} C`);
    hueNear(got.h, ref.h, 0.05, name);
  }
});

test("sRGB transfer functions match the standard and invert each other", () => {
  near(srgbToLinear(0.5), 0.2140411, 1e-6, "srgbToLinear(0.5)");
  near(srgbToLinear(0.04), 0.04 / 12.92, 1e-12, "linear segment");
  near(linearToSrgb(0.0031308), 0.0031308 * 12.92, 1e-9, "linear segment edge");
  assert.equal(srgbToLinear(0), 0);
  assert.equal(srgbToLinear(1), 1);
  near(srgbToLinear(-0.5), -0.2140411, 1e-6, "sign is kept");
  for (let i = 0; i <= 1000; i++) {
    const v = i / 1000;
    near(linearToSrgb(srgbToLinear(v)), v, 1e-12, `round trip ${v}`);
  }
});

test("random sRGB colours survive sRGB to OKLCH to sRGB", () => {
  const rand = seeded(1403);
  for (let i = 0; i < 5000; i++) {
    const rgb = { r: rand(), g: rand(), b: rand() };
    const lch = srgbToOklch(rgb.r, rgb.g, rgb.b);
    const back = oklchToSrgb(lch.l, lch.c, lch.h);
    for (const k of ["r", "g", "b"]) {
      near(back[k], rgb[k], 1e-12, `channel ${k} of colour ${i}`);
    }
  }
});

test("OKLab and linear sRGB round trip, and OKLCH and OKLab round trip", () => {
  const rand = seeded(250);
  for (let i = 0; i < 2000; i++) {
    const [r, g, b] = [rand(), rand(), rand()];
    const lab = linearSrgbToOklab(r, g, b);
    const lin = oklabToLinearSrgb(lab.l, lab.a, lab.b);
    near(lin.r, r, 1e-9, "r");
    near(lin.g, g, 1e-9, "g");
    near(lin.b, b, 1e-9, "b");
    const lch = oklabToOklch(lab.l, lab.a, lab.b);
    const lab2 = oklchToOklab(lch.l, lch.c, lch.h);
    near(lab2.a, lab.a, 1e-12, "a");
    near(lab2.b, lab.b, 1e-12, "b");
  }
});

test("maxChroma finds the gamut edge, and the primaries sit on it", () => {
  for (const [name, , ref] of REFERENCE) {
    if (name === "blue") continue;
    near(maxChroma(ref.l, ref.h), ref.c, 1e-4, `${name} is on the edge`);
  }
  // At pure blue's L the ray leaves through the r = 0 face before the blue corner and
  // comes back at it; maxChroma reports the first exit, where every lower chroma fits.
  const blue = REFERENCE.find(([name]) => name === "blue")[2];
  const exit = maxChroma(blue.l, blue.h);
  near(exit, 0.26559, 1e-4, "blue's first exit");
  for (let c = 0; c <= exit; c += exit / 200) {
    assert.ok(
      inGamut(oklchToSrgbUnmapped(blue.l, c, blue.h)),
      `blue ray in gamut at ${c}`,
    );
  }
  assert.ok(
    !inGamut(oklchToSrgbUnmapped(blue.l, 0.29, blue.h)),
    "blue ray out at 0.29",
  );
  for (let h = 0; h < 360; h += 7) {
    for (const l of [0.1, 0.3, 0.5, 0.7, 0.9]) {
      const c = maxChroma(l, h);
      assert.ok(
        inGamut(oklchToSrgbUnmapped(l, c, h)),
        `edge in gamut at l ${l} h ${h}`,
      );
      assert.ok(
        !inGamut(oklchToSrgbUnmapped(l, c + 0.001, h)),
        `past edge out at l ${l} h ${h}`,
      );
    }
  }
  assert.equal(maxChroma(0, 120), 0);
  assert.equal(maxChroma(1, 120), 0);
});

test("gamut mapping leaves in-gamut colours alone", () => {
  for (
    const [l, c, h] of [[0.6, 0.1, 30], [0.5, 0, 0], [0.9, 0.05, 250], [
      0.3,
      0.08,
      150,
    ]]
  ) {
    const raw = oklchToSrgbUnmapped(l, c, h);
    assert.deepEqual(oklchToSrgb(l, c, h), clip(raw));
  }
});

test("gamut mapping keeps L and hue within one JND and lands on the gamut edge", () => {
  for (let h = 0; h < 360; h += 5) {
    for (const l of [0.2, 0.45, 0.7, 0.93]) {
      const rgb = oklchToSrgb(l, 0.37, h);
      assert.ok(inGamut(rgb, 0), `in gamut at l ${l} h ${h}`);
      const got = srgbToOklch(rgb.r, rgb.g, rgb.b);
      const edge = maxChroma(l, h);
      // The CSS rule allows the clipped colour within 0.02 deltaEOK of the
      // chroma-reduced one, so L and C may drift a little, never far.
      near(got.l, l, 0.02, `L at l ${l} h ${h}`);
      assert.ok(got.c <= 0.37, "chroma only goes down");
      // Not below the first edge; it may pass it where the ray re-enters the gamut.
      assert.ok(got.c >= edge - 0.02, `chroma at the edge at l ${l} h ${h}`);
      const target = oklchToOklab(l, got.c, h);
      const gotLab = oklchToOklab(got.l, got.c, got.h);
      assert.ok(
        deltaEOK(gotLab, target) < 0.02,
        `within one JND at l ${l} h ${h}`,
      );
    }
  }
});

test("lightness at or past the ends maps to white and black", () => {
  assert.deepEqual(oklchToSrgb(1, 0.2, 40), { r: 1, g: 1, b: 1 });
  assert.deepEqual(oklchToSrgb(1.2, 0, 0), { r: 1, g: 1, b: 1 });
  assert.deepEqual(oklchToSrgb(0, 0.2, 40), { r: 0, g: 0, b: 0 });
  assert.deepEqual(oklchToSrgb(-0.1, 0, 0), { r: 0, g: 0, b: 0 });
});

test("hex output and parsing", () => {
  assert.equal(toHex({ r: 1, g: 1, b: 1 }), "#ffffff");
  assert.equal(toHex({ r: 0, g: 0, b: 0 }), "#000000");
  assert.equal(toHex({ r: 0.5, g: 0.5, b: 0.5 }), "#808080");
  assert.equal(
    toHex({ r: 1.2, g: -0.1, b: 0.2 }),
    "#ff0033",
    "channels clamp to 0-1",
  );
  assert.equal(toHex({ r: 0, g: 0, b: 0 }, 0.5), "#00000080");
  assert.equal(toHex(oklchToSrgb(0.627955, 0.257683, 29.2339)), "#ff0000");
  assert.deepEqual(parseHex("#FF8000"), { r: 1, g: 128 / 255, b: 0, a: 1 });
  assert.equal(parseHex("#00000080").a, 128 / 255);
  assert.throws(() => parseHex("#fff"), /Not a #rrggbb/);
  assert.throws(() => parseHex("red"), /Not a #rrggbb/);
  for (let v = 0; v < 256; v += 5) {
    const hex = "#" +
      [v, 255 - v, (v * 7) % 256].map((n) => n.toString(16).padStart(2, "0"))
        .join("");
    assert.equal(toHex(parseHex(hex)), hex);
  }
});

test("WCAG luminance and contrast match the known values", () => {
  assert.equal(relativeLuminance("#ffffff"), 1);
  assert.equal(relativeLuminance("#000000"), 0);
  near(relativeLuminance("#808080"), 0.2158605, 1e-6, "#808080 luminance");
  near(relativeLuminance({ r: 1, g: 0, b: 0 }), 0.2126, 1e-12, "red luminance");
  assert.equal(contrast("#ffffff", "#000000"), 21);
  assert.equal(contrast("#000000", "#ffffff"), 21, "order does not matter");
  assert.equal(contrast("#3a7bd5", "#3a7bd5"), 1);
  near(contrast("#767676", "#ffffff"), 4.54, 0.005, "#767676 on white");
  near(contrast("#777777", "#ffffff"), 4.48, 0.005, "#777777 on white");
  near(contrast("#0000ff", "#ffffff"), 8.59, 0.005, "blue on white");
});

test("alpha compositing is source-over in gamma-encoded sRGB", () => {
  const half = composite("#ffffff", 0.5, "#000000");
  for (const k of ["r", "g", "b"]) near(half[k], 0.5, 1e-12, k);
  assert.deepEqual(composite({ r: 0.2, g: 0.4, b: 0.6 }, 1, "#ffffff"), {
    r: 0.2,
    g: 0.4,
    b: 0.6,
  });
  assert.deepEqual(composite("#ffffff", 0, { r: 0.1, g: 0.2, b: 0.3 }), {
    r: 0.1,
    g: 0.2,
    b: 0.3,
  });
  const mixed = composite("#ff0000", 0.25, "#0000ff");
  near(mixed.r, 0.25, 1e-12, "r");
  near(mixed.b, 0.75, 1e-12, "b");
});
