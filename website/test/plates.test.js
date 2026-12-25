// What words are written on (public/js/moon/plates.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { luminance } from '../testkit/crest.js';
import { Page } from '../public/js/page.js';
import { INK } from '../public/js/paints.js';
import { Stage } from '../public/js/stage.js';
import { PLATES, plate } from '../public/js/moon/plates.js';

test('a panel and a page are pale where words are written on them', () => {
  for (const [w, h] of [[153, 42], [122, 98], [130, 52]]) {
    for (const [name, paint] of Object.entries(PLATES)) {
      const P = paint(w, h);
      const inside = [];
      // The rings go through the top of a page
      for (let y = 13; y < h - 8; y += 1) for (let x = 8; x < w - 8; x += 1) inside.push(luminance(P.at(x, y)));
      assert.ok(Math.min(...inside) > 0.6, `${name}: ${Math.min(...inside)}`);
    }
  }
});

test('a panel has four screws, and its corners are cut off', () => {
  const P = PLATES.enamel(150, 40);
  assert.equal(P.at(0, 0), 0);
  assert.equal(P.at(149, 39), 0);
  for (const [x, y] of [[5, 5], [144, 5], [5, 34], [144, 34]]) assert.equal(P.at(x, y), INK.K, `${x}, ${y}`);
  assert.equal(P.at(75, 0), INK.K, 'and it has an edge');
});

test('a page hangs in three rings, or in two where it is narrow', () => {
  const rings = (w) => {
    const P = PLATES.card(w, 60);
    // Each ring is three wires
    return Array.from({ length: w }, (_, x) => x).filter((x) => P.at(x, 1) && !P.at(x - 1, 1)).length / 3;
  };
  assert.equal(rings(324), 3);
  assert.equal(rings(128), 2);
});

test('the canvas behind a panel says what it is, and is painted to the size of the panel', async () => {
  const page = browser('<html><body><div class="moon"><div class="panel"><canvas class="plate" data-plate="enamel"></canvas></div></div></body></html>', {
    width: 1440, layout: (element) => (element.closest('.panel') ? [0, 0, 612, 166] : [0, 0, 1440, 900]),
  });
  const canvas = page.find('.plate');
  plate(new Page(page.find('.moon'), new Stage()), canvas);
  await page.advance(200);
  assert.deepEqual([canvas.width, canvas.height], [153, 42]);
});
