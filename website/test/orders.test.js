// Three orders, told on the app's own screen (public/js/ramen/orders.js, public/js/ramen/screen.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { Page } from '../public/js/page.js';
import { Stage } from '../public/js/stage.js';
import { Bill } from '../public/js/ramen/bill.js';
import { COURSES, Orders, countdown, progress } from '../public/js/ramen/orders.js';
import { tidy } from '../public/js/ramen/screen.js';

const lines = (count) => Array.from({ length: count }, (_, i) => `<p class="ln">line ${i + 1}</p>`).join('');
const SECTION = `<html><body><section>
<div class="scene"><canvas class="dots"></canvas><canvas class="type"></canvas></div>
<button type="button" data-slip="cent"></button><button type="button" data-slip="tour"></button><button type="button" data-slip="tip"></button>
<div class="screen"><div class="roll"><div class="hello">hello</div>
<div class="tale" data-tale="cent">${lines(8)}</div><div class="tale" data-tale="tour">${lines(6)}</div>
<div class="tale" data-tale="tip">${lines(3)}<p class="ln"><span data-answer="whole">all</span><span data-answer="food">food</span><span data-answer="fixed">fixed</span></p>${lines(4)}</div>
<div class="ask"><button type="button" data-tip="whole"></button><button type="button" data-tip="food"></button><button type="button" data-tip="fixed"></button><p data-left></p></div>
<p class="busy"><b data-verb></b><i data-took></i></p><div class="rest">prompt</div></div></div></section></body></html>`;

/** The section, with what a visitor can see of its screen. */
function open(options = {}) {
  const page = browser(SECTION, { layout: (el) => (el.classList.contains('scene') || el.tagName === 'CANVAS' ? [0, 0, 544, 720] : [0, 0, 672, 640]), ...options });
  const bill = new Bill();
  const on = (selector) => page.find(selector).dataset.on === 'true';
  const orders = new Orders(new Page(page.find('section'), new Stage()), page.find('section'), bill);
  return {
    page, bill, orders,
    get state() {
      return {
        step: page.find('.screen').dataset.step,
        tale: page.findAll('.tale').filter((tale) => tale.dataset.on === 'true').map((tale) => tale.dataset.tale).join(),
        busy: on('.busy'), asks: on('.ask'), rest: on('.rest'),
      };
    },
  };
}

test('a course puts its lines on the screen one by one, and counts the seconds the app says it took', () => {
  const { cent, tour, tip, tipped } = COURSES;
  assert.deepEqual(progress(cent, 0), { done: false, step: 1, took: 0 });
  assert.deepEqual(progress(cent, 1900), { done: false, step: 3, took: 6 });
  assert.deepEqual(progress(cent, Infinity), { done: true, step: 8, took: 21 });
  assert.deepEqual(progress(tour, 1e6), { done: true, step: 6, took: 9 });
  assert.deepEqual(progress(tip, 1e6), { done: true, step: 3, took: 6 });
  // It goes on where it stopped to ask
  assert.deepEqual(progress(tipped, 0), { done: false, step: 4, took: 6 });
  assert.deepEqual(progress(tipped, 1e6), { done: true, step: 8, took: 17 });
  for (const course of Object.values(COURSES)) {
    let last = { step: 0, took: 0 };
    for (let ms = 0; ms < 7000; ms += 90) {
      const now = progress(course, ms);
      assert.ok(now.step >= last.step && now.took >= last.took);
      last = now;
    }
  }
});

test('it opens on an order that has been cooked, and taking a slip cooks another', async () => {
  const at = open();
  const { page, bill } = at;
  await page.advance(100);
  assert.deepEqual(at.state, { step: '8', tale: 'cent', busy: false, asks: false, rest: true });
  assert.equal(page.find('[data-slip="cent"]').getAttribute('aria-pressed'), 'true');
  assert.equal(bill.cooked, 0);

  await page.press('[data-slip="tour"]');
  assert.deepEqual(at.state, { step: '1', tale: 'tour', busy: true, asks: false, rest: true });
  assert.equal(page.find('[data-verb]').textContent, 'Simmering…');
  assert.equal(page.find('[data-slip="tour"]').getAttribute('aria-pressed'), 'true');
  assert.equal(bill.cooked, 1);
  await page.advance(2100);
  assert.equal(at.state.step, '3');
  assert.equal(page.find('[data-took]').textContent, '4s');
  // Another one before it is done
  await page.press('[data-slip="cent"]');
  assert.deepEqual(at.state, { step: '1', tale: 'cent', busy: true, asks: false, rest: true });
  assert.equal(page.find('[data-verb]').textContent, 'Noodling…');
  await page.advance(6500);
  assert.deepEqual(at.state, { step: '8', tale: 'cent', busy: false, asks: false, rest: true });
  assert.equal(bill.cooked, 2);
  assert.deepEqual(page.errors, []);
});

