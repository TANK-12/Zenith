// A small QR code maker for the pairing address (ISO/IEC 18004): byte mode, versions 1 to 6,
// error correction M where the text fits (else L), all eight masks scored and the lowest
// penalty kept. Pure, no dependencies: qrMatrix gives the modules, qrSvg draws them.

// Per version: total codewords, then [error codewords per block, blocks] for L and M. At
// these versions every block of a level is the same size.
const VERSIONS = [
  null,
  { total: 26, L: [7, 1], M: [10, 1] },
  { total: 44, L: [10, 1], M: [16, 1] },
  { total: 70, L: [15, 1], M: [26, 1] },
  { total: 100, L: [20, 1], M: [18, 2] },
  { total: 134, L: [26, 1], M: [24, 2] },
  { total: 172, L: [18, 2], M: [16, 4] },
];
// The second alignment pattern centre for versions 2 to 6 (the first is always 6).
const ALIGN = [null, null, 18, 22, 26, 30, 34];
// Format bits for each error correction level.
const LEVEL_BITS = { L: 1, M: 0 };
export const MAX_VERSION = 6;

/** Multiplies in GF(256) over the QR polynomial 0x11d. */
function gfMul(x, y) {
  let z = 0;
  for (let i = 7; i >= 0; i--) {
    z = (z << 1) ^ ((z >>> 7) * 0x11d);
    z ^= ((y >>> i) & 1) * x;
  }
  return z & 0xff;
}

/** The Reed-Solomon generator of a degree, highest power left out (it is always 1). */
function rsDivisor(degree) {
  const out = new Array(degree).fill(0);
  out[degree - 1] = 1;
  let root = 1;
  for (let i = 0; i < degree; i++) {
    for (let j = 0; j < degree; j++) {
      out[j] = gfMul(out[j], root);
      if (j + 1 < degree) out[j] ^= out[j + 1];
    }
    root = gfMul(root, 0x02);
  }
  return out;
}

/** The error correction codewords of one block. */
export function rsRemainder(data, degree) {
  const divisor = rsDivisor(degree);
  const out = new Array(degree).fill(0);
  for (const b of data) {
    const factor = b ^ out.shift();
    out.push(0);
    divisor.forEach((c, i) => {
      out[i] ^= gfMul(c, factor);
    });
  }
  return out;
}

/** Data codewords a version holds at a level. */
function dataCodewords(version, level) {
  const v = VERSIONS[version];
  const [ec, blocks] = v[level];
  return v.total - ec * blocks;
}

/** The smallest version and level for `count` bytes: M first, then L. */
export function pickVersion(count) {
  const bits = 4 + 8 + 8 * count;
  for (const level of ["M", "L"]) {
    for (let v = 1; v <= MAX_VERSION; v++) {
      if (dataCodewords(v, level) * 8 >= bits) return { version: v, level };
    }
  }
  throw new Error(
    `Text of ${count} bytes is too long for a QR code here (134 at most)`,
  );
}

/** The data codewords: mode, count, bytes, terminator, then the 0xEC 0x11 pad. */
function encodeData(bytes, version, level) {
  const capacity = dataCodewords(version, level) * 8;
  const bits = [];
  const push = (value, length) => {
    for (let i = length - 1; i >= 0; i--) bits.push((value >>> i) & 1);
  };
  push(0b0100, 4);
  push(bytes.length, 8);
  for (const b of bytes) push(b, 8);
  push(0, Math.min(4, capacity - bits.length));
  push(0, (8 - (bits.length % 8)) % 8);
  for (let pad = 0xec; bits.length < capacity; pad ^= 0xec ^ 0x11) {
    push(pad, 8);
  }
  const out = [];
  for (let i = 0; i < bits.length; i += 8) {
    out.push(bits.slice(i, i + 8).reduce((a, b) => (a << 1) | b, 0));
  }
  return out;
}

