import test from 'node:test';
import assert from 'node:assert/strict';
import { MITTEN, icePop, saucer, stranger } from '../public/js/ramen/strangers.js';
import { TOOLS, chef } from '../public/js/ramen/chefs.js';
import { Pix } from '../public/js/pixels.js';

const box = (P) => {
  const on = [...P.d.keys()].filter((i) => P.d[i]);
  const [xs, ys] = [on.map((i) => i % P.w), on.map((i) => Math.floor(i / P.w))];
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
};
const painted = (w, h, paint) => {
  const P = new Pix(w, h);
  paint(P);
  return P;
};
const differs = (a, b) => [...a.d.keys()].some((i) => a.d[i] !== b.d[i]);

test('the robot, the alien and the yeti stand on the ground, each in a place 24 dots wide', () => {
  for (const who of ['tin', 'slime', 'fur']) {
    const P = painted(60, 50, (Q) => stranger(Q, who, 16, 44));
    const [left, top, right, bottom] = box(P);
    assert.equal(bottom, 43, who);
    assert.ok(left >= 16 && right < 40 && top > 18, `${who}: ${[left, top, right, bottom]}`);
  }
});

test('each of them looks about, blinks, and brings something for the rain', () => {
  for (const who of ['tin', 'slime', 'fur']) {
    const [still, ...others] = [{}, { look: 1 }, { look: -1 }, { shut: true }, { wet: true }].map((does) => painted(60, 60, (P) => stranger(P, who, 16, 54, does)));
    for (const other of others) assert.ok(differs(still, other), who);
    // An umbrella each, one for each eye, or one on the head
    assert.ok(box(others.at(-1))[1] < box(still)[1], who);
  }
  // A key in the side of the robot goes round
  const keys = [0, 0.8, 1.57].map((key) => painted(60, 60, (P) => stranger(P, 'tin', 16, 54, { key })));
  assert.ok(differs(keys[0], keys[1]) && differs(keys[1], keys[2]));
});

test('behind a counter each of them has a hat that is too small, and shows how they are getting on', () => {
  for (const agent of [1, 2, 3]) {
    const [on, ...faces] = ['on', 'shut', 'glad', 'load'].map((face) => painted(90, 90, (P) => chef(P, agent, 44, 80, { face })));
    for (const face of faces) assert.ok(differs(on, face), String(agent));
    const [left, top, right] = box(on);
    assert.ok(right - left < 70 && top > 5, `${agent}: ${[left, top, right]}`);
  }
  for (const tool of ['ladle', 'cleaver', 'shaker', 'sticks']) {
    const P = painted(40, 40, (Q) => TOOLS[tool](Q, 20, 30));
    assert.ok(box(P)[1] < 20, tool);
  }
});

test('a pose is drawn once, and the same one looks the same wherever it is put', () => {
  const [here, there] = [[16, 44], [21, 40]].map(([x, y]) => painted(70, 60, (P) => stranger(P, 'fur', x, y, { look: 1 })));
  for (let y = 0; y < 40; y += 1) for (let x = 0; x < 60; x += 1) assert.equal(here.at(x, y + 4), there.at(x + 5, y));
});

test('two of them share a lift home, with supper in a bag underneath', () => {
  const [bare, packed] = [false, true].map((bag) => painted(60, 60, (P) => saucer(P, 1, 2, 0, { bag })));
  assert.ok(box(bare)[3] < 36 && box(packed)[3] > 44);
  const [left, , right] = box(packed);
  assert.ok(left >= 0 && right < 54);
  const later = painted(60, 60, (P) => saucer(P, 1, 2, 900, { bag: true }));
  assert.ok(differs(packed, later));
});

test('an ice pop gets shorter when it is bitten, and a mitten is for a left or a right hand', () => {
  const [whole, bitten] = [false, true].map((bite) => painted(20, 20, (P) => icePop(P, 5, 4, bite)));
  assert.ok(differs(whole, bitten));
  assert.equal(new Set(MITTEN.map((row) => row.length)).size, 1);
  assert.notDeepEqual(MITTEN, MITTEN.map((row) => [...row].reverse().join('')));
});
