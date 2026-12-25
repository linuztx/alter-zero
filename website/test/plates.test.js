// What words are written on, and the walls behind it all (public/js/ramen/plates.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { luminance } from '../testkit/crest.js';
import { Page } from '../public/js/page.js';
import { INK } from '../public/js/paints.js';
import { Stage } from '../public/js/stage.js';
import { PLATES, SCREEN, WALLS, plate } from '../public/js/ramen/plates.js';

/** How dark and how light it gets inside a panel, `edge` dots in from its sides, `top` from its top and `foot` from its foot. */
function middle(P, edge = 9, top = edge, foot = edge) {
  const inside = [];
  for (let y = top; y < P.h - foot; y += 1) for (let x = edge; x < P.w - edge; x += 1) inside.push(luminance(P.at(x, y)));
  return [Math.min(...inside), Math.max(...inside)];
}

test('wood is dark where words are written on it, and paper is pale', () => {
  for (const seed of [0, 3, 7]) {
    const [, palest] = middle(PLATES.board(150, 60, seed));
    assert.ok(palest < 0.05, `${palest} on board ${seed}`);
  }
  assert.ok(middle(PLATES.menu(120, 90))[0] > 0.6);
  for (const seed of [0, 1, 2]) assert.ok(middle(PLATES.slip(60, 46, seed), 4, 10, 7)[0] > 0.6);
});

test('a slip hangs from its clip, has the colour of its order, and a torn foot inside its panel', () => {
  const [one, other] = [0, 1].map((seed) => PLATES.slip(61, 46, seed));
  assert.equal(one.at(30, 1), INK.S);
  assert.notEqual(one.at(5, 6), other.at(5, 6));
  // The foot is a zigzag: some of the last rows are clear, and none of the sides
  const foot = Array.from({ length: 61 }, (_, x) => Array.from({ length: 46 }, (__, y) => y).findLast((y) => one.at(x, y)));
  assert.ok(new Set(foot).size > 2 && Math.max(...foot) <= 45, String(foot));
  for (let y = 4; y < 40; y += 1) assert.ok(one.at(0, y) && one.at(60, y));
});

test("the television has a hole where the app's screen goes, and an aerial over it", () => {
  for (const [w, h] of [[178, 191], [94, 230], [130, 214]]) {
    const P = PLATES.tv(w, h);
    const [left, top, right, bottom] = [SCREEN.side, SCREEN.aerial + SCREEN.side, w - SCREEN.side, h - SCREEN.foot];
    for (const [x, y] of [[left, top], [right - 1, top], [left, bottom - 1], [right - 1, bottom - 1], [w >> 1, h >> 1]]) assert.equal(P.at(x, y), INK.K, `${x}, ${y} of ${w} by ${h}`);
    assert.ok([...P.d.slice(0, w * 9)].some(Boolean), 'no aerial');
    assert.equal(P.at(1, 1), 0);
    assert.ok(P.at(3, h >> 1) && P.at(w - 4, h >> 1));
  }
});

test('every wall is painted from corner to corner', () => {
  for (const [name, paint] of Object.entries(WALLS)) {
    for (const [w, h] of [[360, 210], [107, 420]]) assert.ok(paint(w, h).d.every(Boolean), `${name} has a hole at ${w} by ${h}`);
  }
});

test('each is painted once, and again when its size changes; a wall is never too small for its section', async () => {
  let wide = 602;
  const page = browser(`<html><body>
<div class="found"><canvas class="plate" data-plate="slip" data-seed="1"></canvas><p>Words</p></div>
<div class="room"><canvas class="plate" data-plate="honey"></canvas></div></body></html>`, {
    layout: (element) => (element.matches('.found, .room') ? [100, 100, wide, 201] : [0, 0, 1440, 900]),
  });
  const root = new Page(page.document.documentElement, new Stage());
  const [canvas, wall] = page.findAll('.plate');
  plate(root, canvas);
  plate(root, wall);
  await page.advance(500);
  assert.deepEqual([canvas.width, canvas.height, canvas.style.width], [151, 50, '604px']);
  assert.deepEqual([wall.width, wall.height], [151, 51]);
  assert.ok(page.idle);
  wide = 400;
  page.resize(1440, 900);
  await page.advance(500);
  assert.deepEqual([canvas.width, canvas.style.width], [100, '400px']);
  assert.deepEqual(page.errors, []);
});
