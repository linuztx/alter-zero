import test from 'node:test';
import assert from 'node:assert/strict';
import { Pix, clamp, ease, ink, lerp, mixInk, pickInk, smooth } from '../public/js/pixels.js';
import { CREST, blocks } from '../public/js/mascots.js';

const bytes = (colour) => [...new Uint8Array(new Uint32Array([colour]).buffer)];

test('rough ground has no steps in it, and is the same every time', () => {
  const at = Array.from({ length: 400 }, (_, i) => smooth(i / 40, 2.3, 7));
  assert.ok(Math.max(...at) - Math.min(...at) > 0.4);
  at.slice(1).forEach((v, i) => assert.ok(v >= 0 && v <= 1 && Math.abs(v - at[i]) < 0.05));
  assert.equal(smooth(3.4, 2.3, 7), smooth(3.4, 2.3, 7));
  assert.notEqual(smooth(3.4, 2.3, 7), smooth(3.4, 2.3, 8));
});

test('an ink is stored as the canvas wants it: red, green, blue, opaque', () => {
  assert.deepEqual(bytes(ink('#12ab5c')), [0x12, 0xab, 0x5c, 255]);
});

test('mixing two inks meets both ends', () => {
  const a = ink('#102030'), b = ink('#d0c0b0');
  assert.equal(mixInk(a, b, 0), a);
  assert.equal(mixInk(a, b, 1), b);
  assert.deepEqual(bytes(mixInk(a, b, 0.5)), [0x70, 0x70, 0x70, 255]);
});

test('a shade is always one of the ramp\'s inks, however far off the ramp it is asked for', () => {
  const ramp = [1, 2, 3];
  for (let v = -4; v < 8; v += 0.1) {
    for (let i = 0; i < 16; i += 1) assert.ok(ramp.includes(pickInk(ramp, v, i & 3, i >> 2)), String(v));
  }
});

test('a shade between two inks is a weave of both, in proportion', () => {
  const lighter = (v) => {
    let n = 0;
    for (let i = 0; i < 16; i += 1) n += pickInk([0, 1], v, i & 3, i >> 2);
    return n;
  };
  assert.equal(lighter(0), 0);
  assert.equal(lighter(0.25), 4);
  assert.equal(lighter(0.5), 8);
  assert.equal(lighter(0.75), 12);
});

test('drawing off the edge of a sheet is ignored, not wrapped to the next row', () => {
  const sheet = new Pix(4, 3);
  sheet.dot(-1, 1, 9);
  sheet.dot(4, 1, 9);
  sheet.dot(1, 3, 9);
  assert.ok(sheet.d.every((c) => c === 0));
  sheet.rect(-2, -2, 4, 4, 7);
  assert.deepEqual([...sheet.d], [7, 7, 0, 0, 7, 7, 0, 0, 0, 0, 0, 0]);
});

test('a line reaches both of its ends', () => {
  const sheet = new Pix(5, 5);
  sheet.line(0, 4, 4, 0, 3);
  assert.equal(sheet.d[4 * 5], 3);
  assert.equal(sheet.d[4], 3);
});

test('sprites are typed as rows of letters, and can face the other way', () => {
  const sheet = new Pix(3, 1);
  sheet.art(['ab.'], { a: 1, b: 2 }, 0, 0);
  assert.deepEqual([...sheet.d], [1, 2, 0]);
  sheet.clear();
  sheet.art(['ab.'], { a: 1, b: 2 }, 0, 0, true);
  assert.deepEqual([...sheet.d], [0, 2, 1]);
});

test('a mascot with a seam has it all the way round him, and in his eyes', () => {
  const [blue, seam] = [ink('#89b4fa'), ink('#1a0b1f')];
  for (const u of [1, 2]) {
    const P = new Pix(22 * u, 16 * u);
    const at = (x, y) => P.d[y * P.w + x];
    P.mascot(CREST.rest, 2 * u, 2 * u, u, blue, seam);
    const him = [...P.d.keys()].filter((i) => P.d[i] === blue);
    assert.equal(him.length, blocks(CREST.rest).reduce((n, [, , w, h]) => n + w * h, 0) * u * u);
    for (const i of him) for (const next of [i - 1, i + 1, i - P.w, i + P.w]) assert.notEqual(P.d[next], 0);
    // An eye is two dots by two, four and twelve dots across, on the second row of cells
    for (const left of [4, 12]) {
      for (let x = 0; x < 2 * u; x += 1) for (let y = 0; y < 2 * u; y += 1) assert.equal(at((2 + left) * u + x, (2 + 4) * u + y), seam);
    }
  }
});

