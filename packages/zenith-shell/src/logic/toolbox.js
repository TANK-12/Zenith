// Pure offline utilities for Zenith Toolbox: safe maths parser, unit converter,
// colour & WCAG contrast maths, text metrics, formatting and timestamp parsing.
// No eval, no network calls, no DOM touches.

/** Safe recursive-descent arithmetic evaluator (+ - * / ^ %, parens, sqrt, abs, round, pi, e). */
export function evalExpression(raw) {
  const input = String(raw ?? "").trim();
  if (!input || input.length > 160) return null;
  const tokens = [];
  let i = 0;
  while (i < input.length) {
    const ch = input[i];
    if (/\s/.test(ch)) {
      i++;
      continue;
    }
    if (/[0-9.]/.test(ch)) {
      let j = i;
      while (j < input.length && /[0-9._]/.test(input[j])) j++;
      const num = Number(input.slice(i, j).replace(/_/g, ""));
      if (!Number.isFinite(num)) return null;
      tokens.push({ t: "num", v: num });
      i = j;
      continue;
    }
    if (/[a-zA-Z]/.test(ch)) {
      let j = i;
      while (j < input.length && /[a-zA-Z]/.test(input[j])) j++;
      tokens.push({ t: "id", v: input.slice(i, j).toLowerCase() });
      i = j;
      continue;
    }
    if ("+-*/^%(),".includes(ch)) {
      tokens.push({ t: "op", v: ch });
      i++;
      continue;
    }
    return null;
  }
  if (!tokens.length) return null;
  let pos = 0;
  const peek = () => tokens[pos];
  const take = () => tokens[pos++];

  function parseAdd() {
    let left = parseMul();
    while (peek()?.t === "op" && (peek().v === "+" || peek().v === "-")) {
      const op = take().v;
      const right = parseMul();
      left = op === "+" ? left + right : left - right;
    }
    return left;
  }
  function parseMul() {
    let left = parsePow();
    while (peek()?.t === "op" && (peek().v === "*" || peek().v === "/")) {
      const op = take().v;
      const right = parsePow();
      if (op === "/" && right === 0) throw new Error("divide by zero");
      left = op === "*" ? left * right : left / right;
    }
    return left;
  }
  function parsePow() {
    let left = parseUnary();
    if (peek()?.t === "op" && peek().v === "^") {
      take();
      const right = parsePow();
      left = Math.pow(left, right);
    }
    return left;
  }
  function parseUnary() {
    if (peek()?.t === "op" && peek().v === "-") {
      take();
      return -parseUnary();
    }
    if (peek()?.t === "op" && peek().v === "+") {
      take();
      return parseUnary();
    }
    let v = parseAtom();
    while (peek()?.t === "op" && peek().v === "%") {
      take();
      v /= 100;
    }
    return v;
  }
  function parseAtom() {
    const tk = peek();
    if (!tk) throw new Error("unexpected end");
    if (tk.t === "num") {
      take();
      return tk.v;
    }
    if (tk.t === "id") {
      take();
      if (tk.v === "pi") return Math.PI;
      if (tk.v === "e") return Math.E;
      if (peek()?.t === "op" && peek().v === "(") {
        take();
        const arg = parseAdd();
        if (take()?.v !== ")") throw new Error("missing )");
        if (tk.v === "sqrt") return Math.sqrt(arg);
        if (tk.v === "abs") return Math.abs(arg);
        if (tk.v === "round") return Math.round(arg);
        if (tk.v === "floor") return Math.floor(arg);
        if (tk.v === "ceil") return Math.ceil(arg);
        if (tk.v === "sin") return Math.sin(arg);
        if (tk.v === "cos") return Math.cos(arg);
        if (tk.v === "ln") return Math.log(arg);
        if (tk.v === "log") return Math.log10(arg);
      }
      throw new Error("unknown symbol");
    }
    if (tk.t === "op" && tk.v === "(") {
      take();
      const v = parseAdd();
      if (take()?.v !== ")") throw new Error("missing )");
      return v;
    }
    throw new Error("bad token");
  }

  try {
    const val = parseAdd();
    if (pos !== tokens.length || !Number.isFinite(val)) return null;
    return Number(val.toPrecision(12));
  } catch {
    return null;
  }
}

