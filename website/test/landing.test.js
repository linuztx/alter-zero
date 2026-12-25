import test from 'node:test';
import assert from 'node:assert/strict';
import { noteFor } from '../public/js/moon/landing.js';
import { Mission } from '../public/js/moon/mission.js';
import { scenery } from '../public/js/moon/site.js';
import { INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';
import { browser } from '../testkit/browser.js';
import { BLUES } from '../testkit/crest.js';

/** The first screen in a window of 1440 or 390 pixels, as the page lays it out: every box in its pixels. */
const WIDE = {
  width: 1440, height: 880, s: 4,
  words: [{ x: 72, y: 80, w: 656, h: 232 }, { x: 72, y: 322, w: 570, h: 122 }], menu: [{ x: 304, y: 14, w: 108, h: 48 }, { x: 770, y: 14, w: 66, h: 48 }],
  panel: { x: 72, y: 471, w: 612, h: 166 }, sign: { x: 72, y: 769, w: 453, h: 81 }, globe: { x: 736, y: 56, w: 372, h: 372 }, yard: { x: 0, y: 0, w: 1440, h: 880 },
};
const PHONE = {
  width: 390, height: 1200, s: 3,
  words: [{ x: 20, y: 80, w: 350, h: 92 }, { x: 20, y: 196, w: 350, h: 152 }], menu: [{ x: 250, y: 14, w: 60, h: 48 }],
  panel: { x: 12, y: 380, w: 366, h: 294 }, sign: { x: 20, y: 1113, w: 350, h: 69 }, globe: { x: 10, y: 704, w: 196, h: 196 }, yard: { x: 0, y: 684, w: 390, h: 516 },
};

const paint = (view) => {
  browser('<html><body></body></html>');
  const P = new Pix(Math.ceil(view.width / view.s), Math.ceil(view.height / view.s));
  return { P, ...scenery(P, view) };
};

test('there is ground from the horizon down, a sky above it, and no star behind a word', () => {
  for (const view of [WIDE, PHONE]) {
    const { P, horizon } = paint(view);
    assert.ok(horizon > P.h / 2 && horizon < P.h - 50);
    const plain = (x, y, w, h) => {
      const [across, down] = [w, h].map((v) => Math.floor(v / view.s));
      const [left, top] = [x, y].map((v) => Math.ceil(v / view.s));
      return Array.from({ length: across * down }, (_, i) => P.at(left + (i % across), top + Math.floor(i / across)));
    };
    for (const { x, y, w, h } of view.words) {
      const inks = new Set(plain(x, y, w, h));
      assert.ok(inks.size <= 12, `${inks.size} colours behind the words`);
      assert.ok(!inks.has(INK.W) && !inks.has(INK.w), 'a star');
    }
    assert.ok(new Set(P.d).size > 30);
    assert.ok(P.d.every(Boolean), 'and no hole in any of it');
  }
});

test("the other rocket's screen is where it can be read, and so is its ramp", () => {
  for (const view of [WIDE, PHONE]) {
    const { P, screen: [x, y, w, h], horizon } = paint(view);
    // On a phone its hull goes off the page, but not the words, which keep four dots from the frame
    assert.ok(x > P.w / 2 && x + w <= P.w + 4 && y > 0 && y + h < horizon, `${[x, y, w, h]}`);
  }
});

test('his own colour is kept for him: nothing in the place he stands in has it', () => {
  for (const view of [WIDE, PHONE]) {
    const { P } = paint(view);
    assert.equal(P.d.filter((dot) => BLUES.has(dot)).length, 0);
  }
});

test('the note beside the button says what has just happened', () => {
  const mission = new Mission();
  const says = (more = {}) => noteFor(mission, { verb: 'Click', ...more });
  assert.match(says(), /one sixth of yours\. Click the dust/);
  assert.match(says({ verb: 'Tap' }), /Tap the dust/);
  mission.jump();
  assert.match(says(), /Three seconds in the air/);
  assert.match(says({ flipped: true }), /Show-off/);
  mission.tread();
  assert.match(says({ flipped: true }), /a million years/);
  for (let i = 0; i < 20; i += 1) mission.tread();
  assert.match(says(), /^21 footprints/);
  for (let i = 0; i < 30; i += 1) mission.tread();
  assert.match(says(), /he swept this morning/);
  assert.match(says({ aside: 'crate' }), /smaller crates/);
  assert.match(says({ aside: 'rock' }), /only a rock/);
});
