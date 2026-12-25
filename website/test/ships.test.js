import test from 'node:test';
import assert from 'node:assert/strict';
import { SIGNS, giant, progress, sign } from '../public/js/moon/giant.js';
import { bootprint, flag, lander } from '../public/js/moon/lander.js';
import { DUST, INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';

function painted(w, h, paint) {
  const P = new Pix(w, h);
  return { P, back: paint(P) };
}
const box = (P) => {
  const on = [...P.d.keys()].filter((i) => P.d[i]);
  const [xs, ys] = [on.map((i) => i % P.w), on.map((i) => Math.floor(i / P.w))];
  return { left: Math.min(...xs), top: Math.min(...ys), right: Math.max(...xs), bottom: Math.max(...ys) };
};

test('the tin can stands on the ground with its door, window and lamp where it says they are', () => {
  for (const k of [1, 1.4]) {
    const { P, back: { lamp, door, window } } = painted(120, 90, (Q) => lander(Q, 50, 80, k, { shadow: false }));
    const { left, top, right, bottom } = box(P);
    assert.ok(Math.abs(bottom - 80) <= 3 * k, `${bottom}`);
    assert.ok(right - left < 56 * k && bottom - top < 56 * k);
    assert.equal(P.at(...lamp), INK.t);
    assert.equal(lamp[1], top);
    const [wx, wy, wr] = window;
    assert.ok(wx < 50 && door[0] > 50 && wr > 3);
    assert.ok([INK.U, INK.u, INK.c, INK.w].includes(P.at(Math.round(wx), Math.round(wy))));
  }
  // Its lamp blinks, so whoever draws it can leave that out
  const { P, back: { lamp } } = painted(120, 90, (Q) => lander(Q, 50, 80, 1, { shadow: false, lamp: false }));
  assert.equal(P.at(...lamp), 0);
});

test('nothing moves the flag but somebody landing beside it', () => {
  const at = (shake) => painted(60, 60, (P) => flag(P, 20, 50, shake)).P;
  assert.deepEqual(at(0).d, at(0).d);
  const [calm, shaken] = [at(0), at(1)];
  assert.notDeepEqual(shaken.d, calm.d);
  // Its pole and the rod that holds it open stay where they are
  for (let y = 0; y < 60; y += 1) for (let x = 0; x < 21; x += 1) assert.equal(shaken.at(x, y), calm.at(x, y), `${x}, ${y}`);
  assert.ok(calm.d.filter((dot) => dot === INK.W).length > 60, 'with a face on it');
});

test('a boot leaves its ribs in the dust, pointing where it went', () => {
  const [right, left] = [1, -1].map((way) => painted(10, 5, (P) => bootprint(P, 0, 0, way)).P);
  assert.ok(right.d.every((dot) => !dot || DUST.includes(dot)));
  for (let y = 0; y < 5; y += 1) for (let x = 0; x < 10; x += 1) assert.equal(left.at(9 - x, y), right.at(x, y));
  assert.notDeepEqual(left.d, right.d);
});

test('the other rocket does not fit in the picture, or ends in a red nose', () => {
  const { P: whole, back } = painted(110, 160, (Q) => giant(Q, 30, 150, 62));
  assert.ok(whole.at(60, 0), 'it goes on past the top');
  const [x, y, w, h] = back.screen;
  assert.ok(x > 30 && x + w < 92 && h > 20);
  assert.ok(back.ports.length >= 2 && back.ports.every(([, py]) => py < y));
  const { P: short, back: { ports } } = painted(110, 160, (Q) => giant(Q, 30, 150, 46, 20));
  assert.equal(short.at(53, 20), 0);
  assert.ok(short.at(53, 22));
  assert.ok(ports.every(([, py]) => py > 20 + 20), 'no window in its nose');
});

test('it never finishes loading: it gets to the last block and thinks of something else', () => {
  const said = new Set();
  let full = 0;
  let before;
  for (let t = 0; t < 520 * 44 * SIGNS.length * 2; t += 520) {
    const { lit, of, says } = progress(t + 1);
    assert.ok(lit <= of, `${lit} of ${of}`);
    full = lit === of ? full + 1 : 0;
    assert.ok(full < 2, 'the last block is never lit for two beats together');
    if (says !== before) assert.ok(lit <= 1, `${says} starts over`);
    before = says;
    said.add(says);
  }
  assert.deepEqual([...said], SIGNS);
  // Where nothing moves, it is well on its way and no further
  const still = progress(4000, true);
  assert.deepEqual([still.says, still.lit < still.of], [SIGNS[0], true]);
});

test('its sign is painted inside its screen', () => {
  const screen = [10, 8, 48, 27];
  const { P } = painted(70, 44, (Q) => sign(Q, screen, 3000));
  const { left, top, right, bottom } = box(P);
  assert.ok(left >= 10 && top >= 8 && right < 58 && bottom < 35, [left, top, right, bottom].join());
});
