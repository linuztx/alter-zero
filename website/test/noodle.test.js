import test from 'node:test';
import assert from 'node:assert/strict';
import { Cord, Noodle, crawl, lane, metres, strand } from '../public/js/ramen/noodle.js';
import { Pix } from '../public/js/pixels.js';
import { luminance } from '../testkit/crest.js';

const PATH = [[8, 4], [10, 20], [30, 26], [52, 8]];

test('a noodle passes every point on its way in one piece, light inside and dark round the edge', () => {
  const P = new Pix(60, 32);
  strand(P, PATH);
  for (const [x, y] of PATH) assert.ok(luminance(P.at(x, y)) > 0.3, `${x}, ${y}`);
  const beside = (x, y) => [[1, 0], [-1, 0], [0, 1], [0, -1]].map(([a, b]) => P.at(x + a, y + b));
  const rim = [...P.d.keys()].filter((i) => P.d[i]).map((i) => [i % 60, Math.floor(i / 60)]).filter(([x, y]) => beside(x, y).includes(0));
  const dark = rim.filter(([x, y]) => luminance(P.at(x, y)) < 0.15);
  assert.ok(rim.length > 100 && dark.length / rim.length > 0.9, `${dark.length} of ${rim.length}`);
});

test('while somebody pulls at it, dark marks run along it, and they get on with the time', () => {
  const marks = (t) => {
    const P = new Pix(60, 32);
    strand(P, PATH);
    const before = P.d.slice();
    crawl(P, PATH, t);
    return [...P.d.keys()].filter((i) => P.d[i] !== before[i]);
  };
  const [first, second] = [marks(1000), marks(1040)];
  assert.ok(first.length > 6 && first.length < 50, String(first.length));
  assert.notDeepEqual(first, second);
});

test('a noodle that is plucked swings out and back, holds on at both ends, and comes to rest', () => {
  const cord = new Cord(60, 7);
  assert.equal(cord.swing(), 0);
  cord.pluck(30, 6);
  let most = 0;
  for (let i = 0; i < 40; i += 1) {
    most = Math.max(most, cord.swing());
    assert.deepEqual([cord.at[0], cord.at[59]], [0, 0]);
  }
  assert.ok(most > 1 && most <= 7, String(most));
  assert.ok(cord.at.some((x) => x < 0) || cord.speed.some((v) => v < 0));
  for (let i = 0; i < 900; i += 1) cord.swing();
  assert.ok(cord.swing() < 0.35);
  // However hard it is hit, it stays in its margin
  for (let i = 0; i < 30; i += 1) {
    cord.pluck(30, 7);
    assert.ok(cord.swing() <= 7);
  }
  cord.pluck(0, 7);
  assert.equal(cord.speed[0], 0);
});

test('it hangs in the middle of a margin, near the edge of a phone, and as far from the right as from the left', () => {
  for (const [width, dot, left] of [[1440, 4, 9], [390, 3, 2], [820, 4, 5], [2560, 4, 79]]) {
    const page = { width, dot };
    assert.equal(lane(page, false), left, String(width));
    assert.ok(Math.abs(width / dot - lane(page, true) - left) <= 1, String(width));
  }
});

test('its length is the page\'s, and once across for every strip between two sections', () => {
  // A CSS inch is 96 pixels, whatever the screen
  assert.equal(metres({ width: 1440, height: 9000 }), (((9000 + 7 * (1440 - 72)) / 96) * 0.0254).toFixed(1));
  assert.equal(metres({ width: 390, height: 12000 }), '3.9');
});

test('it takes a while to slurp up, and then there is another', () => {
  const booked = [];
  const page = { stage: { calm: false }, later: (name, ms, run) => booked.push([ms, run]) };
  const noodle = new Noodle(page);
  const heard = [];
  noodle.listen(() => heard.push([noodle.going, noodle.eaten]));
  noodle.slurp();
  assert.deepEqual([noodle.going, noodle.eaten], [true, false]);
  // There is no hurrying it
  noodle.slurp();
  assert.equal(booked.length, 1);
  assert.ok(booked[0][0] > 1000);
  booked[0][1]();
  assert.deepEqual([noodle.going, noodle.eaten], [false, true]);
  assert.ok(noodle.eatenAt >= noodle.pulledAt && Number.isFinite(noodle.eatenAt));
  noodle.slurp();
  assert.deepEqual([noodle.going, noodle.eaten], [false, false]);
  assert.deepEqual(heard, [[true, false], [false, true], [false, false]]);

  // Without motion it is simply gone
  page.stage.calm = true;
  noodle.slurp();
  assert.deepEqual([noodle.going, noodle.eaten, booked.length], [false, true, 1]);
});