/** Splits the data into blocks, adds each block's error codewords, interleaves them. */
function withErrorCorrection(data, version, level) {
  const [ec, count] = VERSIONS[version][level];
  const size = data.length / count;
  const blocks = [];
  for (let i = 0; i < count; i++) {
    const part = data.slice(i * size, (i + 1) * size);
    blocks.push({ data: part, ec: rsRemainder(part, ec) });
  }
  const out = [];
  for (let i = 0; i < size; i++) for (const b of blocks) out.push(b.data[i]);
  for (let i = 0; i < ec; i++) for (const b of blocks) out.push(b.ec[i]);
  return out;
}

/** The 15 format bits: level and mask, BCH(15,5) with 0x537, masked by 0x5412. */
export function formatBits(level, mask) {
  const data = (LEVEL_BITS[level] << 3) | mask;
  let rem = data;
  for (let i = 0; i < 10; i++) rem = (rem << 1) ^ ((rem >>> 9) * 0x537);
  return ((data << 10) | (rem & 0x3ff)) ^ 0x5412;
}

const MASKS = [
  (x, y) => (x + y) % 2 === 0,
  (_x, y) => y % 2 === 0,
  (x) => x % 3 === 0,
  (x, y) => (x + y) % 3 === 0,
  (x, y) => (Math.floor(x / 3) + Math.floor(y / 2)) % 2 === 0,
  (x, y) => ((x * y) % 2) + ((x * y) % 3) === 0,
  (x, y) => (((x * y) % 2) + ((x * y) % 3)) % 2 === 0,
  (x, y) => (((x + y) % 2) + ((x * y) % 3)) % 2 === 0,
];

/** The function patterns of a version: modules[y][x] and which of them are fixed. */
function baseGrid(version) {
  const size = 17 + 4 * version;
  const dark = Array.from({ length: size }, () => new Array(size).fill(false));
  const fixed = Array.from({ length: size }, () => new Array(size).fill(false));
  const set = (x, y, on) => {
    dark[y][x] = on;
    fixed[y][x] = true;
  };
  for (let i = 0; i < size; i++) {
    set(6, i, i % 2 === 0);
    set(i, 6, i % 2 === 0);
  }
  // Finders with their separators: rings at distance 2 and 4 from the centre are light.
  for (const [cx, cy] of [[3, 3], [size - 4, 3], [3, size - 4]]) {
    for (let dy = -4; dy <= 4; dy++) {
      for (let dx = -4; dx <= 4; dx++) {
        const x = cx + dx;
        const y = cy + dy;
        if (x < 0 || y < 0 || x >= size || y >= size) continue;
        const d = Math.max(Math.abs(dx), Math.abs(dy));
        set(x, y, d !== 2 && d !== 4);
      }
    }
  }
  // Versions 2 to 6 have one alignment pattern; the others would sit on the finders.
  if (ALIGN[version]) {
    const c = ALIGN[version];
    for (let dy = -2; dy <= 2; dy++) {
      for (let dx = -2; dx <= 2; dx++) {
        set(c + dx, c + dy, Math.max(Math.abs(dx), Math.abs(dy)) !== 1);
      }
    }
  }
  drawFormat(dark, fixed, 0);
  return { size, dark, fixed };
}

/** Both copies of the format bits, and the dark module at (8, 4V + 9). */
function drawFormat(dark, fixed, bits) {
  const size = dark.length;
  const bit = (i) => ((bits >>> i) & 1) === 1;
  const set = (x, y, on) => {
    dark[y][x] = on;
    fixed[y][x] = true;
  };
  for (let i = 0; i <= 5; i++) set(8, i, bit(i));
  set(8, 7, bit(6));
  set(8, 8, bit(7));
  set(7, 8, bit(8));
  for (let i = 9; i < 15; i++) set(14 - i, 8, bit(i));
  for (let i = 0; i < 8; i++) set(size - 1 - i, 8, bit(i));
  for (let i = 8; i < 15; i++) set(8, size - 15 + i, bit(i));
  set(8, size - 8, true);
}

/** The codewords in the two-column zigzag, right to left, skipping the timing column. */
function placeData(dark, fixed, codewords) {
  const size = dark.length;
  let i = 0;
  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    const upward = ((right + 1) & 2) === 0;
    for (let vert = 0; vert < size; vert++) {
      const y = upward ? size - 1 - vert : vert;
      for (let j = 0; j < 2; j++) {
        const x = right - j;
        if (fixed[y][x]) continue;
        if (i < codewords.length * 8) {
          dark[y][x] = ((codewords[i >>> 3] >>> (7 - (i & 7))) & 1) === 1;
          i++;
        }
      }
    }
  }
}

