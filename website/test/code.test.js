import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { CELL, Creature, GONE, drop, eye, print, scatter } from '../public/js/dungeon/code.js';
import { ladybird, semicolon } from '../public/js/dungeon/ladybird.js';
import { Pix, ink } from '../public/js/pixels.js';

const open = () => {
  const page = browser('<html><body><canvas></canvas></body></html>');
  const canvas = page.find('canvas');
  return { page, canvas, g: canvas.getContext('2d') };
};
const [GREY, DARK] = [ink('#888888'), ink('#222222')];

/** Three characters across and two down, with one place empty. */
function small() {
  const it = new Creature(3, 2, 10, 20);
  it.put(0, 0, 'a', GREY, DARK);
  it.put(2, 0, 'c', GREY, DARK);
  it.put(1, 1, 'x', GREY, 0);
  return it;
}

test('a creature is printed a row at a time, with its places kept', () => {
  const { page, canvas, g } = open();
  print(g, small());
  assert.deepEqual([...page.words], ['a c', ' x ']);
  // The inks and the dark behind them are two small pictures, a dot to a character
  assert.equal(page.drawn(canvas) < 14, true, `${page.drawn(canvas)} marks`);
  assert.equal(g.globalCompositeOperation, 'source-over');
});

test('a creature that is cleared has nobody in it', () => {
  const it = small();
  it.clear();
  assert.equal(it.letters.join('').trim(), '');
  assert.ok(it.inks.d.every((dot) => dot === 0) && it.backs.d.every((dot) => dot === 0));
  assert.deepEqual(it.pieces(), []);
});

test('what turns to the torch is printed heavier than what turns away', () => {
  const weight = (normal) => {
    const it = new Creature(1, 1, 0, 0);
    it.shade(0, 0, normal, [200, 100, 100], [-300, 0], 0, { gloss: 0 });
    return (it.inks.d[0] & 255) + ((it.inks.d[0] >> 8) & 255);
  };
  assert.ok(weight([-1, 0, 0]) > weight([1, 0, 0]) * 1.5);
});

test('a piece waits for the blow, falls to the floor, bounces, and is gone in time', () => {
  const hit = [100, 100];
  const floor = 600;
  for (let i = 0; i < 60; i += 1) {
    const piece = { x: 40 + i * 9, y: 60 + (i % 20) * 15, own: (i % 7) / 7, other: (i % 11) / 11 };
    const still = drop(piece, 1, hit, floor);
    if (Math.hypot(piece.x - hit[0], piece.y - hit[1]) > 40) assert.deepEqual([still.x, still.y, still.fallen], [piece.x, piece.y, false]);
    let lowest = 0;
    for (let ms = 0; ms < GONE; ms += 20) {
      const { x, y, left } = drop(piece, ms, hit, floor);
      assert.ok([x, y, left].every(Number.isFinite) && left >= 0 && left <= 1);
      assert.ok(y <= floor + 0.01, `below the floor at ${ms}`);
      lowest = Math.max(lowest, y);
    }
    assert.ok(lowest > floor - 30, `it never got down: ${lowest}`);
    assert.equal(drop(piece, GONE, hit, floor).left, 0);
  }
});

test('a creature that comes apart keeps every one of its characters until they are gone', () => {
  const { page, canvas, g } = open();
  const pieces = small().pieces();
  assert.deepEqual(pieces.map(({ letter, x, y }) => [letter, x, y]), [['a', 10, 20], ['c', 10 + 2 * CELL.w, 20], ['x', 10 + CELL.w, 20 + CELL.h]]);
  scatter(g, pieces, 300, { hit: [10, 20], floor: 100 });
  assert.deepEqual([...page.words].sort(), ['a', 'c', 'x']);
  const before = page.drawn(canvas);
  scatter(g, pieces, GONE + 1, { hit: [10, 20], floor: 100 });
  assert.equal(page.drawn(canvas), before);
});

test('an eye that looks the same way twice is painted once', () => {
  const { page, g } = open();
  let made = 0;
  const create = page.document.createElement;
  page.document.createElement = (...what) => { made += 1; return create(...what); };
  for (let i = 0; i < 40; i += 1) eye(g, 50, 60, 6, 4, { x: Math.sin(i), y: 0 });
  assert.ok(made > 1 && made <= 5, `${made} pictures for one eye`);
  eye(g, 50, 60, 6, 4, { shut: true });
  eye(g, 50, 60, 6, 4, { shut: true });
  assert.ok(made <= 6);
});

test('the big bug stands on all of its legs, and comes in from the right without being cut off anywhere else', () => {
  const bug = new Creature(76, 37, 0, 52);
  for (const t of [0, 1200, 5000, 9100]) {
    const { eyes } = ladybird(bug, t, [150, 560]);
    const on = (i, j) => bug.letters[j * bug.cols + i] !== ' ';
    const full = bug.letters.filter((letter) => letter !== ' ').length;
    assert.ok(full > 1000 && full < 1900, `${full} characters at ${t}`);
    for (let j = 0; j < bug.rows; j += 1) assert.ok(!on(0, j), `cut off on the left at ${t}`);
    for (let i = 0; i < bug.cols; i += 1) assert.ok(!on(i, 0), `cut off at the top at ${t}`);
    // Four feet, each on the floor by itself
    const row = Array.from({ length: bug.cols }, (_, i) => (on(i, 36) ? '#' : ' ')).join('');
    assert.equal(row.split(/\s+/).filter(Boolean).length, 4, row);
    assert.equal(eyes.length, 3);
    for (const [x, y] of eyes) assert.ok(on(Math.round(x / CELL.w), Math.round((y - 52) / CELL.h)), 'an eye beside its head');
  }
});

test('one semicolon, on foot, stands where it is put', () => {
  for (const t of [0, 130, 700, 3400]) {
    const P = new Pix(40, 40);
    semicolon(P, 20, 30, t, { hop: 3 });
    const rows = [...P.d.keys()].filter((i) => P.d[i]).map((i) => Math.floor(i / 40));
    assert.ok(Math.min(...rows) >= 6 && Math.max(...rows) <= 32);
  }
});
