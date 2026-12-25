import test from 'node:test';
import assert from 'node:assert/strict';
import { SPILT, crate, gangway, hatch, pile, rampAt, spill } from '../public/js/moon/bay.js';
import { robot } from '../public/js/moon/robot.js';
import { INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';

function painted(w, h, paint) {
  const P = new Pix(w, h);
  paint(P);
  return P;
}
const dots = (P, c) => [...P.d.keys()].filter((i) => P.d[i] === c).map((i) => [i % P.w, Math.floor(i / P.w)]);
const all = (P) => [...P.d.keys()].filter((i) => P.d[i]).map((i) => [i % P.w, Math.floor(i / P.w)]);
const him = (pose) => painted(50, 60, (P) => robot(P, 25, 50, pose));

test('he stands on one wheel, and his face is a screen', () => {
  const P = him();
  assert.ok(Math.max(...all(P).map(([, y]) => y)) - 50 <= 1);
  const eyes = dots(P, INK.Q);
  assert.equal(eyes.length, 12, 'two eyes, two across and three down');
  // As far from the left of his face as from the right
  const [left, right] = [Math.min(...eyes.map(([x]) => x)), Math.max(...eyes.map(([x]) => x))];
  assert.equal(left - 18, 32 - right);
});

test('one look at him says how it is going', () => {
  const faces = ['up', 'nap', 'oh', 'glad', 'sad'].map((face) => him({ face }));
  for (const [i, a] of faces.entries()) for (const b of faces.slice(i + 1)) assert.notDeepEqual(a.d, b.d);
  // Asleep, his eyes are two thin lines
  const shut = dots(him({ face: 'nap' }), INK.Q);
  assert.equal(new Set(shut.map(([, y]) => y)).size, 1);
  assert.throws(() => him({ face: 'bored' }), /bored/);
});

test('he looks where he is told to, and never out of his screen', () => {
  const middle = dots(him(), INK.Q);
  for (const [lx, ly] of [[-1, 0], [1, 0], [0, -1], [0, 1]]) {
    assert.deepEqual(dots(him({ look: [lx, ly] }), INK.Q), middle.map(([x, y]) => [x + lx, y + ly]));
  }
});

test('his back is a panel with a key and two lamps, and no face', () => {
  assert.equal(dots(him({ back: true }), INK.Q).length, 0);
  assert.equal(dots(him({ turn: true }), INK.Q).length, 0);
  // Half way round he is thin
  const wide = (P) => Math.max(...all(P).map(([x]) => x)) - Math.min(...all(P).map(([x]) => x));
  assert.ok(wide(him({ turn: true })) < wide(him()));
});

test('what he carries is over his head, between his hands', () => {
  const [empty, full] = [him({ arms: 'up' }), him({ arms: 'up', crate: true })];
  const top = (P) => Math.min(...all(P).map(([, y]) => y));
  assert.ok(top(full) < top(empty) - 6);
  const xs = dots(full, INK.B).map(([x]) => x);
  assert.ok(Math.abs((Math.min(...xs) + Math.max(...xs)) / 2 - 25) <= 1);
});

test('his lamp is bright or dark, and his wheel goes round', () => {
  assert.notDeepEqual(him({ lit: true }).d, him().d);
  assert.ok(dots(him({ lit: true }), INK.t).length > dots(him(), INK.t).length);
  assert.notDeepEqual(him({ spin: 0.5 }).d, him().d);
});

const BAY = { low: false, wide: 11, flat: 60, top: [55, 45], foot: [90, 73], legs: [46, 59], gap: 8 };

test('the ramp goes from the hatch to the ground without a step in it', () => {
  assert.equal(rampAt(BAY, BAY.top[0]), BAY.top[1]);
  assert.equal(rampAt(BAY, BAY.foot[0] + 20), BAY.foot[1]);
  for (let x = 40; x < 100; x += 1) {
    const step = rampAt(BAY, x + 1) - rampAt(BAY, x);
    assert.ok(step >= 0 && step <= 1, `${step} at ${x}`);
  }
  // And it is painted there
  const P = painted(120, 90, (Q) => gangway(Q, BAY, 0, 0));
  for (let x = BAY.top[0]; x < BAY.foot[0]; x += 1) {
    assert.equal(P.at(x, rampAt(BAY, x) - 1), INK.K, `${x}`);
    assert.ok([INK.w, INK.s].includes(P.at(x, rampAt(BAY, x))), `${x}`);
  }
});

test('behind the door is what he has just brought, and nobody sees it until it is open', () => {
  const at = (open, load) => painted(120, 90, (P) => hatch(P, BAY, open, load, 0, 0));
  assert.deepEqual(at(0, true).d, at(0, false).d);
  assert.notDeepEqual(at(1, true).d, at(1, false).d);
  // It goes up a little at a time
  const dark = [0, 0.25, 0.5, 0.75, 1].map((open) => dots(at(open, false), INK.s).length);
  assert.deepEqual([...dark].sort((a, b) => b - a), dark);
  assert.ok(dark[0] > dark[4]);
});

test('there is always more waiting at the foot of the ramp', () => {
  const xs = all(painted(180, 90, (P) => pile(P, BAY, 0, 0))).map(([x]) => x);
  assert.ok(Math.min(...xs) > BAY.foot[0]);
  assert.ok(Math.max(...xs) - Math.min(...xs) > 30);
});

test('a dropped crate falls to the ground, breaks into smaller ones, and after a while there is nothing left of it', () => {
  const at = (age) => all(painted(120, 80, (P) => spill(P, 70, 20, 50, 60, age)));
  const low = (list) => Math.max(...list.map(([, y]) => y));
  assert.ok(low(at(0)) < 34 && low(at(900)) > 45);
  assert.ok(low(at(1000)) <= 61);
  assert.ok(at(3000).length > 60, 'four small ones lie about');
  assert.equal(at(SPILT).length, 0);
});

test('a crate is a crate at any size', () => {
  for (const n of [6, 12, 13]) {
    const P = painted(20, 20, (Q) => crate(Q, 2, 2, n));
    assert.equal(Math.max(...all(P).map(([x]) => x)), 1 + n);
    assert.ok(dots(P, INK.B).length > 3);
  }
});
