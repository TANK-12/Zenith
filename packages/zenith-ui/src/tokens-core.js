// zenith-ui design tokens: resolves the OKLCH token data into sRGB hex themes and CSS
// custom properties. Pure (no DOM, no fetch), so the build, the runtime theme and the
// tests all call the same functions and what is tested is what is drawn.

import colourData from "../tokens/color.json" with { type: "json" };
import pairData from "../tokens/pairs.json" with { type: "json" };
import sizeData from "../tokens/size.json" with { type: "json" };
import typeData from "../tokens/type.json" with { type: "json" };
import motionData from "../tokens/motion.json" with { type: "json" };
import looksData from "../tokens/looks.json" with { type: "json" };
import {
  composite,
  contrast,
  maxChroma,
  oklchToSrgb,
  parseHex,
  relativeLuminance,
  toHex,
} from "./oklch.js";

/** Token files in the order their properties are written (static tokens). */
export const STATIC_SOURCES = [
  ["tokens/size.json", sizeData],
  ["tokens/type.json", typeData],
  ["tokens/motion.json", motionData],
];

/** Every token file the themes and CSS come from. */
export const SOURCES = [
  "tokens/color.json",
  "tokens/pairs.json",
  "tokens/looks.json",
  ...STATIC_SOURCES.map(([file]) => file),
];

export const MODES = Object.keys(colourData.modes);
export const DEFAULTS = Object.freeze({ ...colourData.defaults });
export const PAIRS = pairData.pairs;
export const REDUCED_MOTION = motionData.reduced;

/** Zenith's own looks (tokens/looks.json): the plain look's id, and the looks themselves. */
export const PLAIN_LOOK = looksData.plain.id;
export const LOOKS = looksData.looks;
export const LOOK_IDS = [PLAIN_LOOK, ...LOOKS.map((look) => look.id)];

/** The registry entry for a look id (throws on an unknown id; the plain look has none). */
export function lookById(id) {
  const look = LOOKS.find((l) => l.id === id);
  if (!look) {
    throw new Error(`Unknown look "${id}": use ${LOOK_IDS.join(", ")}`);
  }
  return look;
}

// A look's mode spec: its mode's roles with the look's partial specs laid over them.
const lookModes = new Map();
function modeSpecFor(mode, lookId) {
  if (!lookId) return colourData.modes[mode];
  if (!lookModes.has(lookId)) {
    const look = lookById(lookId);
    const base = colourData.modes[look.mode];
    const roles = Object.fromEntries(
      Object.entries(base.roles).map((
        [name, spec],
      ) => [name, { ...spec, ...look.roles?.[name] }]),
    );
    lookModes.set(lookId, {
      ...base,
      roles,
      glassFloor: look.glassFloor ?? base.glassFloor,
      neutralMaxChroma: look.neutralMaxChroma,
    });
  }
  return lookModes.get(lookId);
}

/** Hue in degrees folded into [0, 360). */
export function normaliseHue(hue) {
  const h = Number(hue) % 360;
  return h < 0 ? h + 360 : h;
}

/** The accent hue guard's bands, [[from, to], ...] in degrees (status hues live there). */
export const HUE_BANDS = colourData.hueGuard.bands.map(([lo, hi]) => [lo, hi]);

/** The hue guard: an accent hue inside a status band moves to the band's nearest edge. */
export function guardHue(hue) {
  const h = normaliseHue(hue);
  for (const [lo, hi] of colourData.hueGuard.bands) {
    if (h > lo && h < hi) return h - lo < hi - h ? lo : hi;
  }
  return h;
}

const round = (v, digits) => Number(v.toFixed(digits));

// maxChroma is the costly step of a resolve; the same (l, h) recurs across tints and
// for the fixed status hues, so keep a small cache.
const edgeCache = new Map();
function edgeChroma(l, h) {
  const key = `${l} ${h}`;
  let c = edgeCache.get(key);
  if (c === undefined) {
    if (edgeCache.size >= 8192) edgeCache.clear();
    c = maxChroma(l, h);
    edgeCache.set(key, c);
  }
  return c;
}
const clampTint = (t) => Math.min(1, Math.max(0, Number(t)));

