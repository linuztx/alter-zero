import test from 'node:test';
import assert from 'node:assert/strict';
import { BLUES, surrounds } from '../testkit/crest.js';
import { browser } from '../testkit/browser.js';
import { friend, guide, knight } from '../public/js/dungeon/folk.js';
import { CREST } from '../public/js/mascots.js';
import { INK } from '../public/js/paints.js';
import { Pix, ink } from '../public/js/pixels.js';

const PALE = ink('#fff6d8');
/** The box of whatever isn't the wall behind: left, top, right, bottom. */
function box(P) {
  const on = [...P.d.keys()].filter((i) => P.d[i] !== PALE).map((i) => [i % P.w, Math.floor(i / P.w)]);
  const [xs, ys] = [on.map(([x]) => x), on.map(([, y]) => y)];
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
}
const pale = (w = 90, h = 90) => {
  const P = new Pix(w, h);
  P.rect(0, 0, w, h, PALE);
  return P;
};

test('Crest stands out from the palest wall there is, whatever he is doing', () => {
  browser('<html><body></body></html>');
  for (const [name, art] of Object.entries(CREST)) {
    const P = pale();
    guide(P, 45, 70, 900, { art });
    assert.ok(P.d.some((dot) => BLUES.has(dot)), name);
    assert.ok(surrounds(P.image) > 0.95, `${name}: ${surrounds(P.image)}`);
  }
});

test('the light comes from the flame in his hand, on the side he is facing', () => {
  for (const [face, side] of [[1, 1], [-1, -1]]) {
    const P = pale();
    const flame = guide(P, 45, 70, 900, { face });
    assert.ok((flame.x - 45) * side > 12, `${flame.x} when he faces ${face}`);
    assert.ok(P.at(flame.x, flame.y) !== PALE && !BLUES.has(P.at(flame.x, flame.y)));
    // He holds it: his own blue is on the stick
    let hand = 0;
    for (let y = 40; y < 70; y += 1) for (let x = flame.x - 2; x <= flame.x + 2; x += 1) if (BLUES.has(P.at(x, y))) hand += 1;
    assert.ok(hand > 0);
  }
  const P = pale();
  const without = guide(P, 45, 70, 900, { bare: true });
  assert.equal(P.at(without.x, without.y), PALE);
});

test('they all stand on the same line, a pool of shadow under each', () => {
  for (const who of ['twin', 'gem', 'bloom', 'sprout']) {
    const P = pale();
    friend(P, who, 30, 60, 0, 0, { still: true });
    const [left, top, right, bottom] = box(P);
    assert.ok(bottom >= 60 && bottom <= 62, `${who}'s feet are at ${bottom}`);
    assert.ok(left >= 26 && right <= 54 && top > 30, `${who} is at ${[left, top, right, bottom]}`);
  }
  for (const who of [1, 2, 3]) {
    const P = pale();
    knight(P, 45, 70, who);
    const [left, top, right, bottom] = box(P);
    assert.ok(bottom >= 70 && bottom <= 72 && right - left < 26 && top > 34, String([left, top, right, bottom]));
  }
});

test('the three in armour are told apart by their plumes alone', () => {
  const suits = [1, 2, 3].map((who) => {
    const P = pale();
    knight(P, 45, 70, who);
    return P;
  });
  const [, top] = box(suits[0]);
  const differ = [...suits[0].d.keys()].filter((i) => new Set(suits.map((P) => P.d[i])).size > 1).map((i) => Math.floor(i / 90));
  assert.ok(differ.length > 10);
  assert.ok(Math.max(...differ) < top + 9, 'the suit itself differs');
  // ... and shut their eyes
  const shut = pale();
  knight(shut, 45, 70, 1, { shut: true });
  assert.ok(suits[0].d.includes(INK.Y) && !shut.d.slice(0, 90 * 55).includes(INK.Y));
});
