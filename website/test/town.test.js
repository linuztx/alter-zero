import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { INK, shades } from '../public/js/paints.js';
import { Pix, ink } from '../public/js/pixels.js';
import { rain, reflect, steam } from '../public/js/ramen/rain.js';
import { JARS, STALL, bigPlace, curtains, pot, stallBack, stallFront, stool } from '../public/js/ramen/stall.js';
import { ROOMS, bricks, fire, planks, tiles } from '../public/js/ramen/walls.js';
import { luminance } from '../testkit/crest.js';

const SKY = ink('#241b52');
const painted = (w, h, paint, ground = 0) => {
  const P = new Pix(w, h);
  if (ground) P.rect(0, 0, w, h, ground);
  paint(P);
  return P;
};
const rows = (P, own) => [...new Set([...P.d.keys()].filter((i) => own(P.d[i])).map((i) => Math.floor(i / P.w)))];

test('the stall stands on two posts with a roof over them, and there is room between them for a cook', () => {
  const [left, right, foot] = [30, 130, 100];
  const P = painted(160, 110, (Q) => stallFront(Q, left, right, foot));
  const inside = [];
  for (let y = foot - STALL.roof + 18; y < foot - STALL.counter; y += 1) for (let x = left + 6; x < right - 6; x += 1) if (P.at(x, y)) inside.push([x, y]);
  // Only the edge of the awning hangs in
  assert.ok(inside.every(([, y]) => y < foot - STALL.roof + 23), String(inside.at(-1)));
  assert.equal(Math.min(...rows(P, Boolean)), foot - STALL.roof);
  for (let x = left; x < right; x += 1) assert.ok(P.at(x, foot - STALL.counter), `no counter at ${x}`);
  const back = painted(160, 110, (Q) => stallBack(Q, left, right, foot), SKY);
  assert.ok(luminance(back.at(80, foot - 45)) > 0.3, 'it is dark in there');
});

test('when he has sold out there is nothing on his shelves', () => {
  const [left, right, foot] = [30, 130, 100];
  const shelves = (does) => {
    const P = painted(160, 110, (Q) => stallBack(Q, left, right, foot, does), SKY);
    // Between a shelf and the one over it, where only the wall can be seen
    return new Set([...P.d.keys()].filter((i) => i % 160 >= left && i % 160 < right && [foot - 58, foot - 48].includes(Math.floor(i / 160))).map((i) => P.d[i]));
  };
  const jars = [...shelves()].filter((dot) => JARS.includes(dot));
  assert.ok(jars.length > 1);
  assert.deepEqual([...shelves({ sold: true })].filter((dot) => JARS.includes(dot)), []);
});

test('four short curtains hang in the wind by their upper edge', () => {
  const [now, later] = [0, 900].map((t) => painted(90, 30, (P) => curtains(P, 8, 4, t)));
  for (let x = 8; x < 76; x += 1) if ((x - 8) % 17 < 16) assert.equal(now.at(x, 4), later.at(x, 4));
  assert.ok([...now.d.keys()].some((i) => now.d[i] !== later.d[i]));
});

test('a pot, a stool and the big place across the street', () => {
  assert.ok(painted(40, 30, (P) => pot(P, 8, 6, 22)).at(20, 7));
  assert.deepEqual(rows(painted(20, 20, (P) => stool(P, 3, 4)), Boolean), [...Array(13).keys()].map((y) => y + 4));
  const P = painted(120, 70, (Q) => bigPlace(Q, 0, 110, 10, 66), SKY);
  assert.ok(luminance(P.at(60, 40)) < 0.05 && P.at(115, 40) === SKY);
});

test('a wet street shows what stands on it upside down, and rain falls everywhere but under an umbrella', () => {
  const LAMP = ink('#ffd23f');
  const P = painted(80, 60, (Q) => {
    Q.rect(30, 20, 14, 20, LAMP);
    reflect(Q, 40, 0);
  }, SKY);
  const [under, beside] = [luminance(P.at(36, 46)), luminance(P.at(70, 46))];
  assert.ok(under > beside * 1.5, `${under}, ${beside}`);
  for (let i = 40 * 80; i < 60 * 80; i += 1) assert.ok(P.d[i], 'there is a hole in the street');

  const dry = (x) => x < 40;
  const before = painted(80, 60, () => {}, SKY);
  const wet = painted(80, 60, (Q) => rain(Q, 50, 1200, 40, dry), SKY);
  const drops = [...wet.d.keys()].filter((i) => wet.d[i] !== before.d[i]);
  assert.ok(drops.length > 30 && drops.every((i) => i % 80 >= 40 && Math.floor(i / 80) <= 50));
});

test('steam rises from where it is made, and goes out on the way', () => {
  const page = browser('<html><body><canvas></canvas></body></html>');
  const g = page.find('canvas').getContext('2d');
  const puffs = [];
  g.fillText = (text, x, y) => puffs.push([text, x, y, Number(g.fillStyle.match(/([\d.]+)\)$/)[1])]);
  steam(g, 100, 200, { puffs: 24, wide: 30, tall: 160, size: 20 }, 4000);
  assert.equal(puffs.length, 24);
  for (const [text, x, y, solid] of puffs) {
    assert.equal([...text].length, 1);
    assert.ok(Math.abs(x - 100) < 80 && y <= 200 && y >= 40 && solid >= 0 && solid <= 1);
  }
  const [low, high] = [puffs.filter(([, , y]) => y > 80), puffs.filter(([, , y]) => y < 55)];
  assert.ok(Math.max(...low.map((puff) => puff[3])) > 0.8 && high.every((puff) => puff[3] < 0.45));
});

test('every wall is quiet enough to write on', () => {
  const light = (dot) => luminance(dot);
  const words = { night: '#fff6e6', honey: '#3a1420', tile: '#fff6e6' };
  for (const [name, paint] of [['night', (P, room) => bricks(P, room, { k: 1.3 })], ['honey', (P, room) => planks(P, room, 30, 3)], ['tile', (P, room) => tiles(P, room, 12)]]) {
    const P = painted(120, 80, (Q) => paint(Q, ROOMS[name]));
    assert.ok(P.d.every(Boolean), name);
    const own = [...P.d].map(light).sort((a, b) => a - b);
    // Nearly every dot, as the grouting between two bricks is only one wide
    const ends = [own[Math.floor(own.length * 0.02)], own[Math.floor(own.length * 0.98)]];
    const word = luminance(ink(words[name]));
    const contrast = Math.min(...ends.map((one) => (Math.max(one, word) + 0.05) / (Math.min(one, word) + 0.05)));
    assert.ok(contrast > 4.5, `${name}: ${contrast}`);
  }
});

test('a fire is hottest in the middle of its foot, and never still', () => {
  const flame = shades('#fff6d0', '#ffd23f', '#ff9a4a', '#f2661f', '#a02038');
  const [one, other] = [0, 260].map((t) => painted(40, 40, (P) => fire(P, 20, 36, 26, 10, t, flame)));
  assert.ok([...one.d.keys()].some((i) => one.d[i] !== other.d[i]));
  assert.ok(luminance(one.at(20, 36)) > luminance(one.at(11, 36)));
  assert.ok(rows(one, Boolean)[0] >= 10 && one.at(20, 37) === 0);
  assert.equal(painted(20, 20, (P) => fire(P, 10, 16, 0, 6, 0, flame)).d.some(Boolean), false);
  assert.ok(INK.K);
});
