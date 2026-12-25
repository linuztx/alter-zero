// The four rockets of the benchmark, and what is under them (public/js/moon/rockets.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { jet, lens, rocket, slab, stand, tin } from '../public/js/moon/rockets.js';
import { INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';

const tall = (P) => {
  const rows = [...Array(P.h).keys()].filter((y) => P.d.subarray(y * P.w, (y + 1) * P.w).some(Boolean));
  return rows.length ? rows.at(-1) - rows[0] + 1 : 0;
};

test('a rocket is as tall as it is asked to be, whichever of the three it is', () => {
  for (const kind of [1, 2, 3]) {
    for (const h of [16, 39, 62, 88, 104]) {
      const { P, foot, mid } = rocket(kind, h, 9);
      assert.ok(Math.abs(tall(P) - h) <= 1, `${tall(P)} is not ${h}`);
      assert.equal(foot, h);
      assert.ok(Math.abs(mid - P.w / 2) <= 1);
    }
  }
  assert.equal(rocket(2, 74, 9), rocket(2, 74, 9), 'and painted once');
  assert.notEqual(rocket(2, 74, 9), rocket(2, 75, 9));
});

test('his is the tin can, in any size, and it says where its roof is', () => {
  for (const k of [0.38, 0.5, 0.75, 1]) {
    const { P, foot, roof, mid } = tin(k);
    assert.ok(roof < foot && roof > 0);
    assert.ok(Math.abs(mid - P.w / 2) <= 1);
    // The roof is wide enough to stand on, and an aerial is not
    assert.ok(P.d.subarray(roof * P.w, (roof + 1) * P.w).filter(Boolean).length >= 15 * k);
  }
  assert.ok(tin(1).foot > tin(0.5).foot);
});

test('a flame is just as long as what it stands for', () => {
  for (const long of [1, 7, 38, 74]) {
    const P = new Pix(26, 90);
    jet(P, 13, 2, 6, long, 900, 1);
    assert.equal(tall(P), long);
  }
  const P = new Pix(26, 90);
  jet(P, 13, 2, 6, 0, 900, 1);
  assert.equal(tall(P), 0);
});

test('his pad is yellow, and the others are white', () => {
  const P = new Pix(200, 60);
  slab(P, { x: 20, y: 30, w: 60, h: 20 }, true);
  slab(P, { x: 110, y: 30, w: 60, h: 20 }, false);
  const channel = (dot, i) => (dot >> (i * 8)) & 255;
  const [mine, theirs] = [P.at(50, 42), P.at(140, 42)];
  assert.ok(channel(mine, 0) - channel(mine, 2) > 80, 'yellow');
  assert.ok(channel(theirs, 0) - channel(theirs, 2) < 30, 'white');
});

test('every engine hangs over the middle of its pad, on a stand with two legs at each', () => {
  const pads = [0, 80, 160, 240].map((x) => ({ x: x + 6, w: 60, mid: x + 36 }));
  for (const small of [true, false]) {
    const P = new Pix(320, 90);
    stand(P, pads, 84, small);
    for (const { mid, x, w } of pads) {
      assert.ok(P.at(mid, small ? 11 : 13), 'an engine');
      assert.ok(P.at(x + 2, 50) && P.at(x + w - 3, 50), 'and two legs');
      assert.equal(P.at(mid, 40), 0, 'with room for a flame between them');
    }
  }
});

test('the magnifying glass has a tin can in it, and its handle points down to the right', () => {
  for (const r of [12, 17]) {
    const { P, x, y } = lens(r);
    assert.equal(P.at(x - r - 2, y), INK.K, 'a frame');
    const out = [...P.d.keys()].filter((i) => P.d[i]).map((i) => [(i % P.w) - x, Math.floor(i / P.w) - y]).filter(([i, j]) => Math.hypot(i, j) > r + 3);
    assert.ok(out.length > 40 && out.every(([i, j]) => i > 0 && j > 0), 'and a handle');
  }
});
