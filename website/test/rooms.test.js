// The fourteen rooms of the ship, and who is in them (public/js/moon/rooms.js,
// public/js/moon/upstairs.js, public/js/moon/downstairs.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { HIGH, WIDE } from '../public/js/moon/indoors.js';
import { ALL } from '../public/js/moon/mission.js';
import { ROOMS, room } from '../public/js/moon/rooms.js';
import { INK, shades } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';
import { BLUES, luminance } from '../testkit/crest.js';

const EDGE = 4;

/** One room, with some empty sheet round it. */
function look(key, state = {}) {
  const P = new Pix(WIDE + EDGE * 2, HIGH + EDGE * 2);
  room(P, key, EDGE, EDGE, { t: 4300, lit: true, age: 9000, ...state });
  return P;
}
const seen = (key, state) => look(key, state).d.join();
const count = (P, inks) => P.d.filter((dot) => inks.includes(dot)).length;

test('there are fourteen rooms, no two of them alike', () => {
  assert.equal(ROOMS.length, ALL.rooms);
  assert.equal(new Set(ROOMS).size, 14);
  assert.equal(new Set(ROOMS.map((key) => seen(key))).size, 14);
  assert.throws(() => look('basement'), /basement/);
});

test('a room fills its walls and never paints on the one next door', () => {
  for (const key of ROOMS) {
    for (let t = 0; t < 12000; t += 370) {
      for (const state of [{ now: true, age: t }, { lit: false }, { now: true, still: true, age: 0 }]) {
        const P = look(key, { t, ...state });
        for (let y = 0; y < P.h; y += 1) {
          for (let x = 0; x < P.w; x += 1) {
            const inside = x >= EDGE && x < EDGE + WIDE && y >= EDGE && y < EDGE + HIGH;
            assert.equal(Boolean(P.at(x, y)), inside, `${key} at ${x},${y} after ${t} ms`);
          }
        }
      }
    }
  }
});

test('it is dark where nobody has been, and lightest where they are looking', () => {
  const light = (P) => P.d.reduce((sum, dot) => sum + (dot ? luminance(dot) : 0), 0);
  for (const key of ROOMS) {
    const [dark, lit, now] = [{ lit: false }, {}, { now: true, still: true }].map((state) => light(look(key, state)));
    assert.ok(dark < lit * 0.8, `${key}: ${dark} in the dark, ${lit} with the light on`);
    // Somebody stands in the light of the empty one
    if (key !== 'empty') assert.ok(now > lit, `${key}: ${now} now, ${lit} before`);
  }
});

test('whoever is in there gets on with it while somebody looks', () => {
  /** How much of a room changes from one frame to the next. */
  const work = (key, state) => {
    let changed = 0;
    for (let [t, before] = [0, undefined]; t < 5000; t += 130) {
      const { d } = look(key, { t, ...state });
      if (before) changed += d.filter((dot, i) => dot !== before[i]).length;
      before = d.slice();
    }
    return changed;
  };
  for (const key of ROOMS) {
    const [looking, not] = [work(key, { now: true }), work(key, {})];
    assert.ok(looking > 40 && looking > not, `${key}: ${looking} dots while they look, ${not} when not`);
  }
});

test('Crest is out there showing people round: indoors he is only in the mirror, for a moment', () => {
  for (const key of ROOMS) {
    const times = Array.from({ length: 40 }, (_, i) => i * 130).filter((t) => look(key, { now: true, t }).d.some((dot) => BLUES.has(dot)));
    assert.equal(times.length > 0, key === 'mascots', key);
    assert.ok(times.length < 20, `${key} has him in it for ${times.length} looks of 40`);
  }
});

test('somebody is in the empty room until the light goes on, and then he has been a rock all along', () => {
  const skin = shades('#ff8f74', '#f2574f', '#c93650');
  const him = (state) => count(look('empty', state), skin);
  // In the dark there are only his eyes
  assert.equal(him({ lit: false }), 0);
  assert.ok(count(look('empty', { lit: false }), [INK.w]) >= 10);
  assert.ok(him({ now: true, age: 100 }) > 60, 'he is caught');
  assert.equal(him({ now: true, age: 3000 }), 0, 'and there he is, being a rock');
  assert.equal(him({ now: false, age: 100 }), 0, 'who looks away has seen nothing');
  // Where nothing may move he never gets as far as that
  assert.ok(him({ now: true, still: true, age: 9000 }) > 60);
});
