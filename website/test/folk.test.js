import test from 'node:test';
import assert from 'node:assert/strict';
import { brolly, cat, cook, curled, guest, lantern, portrait, raccoon } from '../public/js/ramen/folk.js';
import { CREST } from '../public/js/mascots.js';
import { INK, TINT } from '../public/js/paints.js';
import { Pix, ink } from '../public/js/pixels.js';
import { luminance, surrounds } from '../testkit/crest.js';

/** What a painter puts on a clear sheet, or on one that is all `ground`. */
function painted(w, h, paint, ground = 0) {
  const P = new Pix(w, h);
  if (ground) P.rect(0, 0, w, h, ground);
  paint(P);
  return P;
}
const box = (P, own = Boolean) => {
  const on = [...P.d.keys()].filter((i) => own(P.d[i]));
  const [xs, ys] = [on.map((i) => i % P.w), on.map((i) => Math.floor(i / P.w))];
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
};
const PLANK = ink('#d08a50');

test('the cook has a dark line all the way round him, whatever he does and however big he is', () => {
  for (const u of [1, 2, 3]) {
    for (const [name, art] of Object.entries(CREST)) {
      const P = painted(80, 60, (Q) => cook(Q, 8, 8, u, art), PLANK);
      const dark = surrounds({ data: P.d, width: P.w }, { band: true });
      assert.ok(dark > 0.85, `${name} at ${u}: ${dark}`);
    }
  }
});

test('his band is white with a red dot, and it covers neither his eyes nor his feet', () => {
  for (const u of [1, 2, 3]) {
    const [bare, dressed] = [(Q) => Q.mascot(CREST.rest, 8, 8, u, TINT.crest, ink('#0b1a22')), (Q) => cook(Q, 8, 8, u)].map((paint) => painted(80, 60, paint));
    const changed = [...bare.d.keys()].filter((i) => bare.d[i] !== dressed.d[i]);
    const rows = changed.map((i) => Math.floor(i / 80) - 8);
    assert.ok(changed.length > 15 && Math.min(...rows) >= Math.floor(1.5 * u) && Math.max(...rows) < 4 * u, `${u}: ${Math.min(...rows)} to ${Math.max(...rows)}`);
    assert.ok(changed.some((i) => dressed.d[i] === INK.t) && changed.some((i) => dressed.d[i] === INK.W), String(u));
  }
});

test('every guest can be seen from the back of the queue, in their own colour', () => {
  for (const who of ['bloom', 'sprout', 'twin', 'skiter', 'gem']) {
    const P = painted(30, 20, (Q) => guest(Q, who, 4, 4));
    assert.ok(P.d.filter((dot) => dot === TINT[who]).length > 60, who);
    const [left, top, right, bottom] = box(P);
    assert.ok(right - left < 22 && bottom - top < 15, who);
  }
});

test('an umbrella is rounder than it is high, and its stick is in the middle', () => {
  for (const [half, tall] of [[11, 7], [15, 9]]) {
    const P = painted(50, 50, (Q) => brolly(Q, 24, 6, INK.t, INK.r, half, tall));
    const [left, top, right, bottom] = box(P);
    assert.deepEqual([left, right, top], [24 - half, 24 + half, 4]);
    assert.ok(bottom > 6 + tall + half);
    assert.ok(P.at(24, bottom) && !P.at(23, bottom) && !P.at(25, bottom));
  }
});

test('a paper lantern lights the wood behind it', () => {
  const P = painted(80, 80, (Q) => lantern(Q, 40, 40), INK.N);
  assert.ok(luminance(P.at(40, 41)) > 0.3);
  assert.ok(luminance(P.at(40, 52)) > luminance(INK.N) && P.at(2, 2) === INK.N);
});

test('the raccoon and the cat are the same from both sides, awake, asleep and rolled up', () => {
  const [one, other] = [false, true].map((flipped) => painted(60, 40, (P) => raccoon(P, 20, 4, { flipped })));
  // Its tail is on the other side
  assert.ok(box(one)[2] > 40 && box(other)[0] < 18);
  const [open, shut] = [false, true].map((asleep) => painted(60, 40, (P) => raccoon(P, 20, 4, { asleep })));
  const changed = [...open.d.keys()].filter((i) => open.d[i] !== shut.d[i]).map((i) => Math.floor(i / 60));
  assert.ok(changed.length && changed.every((y) => y === 10), String(changed));
  const [left, , right, bottom] = box(painted(80, 40, (P) => curled(P, 10, 30)));
  assert.ok(left >= 9 && right < 60 && bottom <= 30);
  const [awake, dozing] = [false, true].map((asleep) => painted(30, 20, (P) => cat(P, 4, 4, { asleep })));
  const yellow = (P) => P.d.filter((dot) => dot === INK.y).length;
  assert.ok(yellow(awake) > 0 && yellow(dozing) === 0);
});

test('the cat can be drawn twice as big, and looking the other way', () => {
  const small = painted(40, 24, (Q) => cat(Q, 2, 2));
  const big = painted(40, 24, (Q) => cat(Q, 2, 2, { u: 2 }));
  const turned = painted(40, 24, (Q) => cat(Q, 2, 2, { flipped: true }));
  for (let y = 0; y < 10; y += 1) {
    for (let x = 0; x < 16; x += 1) {
      const dot = small.at(2 + x, 2 + y);
      for (const [dx, dy] of [[0, 0], [1, 0], [0, 1], [1, 1]]) assert.equal(big.at(2 + x * 2 + dx, 2 + y * 2 + dy), dot);
      assert.equal(turned.at(2 + 15 - x, 2 + y), dot);
    }
  }
});

test('asleep, the cat has no yellow in its eyes, and its shape stays the same', () => {
  const [awake, asleep] = [false, true].map((tired) => painted(24, 16, (Q) => cat(Q, 2, 2, { asleep: tired })));
  assert.ok(awake.d.includes(INK.y) && !asleep.d.includes(INK.y));
  assert.deepEqual([...asleep.d].map(Boolean), [...awake.d].map(Boolean));
});

test('Crest stands beside his name in a picture that just fits him, outline and all', () => {
  const P = portrait();
  assert.deepEqual([P.w, P.h], [20, 14]);
  assert.equal(surrounds({ data: P.d, width: P.w }), 1);
  const edge = [...P.d.keys()].filter((i) => P.d[i] && (i % 20 === 0 || i % 20 === 19 || i < 20 || i >= 260));
  assert.ok(edge.length > 0, 'he could be bigger');
  assert.ok(edge.every((i) => luminance(P.d[i]) < 0.05), 'he is cut off');
});
