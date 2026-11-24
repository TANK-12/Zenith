// Pure colour maths for zenith-ui: OKLCH and OKLab to sRGB and back, CSS Color 4
// gamut mapping, hex, WCAG luminance and contrast, alpha compositing.
// No DOM and no I/O, so the build, the browser and the tests share it.
// OKLab matrices: Bjorn Ottosson, "A perceptual color space for image processing" (2020).
// Gamut mapping: CSS Color Module Level 4, "binary search gamut mapping with local MINDE".

const DEG = Math.PI / 180;
const ACHROMATIC = 1e-6; // below this chroma the hue means nothing and reads as 0
const GAMUT_EPS = 1e-6; // tolerance on the 0-1 range of gamma-encoded sRGB channels
const JND = 0.02; // deltaEOK just-noticeable difference (CSS Color 4)
const MAP_EPS = 0.0001; // chroma search precision (CSS Color 4)

/** sRGB transfer function: gamma-encoded channel (0-1) to linear light. Sign-preserving. */
export function srgbToLinear(v) {
  const a = Math.abs(v);
  const out = a <= 0.04045 ? a / 12.92 : ((a + 0.055) / 1.055) ** 2.4;
  return v < 0 ? -out : out;
}

/** Inverse sRGB transfer function: linear light to a gamma-encoded channel. Sign-preserving. */
export function linearToSrgb(v) {
  const a = Math.abs(v);
  const out = a <= 0.0031308 ? a * 12.92 : 1.055 * a ** (1 / 2.4) - 0.055;
  return v < 0 ? -out : out;
}

// Ottosson's forward matrices: linear sRGB to LMS, and cube-rooted LMS to OKLab. The
// reverse matrices are their exact inverses in double precision, so round trips are
// lossless to about 1e-15 (his published inverses, rounded to 10 places, agree to 1e-7).
const M1 = [
  [0.4122214708, 0.5363325363, 0.0514459929],
  [0.2119034982, 0.6806995451, 0.1073969566],
  [0.0883024619, 0.2817188376, 0.6299787005],
];
const M2 = [
  [0.2104542553, 0.793617785, -0.0040720468],
  [1.9779984951, -2.428592205, 0.4505937099],
  [0.0259040371, 0.7827717662, -0.808675766],
];

function invert3(m) {
  const [[a, b, c], [d, e, f], [g, h, i]] = m;
  const A = e * i - f * h;
  const B = f * g - d * i;
  const C = d * h - e * g;
  const det = a * A + b * B + c * C;
  return [
    [A / det, (c * h - b * i) / det, (b * f - c * e) / det],
    [B / det, (a * i - c * g) / det, (c * d - a * f) / det],
    [C / det, (b * g - a * h) / det, (a * e - b * d) / det],
  ];
}

const M1_INV = invert3(M1);
const M2_INV = invert3(M2);

const apply = (m, x, y, z) => [
  m[0][0] * x + m[0][1] * y + m[0][2] * z,
  m[1][0] * x + m[1][1] * y + m[1][2] * z,
  m[2][0] * x + m[2][1] * y + m[2][2] * z,
];

/** Linear sRGB to OKLab. */
export function linearSrgbToOklab(r, g, b) {
  const [l, m, s] = apply(M1, r, g, b).map(Math.cbrt);
  const [L, A, B] = apply(M2, l, m, s);
  return { l: L, a: A, b: B };
}

/** OKLab to linear sRGB (may fall outside 0-1 when out of gamut). */
export function oklabToLinearSrgb(L, a, b) {
  const [l, m, s] = apply(M2_INV, L, a, b).map((v) => v * v * v);
  const [r, g, bl] = apply(M1_INV, l, m, s);
  return { r, g, b: bl };
}

/** OKLCH (hue in degrees) to OKLab. */
export function oklchToOklab(l, c, h) {
  return { l, a: c * Math.cos(h * DEG), b: c * Math.sin(h * DEG) };
}

/** OKLab to OKLCH; hue in [0, 360), 0 for achromatic colours. */
export function oklabToOklch(l, a, b) {
  const c = Math.hypot(a, b);
  if (c < ACHROMATIC) return { l, c: 0, h: 0 };
  const h = Math.atan2(b, a) / DEG;
  return { l, c, h: h < 0 ? h + 360 : h };
}

function oklabToSrgb(L, a, b) {
  const lin = oklabToLinearSrgb(L, a, b);
  return {
    r: linearToSrgb(lin.r),
    g: linearToSrgb(lin.g),
    b: linearToSrgb(lin.b),
  };
}

function srgbToOklab(rgb) {
  return linearSrgbToOklab(
    srgbToLinear(rgb.r),
    srgbToLinear(rgb.g),
    srgbToLinear(rgb.b),
  );
}

/** OKLCH to gamma-encoded sRGB with no gamut mapping (channels may leave 0-1). */
export function oklchToSrgbUnmapped(l, c, h) {
  const lab = oklchToOklab(l, c, h);
  return oklabToSrgb(lab.l, lab.a, lab.b);
}

/** Gamma-encoded sRGB (0-1) to OKLCH. */
export function srgbToOklch(r, g, b) {
  const lab = srgbToOklab({ r, g, b });
  return oklabToOklch(lab.l, lab.a, lab.b);
}

