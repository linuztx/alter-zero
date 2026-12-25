import test from 'node:test';
import assert from 'node:assert/strict';
import { over, wear } from '../public/js/moon/suits.js';
import { CAST, CREST } from '../public/js/mascots.js';
import { DUST, TINT } from '../public/js/paints.js';
import { Pix, ink } from '../public/js/pixels.js';
import { surrounds } from '../testkit/crest.js';

/** What a painter puts on a clear sheet, or on one that is all `ground`. */
function painted(w, h, paint, ground = 0) {
  const P = new Pix(w, h);
  if (ground) P.rect(0, 0, w, h, ground);
  paint(P);
  return P;
}
const box = (P) => {
  const on = [...P.d.keys()].filter((i) => P.d[i]);
  const [xs, ys] = [on.map((i) => i % P.w), on.map((i) => Math.floor(i / P.w))];
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
};

test('Crest stands out in his suit on the brightest dust there is, whatever he does', () => {
  for (const u of [1, 2]) {
    for (const [name, art] of Object.entries(CREST)) {
      const P = painted(90, 60, (Q) => wear(Q, 'crest', art, 45, 50, u), DUST[0]);
      const dark = surrounds({ data: P.d, width: P.w });
      assert.ok(dark > 0.85, `${name} at ${u}: ${dark}`);
    }
  }
});

test('everybody fits in their own suit, in their own colour', () => {
  for (const who of ['bloom', 'sprout', 'twin', 'skiter', 'gem']) {
    const P = painted(40, 30, (Q) => wear(Q, who, CAST[who], 20, 24, 1));
    assert.ok(P.d.filter((dot) => dot === TINT[who]).length > 60, who);
    const [left, top, right, bottom] = box(P);
    assert.ok(right - left < 28 && bottom - top < 20, who);
    // They are in the middle of it, and it touches the ground
    assert.ok(Math.abs((left + right) / 2 - 20) <= 1, `${who}: ${left} to ${right}`);
    assert.ok(Math.abs(bottom - 24) <= 1, `${who}: ${bottom}`);
  }
});

test('a suit is glass: what is behind it shows through, only paler', () => {
  const [dark, light] = [ink('#101010'), DUST[0]].map((ground) => painted(90, 60, (P) => wear(P, 'crest', CREST.rest, 45, 50, 2), ground));
  // Between his head and the top of the bubble
  const through = [dark, light].map((P) => P.at(45, 26));
  assert.notEqual(through[0], through[1]);
  assert.ok(through.every((dot) => dot >>> 24 === 255));
  assert.notEqual(through[0], ink('#101010'));
  // On a sheet that is clear there it stays glass, so that the canvas behind shows through too
  const alone = painted(90, 60, (P) => wear(P, 'crest', CREST.rest, 45, 50, 2)).at(45, 26);
  assert.ok(alone >>> 24 > 0 && alone >>> 24 < 255);
});

test('he turns over in the air a quarter at a time, and four of them are none', () => {
  const at = (turn) => painted(90, 90, (P) => wear(P, 'crest', CREST.arms, 45, 60, 2, turn));
  const [upright, side, down, other] = [0, 1, 2, 3].map(at);
  assert.deepEqual(at(4).d, upright.d);
  assert.deepEqual(at(-1).d, other.d);
  for (const P of [side, down, other]) assert.notDeepEqual(P.d, upright.d);
  // On his side the bubble is as high as it was wide, and its middle stays where it was
  const [a, b] = [box(upright), box(side)];
  assert.ok(Math.abs(a[2] - a[0] - (b[3] - b[1])) <= 1 && Math.abs(a[3] - a[1] - (b[2] - b[0])) <= 1);
  for (const axis of [0, 1]) assert.ok(Math.abs(a[axis] + a[axis + 2] - b[axis] - b[axis + 2]) <= 2, `${a} and ${b}`);
});

test('a sheet laid over another covers it, except where it is glass or clear', () => {
  const [red, blue] = [ink('#ff0000'), ink('#0000ff')];
  const half = ((128 << 24) | (blue & 0xffffff)) >>> 0;
  const S = new Pix(3, 1);
  S.dot(0, 0, blue);
  S.dot(1, 0, half);
  const P = painted(5, 1, (Q) => over(Q, S, 1, 0), red);
  assert.equal(P.at(1, 0), blue);
  assert.equal(P.at(3, 0), red);
  const mixed = [P.at(2, 0) & 255, (P.at(2, 0) >> 16) & 255];
  assert.ok(mixed.every((v) => v > 100 && v < 150), mixed.join());
  const turned = painted(5, 1, (Q) => over(Q, S, 1, 0, true), red);
  assert.deepEqual([turned.at(1, 0), turned.at(3, 0)], [red, blue]);
});
