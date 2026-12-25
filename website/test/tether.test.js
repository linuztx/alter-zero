// What is out there on the end of his rope, and the rope itself (public/js/moon/errands.js, tether.js, cord.js, hole.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';
import { arm, coil, cord, hand } from '../public/js/moon/cord.js';
import { DRONE, ERRANDS, HE, MODES, YOU, holder, showing } from '../public/js/moon/errands.js';
import { hole } from '../public/js/moon/hole.js';
import { beam, bird, drone, logbook, rig } from '../public/js/moon/tether.js';

const held = (mode, rule = false) => ERRANDS.map((errand) => holder(errand, { mode, rule }));

/** What `paint` leaves on a sheet, and the box round it. */
function painted(w, h, paint) {
  const P = new Pix(w, h);
  paint(P);
  const on = [...P.d.keys()].filter((i) => P.d[i]).map((i) => [i % w, Math.floor(i / w)]);
  const [xs, ys] = [on.map(([x]) => x), on.map(([, y]) => y)];
  return { d: P.d, dots: on.length, left: Math.min(...xs), right: Math.max(...xs), top: Math.min(...ys), foot: Math.max(...ys), has: (c) => P.d.includes(c), count: (c) => P.d.filter((dot) => dot === c).length };
}
const differ = (a, b) => a.d.filter((dot, i) => dot !== b.d[i]).length;

test('each mode lets him do more alone, and he can always read', () => {
  assert.deepEqual(ERRANDS, ['read', 'change', 'run', 'rm']);
  assert.deepEqual(MODES, ['manual', 'edit', 'auto', 'master']);
  assert.deepEqual(held('manual'), [HE, YOU, YOU, YOU]);
  assert.deepEqual(held('edit'), [HE, HE, YOU, YOU]);
  assert.deepEqual(held('auto'), [HE, HE, DRONE, DRONE]);
  assert.deepEqual(held('master'), [HE, HE, HE, HE]);
  // "Don't ask again" is about that one command
  assert.deepEqual(held('edit', true), [HE, HE, HE, YOU]);
  assert.deepEqual(held('auto', true), [HE, HE, HE, DRONE]);
});

test('the screen shows what he was sent for, how it went, and either a prompt or the composer', () => {
  const on = (errand, answer, by = '') => [...showing({ errand, answer, by })].sort();
  assert.deepEqual(on('read', 'yes'), ['base', 'done', 'read']);
  assert.deepEqual(on('change', 'ask'), ['askChange', 'change', 'wait']);
  assert.deepEqual(on('run', 'check'), ['base', 'run', 'wait']);
  assert.deepEqual(on('run', 'no'), ['base', 'no', 'refused', 'run']);
  // It says who said no
  assert.deepEqual(on('rm', 'no', 'drone'), ['base', 'denied', 'no', 'rm']);
  assert.deepEqual(on('rm', 'no'), ['base', 'no', 'refused', 'rm']);
  assert.deepEqual(on('rm', 'gone'), ['base', 'done', 'rm']);
});

test('the drone has a face for whatever it thinks, and a line runs down it while it reads', () => {
  const face = (name, t = 0) => painted(40, 30, (P) => drone(P, 20, 15, name, t));
  const faces = ['nap', 'up', 'tick', 'cross', 'read'].map((name) => face(name));
  faces.forEach((one, i) => faces.slice(i + 1).forEach((other) => assert.ok(differ(one, other) > 3)));
  assert.ok(face('tick').has(INK.G) && !face('cross').has(INK.G));
  assert.ok(face('cross').count(INK.t) > face('up').count(INK.t));
  assert.notDeepEqual(face('read', 0).d, face('read', 100).d);
  for (const one of faces) assert.ok(one.left >= 9 && one.right <= 31 && one.top >= 4 && one.foot <= 20, JSON.stringify([one.left, one.right, one.top, one.foot]));
});

test('it reads him by a light that is wider where he is', () => {
  const at = (t) => painted(120, 100, (P) => beam(P, [60, 10], [60, 90], 2, t));
  const { d } = at(0);
  const wide = (y) => { const xs = [...Array(120).keys()].filter((x) => d[y * 120 + x]); return Math.max(...xs) - Math.min(...xs); };
  assert.ok(Math.max(wide(80), wide(81), wide(82)) > Math.max(wide(30), wide(31), wide(32)) + 10);
  assert.notDeepEqual(at(0).d, at(200).d);
});

