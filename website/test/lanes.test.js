// The noodle in the margins (public/js/ramen/lanes.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { WIDTHS, dotOf } from '../testkit/widths.js';
import { Page } from '../public/js/page.js';
import { Stage } from '../public/js/stage.js';
import { Lane } from '../public/js/ramen/lanes.js';
import { Noodle, STRAND, gutter, lane } from '../public/js/ramen/noodle.js';

const TALL = 700;
const PAGE = '<html><body><main><div class="lane" aria-hidden="true"><canvas class="dots"></canvas></div><div class="lane right" aria-hidden="true"><canvas class="dots"></canvas></div></main></body></html>';

/** Where the style sheet puts a lane: as wide as the page's margin, and nearer to the text once that has stopped growing. */
function at(width, right) {
  const wide = Math.max(20, Math.min(72, width * 0.05));
  const out = Math.max(0, (width - 1440) / 4);
  return [right ? width - out - wide : out, 100, wide, TALL];
}

function open({ width = 1440, ...options } = {}) {
  const page = browser(PAGE, { width, layout: (el) => (el.closest('.lane') ? at(width, el.closest('.lane').classList.contains('right')) : [0, 0, width, 2000]), ...options });
  const root = new Page(page.find('main'), new Stage());
  const noodle = new Noodle(root);
  const lanes = page.findAll('.lane').map((box) => new Lane(root, box, noodle));
  const [left, right] = page.findAll('canvas');
  return { page, root, noodle, lanes, left, right };
}

const NOODLE = new Set(STRAND.slice(0, 3));
/** The middle of the noodle in one row of a canvas, or nothing. */
function column(page, canvas, y) {
  const { data, width } = page.sheet(canvas);
  const dots = new Uint32Array(data.buffer);
  const row = [...Array(width).keys()].filter((x) => NOODLE.has(dots[y * width + x]));
  return row.length ? (row[0] + row.at(-1)) / 2 : undefined;
}

test('it hangs from the top of its margin to the foot in one piece, where the strips above and below have it', async () => {
  for (const width of WIDTHS) {
    const { page, root, left, right } = open({ width });
    await page.advance(200);
    const s = dotOf(width);
    for (const canvas of [left, right]) {
      const from = at(width, canvas === right)[0] / s;
      const high = page.sheet(canvas).height;
      const hangs = Array.from({ length: high }, (_, y) => column(page, canvas, y));
      assert.ok(hangs.every((x) => x !== undefined), `there is a hole in it at ${width}`);
      for (const x of [hangs[1], hangs.at(-2)]) assert.ok(Math.abs(x + from - lane(root, canvas === right)) <= 1.6, `${x + from} at ${width}`);
      assert.ok(Math.max(...hangs) - Math.min(...hangs) < gutter(root) / s, String(width));
    }
  }
});

test('brushed past, it swings, and after a while it hangs still and costs nothing', async () => {
  const { page, left, right } = open();
  await page.advance(300);
  const before = page.drawn(left);
  await page.advance(1000);
  assert.equal(page.drawn(left), before, 'it is painted again though nothing moves');
  const rest = column(page, left, 80);

  // The first that is heard of a pointer is no brush, wherever it is
  page.move(700, 420);
  await page.advance(100);
  assert.equal(page.drawn(left), before);
  for (const x of [120, 60, 20]) { page.move(x, 420); await page.advance(60); }
  const swung = [];
  for (let i = 0; i < 12; i += 1) { await page.advance(60); swung.push(column(page, left, 80) - rest); }
  assert.ok(Math.max(...swung.map(Math.abs)) >= 1, String(swung));
  assert.ok(page.drawn(left) > before + 5);
  assert.equal(page.drawn(right), before, 'the other one was not touched');

  await page.advance(20_000);
  assert.equal(column(page, left, 80), rest);
  const after = page.drawn(left);
  await page.advance(1000);
  assert.equal(page.drawn(left), after);
  assert.deepEqual(page.errors, []);
});

test('somebody slurps it up: it runs, it is gone, and there is another', async () => {
  const { page, noodle, left } = open();
  await page.advance(300);
  const frame = () => [...page.sheet(left).data];
  const rest = frame();
  noodle.slurp();
  await page.advance(200);
  const first = frame();
  await page.advance(100);
  assert.notDeepEqual(first, rest);
  assert.notDeepEqual(frame(), first);
  await page.advance(2500);
  assert.ok(frame().every((v) => v === 0));
  noodle.slurp();
  await page.advance(300);
  assert.deepEqual(frame(), rest);
});

test('with less motion it only hangs there, until it is gone', async () => {
  const { page, root, noodle, left } = open({ calm: true });
  noodle.listen(() => root.stage.changed());
  await page.advance(300);
  assert.ok(page.idle);
  for (const x of [120, 60, 20]) { page.move(x, 420); await page.advance(60); }
  assert.ok(page.idle);
  noodle.slurp();
  await page.advance(300);
  assert.ok([...page.sheet(left).data].every((v) => v === 0));
  noodle.slurp();
  await page.advance(300);
  assert.equal(typeof column(page, left, 80), 'number');
  assert.ok(page.idle);
});
