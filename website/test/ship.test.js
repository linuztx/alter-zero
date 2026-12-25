// The whole ship, cut in half (public/js/moon/ship.js, public/js/moon/hull.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { HIGH, WIDE } from '../public/js/moon/indoors.js';
import { ALL, Mission } from '../public/js/moon/mission.js';
import { ROOMS } from '../public/js/moon/rooms.js';
import { Ship, visited } from '../public/js/moon/ship.js';
import { Page } from '../public/js/page.js';
import { INK } from '../public/js/paints.js';
import { ink } from '../public/js/pixels.js';
import { Stage } from '../public/js/stage.js';
import { browser } from '../testkit/browser.js';
import { BLUES, surrounds } from '../testkit/crest.js';

const SHADOW = ink('#2b2640');

/** Where everything is in a window of 1440, 390 and 330 pixels: the rooms are in fours, threes and pairs under the two at the top. */
const LAYOUTS = {
  1440: { s: 4, hold: [708, 0, 688, 772], first: [736, 124], pitch: [160, 136], across: 4, top: [1, 2], h: 132, slate: [72, 1200, 300, 206] },
  390: { s: 3, hold: [0, 0, 390, 660], first: [18, 66], pitch: [120, 105], across: 3, top: [0.5, 1.5], h: 102, slate: [10, 905, 360, 90] },
  330: { s: 3, hold: [30, 0, 270, 870], first: [48, 66], pitch: [120, 105], across: 2, top: [0, 1], h: 102, slate: [10, 905, 300, 90] },
};
function placeOf({ s, first: [x, y], pitch: [right, down], across, top, h }, i) {
  const [column, row] = i < 2 ? [top[i], 0] : [(i - 2) % across, 1 + Math.floor((i - 2) / across)];
  return [x + column * right, 1000 + y + row * down, WIDE * s, h];
}

const MARKUP = `<html><body><div class="moon"><section id="ship">
  <div class="scene ground"><canvas class="dots"></canvas></div>
  <h2 class="ink"></h2><div class="slate">${ROOMS.map((key) => `<div class="card" data-card="${key}" hidden></div>`).join('')}</div>
  <p class="ink" data-visited></p><div class="scene guide"><canvas class="dots"></canvas></div>
  <div class="hold"><div class="scene"><canvas class="dots"></canvas></div>
  <div class="rooms">${ROOMS.map((key) => `<button class="room" data-room="${key}" aria-pressed="false"></button>`).join('')}</div></div>
</section></div></body></html>`;

function open({ width = 1440, calm = false } = {}) {
  const at = LAYOUTS[width];
  const [left, , w, h] = at.hold;
  const page = browser(MARKUP, {
    width, calm, layout: (element) => {
      if (element.classList.contains('room')) return placeOf(at, page.findAll('.room').indexOf(element));
      if (element.classList.contains('guide') || element.closest('.guide')) return width > 1180 ? [52, 1400, 460, 176] : [0, 0, 0, 0];
      if (element.closest('.hold')) return [left, 1000, w, h];
      if (element.classList.contains('slate')) return at.slate;
      if (element.closest('.ground') || element.id === 'ship') return [0, 900, width, h + 200];
      if (element.classList.contains('ink')) return [72, 1010, 300, 60];
      return [0, 0, width, 3000];
    },
  });
  page.scrollTo(900);
  const mission = new Mission();
  const ship = new Ship(new Page(page.find('.moon'), new Stage()), page.find('#ship'), mission);
  const dots = (selector) => {
    const { data, width: across } = page.sheet(page.find(selector));
    const own = new Uint32Array(data.buffer);
    return (x, y) => own[y * across + x];
  };
  return { page, mission, ship, at, dots, card: () => page.findAll('.card').filter((card) => !card.hidden).map((card) => card.dataset.card) };
}
const on = (page) => page.findAll('.room').filter((room) => room.getAttribute('aria-pressed') === 'true').map((room) => room.dataset.room);

test('the note counts the rooms they have been in', () => {
  assert.equal(visited(1), 'You have been in one of them.');
  assert.equal(visited(2), 'You have been in 2 of them.');
  assert.equal(visited(ALL.rooms), 'That was all fourteen. There is no basement.');
});