function roleHue(spec, requestedHue, hue) {
  if (spec.hue === "neutral") return requestedHue;
  if (spec.hue === "accent") return hue;
  return normaliseHue(spec.hue);
}

function roleChroma(spec, l, h, tint, modeSpec) {
  const kind = spec.chroma ?? "fixed";
  if (kind === "tint") {
    const most = modeSpec.neutralMaxChroma ?? colourData.neutralMaxChroma;
    let c = Math.min(spec.c * tint, most);
    const cap = modeSpec.neutralCap;
    if (cap && h >= cap.from && h <= cap.to) c = Math.min(c, cap.c);
    return c;
  }
  if (kind === "cap") {
    return Math.min(spec.c, colourData.capFraction * edgeChroma(l, h));
  }
  if (kind === "fixed") return spec.c;
  throw new Error(`Unknown chroma kind "${kind}"`);
}

/** The lightness nearest `against` whose hex colour reaches `ratio` (binary search). */
function solveLightness(c, h, againstHex, againstL, ratio, darker) {
  let near = againstL;
  let far = darker ? 0 : 1;
  for (let i = 0; i < 40; i++) {
    const mid = (near + far) / 2;
    if (contrast(toHex(oklchToSrgb(mid, c, h)), againstHex) >= ratio) far = mid;
    else near = mid;
  }
  return far;
}

/** Roles laid over the wallpaper with a computed alpha: glass (the drawers) and wash (the
 * tint chrome plane: rail, header, margin and gutters). Their pairs are measured over the
 * backdrop's lo and hi. */
export const VEIL_ROLES = Object.entries(colourData.modes.light.roles)
  .filter(([, spec]) => spec.glass || spec.wash)
  .map(([name]) => name);

/** Text roles as drawn on the wash (washInk): resolved with the wash alpha. */
export const WASH_INK_ROLES = Object.entries(colourData.modes.light.roles)
  .filter(([, spec]) => spec.washInk)
  .map(([name]) => name);

const DEPENDENT_ROLES = [...VEIL_ROLES, ...WASH_INK_ROLES];

/**
 * Contrast of every pair in tokens/pairs.json for a resolved theme, on the hex values
 * cssVariables emits. A pair on a veil (glass or wash) is measured over the backdrop's lo
 * and hi (the lower ratio counts) with the alpha byte of the veil's hex, as a browser
 * paints it; with no backdrop the veil is solid and measured as it is. pass means the
 * ratio reaches the pair's min plus headroom (0 unless asked).
 */
export function measurePairs(theme, pairs = PAIRS, headroom = 0) {
  const { roles, backdrop } = theme;
  const lum = new Map();
  const y = (name) => {
    if (!lum.has(name)) {
      lum.set(name, relativeLuminance(roles[name].slice(0, 7)));
    }
    return lum.get(name);
  };
  const ratioOf = (a, b) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
  const over = new Map();
  if (backdrop) {
    for (const veil of VEIL_ROLES) {
      if (!roles[veil]) continue;
      const colour = parseHex(roles[veil]);
      over.set(
        veil,
        [backdrop.lo, backdrop.hi].map((c) =>
          relativeLuminance(composite(colour, colour.a, c))
        ),
      );
    }
  }
  return pairs.map((pair) => {
    const fg = y(pair.fg);
    const under = over.get(pair.bg);
    const ratio = under
      ? Math.min(ratioOf(fg, under[0]), ratioOf(fg, under[1]))
      : ratioOf(fg, y(pair.bg));
    return { ...pair, ratio, pass: ratio >= pair.min + headroom };
  });
}

/** The glass hex for a base colour and alpha; alpha 1 is solid ("ff"). */
export function glassHex(baseHex, alpha) {
  return toHex(parseHex(baseHex), alpha);
}

/** The pairs measured on glass, which the glass alpha must satisfy. */
export const GLASS_PAIRS = PAIRS.filter((p) => p.bg === "glass");

/** The pairs measured on the gutter wash, which the wash alpha must satisfy. */
export const WASH_PAIRS = PAIRS.filter((p) => p.bg === "wash");