test('the third one stops to ask, and the clock beside the question runs', async () => {
  const at = open();
  const { page } = at;
  await page.press('[data-slip="tip"]');
  await page.advance(2300);
  assert.deepEqual(at.state, { step: '3', tale: 'tip', busy: false, asks: true, rest: false });
  assert.equal(page.find('[data-left]').textContent, 'Timeout: 10:00');
  await page.advance(62000);
  assert.equal(page.find('[data-left]').textContent, 'Timeout: 8:58');

  await page.press('[data-tip="food"]');
  assert.deepEqual(at.state, { step: '4', tale: 'tip', busy: true, asks: false, rest: true });
  assert.deepEqual(page.findAll('[data-answer]').map((el) => el.dataset.on), ['false', 'true', 'false']);
  // The answer that had the focus is gone
  assert.equal(page.focused, page.find('[data-slip="tip"]'));
  await page.advance(3200);
  assert.deepEqual(at.state, { step: '8', tale: 'tip', busy: false, asks: false, rest: true });
  // Asked again, it asks again
  await page.press('[data-slip="tip"]');
  await page.advance(2300);
  assert.equal(at.state.asks, true);
  // and it can be left hanging
  await page.press('[data-slip="cent"]');
  await page.advance(7000);
  assert.deepEqual(at.state, { step: '8', tale: 'cent', busy: false, asks: false, rest: true });
  assert.deepEqual(page.errors, []);
});

test('the clock goes down to nothing and stays there', () => {
  assert.equal(countdown(0), '10:00');
  assert.equal(countdown(999), '10:00');
  assert.equal(countdown(61500), '8:59');
  assert.equal(countdown(1e9), '0:00');
});

test('with less motion an order is ready at once, but still asks', async () => {
  const at = open({ calm: true });
  const { page, bill } = at;
  await page.press('[data-slip="tour"]');
  assert.deepEqual(at.state, { step: '6', tale: 'tour', busy: false, asks: false, rest: true });
  await page.press('[data-slip="tip"]');
  assert.equal(at.state.asks, true);
  await page.press('[data-tip="fixed"]');
  assert.deepEqual(at.state, { step: '8', tale: 'tip', busy: false, asks: false, rest: true });
  assert.equal(bill.cooked, 2);
  await page.advance(2000);
  assert.ok(page.idle);
  assert.deepEqual(page.errors, []);
});

test('lines that no longer fit leave a screen from the top, whole, and the banner goes first', () => {
  const high = { hello: 70, ln: 30, busy: 34, rest: 80 };
  const shown = (el) => !el.hidden && el.dataset.on !== 'false';
  let room = 640;
  const page = browser(SECTION, {
    layout: (el) => {
      if (el.classList.contains('screen')) return [0, 0, 672, room];
      if (!el.classList.contains('roll')) return undefined;
      const parts = Object.entries(high).flatMap(([name, h]) => [...el.querySelectorAll(`.${name}`)].map((part) => [part, h]));
      return [0, 0, 672, Math.max(room, parts.filter(([part]) => shown(part) && (part.closest('.tale')?.dataset.on ?? 'true') === 'true').reduce((sum, [, h]) => sum + h, 0))];
    },
  });
  const screen = page.find('.screen');
  for (const tale of page.findAll('.tale')) tale.dataset.on = String(tale.dataset.tale === 'cent');
  const gone = () => [screen.querySelector('.hello'), ...screen.querySelector('[data-tale="cent"]').querySelectorAll('.ln')].map((el) => Number(el.hidden)).join('');
  tidy(screen);
  assert.equal(gone(), '000000000');
  room = 370;
  tidy(screen);
  assert.equal(gone(), '100000000');
  room = 300;
  tidy(screen);
  assert.equal(gone(), '111000000');
  room = 640;
  tidy(screen);
  assert.equal(gone(), '000000000');
});