test('the ship is sawn through just where the rooms are, and every room has a sign for its name', async () => {
  for (const width of Object.keys(LAYOUTS).map(Number)) {
    const { page, at, dots } = open({ width });
    await page.advance(100);
    const [hull, inside] = [dots('.ground canvas'), dots('.hold canvas')];
    ROOMS.forEach((key, i) => {
      const [x, y, w, h] = placeOf(at, i);
      const [left, top, wide, tall] = [x / at.s, (y - 900) / at.s, w / at.s, h / at.s].map(Math.round);
      for (const [a, b] of [[left - 1, top + 9], [left + wide, top + 9], [left + 9, top - 1]]) assert.equal(hull(a, b), INK.K, `${key} at ${width} has no frame`);
      for (let a = left; a < left + wide; a += 1) assert.equal(hull(a, top + HIGH + 3), INK.W, `${key} at ${width} has no sign`);
      assert.ok(tall > HIGH + 5);
      const [col, row] = [(x - at.hold[0]) / at.s, (y - 1000) / at.s].map(Math.round);
      assert.ok(inside(col, row) && inside(col + WIDE - 1, row + HIGH - 1), `${key} at ${width} is somewhere else`);
      assert.ok(!inside(col, row + HIGH), 'nothing is painted over its sign');
    });
  }
});

test('the light goes on where somebody points, tabs or presses, and stays on behind them', async () => {
  const { page, mission, card, dots } = open();
  await page.advance(200);
  assert.deepEqual([on(page), card()], [['plan'], ['plan']]);
  const light = (key) => {
    const own = dots('.hold canvas');
    const [x, y] = placeOf(LAYOUTS[1440], ROOMS.indexOf(key)).map((v, i) => Math.round((v - [708, 1000][i]) / 4));
    return own(x + 17, y) === INK.w;
  };
  assert.equal(light('secrets'), false);
  page.find('[data-room=secrets]').dispatch('pointerenter', { pointerType: 'mouse' });
  await page.advance(200);
  assert.deepEqual([on(page), card()], [['secrets'], ['secrets']]);
  assert.ok(light('secrets') && light('plan'));
  // A finger that only scrolls past means nothing by it
  page.find('[data-room=goal]').dispatch('pointerenter', { pointerType: 'touch' });
  await page.advance(200);
  assert.deepEqual(on(page), ['secrets']);
  page.find('[data-room=goal]').dispatch('focus');
  await page.advance(200);
  assert.deepEqual([on(page), card()], [['goal'], ['goal']]);
  await page.press('[data-room=rewind]');
  assert.deepEqual([on(page), card()], [['rewind'], ['rewind']]);
  assert.deepEqual([...mission.rooms], ['plan', 'secrets', 'goal', 'rewind']);
  assert.equal(page.find('[data-visited]').textContent, visited(4));
});

test('Crest points at the ship, hops when they go into another room, and can be seen doing it', async () => {
  const { page } = open();
  await page.advance(1500);
  const sheet = () => page.sheet(page.find('.guide canvas'));
  /** The lowest row that has some of him in it. */
  const foot = () => {
    const own = new Uint32Array(sheet().data.buffer);
    return Math.floor(own.findLastIndex((dot) => BLUES.has(dot)) / sheet().width);
  };
  assert.ok(surrounds(sheet()) > 0.85, `${surrounds(sheet())}`);
  const before = foot();
  await page.press('[data-room=empty]');
  await page.advance(450);
  assert.ok(foot() < before - 8, `${foot()} from ${before}`);
  assert.ok(surrounds(sheet()) > 0.85);
  await page.advance(1000);
  assert.ok(Math.abs(foot() - before) < 2, 'he is down again');
  // The same room is no reason to hop
  await page.press('[data-room=empty]');
  await page.advance(450);
  assert.ok(Math.abs(foot() - before) < 2);
});

test('a card that follows the reader has no shadow to leave behind', async () => {
  const shaded = async (width) => {
    const { page, dots } = open({ width });
    await page.advance(100);
    const { s, slate: [x, y, w, h] } = LAYOUTS[width];
    return dots('.ground canvas')(Math.round((x + w) / s) + 2, Math.round((y + h - 900) / s) - 1) === SHADOW;
  };
  assert.equal(await shaded(1440), true);
  assert.equal(await shaded(390), false);
});

test('where the window is too narrow for him the ship does without a guide', async () => {
  const { page } = open({ width: 390 });
  await page.advance(500);
  assert.equal(page.drawn(page.find('.guide canvas')), 0);
  assert.ok(page.drawn(page.find('.hold canvas')) > 0);
});

test('where nothing may move the light still goes on, once', async () => {
  const { page } = open({ calm: true });
  await page.advance(300);
  const before = page.drawn(page.find('.hold canvas'));
  await page.press('[data-room=storage]');
  await page.advance(300);
  assert.equal(page.drawn(page.find('.hold canvas')), before + 1);
  assert.ok(page.idle);
});
