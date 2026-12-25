import test from 'node:test';
import assert from 'node:assert/strict';
import { flames } from '../public/js/dungeon/fire.js';
import { HUE, Room, flicker, kindle, lamp, shine } from '../public/js/dungeon/light.js';
import { STONE, arch, bricks, moss, paving, pillar } from '../public/js/dungeon/stone.js';
import { Pix, ink, rnd } from '../public/js/pixels.js';

const bytes = (dot) => [dot & 255, (dot >> 8) & 255, (dot >> 16) & 255];

/** A wall of every shade there is, by day. */
function wall(w = 60, h = 40) {
  const P = new Pix(w, h);
  for (let i = 0; i < w * h; i += 1) P.d[i] = ink(`#${[1, 2, 3].map((k) => Math.floor(rnd(i, k) * 256).toString(16).padStart(2, '0')).join('')}`);
  return P;
}

const copyOf = (sheet) => {
  const copy = new Pix(sheet.w, sheet.h);
  copy.copy(sheet);
  return copy;
};

test('without a lamp a room is dark, and by a lamp what it was painted', () => {
  const day = new Pix(80, 40);
  day.rect(0, 0, 80, 40, ink('#808080'));
  const night = copyOf(day);
  shine(night, [lamp(40, 20, 18, 1)]);
  const [corner, middle] = [bytes(night.at(1, 1)), bytes(night.at(40, 20))];
  assert.ok(Math.max(...corner) < 45, `${corner} in the corner`);
  assert.ok(Math.min(...middle) > 60 && middle[0] > 128, `${middle} at the lamp`);
  // Firelight is warm, and the dark is blue
  assert.ok(middle[0] > middle[2] && corner[2] > corner[0]);
});

test('the edge of the light is woven, and never lighter further out', () => {
  const P = new Pix(120, 4);
  P.rect(0, 0, 120, 4, ink('#ffffff'));
  shine(P, [lamp(0, 2, 110, 1, HUE.wisp)]);
  const rows = (x) => [0, 1, 2, 3].map((y) => bytes(P.at(x, y))[1]);
  const mean = (from) => { let sum = 0; for (let x = from; x < from + 8; x += 1) sum += rows(x).reduce((a, b) => a + b); return sum; };
  for (let x = 0; x < 104; x += 8) assert.ok(mean(x) >= mean(x + 8), `at ${x}`);
  assert.ok(Array.from({ length: 100 }, (_, x) => new Set(rows(x)).size).filter((n) => n > 1).length > 30, 'it falls in bands');
});

test('a lamp added to a lit room gives what lighting it with all of them would', () => {
  const day = wall();
  const still = [lamp(12, 10, 30, 1.1), lamp(50, 30, 22, 0.7, HUE.dawn)];
  const moving = [lamp(30.4, 18.2, 16, 0.9, HUE.wisp), lamp(36, 24, 12, 1.2)];
  const all = copyOf(day);
  shine(all, [...still, ...moving]);
  const added = copyOf(day);
  shine(added, still);
  for (const one of moving) kindle(added, day, one);
  for (let i = 0; i < all.d.length; i += 1) {
    const [a, b] = [bytes(all.d[i]), bytes(added.d[i])];
    // Each time it is stored a shade is rounded down
    a.forEach((v, k) => assert.ok(Math.abs(v - b[k]) <= 2, `dot ${i}: ${a} and ${b}`));
  }
});

test('light falls on no dot that isn\'t there, and a lamp may be off the sheet', () => {
  const day = wall(20, 20);
  day.rect(4, 4, 6, 6, 0);
  for (const at of [[10, 10], [-5, 10], [200, 200]]) {
    const lit = copyOf(day);
    shine(lit, [lamp(...at, 15, 1)]);
    kindle(lit, day, lamp(...at, 15, 1));
    assert.equal(lit.at(5, 5), 0);
    assert.equal(lit.at(15, 15) >>> 24, 255);
  }
});

test('a lamp that is out changes nothing', () => {
  const day = wall(20, 20);
  const lit = copyOf(day);
  for (const [reach, strength] of [[0, 1], [10, 0], [-4, 1]]) kindle(lit, day, lamp(10, 10, reach, strength));
  assert.deepEqual(lit.d, day.d);
});

