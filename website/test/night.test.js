import test from 'node:test';
import assert from 'node:assert/strict';
import { halo, moon, sky, stars, towers, wires } from '../public/js/ramen/night.js';
import { Pix, ink } from '../public/js/pixels.js';
import { luminance } from '../testkit/crest.js';

const [DARK, LAMP] = [ink('#1a1539'), ink('#ff9a4a')];

test('a lamp lights what is there, less and less with the distance, and nothing that is clear', () => {
  const P = new Pix(61, 41);
  P.rect(0, 0, 61, 30, DARK);
  halo(P, 30, 15, 20, LAMP, 0.9);
  const light = (from, to) => {
    let sum = 0, n = 0;
    for (let y = 0; y < 30; y += 1) for (let x = 0; x < 61; x += 1) {
      const far = Math.hypot(x - 30, y - 15);
      if (far >= from && far < to) { sum += luminance(P.at(x, y)); n += 1; }
    }
    return sum / n;
  };
  assert.ok(light(0, 4) > light(6, 10) && light(6, 10) > light(12, 16) && light(12, 16) > luminance(DARK));
  assert.ok(Math.abs(light(20.1, 40) - luminance(DARK)) < 1e-9, 'it shines further than it says');
  assert.ok(P.d.slice(61 * 30).every((dot) => dot === 0));
  // In a few steps that are woven together, not in a smooth fade
  assert.ok(new Set(P.d).size < 11);
});

test('the night goes down to the roofs, and is darkest at the top', () => {
  const P = new Pix(40, 60);
  sky(P, 48);
  for (let x = 0; x < 40; x += 1) assert.ok(P.at(x, 0) && P.at(x, 47) && !P.at(x, 48));
  assert.ok(luminance(P.at(3, 1)) < luminance(P.at(3, 46)));
  const before = P.d.slice();
  stars(P, 48, 60, 1, (x) => x < 20);
  const changed = [...P.d.keys()].filter((i) => P.d[i] !== before[i]);
  assert.ok(changed.length > 5 && changed.every((i) => i % 40 < 20 && i / 40 < 26));
});

test('the town stands on its street with no more than an alley between two houses, and the moon is the brightest thing over it', () => {
  const P = new Pix(200, 80);
  sky(P, 70);
  towers(P, 70, 3, { wall: DARK, edge: LAMP, lights: [LAMP], low: 12, high: 40, wide: 18, lit: 0.4 });
  const open = [...Array(200).keys()].filter((x) => ![DARK, LAMP].includes(P.at(x, 69)));
  assert.ok(open.length < 30 && open.every((x) => !open.includes(x + 1) || !open.includes(x + 2) || !open.includes(x + 3)), String(open));
  moon(P, 150, 14, 9);
  const brightest = [...P.d.keys()].sort((a, b) => luminance(P.d[b]) - luminance(P.d[a]))[0];
  assert.ok(Math.hypot((brightest % 200) - 150, Math.floor(brightest / 200) - 14) < 10);
});

test('a wire hangs from both of its ends', () => {
  const P = new Pix(101, 40);
  wires(P, [[10, 14, 8]]);
  const at = (x) => [...Array(40).keys()].find((y) => P.at(x, y));
  assert.deepEqual([at(0), at(100)], [10, 14]);
  assert.ok(at(50) > 18);
  for (let x = 0; x < 101; x += 1) assert.notEqual(at(x), undefined);
});
