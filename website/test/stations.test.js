// Who there is on the radio (public/js/moon/stations.js), its needle (needle.js) and the set itself (receiver.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';
import { Needle } from '../public/js/moon/needle.js';
import { aerial, receiver, wheel } from '../public/js/moon/receiver.js';
import { STATIONS, sign } from '../public/js/moon/stations.js';

test('every station says how you pay for it', () => {
  assert.equal(STATIONS.length, 16);
  assert.equal(new Set(STATIONS.map(({ name }) => name)).size, 16);
  for (const { name, pay } of STATIONS) assert.match(pay, /^[A-Z].*\.$/, name);
  // Two of them are on your own machine, and three are not official: those say so
  assert.deepEqual(STATIONS.filter(({ near }) => near).map(({ name }) => name), ['Ollama', 'LM Studio']);
  const unofficial = STATIONS.filter(({ shaky }) => shaky);
  assert.equal(unofficial.length, 3);
  for (const { name, pay } of unofficial) assert.match(pay, /not documented|may restrict|not official/, name);
});

test('a name is written in its own letters, on two lines where it is too long for one', () => {
  for (const { name } of STATIONS) {
    for (const cols of [36, 44, 82]) {
      const { cells, wide } = sign(name, cols);
      const own = name.toUpperCase().replaceAll(' ', '');
      assert.ok(cells.length > own.length * 5);
      assert.deepEqual(new Set(cells.map(({ letter }) => letter)), new Set(own));
      // In the middle of the window, and never further out than it says
      const xs = cells.map(({ x }) => x);
      assert.ok(Math.max(...xs) <= wide / 2 && Math.min(...xs) >= -wide / 2, name);
      if (name.includes(' ') && name.length * 4 - 1 > cols) assert.ok(wide < name.length * 4 - 1, `${name} in ${cols}`);
      assert.ok(cells.every(({ when }) => when >= 0 && when <= 1));
    }
  }
  assert.equal(sign('Ollama', 82), sign('Ollama', 82), 'and it is only worked out once');
});

test('the needle runs past everybody in between, and stops where it should', () => {
  for (const [from, to] of [[0, 15], [15, 0], [3, 4], [9, 2]]) {
    const needle = new Needle();
    needle.at = from;
    let t = 1000;
    needle.run(to, t);
    const seen = [];
    let arrived = 0;
    while (t < 2400) {
      t += 50;
      arrived += needle.run(to, t);
      seen.push(needle.at);
    }
    assert.equal(needle.at, to);
    assert.equal(arrived, 1, 'it says so once, when it gets there');
    for (let i = 1; i < seen.length; i += 1) assert.ok((seen[i] - seen[i - 1]) * Math.sign(to - from) >= 0, 'it never turns round');
  }
  // Without motion it is there at once
  const still = new Needle();
  assert.equal(still.run(7, 4000, true), true);
  assert.equal(still.at, 7);
  // And after a while off screen it doesn't jump
  const slept = new Needle();
  slept.run(12, 0);
  slept.run(12, 60000);
  assert.ok(slept.at < 4);
});

test('the set has round corners, a window and sixteen numbers', () => {
  const [set, window, dial, bank] = [{ x: 10, y: 20, w: 200, h: 100 }, { x: 16, y: 25, w: 188, h: 34 }, { x: 34, y: 63, w: 152, h: 14 }, { x: 16, y: 82, w: 120, h: 24 }];
  const P = new Pix(230, 140);
  receiver(P, { set, window, dial, bank, r: 9, ends: 2, shade: 14 });
  assert.equal(P.at(10, 20), 0);
  assert.equal(P.at(209, 20), 0);
  assert.ok(P.at(110, 21));
  // The big marks on the scale are where the stations are: one at each of its ends, and the rest evenly between them
  const marks = [];
  for (let x = 0; x < P.w; x += 1) if (P.at(x, 63 + 5) === INK.R && P.at(x, 63 + 2) === INK.R) marks.push(x);
  assert.equal(marks.length, 16);
  assert.ok(Math.abs(marks[0] - (dial.x + 2)) <= 1 && Math.abs(marks[15] - (dial.x + dial.w - 2)) <= 1, `${marks}`);
  marks.slice(1).forEach((x, i) => assert.ok(Math.abs(x - marks[i] - (dial.w - 4) / 15) <= 1));
});

test('the aerial ends in a red ball, wherever it leans', () => {
  for (const lean of [-0.6, 0, 0.4, 1.32]) {
    const P = new Pix(120, 80);
    const [x, y] = aerial(P, 60, 60, lean, 36);
    assert.ok(Math.abs(Math.hypot(x - 60, y - 58) - 36) < 1e-6);
    assert.equal(P.at(Math.round(x), Math.round(y)), INK.t);
    assert.ok(P.at(60, 58), 'and it stands on something');
  }
  // The wheel turns with the needle
  const [one, other] = [0, 0.7].map((at) => { const P = new Pix(20, 30); wheel(P, 4, 4, 20, at, 6); return [...P.d].join(); });
  assert.notEqual(one, other);
});