test('a room is painted once, and lit a few times, however long it is looked at', () => {
  const room = new Room();
  const sheet = new Pix(40, 30);
  let painted = 0;
  const paint = (P) => { painted += 1; P.rect(0, 0, 40, 30, ink('#c0b0a0')); };
  const torch = lamp(20, 15, 12, 1, HUE.fire, 2);
  const looks = new Set();
  for (let t = 0; t < 9000; t += 60) {
    room.show(sheet, t, ['a'], paint, [torch]);
    looks.add(sheet.d.join());
  }
  assert.equal(painted, 1);
  assert.ok(looks.size > 1 && looks.size <= 6, `${looks.size} different looks`);
  assert.equal(room.day.at(3, 3), ink('#c0b0a0'), 'it is kept by day too, for the lamps that move');
  room.show(sheet, 0, ['b'], paint, [torch]);
  assert.equal(painted, 2);
});

test('a room is lit again when one of its lamps changes, and not painted again', () => {
  const room = new Room();
  const sheet = new Pix(40, 30);
  let painted = 0;
  const paint = (P) => { painted += 1; P.rect(0, 0, 40, 30, ink('#c0b0a0')); };
  const look = (...lamps) => { room.show(sheet, 0, [], paint, lamps); return sheet.d.join(); };
  const dim = look(lamp(20, 15, 12, 0.5));
  assert.notEqual(look(lamp(20, 15, 12, 1)), dim);
  assert.equal(look(lamp(20, 15, 12, 0.5)), dim);
  assert.equal(painted, 1);
});

test('a flame only just moves its light', () => {
  for (let t = 0; t < 4000; t += 13) assert.ok(Math.abs(flicker(t, t % 7) - 1) < 0.05);
});

test('a wall, a floor and a pillar leave no hole in the room', () => {
  for (const look of Object.keys(STONE)) {
    const P = new Pix(90, 70);
    bricks(P, 0, 0, 90, 50, look);
    paving(P, 50, 20, look);
    pillar(P, 40, 0, 52, look);
    moss(P, 0, 10, 90, 30, 6, 2);
    assert.ok(P.d.every(Boolean), look);
  }
});

test('an arch shows what is behind it, and its rim is stone', () => {
  const [behind, rim] = [ink('#123456'), new Set(STONE.gate)];
  const P = new Pix(80, 80);
  arch(P, 40, 70, 15, 40, 'gate', behind);
  assert.equal(P.at(40, 60), behind);
  assert.equal(P.at(40, 32), behind, 'its top is round');
  assert.notEqual(P.at(27, 32), behind);
  assert.ok(rim.has(P.at(22, 60)) && rim.has(P.at(58, 60)));
  assert.equal(P.at(40, 72), 0, 'it stands on the floor');
});

test('a flame stands on its base, leans, and stays in the colours of what it burns', () => {
  const colours = ['#ffffff', '#ff0000', '#00ff00', '#0000ff', '#ffff00', '#00ffff'].map(ink);
  for (let t = 0; t < 3000; t += 170) {
    const P = new Pix(40, 40);
    flames(P, 20, 30, 6, 20, t, 1, colours);
    assert.ok(P.d.every((dot) => !dot || colours.includes(dot)));
    assert.ok(P.at(20, 30), `nothing at its foot at ${t}`);
    for (let x = 0; x < 40; x += 1) assert.equal(P.at(x, 31), 0);
  }
});

test('a room whose lamps are steady is lit once', () => {
  const room = new Room();
  const seen = new Set();
  const look = room.look.bind(room);
  let lit = 0;
  room.look = (...what) => { lit += 1; return look(...what); };
  for (let t = 0; t < 900; t += 50) {
    const sheet = new Pix(30, 20);
    room.show(sheet, t, [], (P) => P.rect(0, 0, 30, 20, 0xffffffff), [lamp(10, 10, 12, 1)]);
    seen.add(sheet.d.join());
  }
  assert.deepEqual([lit, seen.size], [1, 1]);
});