function veilAlphaFor(theme, name, base, { floor, step, headroom }) {
  if (!theme.backdrop) return 1;
  const pairs = PAIRS.filter((p) => p.bg === name);
  // Integer hundredths, so 0.72 + 14 x 0.02 lands on 1 exactly.
  const start = Math.round(floor * 100);
  const inc = Math.round(step * 100);
  for (let a = start; a < 100; a += inc) {
    const roles = { ...theme.roles, [name]: glassHex(base, a / 100) };
    const probe = { ...theme, roles };
    if (measurePairs(probe, pairs, headroom).every((p) => p.pass)) {
      return a / 100;
    }
  }
  return 1;
}

/** OKLCH of a text role strengthened a share t (0 to 1) of the way toward another role. */
function strengthen(theme, from, toward, t) {
  const a = theme.requested[from];
  const b = theme.requested[toward];
  const l = a.l + (b.l - a.l) * t;
  const c = a.c + (b.c - a.c) * t;
  return { l: round(l, 6), c: round(c, 6), h: a.h };
}

/**
 * Try the wash at one alpha for a resolved theme (its solid roles in place): every pair on
 * wash must reach its min plus headroom over lo and hi. Below the cap each washInk role is
 * its own role; from the cap on, a washInk role that alone fails is strengthened toward its
 * `toward` role in twentieths, and the lightest strengthening that passes is kept. Returns
 * {pass, alpha, inks: {role: hex}, strength: {role: t}}.
 */
export function washAt(theme, alpha) {
  const specs = modeSpecFor(theme.mode, theme.look).roles;
  const { cap, headroom } = colourData.wash;
  const roles = { ...theme.roles, wash: glassHex(theme.roles.bg, alpha) };
  const inks = {};
  const strength = {};
  for (const name of WASH_INK_ROLES) {
    roles[name] = theme.roles[specs[name].washInk];
    inks[name] = roles[name];
    strength[name] = 0;
  }
  const probe = { ...theme, roles };
  const need = alpha < 1 ? headroom : 0;
  const measured = measurePairs(probe, WASH_PAIRS, need);
  if (measured.every((p) => p.pass)) {
    return { pass: true, alpha, inks, strength };
  }
  const failing = new Set(measured.filter((p) => !p.pass).map((p) => p.fg));
  const fixable = [...failing].every((fg) => WASH_INK_ROLES.includes(fg));
  if (alpha + 1e-9 < cap || !fixable) {
    return { pass: false, alpha, inks, strength };
  }
  for (const name of failing) {
    const own = WASH_PAIRS.filter((p) => p.fg === name);
    let found = false;
    for (let k = 1; k <= 20 && !found; k++) {
      const { l, c, h } = strengthen(
        theme,
        specs[name].washInk,
        specs[name].toward,
        k / 20,
      );
      roles[name] = toHex(oklchToSrgb(l, c, h));
      found = measurePairs(probe, own, need).every((p) => p.pass);
      if (found) {
        inks[name] = roles[name];
        strength[name] = k / 20;
      }
    }
    if (!found) return { pass: false, alpha, inks, strength };
  }
  return { pass: true, alpha, inks, strength };
}

/** The lowest wash alpha on the step grid that passes (washAt), or solid at 1. */
function washFor(theme) {
  const { floor, step } = colourData.wash;
  if (theme.backdrop) {
    const start = Math.round(floor * 100);
    const inc = Math.round(step * 100);
    for (let a = start; a < 100; a += inc) {
      const tried = washAt(theme, a / 100);
      if (tried.pass) return tried;
    }
  }
  return washAt(theme, 1);
}

const oklchHex = ({ l, c, h }, alpha) => toHex(oklchToSrgb(l, c, h), alpha);

/** One backdrop layer as a CSS background layer (tokens/looks.json, kinds below). */
function layerCss(layer) {
  const on = oklchHex(layer.colour, layer.alpha);
  const off = oklchHex(layer.colour, 0);
  const pc = (v) => `${round(v * 100, 3)}%`;
  switch (layer.kind) {
    case "radial":
      return `radial-gradient(${layer.size} at ${layer.at}, ${on}, ${off})`;
    case "ring":
      return `radial-gradient(circle ${layer.radius} at ${layer.at}, ${off} ${
        pc(layer.inner)
      }, ${on} ${pc(layer.peak)}, ${off} ${pc(layer.outer)})`;
    case "dots":
      return `radial-gradient(circle, ${on} ${layer.radius}px, ${off} ${
        round(layer.radius + 0.75, 3)
      }px) ${layer.offset ?? "0 0"} / ${layer.spacing}px ${layer.spacing}px`;
    case "lines":
      return `repeating-linear-gradient(${layer.angle}deg, ${on} 0 ${layer.width}px, ${off} ${layer.width}px ${layer.spacing}px)`;
    default:
      throw new Error(`Unknown backdrop layer kind "${layer.kind}"`);
  }
}

