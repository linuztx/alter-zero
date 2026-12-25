import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { PLATES, plate } from '../public/js/dungeon/plates.js';
import { Page } from '../public/js/page.js';
import { luminance } from '../testkit/crest.js';
import { Stage } from '../public/js/stage.js';

/** The middle of a panel, where its text is. */
function middle(P, edge = 9) {
  const inside = [];
  for (let y = edge; y < P.h - edge; y += 1) for (let x = edge; x < P.w - edge; x += 1) inside.push(luminance(P.at(x, y)));
  return [Math.min(...inside), Math.max(...inside)];
}

test('parchment is pale where words are written on it, and iron is dark', () => {
  for (const seed of [3, 8, 21, 34, 55, 89]) {
    const [darkest] = middle(PLATES.paper(150, 60, seed));
    assert.ok(darkest > 0.45, `${darkest} on ${seed}`);
  }
  const [, palest] = middle(PLATES.iron(140, 40));
  assert.ok(palest < 0.02, String(palest));
});

test('a torn edge stays inside its panel, and no two are torn alike', () => {
  const [one, other] = [3, 8].map((seed) => PLATES.paper(120, 50, seed));
  assert.notDeepEqual([...one.d.slice(0, 120)], [...other.d.slice(0, 120)]);
  // Clear at the corners, solid three dots in
  for (const P of [one, other]) {
    for (let x = 4; x < P.w - 4; x += 1) assert.ok(P.at(x, 4) && P.at(x, P.h - 5));
    for (let y = 4; y < P.h - 4; y += 1) assert.ok(P.at(4, y) && P.at(P.w - 5, y));
  }
});

test('every panel is painted once, and again when its size changes', async () => {
  let wide = 600;
  const page = browser('<html><body><div class="found"><canvas class="plate" data-plate="paper" data-seed="8"></canvas><p>Words</p></div></body></html>', {
    layout: (element) => (element.matches('.found') ? [100, 100, wide, 201] : [0, 0, 1440, 900]),
  });
  const root = new Page(page.document.documentElement, new Stage());
  const canvas = page.find('.plate');
  plate(root, canvas);
  await page.advance(500);
  assert.deepEqual([canvas.width, canvas.height, canvas.style.width], [150, 50, '600px']);
  assert.ok(page.idle);
  wide = 400;
  page.resize(1440, 900);
  await page.advance(500);
  assert.deepEqual([canvas.width, canvas.style.width], [100, '400px']);
});
