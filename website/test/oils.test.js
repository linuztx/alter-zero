import test from 'node:test';
import assert from 'node:assert/strict';
import { Blaze } from '../public/js/dungeon/blaze.js';
import { bottle } from '../public/js/dungeon/bottles.js';
import { DOWN, LIT, journey, plan } from '../public/js/dungeon/cellar.js';
import { FIRES, ODD, OILS } from '../public/js/dungeon/oils.js';
import { INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';
import { read } from '../testkit/repo.js';

const KEYS = Object.keys(OILS);
const channels = (dot) => [dot & 255, (dot >> 8) & 255, (dot >> 16) & 255];
const apart = (a, b) => Math.hypot(...channels(a).map((v, i) => v - channels(b)[i]));

test('there is an oil for every provider the app ships with', () => {
  const shipped = read('providers.toml').split(/^\[providers\.(?=\w+\]$)/m).slice(1);
  // Two are better known by a shorter name
  const short = { 'Agent Zero API': 'Agent Zero', 'ChatGPT Codex': 'ChatGPT' };
  const names = shipped.map((one) => one.match(/^name = "(.+)"$/m)[1]).map((name) => short[name] ?? name);
  assert.deepEqual(KEYS.map((key) => OILS[key].name).sort(), names.sort());
  assert.deepEqual(ODD, ['grok', 'gravity', 'muse']);
});

test('no two oils burn alike, and each says what it takes to get it', () => {
  KEYS.forEach((key, i) => {
    const { name, note, glow } = { ...OILS[key], ...FIRES[key] };
    assert.ok(name && /\.$/.test(note), key);
    assert.ok(glow.every((part) => part > 0.3 && part < 1.4), key);
    for (const other of KEYS.slice(i + 1)) assert.ok(apart(FIRES[key].flame[2], FIRES[other].flame[2]) > 24, `${key} and ${other}`);
  });
  assert.equal(new Set(KEYS.map((key) => OILS[key].shade)).size, 16);
});

test('a bottle stands on its shelf, and one that needs care has a tag round its neck', () => {
  for (const key of KEYS) {
    const P = new Pix(60, 60);
    bottle(P, 30, 50, key);
    const on = [...P.d.keys()].filter((i) => P.d[i]).map((i) => [i % 60, Math.floor(i / 60)]);
    assert.equal(Math.max(...on.map(([, y]) => y)), 49 + Number(OILS[key].glass === 'keg'), `${key} floats or sinks`);
    assert.ok(Math.min(...on.map(([, y]) => y)) >= 18, `${key} is taller than its place on the shelf`);
    assert.ok(on.every(([x]) => x > 14 && x < 46), `${key} is wider than its place on the shelf`);
    assert.ok(P.d.includes(FIRES[key].flame[1]), `${key} shows none of its oil`);
    const tag = P.d.filter((dot) => dot === INK.y).length;
    assert.equal(tag > 40, ODD.includes(key), key);
  }
});

test('a bottle goes from its shelf over the fire and down beside the bowl, without a jump', () => {
  const places = { shelf: { x: 20, y: 40 }, over: { x: 240, y: 90 }, stand: { x: 260, y: 170 } };
  assert.deepEqual(journey(0, places), { ...places.shelf, turn: 0 });
  assert.deepEqual(journey(DOWN, places), { ...places.stand, turn: 0 });
  assert.deepEqual(journey(Infinity, places), { ...places.stand, turn: 0 });
  const pouring = journey(LIT, places);
  assert.deepEqual([pouring.x, pouring.y], [240, 90]);
  assert.ok(pouring.turn < -Math.PI / 2, 'it has to be upside down to pour');
  let was = journey(0, places);
  for (let age = 5; age <= DOWN + 50; age += 5) {
    const now = journey(age, places);
    assert.ok(Math.hypot(now.x - was.x, now.y - was.y) < 8 && Math.abs(now.turn - was.turn) < 0.1, `a jump at ${age} ms`);
    was = now;
  }
});

test('the fire is lit from below, and a letter keeps the colour of its own oil on the way up', () => {
  const blaze = new Blaze(25, 25);
  const rows = (n) => Array.from({ length: 25 }, (_, i) => n * 25 + i);
  for (let i = 0; i < 80; i += 1) blaze.step(3, 1, i * 60);
  const heat = (n) => rows(n).reduce((sum, i) => sum + blaze.heat[i], 0);
  assert.ok(heat(0) > heat(12) && heat(12) > heat(24), 'it cools as it climbs');
  assert.ok(heat(12) > 3, 'it reaches up to the middle');
  for (let i = 0; i < 6; i += 1) blaze.step(9, 1, i * 60);
  const burns = (n) => rows(n).filter((i) => blaze.heat[i] > 0.05).map((i) => blaze.oil[i]);
  assert.ok(burns(2).every((oil) => oil === 9), 'the new oil burns at the foot');
  assert.ok(burns(14).every((oil) => oil === 3), 'the old one is still above it');
  for (let i = 0; i < 60; i += 1) blaze.step(9, 0, i * 60);
  assert.ok(heat(5) < 0.5, 'without oil it goes out');
});

test('he, the bowl and the open bottle have room by the fire at every width', () => {
  for (const width of [320, 390, 600, 760, 981, 1279, 1280, 1366, 1440, 1920, 2560]) {
    const small = width < 760;
    const s = small ? 3 : 4;
    const margin = Math.max(20, Math.min(72, width * 0.05), (width - 1296) / 2);
    const inside = width - margin * 2;
    // Beside the shelves on a wide page, over them on a narrow one
    const beside = width >= 1280;
    const left = beside ? margin + Math.min(820, (inside - 28) / 2 + 200) + 28 : margin;
    const hearth = { x: left / s, y: 20, w: (width - margin - left) / s, h: (small ? 372 : 640) / s };
    const W = Math.ceil(width / s);
    const { fire, crest, stand, over, ground } = plan(hearth, small, W);
    assert.ok(crest.x - 18 >= 0, `he is cut off at ${width}`);
    assert.ok(fire - 33 >= crest.x + 10, `he stands in the bowl at ${width}`);
    assert.ok(stand.x + 11 <= W, `the bottle is cut off at ${width}`);
    assert.ok(over.y > hearth.y && over.y < ground - 60, 'it is poured from above');
  }
});