/** The penalty of a finished symbol (the four rules of the standard). */
export function penalty(dark) {
  const size = dark.length;
  let score = 0;
  const lines = [];
  for (let y = 0; y < size; y++) lines.push(dark[y]);
  for (let x = 0; x < size; x++) lines.push(dark.map((row) => row[x]));
  const finderA = [1, 0, 1, 1, 1, 0, 1, 0, 0, 0, 0];
  const finderB = [0, 0, 0, 0, 1, 0, 1, 1, 1, 0, 1];
  for (const line of lines) {
    let run = 1;
    for (let i = 1; i <= size; i++) {
      if (i < size && line[i] === line[i - 1]) run++;
      else {
        if (run >= 5) score += 3 + run - 5;
        run = 1;
      }
    }
    for (let i = 0; i + 11 <= size; i++) {
      for (const p of [finderA, finderB]) {
        if (p.every((v, k) => (line[i + k] ? 1 : 0) === v)) score += 40;
      }
    }
  }
  let count = 0;
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      if (dark[y][x]) count++;
      if (
        x + 1 < size && y + 1 < size && dark[y][x] === dark[y][x + 1] &&
        dark[y][x] === dark[y + 1][x] && dark[y][x] === dark[y + 1][x + 1]
      ) score += 3;
    }
  }
  const total = size * size;
  // Rule 4 (ISO/IEC 18004): 10 points for each whole 5% the dark share is away from 50%.
  score += Math.floor(Math.abs(count * 20 - total * 10) / total) * 10;
  return score;
}

/**
 * The QR modules for `text` (UTF-8, byte mode) as rows of booleans, true for dark: 21 + 4(v
 * - 1) square. `mask` forces one of the eight masks; by default the lowest penalty wins.
 * Returns {matrix, version, level, mask} from qrCode; qrMatrix gives the matrix alone.
 */
export function qrCode(text, { mask: forced = null } = {}) {
  const bytes = [...new TextEncoder().encode(String(text))];
  const { version, level } = pickVersion(bytes.length);
  const codewords = withErrorCorrection(
    encodeData(bytes, version, level),
    version,
    level,
  );
  const base = baseGrid(version);
  placeData(base.dark, base.fixed, codewords);
  let best = null;
  const masks = forced === null ? [0, 1, 2, 3, 4, 5, 6, 7] : [forced];
  for (const m of masks) {
    const dark = base.dark.map((row, y) =>
      row.map((on, x) => (base.fixed[y][x] ? on : on !== MASKS[m](x, y)))
    );
    drawFormat(dark, base.fixed, formatBits(level, m));
    const score = penalty(dark);
    if (!best || score < best.score) best = { matrix: dark, mask: m, score };
  }
  return { matrix: best.matrix, version, level, mask: best.mask };
}

export function qrMatrix(text) {
  return qrCode(text).matrix;
}

/**
 * An <svg> string of the code: dark #141923 modules on white with the standard 4-module
 * quiet zone, drawn the same in light and dark mode so phone cameras read it either way.
 */
export function qrSvg(text, { size = 160, label = "QR code" } = {}) {
  const matrix = qrMatrix(text);
  const n = matrix.length + 8;
  let d = "";
  matrix.forEach((row, y) => {
    for (let x = 0; x < row.length; x++) {
      if (!row[x]) continue;
      let run = 1;
      while (row[x + run]) run++;
      d += `M${x + 4} ${y + 4}h${run}v1h-${run}z`;
      x += run - 1;
    }
  });
  const safe = String(label).replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);
  return `<svg xmlns="http://www.w3.org/2000/svg" class="zs-qr-svg" width="${size}" height="${size}" ` +
    `viewBox="0 0 ${n} ${n}" shape-rendering="crispEdges" role="img" aria-label="${safe}">` +
    `<rect width="${n}" height="${n}" fill="#ffffff"/><path fill="#141923" d="${d}"/></svg>`;
}
