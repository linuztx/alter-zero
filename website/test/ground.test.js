import test from 'node:test';
import assert from 'node:assert/strict';
import { boulder, dust, halo, hills, kick, shadow, skyline, space } from '../public/js/moon/ground.js';
import { DUST, NIGHT } from '../public/js/paints.js';
import { Pix, ink } from '../public/js/pixels.js';
import { luminance } from '../testkit/crest.js';

/** What a painter puts on a clear sheet, or on one that is all `ground`. */
function painted(w, h, paint, ground = 0) {
  const P = new Pix(w, h);
  if (ground) P.rect(0, 0, w, h, ground);
  paint(P);
  return P;
}
const flat = (w, y) => new Float32Array(w).fill(y);
const part = (P, x, y, w, h) => Array.from({ length: h }, (_, j) => Array.from({ length: w }, (_, i) => P.at(x + i, y + j))).flat();
const mean = (dots) => dots.reduce((sum, dot) => sum + luminance(dot), 0) / dots.length;

test('a skyline goes through its points, and comes out the same every time', () => {
  const points = [[0, 20], [0.5, 4], [1, 12]];
  const line = skyline(200, points, 1.5, 7);
  assert.equal(line.length, 200);
  for (const [share, height] of points) assert.ok(Math.abs(line[Math.min(199, share * 200)] - height) < 3.5, `${share}: ${line[Math.min(199, share * 200)]}`);
  assert.deepEqual(skyline(200, points, 1.5, 7), line);
  assert.notDeepEqual(skyline(200, points, 1.5, 8), line);
  assert.deepEqual([...skyline(3, [[0, 5], [1, 5]], 0, 1)], [5, 5, 5]);
});

test('the sky is black at noon, and its stars keep clear of the words', () => {
  const words = [30, 10, 50, 20];
  const sky = (options) => painted(120, 80, (P) => space(P, 0, 80, { flat: true, dense: 0.02, ...options }));
  const stars = (P) => [...P.d.keys()].filter((i) => P.d[i] !== NIGHT[0]).map((i) => [i % 120, Math.floor(i / 120)]);
  const near = ([x, y]) => x >= words[0] && x < words[0] + words[2] && y >= words[1] && y < words[1] + words[3];
  assert.ok(stars(sky({})).some(near));
  const kept = stars(sky({ clear: [words] }));
  assert.ok(kept.length > 60 && !kept.some(near));
  // It has no colour of its own, only less black towards the ground
  const deep = painted(40, 60, (P) => space(P, 0, 60, { dense: 0 }));
  assert.ok(deep.d.every((dot) => NIGHT.includes(dot)));
  assert.ok(mean(part(deep, 0, 50, 40, 10)) > mean(part(deep, 0, 0, 40, 10)));
});

test('the ground begins where its top is, in every column, and is dust all the way down', () => {
  const top = skyline(90, [[0, 12], [1, 20]], 2, 3);
  const P = painted(90, 60, (Q) => dust(Q, { top }));
  for (let x = 0; x < 90; x += 1) {
    const first = Math.ceil(top[x]);
    assert.equal(P.at(x, first - 1), 0, `above ${x}`);
    for (let y = first; y < 60; y += 1) assert.ok(DUST.includes(P.at(x, y)), `${x}, ${y}`);
  }
});

test('the sun is low on the left, so a crater is dark on that side and bright on the other', () => {
  // One crater in the middle of an empty plain: two across and five away
  const P = painted(160, 90, (Q) => dust(Q, { top: flat(160, 20), craters: 0, big: [[0, 5, 1.2]] }));
  const bare = painted(160, 90, (Q) => dust(Q, { top: flat(160, 20), craters: 0 }));
  const inside = [...P.d.keys()].filter((i) => P.d[i] !== bare.d[i]);
  const [xs, ys] = [inside.map((i) => i % 160), inside.map((i) => Math.floor(i / 160))];
  const [left, right, y] = [Math.min(...xs), Math.max(...xs), Math.round((Math.min(...ys) + Math.max(...ys)) / 2)];
  assert.ok(right - left > 40, `${left} to ${right}`);
  // Its rim is a slope the other way, so look at the walls
  const third = Math.round((right - left) / 4);
  const wall = (x) => mean(part(P, x, y - 3, 8, 6));
  assert.ok(wall(left + third) < wall(right - third - 8) - 0.1, `${wall(left + third)} and ${wall(right - third - 8)}`);
});

