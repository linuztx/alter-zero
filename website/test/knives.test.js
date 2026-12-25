// Many hands: one knife or five (public/js/ramen/knives.js, board.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { surrounds } from '../testkit/crest.js';
import { WIDTHS, dotOf, marginOf } from '../testkit/widths.js';
import { Page } from '../public/js/page.js';
import { Stage } from '../public/js/stage.js';
import { plan } from '../public/js/ramen/board.js';
import { GREENS, cuts, grow } from '../public/js/ramen/greens.js';
import { ALL, Knives, chopped, found } from '../public/js/ramen/knives.js';

/** The board's box in a window of this width, as the style sheet has it. */
const boxIn = (width) => {
  const inside = Math.min(1296, width - 2 * marginOf(width));
  if (width < 760) return [inside + 20, 552];
  if (width <= 1073) return [inside, 736];
  return [inside, width <= 1433 ? 246 : 328];
};

test('five knives are done in the time that one needs for its first board and a bit', () => {
  const ends = (hands) => {
    for (let age = 0; ; age += 10) if (GREENS.every((_, i) => chopped(hands, i, age) === 1)) return age;
  };
  assert.ok(ends('five') < 2500 && ends('one') > ends('five') * 3.5, `${ends('five')} and ${ends('one')}`);
  // One knife is never on two boards
  for (let age = 0; age < 9000; age += 25) {
    const busy = GREENS.filter((_, i) => chopped('one', i, age) > 0 && chopped('one', i, age) < 1);
    assert.ok(busy.length <= 1);
  }
  assert.ok(GREENS.filter((_, i) => chopped('five', i, 1000) > 0 && chopped('five', i, 1000) < 1).length === 5);
});

test('either way finds the same seven places, one by one', () => {
  assert.equal(ALL, 7);
  for (const hands of ['one', 'five']) {
    const counts = Array.from({ length: 1000 }, (_, i) => found(hands, i * 10));
    assert.deepEqual([...new Set(counts)], [0, 1, 2, 3, 4, 5, 6, 7], hands);
    counts.slice(1).forEach((count, i) => assert.ok(count >= counts[i]));
    assert.equal(found(hands, Infinity), ALL);
  }
});

test('five boards fit beside or under each other, cut or whole, at every width', () => {
  for (const width of WIDTHS) {
    const [w, h] = boxIn(width);
    const at = plan(w, h, dotOf(width));
    assert.equal(at.boards.length, 5);
    at.boards.forEach(({ helper, green, label }, i) => {
      const { long } = grow(i, at.long, at.high);
      const pieces = cuts(i, { long, w: at.long * at.s, h: at.high * at.s, s: at.s }).length - 1;
      assert.ok(green.x + at.long + pieces - 1 <= at.W, `${GREENS[i].folder} runs off at ${width}`);
      assert.ok(green.y + at.high <= label && label * at.s + 20 <= h, `no room for its name at ${width}`);
      const next = at.boards[i + 1];
      if (!next) return;
      if (at.tall) assert.ok(next.green.y >= label + 1 && next.helper.y >= helper.y + 26, String(width));
      else assert.ok(next.green.x >= green.x + at.long + pieces - 1 && next.helper.x >= helper.x + 40, `the boards overlap at ${width}`);
    });
  }
});

const SECTION = `<html><body><section>
<button type="button" data-hands="one" aria-pressed="false"></button><button type="button" data-hands="five" aria-pressed="true"></button>
<p data-note></p><div class="chops"><div class="scene"><canvas class="dots"></canvas><canvas class="type"></canvas></div></div></section></body></html>`;

function open({ size = [1296, 328], ...options } = {}) {
  const page = browser(SECTION, { layout: (el) => (el.tagName === 'SECTION' ? [0, 0, options.width ?? 1440, 900] : [0, 0, ...size]), ...options });
  const knives = new Knives(new Page(page.find('section'), new Stage()), page.find('section'));
  return { page, knives, note: () => page.find('[data-note]').textContent };
}

test('it says how far it has got, and in the end what the difference was', async () => {
  const { page, note } = open();
  await page.advance(100);
  assert.match(note(), /^Seven places, from five boards at once\./);
  await page.press('[data-hands="one"]');
  assert.equal(note(), '0 of 7 places so far…');
  assert.equal(page.find('[data-hands="one"]').getAttribute('aria-pressed'), 'true');
  await page.advance(4500);
  assert.match(note(), /^[3-5] of 7 places so far…$/);
  await page.advance(5000);
  assert.match(note(), /^Seven places\. And everything he read to find them is still on his head\.$/);
  // Changing your mind halfway starts it over
  await page.press('[data-hands="five"]');
  await page.advance(600);
  assert.match(note(), /^\d of 7 places so far…$/);
  await page.press('[data-hands="one"]');
  assert.equal(note(), '0 of 7 places so far…');
});

test('with less motion it is chopped at once', async () => {
  const { page, note } = open({ calm: true });
  await page.press('[data-hands="one"]');
  assert.match(note(), /^Seven places\. And/);
  await page.advance(100);
  assert.ok(page.idle);
});

test('he can be seen all the way through, at the end of the board or under all he has read', async () => {
  for (const [width, size] of [[1440, [1296, 328]], [1180, [1062, 246]], [820, [738, 736]], [390, [370, 552]]]) {
    const { page } = open({ width, size });
    const canvas = page.find('.dots');
    for (const hands of ['five', 'one']) {
      await page.press(`[data-hands="${hands}"]`);
      for (let i = 0; i < 22; i += 1) {
        await page.advance(450);
        const dark = surrounds(page.sheet(canvas), { band: true });
        assert.ok(dark > 0.85, `${hands} at ${width}, ${i}: ${dark}`);
      }
    }
  }
});
