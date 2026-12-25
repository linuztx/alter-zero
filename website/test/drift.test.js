// The page that isn't there (public/js/moon/drift.js, public/js/lost.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { surrounds } from '../testkit/crest.js';
import { WIDTHS, dotOf } from '../testkit/widths.js';
import { INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';
import { HALF, LINES, ROOM, chase, letterbox, places, stray } from '../public/js/moon/drift.js';

/** What a picture of the page covers, as its first and last column and row, for every dot or for one ink. */
function box(P, ink) {
  const found = [...P.d.keys()].filter((i) => (ink ? P.d[i] === ink : P.d[i]));
  const [xs, ys] = [found.map((i) => i % P.w), found.map((i) => Math.floor(i / P.w))];
  return { n: found.length, left: Math.min(...xs), right: Math.max(...xs), top: Math.min(...ys), foot: Math.max(...ys) };
}
const at = (turn) => {
  const P = new Pix(60, 60);
  stray(P, 30, 30, turn);
  return P;
};

test('the page says which one it is, and there is nothing on its back', () => {
  assert.ok(box(at(0), INK.t).n > 40);
  assert.equal(box(at(Math.PI), INK.t).n, 0);
  assert.ok(box(at(Math.PI)).n > 700);
});

test('it turns over and over, and never gets out of its place', () => {
  let last;
  for (let turn = 0; turn < 7; turn += 0.05) {
    const { n, left, right, top, foot } = box(at(turn));
    assert.ok(n > 30, `there is hardly anything of it at ${turn}`);
    assert.ok(left >= 30 - HALF[0] && right <= 30 + HALF[0] && top >= 30 - HALF[1] && foot <= 30 + HALF[1], `at ${turn}`);
    assert.ok(last === undefined || Math.abs(right - left - last) <= 3, `it jumps at ${turn}`);
    last = right - left;
  }
});

test('what it came out of stands in the ground, and is open and empty', () => {
  const P = new Pix(60, 60);
  letterbox(P, 30, 50);
  const { left, right, top, foot } = box(P);
  assert.equal(foot, 49);
  assert.ok(left >= 14 && right <= 38 && top >= 24);
  assert.ok(box(P, INK.X).n > 30, 'dark inside');
});

test('he goes after it until there is no more rope, and comes back', () => {
  const trip = Array.from({ length: 600 }, (_, i) => chase(i * 50));
  assert.equal(trip[0].out, 0);
  trip.slice(1).forEach(({ out }, i) => assert.ok(Math.abs(out - trip[i].out) < 0.06, `he jumps at ${i * 50}`));
  assert.ok(trip.some(({ out }) => out === 1) && trip.slice(50).some(({ out }) => out < 0.02));
  for (const { out, tug, says } of trip) {
    if (tug || says) assert.ok(out > 0.9, 'only the end of it pulls');
    assert.ok(tug >= 0 && tug <= 1);
  }
  const said = trip.map(({ says }) => says).filter((says, i, all) => says && says !== all[i - 1]);
  assert.deepEqual(said, [...LINES, LINES[0]]);
});

test('with less motion he is as far as he gets', () => {
  assert.deepEqual(chase(1234, true), { out: 1, tug: 0, says: LINES[0] });
});

test('there is room for all of them in every window, and he never gets hold of it', () => {
  for (const width of WIDTHS) {
    const s = dotOf(width);
    const [W, H] = [Math.ceil(width / s), Math.ceil(ROOM[s] / s)];
    const { floor, holds, near, far, page } = places(W, H, s === 3);
    assert.ok(holds >= 12 && floor <= H - 8, `${width}`);
    assert.ok(page[0] + HALF[0] + 1 < W && page[1] - HALF[1] - 2 >= 0, `the page is at ${page} of ${W}, ${H}`);
    for (let out = 0; out <= 1; out += 0.1) {
      const [x, y] = [0, 1].map((i) => near[i] + (far[i] - near[i]) * out);
      // His bubble is 47 dots wide and 32 high
      const apart = Math.max(page[0] - HALF[0] - (x + 24), y - 16 - (page[1] + HALF[1]));
      assert.ok(apart >= 3, `${width}: he touches it, ${apart}`);
      assert.ok(x - 24 > holds + 4 || y + 16 < floor - 32, `${width}: he sits on somebody's head`);
      assert.ok(y + 16 < floor - 28 && y - 16 > 0, `${width}: he is on the ground, or in the letterbox`);
    }
  }
});

let visits = 0;
async function open({ width, height, calm = false }) {
  const s = dotOf(width);
  const layout = (element) => {
    if (element.closest('.scene')) return [0, 0, width, height];
    if (element.classList.contains('go')) return [width / 2 - 90, height - ROOM[s] - 60, 180, 52];
    if (element.closest('main')) return [20, 60, width - 40, height - ROOM[s] - 60];
    return [0, 0, width, height];
  };
  const page = browser('404.html', { width, height, layout, calm });
  visits += 1;
  await import(`../public/js/lost.js?visit=${visits}`);
  await page.advance(200);
  const [dots, type] = page.findAll('.drift canvas');
  return { page, dots, says: () => page.written(type).join(' ') };
}

test('somebody who took a wrong turn sees him go after it', async () => {
  for (const [width, height] of [[1440, 900], [390, 844], [320, 640]]) {
    const { page, dots, says } = await open({ width, height });
    const heard = new Set();
    for (let i = 0; i < 24; i += 1) {
      page.move(width * 0.7, height - 200 + i * 4);
      await page.advance(500);
      assert.ok(surrounds(page.sheet(dots)) > 0.85, `at ${width}`);
      if (says()) heard.add(says());
    }
    assert.deepEqual([...heard], LINES.slice(0, 2));
    assert.deepEqual(page.errors, []);
  }
});

test('with less motion that page is one picture', async () => {
  const { page, dots, says } = await open({ width: 1440, height: 900, calm: true });
  await page.advance(500);
  assert.ok(page.idle);
  assert.equal(says(), LINES[0]);
  assert.ok(surrounds(page.sheet(dots)) > 0.85);
  assert.deepEqual(page.errors, []);
});
