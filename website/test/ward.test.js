import test from 'node:test';
import assert from 'node:assert/strict';
import { HE, KEYS, OWL, YOU, hang, holder, showing } from '../public/js/dungeon/keys.js';
import { owl } from '../public/js/dungeon/owl.js';
import { SPEECH, placed } from '../public/js/dungeon/speech.js';
import { plan } from '../public/js/dungeon/ward.js';
import { INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';
import { read } from '../testkit/repo.js';

const NAMES = Object.keys(KEYS);
const held = (mode, rule = false) => NAMES.map((key) => holder(key, { mode, rule }));

test('each mode gives him more to do alone, and he can always read', () => {
  assert.deepEqual(NAMES, ['read', 'change', 'run', 'rm']);
  assert.deepEqual(held('manual'), [HE, YOU, YOU, YOU]);
  assert.deepEqual(held('edit'), [HE, HE, YOU, YOU]);
  assert.deepEqual(held('auto'), [HE, HE, OWL, OWL]);
  assert.deepEqual(held('master'), [HE, HE, HE, HE]);
  // "Don't ask again" is about that one command
  assert.deepEqual(held('edit', true), [HE, HE, HE, YOU]);
});

test('the screen shows what was asked, how it went, and either a prompt or the composer', () => {
  const on = (key, answer, owlSaid = '') => [...showing({ key, answer, owl: owlSaid })].sort();
  assert.deepEqual(on('', ''), ['base', 'idle']);
  assert.deepEqual(on('read', 'yes'), ['base', 'done', 'read']);
  assert.deepEqual(on('change', 'ask'), ['askChange', 'change', 'wait']);
  assert.deepEqual(on('run', 'check'), ['base', 'run', 'wait']);
  assert.deepEqual(on('run', 'no'), ['base', 'no', 'refused', 'run']);
  // It says who said no
  assert.deepEqual(on('rm', 'no', 'no'), ['base', 'denied', 'no', 'rm']);
  assert.deepEqual(on('rm', 'no'), ['base', 'no', 'refused', 'rm']);
  assert.deepEqual(on('rm', 'gone'), ['base', 'done', 'rm']);
});

test('four keys that nobody would mix up, each as long as its place under the beam', () => {
  const drawn = NAMES.map((key) => {
    const P = new Pix(40, 40);
    hang(P, 20, 4, key);
    const on = [...P.d.keys()].filter((i) => P.d[i]).map((i) => [i % 40, Math.floor(i / 40)]);
    assert.ok(Math.min(...on.map(([x]) => x)) >= 13 && Math.max(...on.map(([x]) => x)) <= 27, key);
    assert.equal(Math.max(...on.map(([, y]) => y)), 30, key);
    return P.d;
  });
  drawn.forEach((one, i) => drawn.slice(i + 1).forEach((other) => assert.ok(one.filter((dot, n) => dot !== other[n]).length > 60)));
});

test('the owl sleeps with her eyes shut, and wakes to read', () => {
  const gold = (mood) => {
    const P = new Pix(60, 60);
    owl(P, 30, 55, 700, mood, { still: true });
    return P.d.filter((dot) => dot === INK.y).length;
  };
  assert.ok(gold('sleep') < gold('read') - 30, `${gold('sleep')} and ${gold('read')}`);
});

test('a shut eye is a lid with a thin line on it, not a blank disc in a white ring', () => {
  const P = new Pix(60, 60);
  owl(P, 30, 55, 700, 'sleep', { still: true });
  for (const x of [24, 36]) {
    const eye = [];
    for (let j = -5; j <= 5; j += 1) for (let i = -5; i <= 5; i += 1) if (Math.hypot(i, j) <= 5) eye.push([i, j, P.d[(27 + j) * 60 + x + i]]);
    assert.ok(!eye.some(([,, dot]) => dot === INK.S || dot === INK.y), 'the white of her eye shows');
    const line = eye.filter(([i, j, dot]) => dot === INK.K && Math.hypot(i, j) < 4.5);
    assert.deepEqual([...new Set(line.map(([i]) => i))].sort((a, b) => a - b), [-3, -2, -1, 0, 1, 2, 3], 'there is no line across it');
    assert.equal(line.length, 7, 'the line is thin');
    assert.ok(line.every(([, j]) => j <= 1), 'the shelf on a phone would hide it');
  }
});

/** The three of them in a window this wide, and how big a dot is there. */
function floor(width) {
  const small = width < 981;
  const s = width < 760 ? 3 : 4;
  const margin = Math.max(20, Math.min(72, width * 0.05), (width - 1296) / 2);
  const stage = { x: margin / s, y: 60, w: (width - margin * 2) / s, h: (width < 760 ? 552 : small ? 736 : 476) / s };
  return { small, s, stage, at: plan(stage, small) };
}

test('all three who may hold a key are in the picture, at every width', () => {
  for (const width of [320, 390, 600, 760, 980, 981, 1180, 1440, 1920, 2560]) {
    const { small, s, stage, at } = floor(width);
    assert.equal(at.places.length, 3);
    const W = Math.ceil(width / s);
    for (const { x, y } of at.places) assert.ok(x > 16 && x < W - 16 && y >= stage.y);
    const reach = small ? 12 : 23;
    assert.ok(at.crest.x - reach >= 0 && at.crest.x + reach <= W, `Crest is cut off at ${width}`);
    if (small) at.places.slice(1).forEach(({ y }, i) => assert.ok(y - at.places[i].y > 45, 'the shelves are too close'));
    else assert.ok(at.ground - at.places[0].y > 60, 'the keys touch the floor');
  }
});

test('what the owl says is beside her head, and clear of the names of the keys over her', () => {
  const [, top, high] = read('website/public/style.css').match(/^\.key \{[^}]*? top: (\d+)px;[^}]*? height: (\d+)px;/m).map(Number);
  for (const width of [981, 1180, 1440, 1920, 2560]) {
    const { s, stage, at: { places, ground, words } } = floor(width);
    assert.ok(words.y * s - SPEECH.above >= stage.y * s + top + high, `her words are on the names at ${width}`);
    // Her head is fifteen dots to a side, and shakes when she says no
    for (const [text, lean] of [[38, -0.9], [19, -0.5], [38, -0.6]]) {
      const { left, tail } = placed(text, words.x * s, lean, width);
      assert.ok(left - 4 >= (places[OWL].x + 15) * s, `her words are on her head at ${width}`);
      assert.ok(tail <= (places[OWL].x + 22) * s, 'nobody would think it was her');
    }
    assert.ok(words.y * s + SPEECH.h < (ground - 25) * s, 'they are no higher than her eyes');
  }
});