/**
 * A look's backdrop as one CSS background value: its layers, first on top, over the bg
 * colour. Fixed attachment is the stylesheet's job (zenith-ui.css).
 */
export function backdropCss(layers, bgHex) {
  return [...layers.map(layerCss), bgHex].join(", ");
}

/**
 * The darkest and lightest colours a backdrop can show, as {lo, hi} hex. Every layer fades
 * somewhere (a radial to nothing at its edge, dots and lines between their marks), so at a
 * spot each layer shows at any strength from 0 to its alpha, painted in order over bg. Each
 * strength is tried in quarters, every layer against every other (5^n spots, n at most 6).
 * The lightest is exact: luminance is convex in each strength, so it peaks at 0 or full,
 * and those are tried. The darkest is the darkest of the quarters (reasoned to be close).
 * The glass and the wash are proved over lo and hi, as over a wallpaper's.
 */
export function backdropRange(layers, bgHex) {
  if (layers.length > 6) throw new Error("A backdrop has at most 6 layers");
  const base = parseHex(bgHex);
  const rgbs = [...layers].reverse().map((layer) => ({
    rgb: oklchToSrgb(layer.colour.l, layer.colour.c, layer.colour.h),
    alpha: layer.alpha,
  }));
  const steps = [0, 0.25, 0.5, 0.75, 1];
  let lo = { y: Infinity, hex: bgHex };
  let hi = { y: -Infinity, hex: bgHex };
  const visit = (i, under) => {
    if (i === rgbs.length) {
      const hex = toHex(under);
      const y = relativeLuminance(hex);
      if (y < lo.y) lo = { y, hex };
      if (y > hi.y) hi = { y, hex };
      return;
    }
    for (const s of steps) {
      visit(i + 1, composite(rgbs[i].rgb, rgbs[i].alpha * s, under));
    }
  };
  visit(0, base);
  return { lo: lo.hex, hi: hi.hex };
}

/**
 * The soft sheen: the sheen's hues at one light L and C (capped to the gamut), as hex
 * stops, so a look can wash a surface with them; tested like a surface.
 */
export function sheenSoftStops(stops, soft) {
  if (!stops?.length || !soft) return [];
  return stops.map(({ h }) =>
    oklchHex({
      l: soft.l,
      c: Math.min(soft.c, colourData.capFraction * edgeChroma(soft.l, h)),
      h,
    })
  );
}

/**
 * The sheen ring's colours (a look's iridescent edge) as a closed list of hex stops for a
 * conic gradient, or null. The gradient itself is built where it is drawn, so its turn can
 * differ per pane (a var() resolves where it is declared).
 */
export function sheenCss(stops) {
  if (!stops?.length) return null;
  const hexes = stops.map((s) => oklchHex(s));
  return [...hexes, hexes[0]].join(", ");
}

/**
 * Resolve a theme. mode: "light" or "dark"; hue: degrees (the requested hue, before
 * the hue guard); tint: 0 to 1 (neutral chroma); backdrop: optional {lo, hi} hex
 * colours under the glass. Returns {mode, hue, requestedHue, tint, glassAlpha, washAlpha,
 * washInk, roles} with roles as "#rrggbb" (glass, wash and scrim "#rrggbbaa"), plus shadows,
 * backdrop, colorScheme and the requested OKLCH of each role. washInk says how far each
 * washInk role was strengthened (0 when it is its own role).
 */
