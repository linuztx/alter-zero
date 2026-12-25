import test from 'node:test';
import assert from 'node:assert/strict';
import { Creature } from '../public/js/dungeon/code.js';
import { GRID, LAIR, MONSTERS, SOLE } from '../public/js/dungeon/monsters.js';
import { BLOW, STEPS, plan, progress } from '../public/js/dungeon/pit.js';
import { placed } from '../public/js/dungeon/speech.js';
import { INK } from '../public/js/paints.js';

const NAMES = Object.keys(MONSTERS);
const TORCH = [-60, 500];
const made = (name, t = 0, look = {}) => {
  const it = new Creature(GRID.cols, GRID.rows, GRID.x, GRID.y);
  const parts = MONSTERS[name].shape(it, t, TORCH, { x: 320, seen: 0, ...look });
  return { it, parts, rows: Array.from({ length: GRID.rows }, (_, j) => it.letters.slice(j * GRID.cols, (j + 1) * GRID.cols).join('')) };
};
const count = (rows) => rows.join('').replace(/ /g, '').length;

test('three monsters stand in the pit, each whole and on its feet', () => {
  assert.deepEqual(NAMES, ['one', 'two', 'three']);
  for (const name of NAMES) {
    for (let t = 0; t < 9000; t += 1300) {
      const { rows } = made(name, t);
      assert.ok(count(rows) > 600, `${name} is made of ${count(rows)} characters`);
      const last = rows.findLastIndex((row) => row.trim());
      const feet = GRID.y + last * 15;
      assert.ok(feet > SOLE - 48 && feet < LAIR.h, `the feet of ${name} are at ${feet}`);
    }
  }
});

test('the first is one row longer than it thinks, and the last one is late', () => {
  for (let t = 0; t < 6000; t += 700) {
    const { rows: body } = made('one', t).parts;
    // A head and 21 rows
    assert.equal(body.length, 22);
    const gap = (k) => Math.hypot(body[k][0] - body[k - 1][0], body[k][1] - body[k - 1][1]);
    for (let k = 2; k < 21; k += 1) assert.ok(gap(21) > gap(k) + 8, `${gap(21)} is no wider than ${gap(k)}`);
  }
});

test('the second is only there while nobody looks', () => {
  const whole = count(made('two', 700).rows);
  const half = count(made('two', 700, { seen: 0.5 }).rows);
  assert.ok(half < whole * 0.6 && half > whole * 0.35, `${half} of ${whole}`);
  assert.equal(count(made('two', 700, { seen: 1 }).rows), 0);
});

test('the third has two heads, and each looks at the other', () => {
  const { heads, eyes } = made('three', 300).parts;
  assert.equal(heads.length, 2);
  assert.ok(heads[0][0] < heads[1][0]);
  assert.deepEqual(eyes.map(({ side }) => side), [1, -1]);
});

test('what is left of each is drawn with inks we have, on two feet', () => {
  for (const name of NAMES) {
    const { remains } = MONSTERS[name];
    assert.ok(remains.every((row) => row.length === remains[0].length && [...row].every((letter) => letter === '.' || INK[letter])), name);
    assert.equal(remains.at(-1).match(/K+/g).length, 2, name);
  }
});

test('a fight goes through its eight steps in order, and the clock on the screen ends where the text says', () => {
  const seen = [];
  for (let ms = 0; ms <= STEPS.at(-1); ms += 50) seen.push(progress(ms, 21));
  assert.deepEqual([...new Set(seen.map(({ step }) => step))], [1, 2, 3, 4, 5, 6, 7, 8]);
  assert.deepEqual([seen[0].took, seen.at(-1).took], [0, 21]);
  for (let i = 1; i < seen.length; i += 1) assert.ok(seen[i].took >= seen[i - 1].took);
  // It is hit when the change is shown, not before
  assert.equal(progress(BLOW - 1, 21).step, 4);
  assert.equal(progress(BLOW, 21).step, 5);
});

test('the pit has room for whoever is in it, at every width', () => {
  for (const [width, ring] of [[320, { x: 20, w: 280, h: 371 }], [390, { x: 20, w: 350, h: 452 }], [600, { x: 30, w: 540, h: 640 }], [760, { x: 38, w: 684, h: 720 }], [1181, { x: 59, w: 420, h: 760 }], [1440, { x: 72, w: 610, h: 790 }], [2560, { x: 632, w: 610, h: 790 }]]) {
    const s = width < 760 ? 3 : 4;
    const small = width < 760;
    const box = { x: ring.x / s, y: 200 / s, w: ring.w / s, h: ring.h / s };
    const at = plan(box, small, s, Math.ceil((200 + ring.h + 60) / s));
    assert.ok(at.lair.x >= ring.x - 1 && at.lair.x + LAIR.w * at.lair.k <= ring.x + ring.w + 1, `it is too wide at ${width}`);
    assert.ok(Math.abs(at.lair.y + SOLE * at.lair.k - at.ground * s) < 8, `it floats at ${width}`);
    assert.ok(at.crest.x - 17 >= 0 && at.crest.y > at.ground, `Crest is cut off at ${width}`);
    if (small) assert.equal(at.balcony, undefined);
    else assert.ok(at.balcony.half <= box.w / 2 + 1 && at.lair.y > (at.balcony.y + 6) * s, `it stands in the balcony at ${width}`);
  }
});

test('what somebody says stays in the picture, and points at them', () => {
  for (const room of [320, 390, 1440]) {
    for (let x = -40; x < room + 60; x += 17) {
      for (const lean of [-1.7, 0, 0.8]) {
        const { left, wide, tail } = placed(150, x, lean, room);
        assert.ok(left >= 4 && left + wide <= room - 4, `${left} to ${left + wide} in ${room}`);
        assert.ok(tail >= left + 12 && tail + 12 <= left + wide - 12);
        assert.ok([left, wide, tail].every((v) => v % 4 === 0));
      }
    }
  }
});