/** True when every channel of a gamma-encoded sRGB colour is within 0-1. */
export function inGamut(rgb, eps = GAMUT_EPS) {
  return rgb.r >= -eps && rgb.r <= 1 + eps && rgb.g >= -eps &&
    rgb.g <= 1 + eps &&
    rgb.b >= -eps && rgb.b <= 1 + eps;
}

const clamp01 = (v) => (v < 0 ? 0 : v > 1 ? 1 : v);

/** Clamp each channel of a gamma-encoded sRGB colour to 0-1. */
export function clip(rgb) {
  return { r: clamp01(rgb.r), g: clamp01(rgb.g), b: clamp01(rgb.b) };
}

/** deltaEOK: Euclidean distance between two OKLab colours. */
export function deltaEOK(p, q) {
  return Math.hypot(p.l - q.l, p.a - q.a, p.b - q.b);
}

/**
 * OKLCH to gamma-encoded sRGB in 0-1, gamut-mapped the CSS Color 4 way: keep L and h,
 * reduce chroma by binary search until the clipped colour is within one JND (deltaEOK 0.02).
 */
export function oklchToSrgb(l, c, h) {
  if (l >= 1) return { r: 1, g: 1, b: 1 };
  if (l <= 0) return { r: 0, g: 0, b: 0 };
  const origin = oklchToSrgbUnmapped(l, c, h);
  if (inGamut(origin)) return clip(origin);
  let clipped = clip(origin);
  if (deltaEOK(srgbToOklab(clipped), oklchToOklab(l, c, h)) < JND) {
    return clipped;
  }
  let min = 0;
  let max = c;
  let minInGamut = true;
  while (max - min > MAP_EPS) {
    const chroma = (min + max) / 2;
    const current = oklchToSrgbUnmapped(l, chroma, h);
    if (minInGamut && inGamut(current)) {
      min = chroma;
      continue;
    }
    clipped = clip(current);
    const e = deltaEOK(srgbToOklab(clipped), oklchToOklab(l, chroma, h));
    if (e < JND) {
      if (JND - e < MAP_EPS) return clipped;
      minInGamut = false;
      min = chroma;
    } else {
      max = chroma;
    }
  }
  return clipped;
}

/**
 * The largest chroma at lightness l and hue h that sRGB can show: every chroma from 0 up
 * to it is in gamut. Steps out to the first miss, then bisects, because a constant-L ray
 * can leave the gamut and come back (at pure blue's L it leaves near 0.266 and returns
 * at the blue corner, 0.313), and plain bisection could land on the far piece.
 */
export function maxChroma(l, h) {
  if (l <= 0 || l >= 1) return 0;
  const step = 0.005;
  let lo = 0;
  let hi = step;
  while (hi < 0.4 && inGamut(oklchToSrgbUnmapped(l, hi, h), 0)) {
    lo = hi;
    hi += step;
  }
  while (hi - lo > 1e-7) {
    const mid = (lo + hi) / 2;
    if (inGamut(oklchToSrgbUnmapped(l, mid, h), 0)) lo = mid;
    else hi = mid;
  }
  return lo;
}

const byte = (v) => Math.round(clamp01(v) * 255);

/** Gamma-encoded sRGB (0-1) to "#rrggbb", or "#rrggbbaa" when alpha is given. */
export function toHex(rgb, alpha) {
  const parts = [rgb.r, rgb.g, rgb.b];
  if (alpha !== undefined) parts.push(alpha);
  return "#" + parts.map((v) => byte(v).toString(16).padStart(2, "0")).join("");
}

/** "#rrggbb" or "#rrggbbaa" to {r, g, b, a} in 0-1. */
export function parseHex(hex) {
  const m = /^#([0-9a-f]{6})([0-9a-f]{2})?$/i.exec(hex);
  if (!m) throw new Error(`Not a #rrggbb or #rrggbbaa colour: ${hex}`);
  const n = (i) => parseInt(m[1].slice(i, i + 2), 16) / 255;
  return { r: n(0), g: n(2), b: n(4), a: m[2] ? parseInt(m[2], 16) / 255 : 1 };
}

const asRgb = (x) => (typeof x === "string" ? parseHex(x) : x);

/** WCAG 2 relative luminance of a colour given as {r, g, b} (0-1) or hex. */
export function relativeLuminance(colour) {
  const { r, g, b } = asRgb(colour);
  return 0.2126 * srgbToLinear(r) + 0.7152 * srgbToLinear(g) +
    0.0722 * srgbToLinear(b);
}

/** WCAG 2 contrast ratio (1 to 21) between two colours, each {r, g, b} or hex. */
export function contrast(a, b) {
  const la = relativeLuminance(a);
  const lb = relativeLuminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

/** Source-over alpha compositing in gamma-encoded sRGB, as browsers paint. */
export function composite(fg, alpha, bg) {
  const f = asRgb(fg);
  const k = asRgb(bg);
  const mix = (x, y) => x * alpha + y * (1 - alpha);
  return { r: mix(f.r, k.r), g: mix(f.g, k.g), b: mix(f.b, k.b) };
}
