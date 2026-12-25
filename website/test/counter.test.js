import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { surrounds } from '../testkit/crest.js';
import { WIDTHS, dotOf, marginOf } from '../testkit/widths.js';
import { Pix } from '../public/js/pixels.js';
import { INK } from '../public/js/paints.js';
import { LANDS, drop, plan, soup, wordsFor } from '../public/js/ramen/counter.js';
import { REAL, TOPPINGS } from '../public/js/ramen/toppings.js';

/** The room for the bowl in a window of this width, in dots. */
const roomIn = (width) => {
  const inside = width - 2 * marginOf(width);
  const across = width > 1000 ? inside - 520 : inside;
  return [Math.ceil(across / dotOf(width)), Math.ceil((width < 760 ? 300 : 476) / dotOf(width))];
};

function look(at, [W, H] = [190, 119]) {
  const P = new Pix(W, H);
  soup(P, { bowl: new Set(), drops: {}, since: Infinity, at: 0, eaten: 0, t: 0, still: true, ...at });
  return P;
}

test('the bowl stands whole in its picture, with room above it for the cook to look over the edge', () => {
  for (const width of WIDTHS) {
    const [W, H] = roomIn(width);
    const at = plan(W, H);
    assert.ok(at.cx - at.rx > 0 && at.cx + at.rx < W, `cut off at ${width}`);
    assert.ok(at.crest.y - 5 >= 0 && at.crest.y + 30 > at.cy - at.ry && at.crest.x > 0, `he is out of the picture at ${width}`);
    assert.ok(at.cy + at.ry < at.foot && at.foot < H, String(width));
  }
});

test('a topping falls in from above, lands, bobs up once and stays', () => {
  assert.equal(drop(-1, 60), undefined);
  assert.ok(drop(0, 60) < 0);
  assert.ok(drop(200, 60) > drop(100, 60) && drop(200, 60) < 60);
  assert.equal(drop(LANDS, 60), 60);
  assert.ok(drop(LANDS + 120, 60) < 60);
  assert.equal(drop(LANDS + 1000, 60), 60);
});

test('whatever is picked is in the bowl, and nothing covers his face', () => {
  browser('<html><body></body></html>');
  for (const room of WIDTHS.map(roomIn)) {
    const plain = look({}, room);
    const share = surrounds({ data: plain.d, width: plain.w }, { band: true });
    assert.ok(share > 0.85, `${room} ${share}`);
    const full = look({ bowl: new Set([...REAL, 'hair']) }, room);
    const { cx, cy, rx, ry, crest } = plan(...room);
    // From one of his eyes to the other, and down to his mouth
    for (let y = crest.y; y < crest.y + 18; y += 1) {
      for (let x = crest.x + 12; x < crest.x + 42; x += 1) assert.equal(full.at(x, y), plain.at(x, y), `at ${x - crest.x}, ${y - crest.y} of ${room}`);
    }
    for (const name of Object.keys(TOPPINGS)) {
      const one = look({ bowl: new Set([name]) }, room);
      const changed = [...one.d.keys()].filter((i) => one.d[i] !== plain.d[i]).map((i) => [i % room[0], Math.floor(i / room[0])]);
      assert.ok(changed.length > 15, `${name} isn't in the bowl`);
      // Nearly all of it is over the bowl
      const over = changed.filter(([x, y]) => Math.abs(x - cx) <= rx + 1 && y > cy - ry - 22 && y < cy + ry * 2.4);
      assert.ok(over.length === changed.length, `${name} hangs out of the bowl on ${room}`);
    }
  }
});

test('an eaten bowl is empty but for a word of thanks', () => {
  browser('<html><body></body></html>');
  const bowl = new Set(REAL);
  const { cx, cy } = plan(190, 119);
  const count = (P) => new Set(P.d).size;
  assert.ok(count(look({ bowl, eaten: 1 })) < count(look({ bowl })));
  assert.notEqual(look({ bowl, eaten: 1 }).at(cx, cy), INK.y);
});

test('what is written beside it follows the bowl', () => {
  const four = new Set(REAL.slice(0, 4));
  assert.deepEqual(wordsFor(new Set(), false), { button: 'Everything, please', note: 'Just noodles so far. They are good noodles.' });
  assert.deepEqual(wordsFor(new Set(['pine', 'hair']), false).note, 'Just noodles so far. They are good noodles.');
  assert.deepEqual(wordsFor(four, false), { button: 'Everything, please', note: '4 of 12 in the bowl.' });
  assert.deepEqual(wordsFor(new Set([...REAL, 'hair']), false), { button: 'Eat it', note: 'All twelve. That is a big bowl.' });
  assert.deepEqual(wordsFor(new Set(REAL), true), { button: 'Another bowl', note: 'Gone. Not one feature left over.' });
});