test('one sheet pasted on another leaves its clear dots clear, and stays inside', () => {
  const sheet = new Pix(3, 2);
  sheet.rect(0, 0, 3, 2, 9);
  const patch = new Pix(2, 2);
  patch.dot(0, 0, 1);
  patch.dot(1, 1, 2);
  sheet.paste(patch, 0, 0);
  assert.deepEqual([...sheet.d], [1, 9, 9, 9, 2, 9]);
  sheet.paste(patch, 2, 1);
  assert.deepEqual([...sheet.d], [1, 9, 9, 9, 2, 1]);
});

test('a sheet pasted or typed at half a dot lands on a whole one, and either can face the other way', () => {
  const sheet = new Pix(4, 1);
  const patch = new Pix(2, 1);
  patch.dot(0, 0, 1);
  patch.dot(1, 0, 2);
  sheet.paste(patch, 0.6, 0.4);
  assert.deepEqual([...sheet.d], [0, 1, 2, 0]);
  sheet.clear();
  sheet.paste(patch, 1, 0, true);
  assert.deepEqual([...sheet.d], [0, 2, 1, 0]);
  sheet.clear();
  sheet.art(['ab'], { a: 1, b: 2 }, 1.6, -0.4);
  assert.deepEqual([...sheet.d], [0, 0, 1, 2]);
});

test('a sheet begins as a copy of what stands still, and can be dimmed where it isn\'t clear', () => {
  const [red, night] = [ink('#ff0000'), ink('#0000ff')];
  const ground = new Pix(3, 2);
  ground.dot(1, 1, red);
  const sheet = new Pix(3, 2);
  sheet.rect(0, 0, 3, 2, night);
  sheet.copy(ground);
  assert.deepEqual([...sheet.d], [0, 0, 0, 0, red, 0]);
  sheet.dim(night, 0.25);
  assert.deepEqual([...sheet.d], [0, 0, 0, 0, mixInk(red, night, 0.25), 0]);
  assert.equal(ground.at(1, 1), red, 'what it was copied from is left alone');
});

test('a dot can be read back, and there is nothing beyond the edge', () => {
  const sheet = new Pix(2, 2);
  sheet.dot(1, 1, 7);
  assert.equal(sheet.at(1, 1), 7);
  for (const [x, y] of [[0, 0], [2, 1], [1, 2], [-1, 1], [1, -1]]) assert.equal(sheet.at(x, y), 0);
});

test('a disc is round, the same on every side, and can be shaded by place', () => {
  const sheet = new Pix(21, 21);
  sheet.disc(10, 10, 8, 5);
  const filled = sheet.d.filter((c) => c === 5).length;
  assert.ok(Math.abs(filled - Math.PI * 64) < 12, String(filled));
  for (let y = 0; y < 21; y += 1) {
    for (let x = 0; x < 21; x += 1) {
      assert.equal(sheet.at(x, y), sheet.at(20 - x, y));
      assert.equal(sheet.at(x, y), sheet.at(y, x));
    }
  }
  sheet.disc(10, 10, 8, (x) => (x < 10 ? 1 : 2));
  assert.deepEqual([sheet.at(4, 10), sheet.at(16, 10)], [1, 2]);
});

test('an oval fills its box, lies flat or stands up, and can be shaded by place', () => {
  const sheet = new Pix(31, 21);
  sheet.oval(15, 10, 14, 6, 5);
  const filled = sheet.d.filter((c) => c === 5).length;
  assert.ok(Math.abs(filled - Math.PI * 14 * 6) < 16, String(filled));
  assert.deepEqual([sheet.at(1, 10), sheet.at(29, 10), sheet.at(15, 4), sheet.at(15, 16)], [5, 5, 5, 5]);
  assert.deepEqual([sheet.at(0, 10), sheet.at(15, 3), sheet.at(2, 4)], [0, 0, 0]);
  sheet.oval(15, 10, 6, 9, (x, y) => (y < 10 ? 1 : 2));
  assert.deepEqual([sheet.at(15, 2), sheet.at(15, 18)], [1, 2]);
});

test('a box has an edge all the way round and its light from above', () => {
  const sheet = new Pix(6, 5);
  sheet.box(0, 0, 6, 5, [1, 2, 3], 9);
  assert.deepEqual([...sheet.d], [
    9, 9, 9, 9, 9, 9,
    9, 1, 1, 1, 1, 9,
    9, 2, 2, 2, 3, 9,
    9, 3, 3, 3, 3, 9,
    9, 9, 9, 9, 9, 9,
  ]);
});

test('clamp and ease stay inside their ends', () => {
  assert.equal(clamp(9, 0, 5), 5);
  assert.equal(clamp(-9, 0, 5), 0);
  assert.equal(ease(-1), 0);
  assert.equal(ease(0.5), 0.5);
  assert.equal(ease(2), 1);
  assert.equal(lerp(10, 20, 0.25), 12.5);
});