export function resolveTheme(
  {
    mode = "light",
    hue = DEFAULTS.hue,
    tint = DEFAULTS.tint,
    backdrop,
    look = null,
    glass = "on",
  } = {},
) {
  // A look fixes its own mode, hues and tint, and brings its backdrop (DESIGN.md 8).
  const lookSpec = look && look !== PLAIN_LOOK ? lookById(look) : null;
  if (lookSpec) {
    mode = lookSpec.mode;
    hue = lookSpec.hue;
    tint = lookSpec.tint;
    backdrop = undefined;
  }
  const modeSpec = modeSpecFor(mode, lookSpec?.id);
  if (!modeSpec) {
    throw new Error(`Unknown mode "${mode}": use ${MODES.join(" or ")}`);
  }
  if (!Number.isFinite(Number(hue))) {
    throw new Error(`Hue must be a number, not ${hue}`);
  }
  if (!Number.isFinite(Number(tint))) {
    throw new Error(`Tint must be a number, not ${tint}`);
  }
  if (backdrop) {
    parseHex(backdrop.lo);
    parseHex(backdrop.hi);
  }
  const requestedHue = normaliseHue(hue);
  const guarded = guardHue(lookSpec?.accentHue ?? requestedHue);
  const t = clampTint(tint);
  const specs = modeSpec.roles;
  const roles = {};
  const requested = {};
  const pending = new Set();

  const theme = {
    mode,
    hue: guarded,
    requestedHue,
    tint: t,
    glassAlpha: 1,
    washAlpha: 1,
    washInk: {},
    roles,
    colorScheme: modeSpec.colorScheme,
    backdrop: backdrop
      ? { lo: backdrop.lo.toLowerCase(), hi: backdrop.hi.toLowerCase() }
      : null,
    requested,
    shadows: {},
    look: lookSpec?.id ?? null,
    lookVars: null,
  };

  // A look's backdrop range needs its bg, so it is set once the solid roles exist.
  const lookBackdrop = () => {
    if (!lookSpec || theme.lookVars) return;
    const bg = roles.bg;
    theme.backdrop = backdropRange(lookSpec.backdrop, bg);
    theme.lookVars = { backdrop: backdropCss(lookSpec.backdrop, bg) };
    const sheen = sheenCss(lookSpec.sheen);
    if (sheen) theme.lookVars["sheen-stops"] = sheen;
    const soft = sheenSoftStops(lookSpec.sheen, lookSpec.sheenSoft);
    if (soft.length) {
      theme.lookVars["sheen-soft"] = `linear-gradient(100deg, ${
        soft.join(", ")
      })`;
    }
  };

  const resolveSolid = () => {
    for (const other of Object.keys(specs)) {
      if (!DEPENDENT_ROLES.includes(other)) resolve(other);
    }
  };

  const resolve = (name) => {
    if (name in roles) return roles[name];
    const spec = specs[name];
    if (!spec) throw new Error(`Unknown colour role "${name}" in ${mode} mode`);
    if (pending.has(name)) {
      throw new Error(`Colour role "${name}" depends on itself`);
    }
    pending.add(name);
    if (spec.same) {
      roles[name] = resolve(spec.same);
      requested[name] = requested[spec.same];
    } else if (spec.glass) {
      // A veil needs every role its pairs name, so resolve the solid roles first.
      resolveSolid();
      lookBackdrop();
      const base = resolve(spec.glass);
      requested[name] = requested[spec.glass];
      // Under a look, Glass: solid keeps the drawers solid over its backdrop.
      const alpha = lookSpec && glass === "solid"
        ? 1
        : veilAlphaFor(theme, name, base, {
          floor: modeSpec.glassFloor,
          ...colourData.glass,
        });
      theme.glassAlpha = alpha;
      roles[name] = glassHex(base, alpha);
    } else if (spec.wash || spec.washInk) {
      // The wash and the inks drawn on it are found together (washAt).
      resolveSolid();
      lookBackdrop();
      const found = washFor(theme);
      theme.washAlpha = found.alpha;
      theme.washInk = found.strength;
      roles.wash = glassHex(resolve(specs.wash.wash), found.alpha);
      requested.wash = requested[specs.wash.wash];
      for (const [ink, hex] of Object.entries(found.inks)) {
        roles[ink] = hex;
        requested[ink] = strengthen(
          theme,
          specs[ink].washInk,
          specs[ink].toward,
          found.strength[ink],
        );
      }
    } else {
      const h = roleHue(spec, requestedHue, guarded);
      let l = spec.l;
      if (spec.solve) {
        const against = resolve(spec.solve.against);
        const againstL = requested[spec.solve.against].l;
        const c0 = roleChroma(spec, againstL, h, t, modeSpec);
        l = solveLightness(
          c0,
          h,
          against,
          againstL,
          spec.solve.ratio,
          mode === "light",
        );
      }
      const c = roleChroma(spec, l, h, t, modeSpec);
      requested[name] = { l: round(l, 6), c: round(c, 6), h: round(h, 6) };
      const rgb = oklchToSrgb(l, c, h);
      roles[name] = spec.alpha === undefined
        ? toHex(rgb)
        : toHex(rgb, spec.alpha);
    }
    pending.delete(name);
    return roles[name];
  };

  for (const name of Object.keys(specs)) resolve(name);
  lookBackdrop();
  // Veils resolve last but keep their place in the data's order.
  theme.roles = Object.fromEntries(
    Object.keys(specs).map((name) => [name, roles[name]]),
  );
  // A look's lit surface: surface with a share of another role over it (looks.json lift).
  if (lookSpec?.lift) {
    const { toward, share } = lookSpec.lift;
    theme.roles["surface-lit"] = toHex(
      composite(parseHex(roles[toward]), share, parseHex(roles.surface)),
    );
  }

  const shadow = modeSpec.shadow;
  const sh = roleHue(shadow.colour, requestedHue, guarded);
  const sc = roleChroma(shadow.colour, shadow.colour.l, sh, t, modeSpec);
  const shadowRgb = oklchToSrgb(shadow.colour.l, sc, sh);
  for (const [level, layers] of Object.entries(shadow.levels)) {
    theme.shadows[level] = layers
      .map((s) => `0 ${s.y}px ${s.blur}px ${toHex(shadowRgb, s.alpha)}`)
      .join(", ");
  }
  return theme;
}

