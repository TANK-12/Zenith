// Wallpaper analysis for the tint look (DESIGN.md section 4). Pure: it reads RGBA bytes
// from a small sample (about 48x27) and returns the hue, tint strength, mode and the
// colours glass must read over. theme.js does the canvas work; node tests call this.

import { relativeLuminance, srgbToOklch, toHex } from "./oklch.js";

export const HUE_BINS = 36;
export const FALLBACK_HUE = 250;
export const MIN_SHARE = 0.15;
export const CHROMA_CAP = 0.12;
export const RETINT_DEGREES = 20;
export const DARK_BELOW = 0.5;
export const LIGHT_ABOVE = 0.6;

/** Smallest angle between two hues, 0 to 180. */
export function hueDistance(a, b) {
  const d = Math.abs((((a - b) % 360) + 360) % 360);
  return d > 180 ? 360 - d : d;
}

/** Tint strength from the mean chroma: grey walls give 0, colourful ones up to 1. */
export function tintFromChroma(meanChroma) {
  const t = (meanChroma - 0.01) / 0.05;
  return Math.round(Math.min(1, Math.max(0, t)) * 100) / 100;
}

/** Mode from the median lightness with hysteresis: dark below 0.50, light above 0.60. */
export function modeFromLightness(lightness, previousMode = null) {
  if (previousMode === "dark") {
    return lightness > LIGHT_ABOVE ? "light" : "dark";
  }
  if (previousMode === "light") {
    return lightness < DARK_BELOW ? "dark" : "light";
  }
  return lightness < DARK_BELOW ? "dark" : "light";
}

/**
 * The dominant hue by a chroma-weighted histogram: 36 bins, each pixel weighted by
 * min(chroma, 0.12), pixels with L above 0.9 or below 0.08 ignored. The winning bin must
 * hold 15% of the weight; its hue is the weighted circular mean of it and its two
 * neighbours. Returns {hue, share, found}.
 */
export function dominantHue(samples) {
  const weight = new Float64Array(HUE_BINS);
  const sx = new Float64Array(HUE_BINS);
  const sy = new Float64Array(HUE_BINS);
  let total = 0;
  for (const { l, c, h } of samples) {
    if (l > 0.9 || l < 0.08 || !(c > 0)) continue;
    const w = Math.min(c, CHROMA_CAP);
    const bin = Math.floor((((h % 360) + 360) % 360) / (360 / HUE_BINS)) %
      HUE_BINS;
    const rad = (h * Math.PI) / 180;
    weight[bin] += w;
    sx[bin] += w * Math.cos(rad);
    sy[bin] += w * Math.sin(rad);
    total += w;
  }
  if (total <= 0) return { hue: FALLBACK_HUE, share: 0, found: false };
  let best = 0;
  for (let i = 1; i < HUE_BINS; i++) if (weight[i] > weight[best]) best = i;
  const share = weight[best] / total;
  if (share < MIN_SHARE) return { hue: FALLBACK_HUE, share, found: false };
  let x = 0;
  let y = 0;
  for (const i of [best - 1, best, best + 1]) {
    const k = (i + HUE_BINS) % HUE_BINS;
    x += sx[k];
    y += sy[k];
  }
  const hue = ((Math.atan2(y, x) * 180) / Math.PI + 360) % 360;
  return { hue: Math.round(hue * 10) / 10, share, found: true };
}

/**
 * analyseWallpaper(pixels, width, height, previous): pixels are RGBA bytes (row-major),
 * previous the last result for this wallpaper slot (hysteresis and the 20 degree rule).
 * Returns {hue, tint, mode, lightness, lo, hi, share, hueFound}: lo and hi are the 5th and
 * 95th luminance percentile colours, the darkest and brightest the glass must read over.
 */
export function analyseWallpaper(pixels, width, height, previous = null) {
  const count = width * height;
  if (!count || pixels.length < count * 4) {
    throw new Error(
      `Expected ${
        count * 4
      } RGBA bytes for ${width}x${height}, got ${pixels.length}`,
    );
  }
  const samples = [];
  const bright = [];
  const lightness = [];
  let chromaSum = 0;
  for (let i = 0; i < count; i++) {
    const o = i * 4;
    if (pixels[o + 3] === 0) continue;
    const rgb = {
      r: pixels[o] / 255,
      g: pixels[o + 1] / 255,
      b: pixels[o + 2] / 255,
    };
    const lch = srgbToOklch(rgb.r, rgb.g, rgb.b);
    samples.push(lch);
    lightness.push(lch.l);
    chromaSum += lch.c;
    bright.push({ y: relativeLuminance(rgb), rgb });
  }
  if (!samples.length) {
    throw new Error("The wallpaper sample has no opaque pixels");
  }
  lightness.sort((a, b) => a - b);
  const median = lightness[Math.floor((lightness.length - 1) / 2)];
  const picked = dominantHue(samples);
  let hue = picked.hue;
  if (
    previous && Number.isFinite(previous.hue) &&
    hueDistance(hue, previous.hue) < RETINT_DEGREES
  ) {
    hue = previous.hue;
  }
  bright.sort((a, b) => a.y - b.y);
  const at = (q) =>
    bright[
      Math.min(
        bright.length - 1,
        Math.max(0, Math.round(q * (bright.length - 1))),
      )
    ];
  return {
    hue,
    tint: tintFromChroma(chromaSum / samples.length),
    mode: modeFromLightness(median, previous?.mode ?? null),
    lightness: Math.round(median * 1000) / 1000,
    lo: toHex(at(0.05).rgb),
    hi: toHex(at(0.95).rgb),
    share: Math.round(picked.share * 1000) / 1000,
    hueFound: picked.found,
  };
}

/**
 * A separable box blur of RGBA bytes, `passes` times (three passes come close to a
 * Gaussian). theme.js blurs a small copy of the wallpaper once with it, so glass needs
 * no live backdrop-filter. Returns a new Uint8ClampedArray.
 */
export function boxBlur(pixels, width, height, radius, passes = 3) {
  let src = Uint8ClampedArray.from(pixels);
  let dst = new Uint8ClampedArray(src.length);
  const r = Math.max(0, Math.round(radius));
  if (!r) return src;
  const run = (horizontal) => {
    const outer = horizontal ? height : width;
    const inner = horizontal ? width : height;
    for (let a = 0; a < outer; a++) {
      for (let ch = 0; ch < 4; ch++) {
        const idx = (k) => {
          const kk = Math.min(inner - 1, Math.max(0, k));
          return (horizontal ? a * width + kk : kk * width + a) * 4 + ch;
        };
        let sum = 0;
        for (let k = -r; k <= r; k++) sum += src[idx(k)];
        for (let k = 0; k < inner; k++) {
          dst[idx(k)] = sum / (2 * r + 1);
          sum += src[idx(k + r + 1)] - src[idx(k - r)];
        }
      }
    }
    [src, dst] = [dst, src];
  };
  for (let p = 0; p < passes; p++) {
    run(true);
    run(false);
  }
  return src;
}
