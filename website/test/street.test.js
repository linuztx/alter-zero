import test from 'node:test';
import assert from 'node:assert/strict';
import { STALL } from '../public/js/ramen/stall.js';
import { BELL, CROSSES, plan, trail } from '../public/js/ramen/street.js';
import { BELL_STANDS, WIDTHS, dotOf, marginOf } from '../testkit/widths.js';

/** The first screen in a window of this width, near enough: its size, the words on it, and the install panel under them. */
const screen = (width) => {
  const margin = marginOf(width);
  const across = width - 2 * margin;
  const panel = { x: margin, y: width < 760 ? 480 : 440, w: Math.min(560, across), h: width < 760 ? 298 : 165 };
  const height = panel.y + panel.h + (width > 1240 ? 295 : width >= 900 ? 620 : width >= 760 ? 732 : 648);
  return { width, height, words: { x: margin, y: 80, w: Math.min(660, across), h: panel.y + panel.h - 80 }, panel };
};

test('the stall stands whole in the window, clear of the words and the install panel', () => {
  for (const width of WIDTHS) {
    const s = dotOf(width);
    const { height, words, panel } = screen(width);
    const [W, H] = [Math.ceil(width / s), Math.ceil(height / s)];
    const at = plan(width, height, s, words, panel);
    // The awning may reach out of the smallest phones, but not the counter
    const spare = width < 390 ? 7 : 15;
    assert.ok(at.left - spare >= 0 && at.right + spare <= W, `the stall is cut off at ${width}`);
    assert.ok(at.foot + 20 < H, String(width));
    const roof = [(at.left - 15) * s, (at.foot - STALL.roof) * s];
    assert.ok(roof[0] >= panel.x + panel.w || roof[1] >= panel.y + panel.h, `the roof is over the panel at ${width}`);
    // The cook, his pot and his guests have room between the posts
    assert.ok(at.cook.x >= at.left + 4 && at.cook.x + 38 <= at.pot.x + 14 && at.pot.x + at.pot.w <= at.right - 5, `the cook at ${width}`);
    assert.equal(at.seats.length, 3);
    for (const [i, seat] of at.seats.entries()) assert.ok(seat >= at.left && seat + 14 <= at.right && (!i || seat - at.seats[i - 1] >= 20), `seat ${i} at ${width}`);
  }
});

test('what the bell says and the button under it stand on the street, clear of the stools', () => {
  // On a phone they are one above the other, and the words take up to two lines
  const { bottom, gap, line, button } = BELL_STANDS;
  for (const width of WIDTHS.filter((w) => w < 760)) {
    const { height, words, panel } = screen(width);
    const { foot } = plan(width, height, dotOf(width), words, panel);
    assert.ok(foot * dotOf(width) <= height - bottom - button - gap - 2 * line, `the words are over the guests at ${width}`);
  }
});

test('across the street there is room for three who wait, and for a sign that says so', () => {
  for (const width of WIDTHS) {
    const s = dotOf(width);
    const { height, words, panel } = screen(width);
    const { queue, board, moon, left, across } = plan(width, height, s, words, panel);
    assert.equal(queue.at.length, 3);
    for (const [i, x] of queue.at.entries()) {
      assert.ok(x >= 0 && x + 24 <= Math.ceil(width / s), `${i} at ${width}`);
      if (i) assert.ok(x - queue.at[i - 1] >= 17, `${i} stands on somebody at ${width}`);
      // Nobody stands under his roof
      if (across) assert.ok(x + 24 < left - 8, `${i} at ${width}`);
    }
    assert.ok(board.x >= 0 && board.w >= 60 && board.x + board.w <= Math.ceil(width / s), String(width));
    if (moon) assert.ok(moon.x + moon.r > 0 && moon.x - moon.r < Math.ceil(width / s) && moon.y > 0, String(width));
  }
});

test('the noodle goes over the end of the counter and leaves where the next one begins', () => {
  for (const width of WIDTHS) {
    const s = dotOf(width);
    const { height, words, panel } = screen(width);
    const at = plan(width, height, s, words, panel);
    const H = Math.ceil(height / s);
    const out = Math.ceil(width / s) - 6;
    const path = trail(at, out, H, 0);
    assert.equal(path[0][0], at.pot.x + at.pot.w - 7);
    assert.equal(Math.round(path.at(-1)[0]), out);
    assert.ok(path.at(-1)[1] > H && path.every(([x]) => x >= at.pot.x && x < width / s + 2), String(width));
    assert.ok(path.slice(1).every(([x, y], i) => Math.hypot(x - path[i][0], y - path[i][1]) < H), String(width));
  }
});

test('the bell has a line for every ring, and at the third somebody crosses the street', () => {
  assert.equal(new Set(BELL).size, BELL.length);
  assert.match(BELL[0], /Go on/);
  assert.match(BELL[1], /19 ms/);
  assert.match(BELL[CROSSES], /robot/);
  for (const line of BELL) assert.ok(line.length < 90, line);
});