/**
 * CSS declarations (one per line, no selector) for a resolved theme: the theme-dependent
 * custom properties, colours in hex only.
 */
export function cssVariables(theme) {
  const lines = [
    `--z-hue: ${round(theme.hue, 3)};`,
    `--z-tint: ${round(theme.tint, 3)};`,
    `--z-glass-alpha: ${round(theme.glassAlpha, 3)};`,
    `--z-wash-alpha: ${round(theme.washAlpha, 3)};`,
  ];
  for (const [name, hex] of Object.entries(theme.roles)) {
    lines.push(`--z-${name}: ${hex};`);
  }
  for (const [level, value] of Object.entries(theme.shadows)) {
    lines.push(`--z-shadow-${level}: ${value};`);
  }
  for (const [name, value] of Object.entries(theme.lookVars ?? {})) {
    lines.push(`--z-${name}: ${value};`);
  }
  return lines.join("\n");
}

function staticValue(name, token) {
  if ("rem" in token) return `${token.rem}rem`;
  if ("px" in token) {
    return token.as === "rem" ? `${token.px / 16}rem` : `${token.px}px`;
  }
  if ("ms" in token) return `${token.ms}ms`;
  if ("number" in token) return String(token.number);
  if ("css" in token) return token.css;
  throw new Error(`Token "${name}" has no value (rem, px, ms, number or css)`);
}

/** CSS declarations for the tokens that do not depend on the theme (sizes, type, motion). */
export function staticVariables() {
  const lines = [];
  for (const [, data] of STATIC_SOURCES) {
    for (const [name, token] of Object.entries(data.tokens)) {
      lines.push(`--z-${name}: ${staticValue(name, token)};`);
    }
  }
  return lines.join("\n");
}

/** CSS declarations for a look's own sizes (tokens/looks.json `sizes`). */
export function lookSizeVariables(look) {
  return Object.entries(look.sizes ?? {}).map(([name, token]) =>
    `--z-${name}: ${staticValue(name, token)};`
  ).join("\n");
}

/** Declarations that collapse every duration for reduced motion. */
export function reducedMotionVariables() {
  return REDUCED_MOTION.tokens.map((name) =>
    `--z-${name}: ${REDUCED_MOTION.ms}ms;`
  ).join("\n");
}
