import test from 'node:test';
import assert from 'node:assert/strict';
import { Pix } from '../public/js/pixels.js';
import { INK } from '../public/js/paints.js';
import { JOKES, REAL, TOPPINGS, strip } from '../public/js/ramen/toppings.js';

const NAMES = Object.keys(TOPPINGS);

/** One topping by itself on a clear sheet, and the box it takes there. */
function painted(name, alone) {
  const P = new Pix(80, 80);
  TOPPINGS[name].paint(P, 40, 40, alone);
  const on = [...P.d.keys()].filter((i) => P.d[i]);
  const [xs, ys] = [on.map((i) => i % 80), on.map((i) => Math.floor(i / 80))];
  return { P, left: Math.min(...xs) - 40, right: Math.max(...xs) - 40, top: Math.min(...ys) - 40, bottom: Math.max(...ys) - 40 };
}

test('there are twelve toppings worth having, and two that are not', () => {
  assert.equal(REAL.length, 12);
  assert.deepEqual([...REAL, ...JOKES].sort(), [...NAMES].sort());
  const looks = NAMES.map((name) => painted(name).P.d.join());
  assert.equal(new Set(looks).size, NAMES.length);
});

test('each is painted round its own middle, so that it lies in the bowl where it was put', () => {
  for (const name of NAMES) {
    const { left, right, top, bottom } = painted(name);
    assert.ok(left >= -20 && right <= 20 && top >= -20 && bottom <= 12, `${name} ${[left, right, top, bottom]}`);
    // The bowl is 78 dots to either side, and 20 up and down
    const [x, y] = TOPPINGS[name].at;
    assert.ok((x / 78) ** 2 + (y / 20) ** 2 < 1, name);
  }
});

test('each fits on its strip of paper, above its name', () => {
  for (const [wide, high] of [[28, 57], [30, 69], [23, 44], [28, 44]]) {
    for (const name of NAMES) {
      const [free, taken] = [false, true].map((on) => strip(wide, high, name, on));
      const paper = strip(wide, high, undefined, false);
      const changed = [...free.d.keys()].filter((i) => free.d[i] !== paper.d[i]);
      const [xs, ys] = [changed.map((i) => i % wide), changed.map((i) => Math.floor(i / wide))];
      assert.ok(Math.min(...xs) >= 1 && Math.max(...xs) < wide - 1, `${name} is cut off on ${wide} dots`);
      // Under the pin, and off the last 50 pixels, which its name is written over
      assert.ok(Math.min(...ys) >= 4 && Math.max(...ys) < high - 16, `${name} runs into its name on ${high} dots: ${Math.max(...ys)}`);
      // One that is taken gets a red edge
      assert.equal(taken.at(1, high >> 1), INK.T);
      assert.notEqual(free.at(1, high >> 1), INK.T);
    }
  }
});
