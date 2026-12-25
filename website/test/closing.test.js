// Closing time: the bill, the morning, and the other end of the noodle
// (public/js/ramen/closing.js, morning.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { BLUES, surrounds } from '../testkit/crest.js';
import { WIDTHS, dotOf, marginOf } from '../testkit/widths.js';
import { Page } from '../public/js/page.js';
import { Stage } from '../public/js/stage.js';
import { Bill } from '../public/js/ramen/bill.js';
import { Closing, plan, tail } from '../public/js/ramen/closing.js';
import { morning } from '../public/js/ramen/morning.js';
import { Noodle, STRAND, lane, metres } from '../public/js/ramen/noodle.js';

/** How tall the picture is, as the style sheet has it. */
const tall = (width) => (width < 760 ? 348 : 444);
const standing = (width, eaten) => {
  const s = dotOf(width);
  return plan(Math.ceil(width / s), { width, column: lane({ width, dot: s }, false), eaten });
};

test('everybody has a place of their own in front of the stall at every width, before and after', () => {
  for (const width of WIDTHS) {
    for (const eaten of [false, true]) {
      const where = `at ${width}, ${eaten ? 'after' : 'before'}`;
      const W = Math.ceil(width / dotOf(width));
      const { left, right, crest, guest, yeti, coon, broom } = standing(width, eaten);
      assert.ok(crest >= 0 && crest + 54 <= W, `Crest is cut off ${where}`);
      assert.ok(right + 6 <= W, `the stall is cut off ${where}`);
      // Somebody with five metres of noodle inside may stick out of the smallest phone, up to the eyes
      assert.ok(guest.x >= (eaten ? -9 : 0) && guest.x + 18 * guest.u <= crest + 5, `the guest is in front of Crest ${where}`);
      if (yeti !== undefined) assert.ok(yeti >= guest.x + 17 * guest.u && yeti + 23 < crest + 6, `the yeti is in the way ${where}`);
      if (coon !== undefined) assert.ok(coon > right + 8 && coon + 42 <= W, `the raccoon is cut off ${where}`);
      if (broom !== undefined) assert.ok(broom > right + 6 && broom < W, `the broom is ${where}`);
      assert.ok(left > 0);
    }
  }
  // There is room for all of them on a wide page
  const { yeti, coon, broom } = standing(1440, false);
  assert.ok(yeti !== undefined && coon !== undefined && broom !== undefined);
});

test('the morning goes on behind the picture down to the same street', () => {
  for (const width of [390, 820, 1440, 2560]) {
    const W = Math.ceil(width / dotOf(width));
    const P = morning(W, 220, { foot: 180, mid: W >> 1, wide: width > 1310 });
    assert.ok(P.d.every(Boolean), `a hole at ${width}`);
    // The sky is light enough to write on, down to where the houses begin
    const row = Array.from({ length: W }, (_, x) => P.at(x, 180));
    assert.equal(new Set(row).size, 1, 'one kerb, from side to side');
  }
});

const COUNTS = ['bowls', 'toppings', 'cooked', 'hot', 'tickets', 'burnt', 'clock'];
const SECTION = `<html><body><main><section><canvas class="ground"></canvas><div class="dawn"><div class="lift"><canvas class="dots"></canvas></div><div class="way"></div>
<div class="bill"><canvas></canvas><dl>${COUNTS.map((name) => `<div><dd data-count="${name}">0</dd><dt${name === 'hot' ? ' data-hot' : ''}>x</dt></div>`).join('')}</dl><p data-line></p></div>
<div class="one"><p data-noodle></p><button type="button" class="go" data-slurp>Slurp it up</button></div>
<div class="last"><div class="scene"><canvas class="dots"></canvas></div></div></div></section></main></body></html>`;

const HIGH = 9000;
function open({ width = 1440, ...options } = {}) {
  const margin = marginOf(width);
  const h = tall(width);
  const boxes = {
    main: [0, 0, width, HIGH], section: [0, HIGH - 900, width, 900], '.dawn': [margin, HIGH - 860, width - margin * 2, 760],
    '.way': [margin, HIGH - 860, 544, 290], '.bill': [width - margin - 352, HIGH - 860, 352, 420], '.one': [margin, HIGH - 500, 306, 186], '.go': [margin, HIGH - 370, 150, 48],
    '.lift': [400, HIGH - 890, 216, 216], '.last': [0, HIGH - 100 - h, width, h], '.scene': [0, HIGH - 100 - h, width, h],
  };
  const layout = (el) => {
    const [, box] = Object.entries(boxes).findLast(([selector]) => el.matches(selector)) ?? [];
    return box ?? (el.closest('.scene') ? boxes['.scene'] : [margin, HIGH - 800, 300, 24]);
  };
  const page = browser(SECTION, { width, positioned: 'main, section, .dawn, .way, .bill, .one, .last', layout, ...options });
  const root = new Page(page.find('main'), new Stage());
  const [bill, noodle] = [new Bill(), new Noodle(root)];
  const closing = new Closing(root, page.find('section'), bill, noodle);
  page.scrollTo(HIGH - 900);
  const said = (selector) => page.find(selector).textContent;
  return {
    page, bill, noodle, closing, root,
    count: (name) => said(`[data-count="${name}"]`), line: () => said('[data-line]'), says: () => said('[data-noodle]'), button: () => said('[data-slurp]'),
  };
}

