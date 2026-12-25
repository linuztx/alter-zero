import test from 'node:test';
import assert from 'node:assert/strict';
import { Pix } from '../public/js/pixels.js';
import { BITES, leaf, manners } from '../public/js/ramen/supper.js';

/** Long ago enough that nobody minds any more. */
const NEVER = Infinity;

test('the raccoon eats a page a bite at a time, and then finds another', () => {
  const night = Array.from({ length: 600 }, (_, i) => manners(i * 50, NEVER, false));
  assert.equal(night[0].bites, 0);
  const pages = night.filter(({ bites }, i) => i && bites < night[i - 1].bites);
  assert.ok(pages.length >= 2);
  // Each new page is a whole one, and no bite is left out
  for (const { bites } of pages) assert.equal(bites, 0);
  night.forEach(({ bites }, i) => assert.ok(!i || !bites || bites - night[i - 1].bites <= 1, i));
  assert.deepEqual([...new Set(night.map(({ bites }) => bites))].toSorted(), Array.from({ length: BITES + 1 }, (_, i) => i));
  // It has its mouth full until there is nothing left, and only then does it say something
  for (const { bites, chews, burps } of night) {
    assert.ok(!chews || (bites > 0 && bites < BITES), 'chews');
    assert.ok(!burps || bites === BITES, 'burps');
  }
  assert.ok(night.some(({ chews }) => chews) && night.some(({ burps }) => burps));
});

test('when somebody points at it there is no page, and never was', () => {
  for (const since of [0, 400, 1000]) assert.deepEqual(manners(2000, since, false), { bites: BITES, chews: false, burps: false, shy: true });
  assert.equal(manners(2000, 5000, false).shy, false);
});

test('with less motion it is halfway through', () => {
  assert.deepEqual(manners(7777, 0, true), { bites: BITES / 2, chews: false, burps: false, shy: false });
});

test('there is less of the page after each bite, and in the end none', () => {
  const left = Array.from({ length: BITES + 1 }, (_, bites) => {
    const P = new Pix(30, 30);
    leaf(P, 5, 5, bites);
    return P.d.reduce((sum, dot) => sum + (dot ? 1 : 0), 0);
  });
  left.forEach((dots, i) => assert.ok(!i || dots < left[i - 1], `${left}`));
  assert.equal(left.at(-1), 0);
  assert.ok(left[0] > 150);
});
