import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { CAPITALS, KANA, caps, capsWide, glyph, type, typeWide } from '../public/js/ramen/letters.js';
import { Pix } from '../public/js/pixels.js';

/** The box of what is on a sheet: left, top, right, bottom. */
const box = (P) => {
  const on = [...P.d.keys()].filter((i) => P.d[i]);
  const [xs, ys] = [on.map((i) => i % P.w), on.map((i) => Math.floor(i / P.w))];
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
};

test('every little capital is five dots tall, and no two look alike', () => {
  const looks = new Set();
  for (const [letter, rows] of Object.entries(CAPITALS)) {
    assert.equal(rows.length, 5, letter);
    assert.equal(new Set(rows.map((row) => row.length)).size, 1, letter);
    looks.add(rows.join('/'));
  }
  // There is one circle for the letter and another for the number
  assert.equal(looks.size, Object.keys(CAPITALS).length);
  for (const letter of 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789') assert.ok(CAPITALS[letter], letter);
});

test('a price tag is as wide as it says it is, at any size', () => {
  for (const text of ['19 MS', 'OPEN', '0.00', 'rm']) {
    for (const u of [1, 2]) {
      const P = new Pix(120, 20);
      caps(P, text.toUpperCase(), 3, 4, 9, u);
      const [left, top, right, bottom] = box(P);
      assert.deepEqual([left, top, bottom], [3, 4, 4 + 5 * u - 1], text);
      assert.equal(right - left + 1, capsWide(text.toUpperCase(), u), text);
    }
  }
  assert.throws(() => caps(new Pix(9, 9), 'é', 0, 0, 1), /é/);
});

test('the signs in kana are nine dots square', () => {
  assert.deepEqual(Object.keys(KANA), ['ra', 'bar', 'tall', 'me', 'n']);
  for (const [name, rows] of Object.entries(KANA)) {
    assert.deepEqual([rows.length, ...new Set(rows.map((row) => row.length))], [9, 9], name);
    const P = new Pix(9, 9);
    glyph(P, rows, 0, 0, 7);
    assert.equal(P.d.filter((dot) => dot === 7).length, rows.join('').replaceAll('.', '').length);
  }
});

test('the pixel typeface is set dot for dot, with its shade behind it, and says how wide it came out', () => {
  browser('<html><body></body></html>');
  const plain = new Pix(120, 30);
  const wide = type(plain, 'PLEASE WAIT', 4, 6, 16, 5);
  const [left, top, right, bottom] = box(plain);
  assert.ok(left >= 3 && left <= 5 && top >= 6 && bottom <= 6 + 16, String([left, top, right, bottom]));
  assert.ok(Math.abs(right - left + 1 - wide) <= 1, `${right - left + 1} dots, not ${wide}`);
  const shaded = new Pix(120, 30);
  type(shaded, 'PLEASE WAIT', 4, 6, 16, 5, 8);
  assert.deepEqual([shaded.at(right, bottom), shaded.at(right + 1, bottom + 1)], [5, 8]);
  // What was written before is off the slate
  const other = new Pix(120, 30);
  type(other, '?', 4, 6, 16, 5);
  assert.ok(box(other)[2] < 20);
});

test('a word can be measured before it is written, so that it can be centred', () => {
  browser('<html><body></body></html>');
  const P = new Pix(200, 30);
  const size = 16;
  for (const text of ['PLEASE WAIT', 'oops', '7']) assert.equal(typeWide(text, size), type(P, text, 4, 4, size, 1), text);
  assert.ok(typeWide('PLEASE WAIT', size) > typeWide('PLEASE', size));
});