test('the bill keeps count of the whole evening, down to the minutes', async () => {
  const { page, bill, count, line } = open();
  await page.advance(100);
  assert.deepEqual(COUNTS.map(count), ['0', '0', '0', '2', '0', '0', '0:00']);
  assert.match(line(), /^You have not touched anything\./);
  bill.serve();
  bill.taste(['egg', 'corn']);
  bill.cook();
  bill.buy();
  bill.heat('master');
  bill.burn();
  assert.deepEqual(COUNTS.slice(0, 6).map(count), ['1', '2', '1', '1', '1', '1']);
  assert.equal(page.find('[data-hot]').textContent, 'Volcano');
  assert.match(line(), /it was the cat\.$/);
  await page.advance(64_000);
  assert.equal(count('clock'), '1:04');
});

test('somebody slurps up the whole noodle, however long the page has made it', async () => {
  const { page, root, says, button } = open();
  await page.advance(100);
  const long = metres(root);
  assert.equal(long, (((HIGH + 7 * (1440 - 72)) / 96) * 0.0254).toFixed(1));
  assert.ok(says().startsWith(`All ${long} metres of it`), says());
  await page.press('[data-slurp]');
  assert.equal(button(), 'Slurping…');
  await page.advance(2500);
  assert.equal(button(), 'Boil another');
  assert.match(says(), /^Gone\./);
  await page.press('[data-slurp]');
  assert.equal(button(), 'Slurp it up');
  assert.match(says(), /^All /);
  assert.deepEqual(page.errors, []);
});

test('with less motion it is gone at once, and the page rests', async () => {
  const { page, button } = open({ calm: true });
  await page.advance(300);
  assert.ok(page.idle);
  await page.press('[data-slurp]');
  assert.equal(button(), 'Boil another');
  await page.advance(300);
  assert.ok(page.idle);
});

const noodles = new Set(STRAND.slice(0, 3));

test('the noodle comes down out of the margin into the picture, and ends in a mouth', async () => {
  for (const width of [1440, 1180, 820, 390, 320]) {
    const { page, root } = open({ width });
    await page.advance(400);
    const { data, width: W } = page.sheet(page.find('.last .dots'));
    const dots = new Uint32Array(data.buffer);
    const top = Math.round((tall(width) - tail(root)) / dotOf(width));
    assert.ok(top >= 0, `the picture begins below the end of the noodle at ${width}`);
    const across = (y) => [...Array(W).keys()].filter((x) => noodles.has(dots[y * W + x]));
    assert.ok(across(top + 1).some((x) => Math.abs(x - lane(root, false)) <= 2), `it starts at ${across(top + 1)} at ${width}`);
    await page.press('[data-slurp]');
    await page.advance(3000);
    const after = new Uint32Array(page.sheet(page.find('.last .dots')).data.buffer);
    assert.ok(![...after.slice(0, W * (top + 8))].some((dot) => noodles.has(dot)), `some of it is left at ${width}`);
  }
});

test('he can be seen, all of him, before the noodle is gone and after it', async () => {
  for (const width of [1440, 1180, 820, 600, 390, 360, 320]) {
    const { page } = open({ width });
    const blue = () => [...new Uint32Array(page.sheet(page.find('.last .dots')).data.buffer)].filter((dot) => BLUES.has(dot)).length;
    const seen = [];
    for (let i = 0; i < 24; i += 1) {
      if (i === 12) await page.press('[data-slurp]');
      await page.advance(350);
      const sheet = page.sheet(page.find('.last .dots'));
      assert.ok(surrounds(sheet) > 0.85, `${width}, ${i}: ${surrounds(sheet)}`);
      seen.push(blue());
    }
    assert.ok(Math.min(...seen) > Math.max(...seen) * 0.8, `something is in front of him at ${width}: ${seen}`);
  }
});
