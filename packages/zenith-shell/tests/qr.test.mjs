import assert from "node:assert/strict";
import { test } from "node:test";
import {
  formatBits,
  pickVersion,
  qrCode,
  qrMatrix,
  qrSvg,
  rsRemainder,
} from "../src/logic/qr.js";
import {
  dayText,
  deviceMeta,
  expiryText,
  groupCode,
  pairUrl,
  seenText,
} from "../src/logic/reach.js";

const PAIR = "http://192.168.1.42:47861/pair?code=482917";

/** True when the 7x7 block at (x, y) is a finder: dark ring, light ring, dark 3x3 core. */
function isFinder(m, x0, y0) {
  for (let dy = 0; dy < 7; dy++) {
    for (let dx = 0; dx < 7; dx++) {
      const d = Math.max(Math.abs(dx - 3), Math.abs(dy - 3));
      if (m[y0 + dy][x0 + dx] !== (d !== 2)) return false;
    }
  }
  return true;
}

test("the version grows with the text and the matrix is 21 + 4(v - 1) square", () => {
  for (let len = 10; len <= 90; len += 8) {
    const text = PAIR.padEnd(len, "x").slice(0, len);
    const { matrix, version } = qrCode(text);
    assert.equal(matrix.length, 21 + 4 * (version - 1), `length ${len}`);
    for (const row of matrix) assert.equal(row.length, matrix.length);
  }
  assert.deepEqual(pickVersion(14), { version: 1, level: "M" });
  assert.deepEqual(pickVersion(15), { version: 2, level: "M" });
  assert.deepEqual(pickVersion(42), { version: 3, level: "M" });
  assert.deepEqual(pickVersion(106), { version: 6, level: "M" });
  assert.deepEqual(pickVersion(107), { version: 6, level: "L" });
  assert.throws(() => pickVersion(135), /too long/);
});

test("the three finders sit in their corners with light separators", () => {
  for (const text of ["0123456789", PAIR, "p".repeat(90)]) {
    const m = qrMatrix(text);
    const n = m.length;
    assert.ok(isFinder(m, 0, 0), "top left");
    assert.ok(isFinder(m, n - 7, 0), "top right");
    assert.ok(isFinder(m, 0, n - 7), "bottom left");
    for (let i = 0; i < 8; i++) {
      assert.equal(m[7][i], false, "separator under the top left finder");
      assert.equal(m[i][n - 8], false, "separator beside the top right finder");
      assert.equal(m[n - 8][i], false, "separator over the bottom left finder");
    }
    assert.equal(m[n - 8][8], true, "the dark module at (8, 4V + 9)");
  }
});

test("the timing patterns alternate between the finders", () => {
  const m = qrMatrix(PAIR);
  for (let i = 8; i < m.length - 8; i++) {
    assert.equal(m[6][i], i % 2 === 0, `row 6, column ${i}`);
    assert.equal(m[i][6], i % 2 === 0, `column 6, row ${i}`);
  }
});

test("versions 2 and up carry the alignment pattern at the standard centre", () => {
  const { matrix: m, version } = qrCode(PAIR);
  const c = [null, null, 18, 22, 26, 30, 34][version];
  assert.ok(version >= 2);
  assert.equal(m[c][c], true);
  for (const [dx, dy] of [[-1, -1], [1, 0], [0, 1], [1, 1]]) {
    assert.equal(m[c + dy][c + dx], false);
  }
  assert.equal(m[c - 2][c - 2], true);
});

test("the same text gives the same code; the format bits carry level and mask", () => {
  assert.deepEqual(qrMatrix(PAIR), qrMatrix(PAIR));
  assert.equal(qrSvg(PAIR), qrSvg(PAIR));
  // Level M, mask 0 is the standard's worked value 101010000010010.
  assert.equal(formatBits("M", 0), 0b101010000010010);
  assert.equal(formatBits("L", 4), 0b110011000101111);
  const { matrix, level, mask } = qrCode(PAIR);
  const bits = formatBits(level, mask);
  const n = matrix.length;
  for (let i = 0; i < 8; i++) {
    assert.equal(matrix[8][n - 1 - i], ((bits >>> i) & 1) === 1);
  }
});

test("Reed-Solomon matches the standard's 1-M example", () => {
  const data = [
    32,
    91,
    11,
    120,
    209,
    114,
    220,
    77,
    67,
    64,
    236,
    17,
    236,
    17,
    236,
    17,
  ];
  assert.deepEqual(
    rsRemainder(data, 10),
    [196, 35, 39, 119, 235, 215, 231, 226, 93, 23],
  );
});

test("the svg has a white 4-module quiet zone and crisp dark modules", () => {
  for (const len of [10, 44, 62, 90]) {
    const text = PAIR.padEnd(len, "0").slice(0, len);
    const n = qrMatrix(text).length + 8;
    const svg = qrSvg(text, { size: 160 });
    assert.match(svg, /^<svg [^>]*width="160" height="160"/);
    assert.ok(svg.includes(`viewBox="0 0 ${n} ${n}"`));
    assert.ok(svg.includes('shape-rendering="crispEdges"'));
    assert.ok(
      svg.includes(`<rect width="${n}" height="${n}" fill="#ffffff"/>`),
    );
    assert.ok(svg.includes('<path fill="#141923" d="M4 4h7v1h-7z'));
    assert.ok(svg.endsWith("</svg>"));
  }
  assert.ok(
    qrSvg("a", { label: 'say "hi" <now>' }).includes(
      'aria-label="say &#34;hi&#34; &#60;now&#62;"',
    ),
  );
});

test("the dialog's words: code groups, countdown, paired and seen", () => {
  assert.equal(groupCode("482917"), "482 917");
  assert.equal(groupCode(482917), "482 917");
  assert.equal(expiryText(270), "Expires in 4 min 30 s");
  assert.equal(expiryText(300), "Expires in 5 min");
  assert.equal(expiryText(9.2), "Expires in 10 s");
  assert.equal(expiryText(0), "Code expired.");
  assert.equal(expiryText(-3), "Code expired.");
  const now = Date.UTC(2026, 10, 25, 12, 0, 0);
  assert.equal(seenText(now - 20_000, now), "just now");
  assert.equal(seenText(now - 4 * 60_000, now), "4 min ago");
  assert.equal(seenText(now - 3 * 3_600_000, now), "3 h ago");
  assert.equal(dayText(Date.UTC(2026, 10, 24, 12), now), "24 Nov");
  assert.equal(dayText(Date.UTC(2025, 0, 3, 12), now), "3 Jan 2025");
  assert.equal(
    deviceMeta({
      pairedAt: Date.UTC(2026, 10, 24, 12),
      lastSeen: now - 240_000,
    }, now),
    "Paired 24 Nov · Last seen 4 min ago",
  );
  assert.equal(
    pairUrl("http://192.168.1.42:47861/", "482917"),
    "http://192.168.1.42:47861/pair?code=482917",
  );
});
