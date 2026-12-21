import assert from "node:assert/strict";
import test from "node:test";
import { createSeededRng, slide2048Row, stepSnake } from "../src/arcade.js";

test("createSeededRng produces repeatable sequences in [0, 1)", () => {
  const a = createSeededRng(20261221);
  const b = createSeededRng(20261221);
  const c = createSeededRng(20261222);
  const seqA = Array.from({ length: 8 }, () => a());
  const seqB = Array.from({ length: 8 }, () => b());
  const seqC = Array.from({ length: 8 }, () => c());
  assert.deepEqual(seqA, seqB);
  assert.notDeepEqual(seqA, seqC);
  assert.ok(seqA.every((n) => n >= 0 && n < 1));
});

test("slide2048Row merges each pair at most once per slide", () => {
  const r1 = slide2048Row([2, 2, 2, 2]);
  assert.deepEqual(r1.row, [4, 4, 0, 0]);
  assert.equal(r1.gained, 8);
  assert.equal(r1.moved, true);

  const r2 = slide2048Row([4, 0, 0, 0]);
  assert.equal(r2.moved, false);
});

test("stepSnake grows on food and detects wall collisions", () => {
  const start = [
    { x: 2, y: 2 },
    { x: 1, y: 2 },
  ];
  const ate = stepSnake(start, { x: 1, y: 0 }, { x: 3, y: 2 }, 8);
  assert.equal(ate.dead, false);
  assert.equal(ate.ate, true);
  assert.equal(ate.snake.length, 3);

  const wall = stepSnake([{ x: 0, y: 0 }], { x: -1, y: 0 }, { x: 5, y: 5 }, 8);
  assert.equal(wall.dead, true);
});