export const UNIT_GROUPS = [
  {
    id: "length",
    label: "Length",
    units: [
      { id: "m", label: "Metres (m)", factor: 1 },
      { id: "km", label: "Kilometres (km)", factor: 1000 },
      { id: "cm", label: "Centimetres (cm)", factor: 0.01 },
      { id: "mm", label: "Millimetres (mm)", factor: 0.001 },
      { id: "in", label: "Inches (in)", factor: 0.0254 },
      { id: "ft", label: "Feet (ft)", factor: 0.3048 },
      { id: "mi", label: "Miles (mi)", factor: 1609.344 },
    ],
  },
  {
    id: "weight",
    label: "Weight",
    units: [
      { id: "kg", label: "Kilograms (kg)", factor: 1 },
      { id: "g", label: "Grams (g)", factor: 0.001 },
      { id: "lb", label: "Pounds (lb)", factor: 0.45359237 },
      { id: "oz", label: "Ounces (oz)", factor: 0.028349523125 },
    ],
  },
  {
    id: "temp",
    label: "Temperature",
    units: [
      { id: "c", label: "Celsius (°C)" },
      { id: "f", label: "Fahrenheit (°F)" },
      { id: "k", label: "Kelvin (K)" },
    ],
  },
  {
    id: "data",
    label: "Storage",
    units: [
      { id: "gb", label: "Gigabytes (GiB)", factor: 1024 ** 3 },
      { id: "mb", label: "Megabytes (MiB)", factor: 1024 ** 2 },
      { id: "kb", label: "Kilobytes (KiB)", factor: 1024 },
      { id: "tb", label: "Terabytes (TiB)", factor: 1024 ** 4 },
      { id: "b", label: "Bytes (B)", factor: 1 },
    ],
  },
  {
    id: "time",
    label: "Time",
    units: [
      { id: "min", label: "Minutes", factor: 60 },
      { id: "hr", label: "Hours", factor: 3600 },
      { id: "sec", label: "Seconds", factor: 1 },
      { id: "day", label: "Days", factor: 86400 },
    ],
  },
];

/** Converts a numeric value between two units in a group. */
export function convertUnit(value, groupId, fromId, toId) {
  const n = Number(value);
  if (!Number.isFinite(n)) return null;
  if (groupId === "temp") {
    let c = n;
    if (fromId === "f") c = (n - 32) * (5 / 9);
    else if (fromId === "k") c = n - 273.15;
    if (c < -273.15 - 1e-9) return null;
    if (toId === "f") return Number((c * 9 / 5 + 32).toPrecision(8));
    if (toId === "k") return Number((c + 273.15).toPrecision(8));
    return Number(c.toPrecision(8));
  }
  const group = UNIT_GROUPS.find((g) => g.id === groupId);
  const from = group?.units.find((u) => u.id === fromId);
  const to = group?.units.find((u) => u.id === toId);
  if (!from || !to) return null;
  return Number(((n * from.factor) / to.factor).toPrecision(10));
}