test('letters rise from the logbook while he reads it', () => {
  const [shut, open] = [false, true].map((read) => painted(60, 60, (P) => logbook(P, 30, 50, 1000, read)));
  assert.ok(open.dots > shut.dots + 5);
  assert.ok(open.top < shut.top);
  assert.equal(shut.foot, 49);
});

test('one wing of the satellite hangs, until he has been there', () => {
  const [broken, mended] = [false, true].map((ok) => painted(80, 50, (P) => bird(P, 40, 40, 9, ok, { t: 0, still: true })));
  assert.ok(differ(broken, mended) > 20);
  // Mended, both wings are at one height, and its lamp says so
  const foot = ({ d }, from, to) => Math.max(...[...d.keys()].filter((i) => d[i] && i % 80 >= from && i % 80 < to).map((i) => Math.floor(i / 80)));
  assert.equal(foot(mended, 0, 32), foot(mended, 50, 80));
  assert.ok(foot(broken, 50, 80) > foot(broken, 0, 32) + 3);
  assert.ok(mended.has(INK.h) && !broken.has(INK.h));
});

test('the test stand has three lamps, and an engine that burns while it runs', () => {
  const at = (now) => painted(80, 40, (P) => rig(P, 30, 35, { t: 0, still: true, ...now }));
  const [cold, runs, passed] = [at({}), at({ runs: true }), at({ passed: true })];
  assert.equal(cold.count(INK.G), 0);
  assert.equal(passed.count(INK.G), 12);
  assert.ok(runs.right > cold.right + 6);
});

test('the hole is black in the middle, has a ring of light that turns, and grows with what it eats', () => {
  const at = (r, t = 0) => painted(120, 80, (P) => hole(P, 60, 40, r, t));
  const [small, big] = [at(8), at(17)];
  assert.equal(small.d[37 * 120 + 60], INK.K);
  assert.ok(big.dots > small.dots * 3);
  assert.ok(differ(at(8, 0), at(8, 700)) > 20);
  assert.ok(big.right - big.left > (big.foot - big.top) * 1.3, 'its ring is seen from the side');
});

test('a rope is as long as it was let out, and what is left over goes into loops', () => {
  const at = (long) => painted(240, 160, (P) => cord(P, [20, 80], [160, 80], long, { t: 0 }));
  const [taut, loose, looser] = [at(140.5), at(180), at(230)];
  assert.ok(taut.foot - taut.top <= 4, `it sags ${taut.foot - taut.top}`);
  assert.ok(loose.foot - loose.top > 8);
  assert.ok(looser.foot - looser.top > loose.foot - loose.top);
  assert.ok(looser.dots > loose.dots && loose.dots > taut.dots);
  // Both of its ends are where they are held
  for (const { left, right } of [taut, loose]) {
    assert.ok(Math.abs(left - 20) <= 2 && Math.abs(right - 160) <= 2, `${left} to ${right}`);
  }
  // Far away it is a line and no more
  const thin = painted(240, 160, (P) => cord(P, [20, 80], [160, 80], 140.5, { t: 0, fat: false }));
  assert.ok(thin.dots < taut.dots && !thin.has(INK.P));
  // Pulled at, it shakes
  assert.ok(differ(taut, painted(240, 160, (P) => cord(P, [20, 80], [160, 80], 140.5, { t: 0, twang: 3 }))) > 60);
  // Neither end may be on top of the other, whatever a small window makes of it
  assert.ok(painted(60, 60, (P) => cord(P, [30, 30], [30, 30], 20, { t: 0 })).dots > 0);
});

test('the shorter his rope, the more of it is in your hand', () => {
  const [four, one] = [4, 1].map((loops) => painted(60, 50, (P) => coil(P, 30, 8, loops, 2)));
  assert.ok(four.dots > one.dots * 2);
  const [holds, lets] = [false, true].map((open) => painted(80, 50, (P) => hand(P, 24, 12, open, 2)));
  assert.ok(differ(holds, lets) > 60);
  // It comes from the edge of the page, and goes as far as the glove
  const { left, right } = painted(80, 50, (P) => arm(P, 24, 12, 2));
  assert.deepEqual([left, right], [0, 24]);
  assert.ok(holds.left <= right + 1);
});
