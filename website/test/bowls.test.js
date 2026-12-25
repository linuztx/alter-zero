import test from 'node:test';
import assert from 'node:assert/strict';
import { bowl, dish } from '../public/js/ramen/bowls.js';
import { INK } from '../public/js/paints.js';
import { Pix, ink } from '../public/js/pixels.js';

const column = (P, x) => [...Array(P.h).keys()].map((y) => P.at(x, y));

test('a small bowl is fourteen dots across, and only a full one has something in it', () => {
  const [full, empty] = [{}, { empty: true }].map((options) => {
    const P = new Pix(20, 12);
    dish(P, 3, 2, options);
    return P;
  });
  for (const P of [full, empty]) {
    const across = [...Array(20).keys()].filter((x) => column(P, x).some(Boolean));
    assert.deepEqual([across[0], across.at(-1)], [3, 16]);
  }
  assert.ok([2, 3].some((y) => full.at(8, y)));
  assert.ok([2, 3].every((y) => !empty.at(8, y)));
});

test('a big bowl is round, stands on its foot, and is filled to just under its lip', () => {
  const SOUP = ink('#d08040');
  const P = new Pix(140, 110);
  bowl(P, 70, 30, 60, { fill: () => SOUP });
  const across = [...Array(140).keys()].filter((x) => column(P, x).some(Boolean));
  assert.deepEqual([across[0], across.at(-1)], [9, 131]);
  // The same on both sides, but for the light
  for (let x = 0; x < 60; x += 5) assert.ok(Math.abs(column(P, 70 - x).filter(Boolean).length - column(P, 70 + x).filter(Boolean).length) <= 2, String(x));
  const soup = [...P.d.keys()].filter((i) => P.d[i] === SOUP).map((i) => [i % 140, Math.floor(i / 140)]);
  assert.ok(soup.length > 2000);
  for (const [x, y] of soup) assert.ok(((x - 70) / 60) ** 2 + ((y - 31) / 15.6) ** 2 < 1, `${x}, ${y} is spilt`);
  const foot = column(P, 70).lastIndexOf(INK.K);
  assert.ok(foot > 70 && foot < 109, String(foot));
});