/** Parses #rgb or #rrggbb into { r, g, b } (0-255). */
export function hexToRgb(hex) {
  const clean = String(hex ?? "").trim().replace(/^#/, "");
  const full = clean.length === 3
    ? clean.split("").map((c) => c + c).join("")
    : clean;
  if (!/^[0-9a-fA-F]{6}$/.test(full)) return null;
  return {
    r: parseInt(full.slice(0, 2), 16),
    g: parseInt(full.slice(2, 4), 16),
    b: parseInt(full.slice(4, 6), 16),
  };
}

/** Converts RGB (0-255) to HSL strings. */
export function rgbToHsl({ r, g, b }) {
  const rn = r / 255;
  const gn = g / 255;
  const bn = b / 255;
  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const d = max - min;
  const l = (max + min) / 2;
  let h = 0;
  const s = d === 0 ? 0 : d / (1 - Math.abs(2 * l - 1));
  if (d !== 0) {
    if (max === rn) h = ((gn - bn) / d) % 6;
    else if (max === gn) h = (bn - rn) / d + 2;
    else h = (rn - gn) / d + 4;
    h = Math.round(h * 60);
    if (h < 0) h += 360;
  }
  return { h, s: Math.round(s * 100), l: Math.round(l * 100) };
}

function relLuminance({ r, g, b }) {
  const chan = [r, g, b].map((v) => {
    const n = v / 255;
    return n <= 0.03928 ? n / 12.92 : Math.pow((n + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * chan[0] + 0.7152 * chan[1] + 0.0722 * chan[2];
}

/** WCAG 2.1 contrast ratio between two hex colours (1.0 to 21.0). */
export function contrastRatio(hexA, hexB) {
  const a = hexToRgb(hexA);
  const b = hexToRgb(hexB);
  if (!a || !b) return null;
  const la = relLuminance(a);
  const lb = relLuminance(b);
  const hi = Math.max(la, lb);
  const lo = Math.min(la, lb);
  return Math.round(((hi + 0.05) / (lo + 0.05)) * 100) / 100;
}

/** Plain-English WCAG readability rating for a contrast ratio. */
export function wcagBadge(ratio) {
  if (ratio == null) return "Enter two valid hex colours";
  if (ratio >= 7) return "AAA · Crisp for every text size";
  if (ratio >= 4.5) return "AA · Good for body text";
  if (ratio >= 3) return "AA Large · Headings and icons only";
  return "Low · Hard to read";
}

/** Counts words, characters, lines, UTF-8 bytes and estimated reading time. */
export function textStats(text) {
  const s = String(text ?? "");
  const trimmed = s.trim();
  const words = trimmed ? trimmed.split(/\s+/).length : 0;
  const lines = s ? s.split(/\r?\n/).length : 0;
  const bytes = new TextEncoder().encode(s).length;
  const mins = words ? Math.max(1, Math.round(words / 220)) : 0;
  return {
    words,
    chars: s.length,
    lines,
    bytes,
    readTime: mins ? `~${mins} min read` : "Empty",
  };
}

/** Formats seconds of uptime into a calm readable phrase. */
export function formatUptime(secs) {
  if (!Number.isFinite(secs) || secs < 0) return "—";
  const s = Math.floor(secs);
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (d > 0) return `${d}d ${h}h`;
  if (h > 0) return `${h}h ${m}m`;
  return `${Math.max(1, m)}m`;
}

/** Formats bytes using binary GiB/MiB/KiB units. */
export function formatBytes(bytes) {
  if (!Number.isFinite(bytes) || bytes < 0) return "—";
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  let v = bytes;
  let u = 0;
  while (v >= 1024 && u < units.length - 1) {
    v /= 1024;
    u++;
  }
  const fixed = v >= 100 || u === 0 ? 0 : 1;
  return `${v.toFixed(fixed)} ${units[u]}`;
}

/** Converts a Unix timestamp (seconds or ms) or ISO date string into both formats. */
export function parseTimestamp(raw) {
  const s = String(raw ?? "").trim();
  if (!s) return null;
  let date;
  if (/^-?\d+(\.\d+)?$/.test(s)) {
    const n = Number(s);
    const ms = Math.abs(n) < 1e11 ? n * 1000 : n;
    date = new Date(ms);
  } else {
    date = new Date(s);
  }
  if (Number.isNaN(date.getTime())) return null;
  return {
    unixSecs: Math.floor(date.getTime() / 1000),
    unixMs: date.getTime(),
    iso: date.toISOString(),
    local: date.toLocaleString("en-GB", {
      weekday: "short",
      day: "numeric",
      month: "short",
      year: "numeric",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    }),
  };
}

const PASS_WORDS = [
  "amber",
  "cedar",
  "cobalt",
  "ember",
  "fjord",
  "granite",
  "harbour",
  "indigo",
  "kestrel",
  "lantern",
  "meadow",
  "nebula",
  "obsidian",
  "pebble",
  "quartz",
  "river",
  "saffron",
  "thistle",
  "umbra",
  "velvet",
  "willow",
  "zenith",
  "aurora",
  "breeze",
  "canyon",
  "drift",
  "falcon",
  "glacier",
  "horizon",
  "island",
  "juniper",
  "summit",
];

/** Converts { r, g, b } (0-255) to canonical 6-digit #rrggbb hex. */
export function rgbToHex({ r, g, b }) {
  const c = (n) =>
    Math.max(0, Math.min(255, Math.round(n))).toString(16).padStart(2, "0");
  return `#${c(r)}${c(g)}${c(b)}`;
}

/** Generates a crypto-random UUID v4 without requiring a SecureContext. */
export function generateUuid() {
  const bytes = new Uint8Array(16);
  crypto.getRandomValues(bytes);
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${
    hex.slice(16, 20)
  }-${hex.slice(20)}`;
}

const SHA256_K = [
  0x428a2f98,
  0x71374491,
  0xb5c0fbcf,
  0xe9b5dba5,
  0x3956c25b,
  0x59f111f1,
  0x923f82a4,
  0xab1c5ed5,
  0xd807aa98,
  0x12835b01,
  0x243185be,
  0x550c7dc3,
  0x72be5d74,
  0x80deb1fe,
  0x9bdc06a7,
  0xc19bf174,
  0xe49b69c1,
  0xefbe4786,
  0x0fc19dc6,
  0x240ca1cc,
  0x2de92c6f,
  0x4a7484aa,
  0x5cb0a9dc,
  0x76f988da,
  0x983e5152,
  0xa831c66d,
  0xb00327c8,
  0xbf597fc7,
  0xc6e00bf3,
  0xd5a79147,
  0x06ca6351,
  0x14292967,
  0x27b70a85,
  0x2e1b2138,
  0x4d2c6dfc,
  0x53380d13,
  0x650a7354,
  0x766a0abb,
  0x81c2c92e,
  0x92722c85,
  0xa2bfe8a1,
  0xa81a664b,
  0xc24b8b70,
  0xc76c51a3,
  0xd192e819,
  0xd6990624,
  0xf40e3585,
  0x106aa070,
  0x19a4c116,
  0x1e376c08,
  0x2748774c,
  0x34b0bcb5,
  0x391c0cb3,
  0x4ed8aa4a,
  0x5b9cca4f,
  0x682e6ff3,
  0x748f82ee,
  0x78a5636f,
  0x84c87814,
  0x8cc70208,
  0x90befffa,
  0xa4506ceb,
  0xbef9a3f7,
  0xc67178f2,
];

/** Pure-JS SHA-256 hex digest (works offline and over plain HTTP LAN reach). */
export function sha256Fallback(text) {
  const bytes = new TextEncoder().encode(String(text ?? ""));
  const bitLen = bytes.length * 8;
  const paddedLen = Math.ceil((bytes.length + 9) / 64) * 64;
  const buf = new Uint8Array(paddedLen);
  buf.set(bytes);
  buf[bytes.length] = 0x80;
  const view = new DataView(buf.buffer);
  view.setUint32(paddedLen - 8, Math.floor(bitLen / 0x100000000), false);
  view.setUint32(paddedLen - 4, bitLen >>> 0, false);

  let h0 = 0x6a09e667;
  let h1 = 0xbb67ae85;
  let h2 = 0x3c6ef372;
  let h3 = 0xa54ff53a;
  let h4 = 0x510e527f;
  let h5 = 0x9b05688c;
  let h6 = 0x1f83d9ab;
  let h7 = 0x5be0cd19;
  const w = new Uint32Array(64);
  const rotr = (x, n) => (x >>> n) | (x << (32 - n));

  for (let i = 0; i < paddedLen; i += 64) {
    for (let j = 0; j < 16; j++) w[j] = view.getUint32(i + j * 4, false);
    for (let j = 16; j < 64; j++) {
      const s0 = rotr(w[j - 15], 7) ^ rotr(w[j - 15], 18) ^ (w[j - 15] >>> 3);
      const s1 = rotr(w[j - 2], 17) ^ rotr(w[j - 2], 19) ^ (w[j - 2] >>> 10);
      w[j] = (w[j - 16] + s0 + w[j - 7] + s1) >>> 0;
    }
    let a = h0;
    let b = h1;
    let c = h2;
    let d = h3;
    let e = h4;
    let f = h5;
    let g = h6;
    let h = h7;
    for (let j = 0; j < 64; j++) {
      const S1 = rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25);
      const ch = (e & f) ^ (~e & g);
      const t1 = (h + S1 + ch + SHA256_K[j] + w[j]) >>> 0;
      const S0 = rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22);
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const t2 = (S0 + maj) >>> 0;
      h = g;
      g = f;
      f = e;
      e = (d + t1) >>> 0;
      d = c;
      c = b;
      b = a;
      a = (t1 + t2) >>> 0;
    }
    h0 = (h0 + a) >>> 0;
    h1 = (h1 + b) >>> 0;
    h2 = (h2 + c) >>> 0;
    h3 = (h3 + d) >>> 0;
    h4 = (h4 + e) >>> 0;
    h5 = (h5 + f) >>> 0;
    h6 = (h6 + g) >>> 0;
    h7 = (h7 + h) >>> 0;
  }
  return [h0, h1, h2, h3, h4, h5, h6, h7]
    .map((n) => n.toString(16).padStart(8, "0"))
    .join("");
}

/** Generates a local four-word memorable passphrase using Web Crypto randomness. */
export function generatePassphrase(words = 4) {
  const buf = new Uint32Array(words + 1);
  crypto.getRandomValues(buf);
  const picked = [];
  for (let i = 0; i < words; i++) {
    picked.push(PASS_WORDS[buf[i] % PASS_WORDS.length]);
  }
  const num = String(10 + (buf[words] % 90));
  return `${picked.join("-")}-${num}`;
}