test('no crater is dug where words go, and where somebody has swept it is smooth', () => {
  const at = [50, 40, 60, 20];
  const [plain, dug] = [0, 60].map((craters) => painted(160, 80, (Q) => dust(Q, { top: flat(160, 10), craters, clear: [at], seed: 5 })));
  assert.notDeepEqual(dug.d, plain.d);
  assert.deepEqual(part(dug, ...at), part(plain, ...at));
  const swept = painted(160, 80, (Q) => dust(Q, { top: flat(160, 10), swept: [at] }));
  assert.ok(part(swept, 64, 50, 32, 2).every((dot) => dot === DUST[1]));
});

test('hills stand on the horizon, as high as they are told to', () => {
  const P = painted(60, 40, (Q) => hills(Q, flat(60, 30), flat(60, 9)));
  for (let x = 0; x < 60; x += 1) {
    assert.equal(P.at(x, 21), 0);
    for (let y = 22; y <= 30; y += 1) assert.ok(DUST.includes(P.at(x, y)), `${x}, ${y}`);
    assert.equal(P.at(x, 31), 0);
  }
});

test('a boulder is lit from the left, and its shadow falls to the right', () => {
  const P = painted(60, 30, (Q) => boulder(Q, 20, 20, 12, 8));
  const row = part(P, 0, 17, 60, 1);
  const [first, last] = [row.findIndex(Boolean), row.findLastIndex(Boolean)];
  assert.ok(luminance(row[first]) > 0.8 && luminance(row[last]) < 0.2);
  // On the ground there is more to its right than to its left
  const ground = part(P, 0, 20, 60, 1);
  assert.ok(ground.findLastIndex(Boolean) - 26 > 14 - ground.findIndex(Boolean));
});

test('a shadow is long and thin, and all to one side of what throws it', () => {
  const P = painted(80, 20, (Q) => shadow(Q, 20, 10, 40, 2));
  const xs = [...P.d.keys()].filter((i) => P.d[i]).map((i) => i % 80);
  const ys = [...P.d.keys()].filter((i) => P.d[i]).map((i) => Math.floor(i / 80));
  assert.deepEqual([Math.min(...xs), Math.max(...xs)], [18, 59]);
  assert.deepEqual([Math.min(...ys), Math.max(...ys)], [8, 12]);
});

test('kicked dust flies like a thrown ball, and is down again after most of a second', () => {
  const up = (age) => {
    const P = painted(60, 40, (Q) => kick(Q, 30, 30, age, 20, 14));
    const ys = [...P.d.keys()].filter((i) => P.d[i]).map((i) => Math.floor(i / 60));
    return ys.length ? 30 - Math.min(...ys) : -1;
  };
  assert.equal(up(-1), -1);
  assert.ok(up(300) > up(60) && up(300) > up(560), [60, 300, 560].map(up).join());
  assert.equal(up(700), -1);
});

test('a glow only lights what is there, and only as far as it reaches', () => {
  const grey = ink('#202020');
  const P = painted(60, 60, (Q) => {
    Q.rect(0, 0, 30, 60, grey);
    halo(Q, 30, 30, 20, ink('#ffffff'), 1);
  });
  assert.ok(luminance(P.at(27, 30)) > luminance(grey));
  assert.equal(P.at(33, 30), 0);
  assert.equal(P.at(5, 30), grey);
});
