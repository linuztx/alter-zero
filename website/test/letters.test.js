import test from 'node:test';
import assert from 'node:assert/strict';
import { CAPITALS, caps, capsWide, centred } from '../public/js/moon/letters.js';
import { Pix } from '../public/js/pixels.js';

/** The box of what is on a sheet: left, top, right, bottom. */
const box = (P) => {
  const on = [...P.d.keys()].filter((i) => P.d[i]);
  const [xs, ys] = [on.map((i) => i % P.w), on.map((i) => Math.floor(i / P.w))];
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
};

test('every little capital is three dots wide and five tall, and no two look alike', () => {
  const looks = new Set();
  for (const [letter, rows] of Object.entries(CAPITALS)) {
    assert.match(rows, /^[0-7]{5}$/, letter);
    looks.add(rows);
  }
  // But for the nought, which is an O here as on most crates
  assert.equal(CAPITALS[0], CAPITALS.O);
  assert.equal(looks.size, Object.keys(CAPITALS).length - 1);
  for (const letter of 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789') assert.ok(CAPITALS[letter], letter);
});

test('a label is as wide as it says it is, at any size', () => {
  for (const text of ['NO GO', '384,400', 'M?']) {
    for (const u of [1, 2, 3]) {
      const P = new Pix(120, 24);
      caps(P, text, 3, 4, 9, u);
      const [left, top, right, bottom] = box(P);
      assert.deepEqual([left, top], [3, 4], text);
      assert.ok(bottom <= 4 + 5 * u, text);
      assert.equal(right - left + 1, capsWide(text, u), text);
    }
  }
  assert.throws(() => caps(new Pix(9, 9), 'é', 0, 0, 1), /no little capital "É"/);
});

test('small letters are painted as capitals, since there are no others', () => {
  const [small, big] = ['go', 'GO'].map((text) => {
    const P = new Pix(12, 7);
    caps(P, text, 1, 1, 5);
    return P;
  });
  assert.deepEqual(small.d, big.d);
});

test('a label can stand in the middle of a screen', () => {
  for (const [text, x, wide] of [['GO', 10, 22], ['NO SIGNAL', 0, 60]]) {
    const P = new Pix(80, 9);
    centred(P, text, x, wide, 2, 3);
    const [left, , right] = box(P);
    assert.ok(Math.abs(left - x - (x + wide - 1 - right)) <= 1, `${text}: ${left - x} dots before it and ${x + wide - 1 - right} after`);
  }
});
