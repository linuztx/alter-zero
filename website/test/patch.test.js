// The patch that everybody goes home with (public/js/moon/patch.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';
import { surrounds } from '../testkit/crest.js';
import { Mission } from '../public/js/moon/mission.js';
import { ROOMS } from '../public/js/moon/rooms.js';
import { PATCH, sew } from '../public/js/moon/patch.js';

const sewn = (does = () => {}) => {
  const [P, mission] = [new Pix(PATCH, PATCH), new Mission()];
  does(mission);
  sew(P, mission);
  return P;
};
const count = (P, ink) => [...P.d].filter((c) => c === ink).length;
const changed = (a, b) => [...a.d].filter((c, i) => c !== b.d[i]).length;

test('it is round, and he is in the middle of it', () => {
  const P = sewn();
  for (const [x, y] of [[0, 0], [PATCH - 1, 0], [0, PATCH - 1], [PATCH - 1, PATCH - 1]]) assert.equal(P.at(x, y), 0);
  assert.ok(P.at(PATCH / 2, 1) && P.at(1, PATCH / 2));
  assert.ok(surrounds({ data: new Uint8ClampedArray(P.d.buffer), width: P.w }) > 0.7);
});

test('everything that somebody did up there is sewn onto it', () => {
  const plain = sewn();
  const does = {
    'a room': (m) => m.enter(ROOMS[5]),
    'a problem': (m) => m.mend('planet'),
    'a home folder': (m) => m.ruin(),
    'the far side': (m) => m.search(true),
    'the radio': (m) => m.tune(),
    'a footprint': (m) => m.tread(),
  };
  for (const [what, run] of Object.entries(does)) assert.ok(changed(plain, sewn(run)) > 1, what);
  // A part of the far side is no flag yet
  assert.equal(changed(plain, sewn((m) => m.search(false))), 0);
  // One light for every room, and one star for every problem
  const lights = (n) => count(sewn((m) => ROOMS.slice(0, n).forEach((room) => m.enter(room))), INK.Y);
  assert.equal(lights(14) - lights(1), 13 * 4);
  const stars = (tales) => count(sewn((m) => tales.forEach((tale) => m.mend(tale))), INK.y);
  assert.equal(stars(['planet', 'day', 'signal']) - stars([]), 3 * (stars(['day']) - stars([])));
});
