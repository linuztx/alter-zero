// How far it is to go home (public/js/moon/away.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { Page } from '../public/js/page.js';
import { Stage } from '../public/js/stage.js';
import { Away, kilometres } from '../public/js/moon/away.js';

const PLACES = { rope: 3600, far: 4600, radio: 5700, splash: 6400 };

test('the Moon is where it is, and he goes round it on his rope', () => {
  const at = (y, fell) => kilometres(y, PLACES, fell);
  assert.equal(at(0), 384400);
  assert.equal(at(PLACES.rope - 400), 384400);
  // In orbit he is a little nearer, behind the Moon a good deal further off
  assert.equal(at(PLACES.rope + 500), 384290);
  assert.equal(at(PLACES.far + 700), 387900);
  assert.equal(at(PLACES.radio + 400), 384400);
  // Down there it only counts how far he has fallen
  assert.equal(at(PLACES.splash + 300, 0), 384400);
  assert.equal(at(PLACES.splash + 300, 1), 0);
  const falls = [0.1, 0.3, 0.5, 0.7, 0.9, 0.97].map((fell) => at(PLACES.splash + 300, fell));
  falls.slice(1).forEach((km, i) => assert.ok(km < falls[i]));
  // Round numbers, until he is nearly there
  for (let y = 0; y < 7000; y += 37) assert.equal(at(y) % 10, 0);
});

test('the sign shows while somebody scrolls, and leaves them alone when they read', async () => {
  const tops = { top: 0, ...PLACES };
  const page = browser(`<html><body><div class="moon">${Object.keys(tops).map((id) => `<section id="${id}"></section>`).join('')}</div><p class="away" hidden></p></body></html>`, {
    width: 1440, height: 900, layout: (element) => (element.id ? [0, tops[element.id], 1440, 900] : [0, 0, 1440, 7600]),
  });
  const sign = page.find('.away');
  const away = new Away(new Page(page.find('.moon'), new Stage()), sign);
  assert.equal(sign.hidden, false);
  assert.equal(sign.textContent, '384,400 km from home');
  assert.equal(sign.dataset.show, 'true', 'and that is the first thing it says');
  await page.advance(5000);
  assert.equal(sign.dataset.show, 'true');
  page.scrollTo(4600);
  assert.equal(sign.textContent, '387,900 km from home');
  await page.advance(1000);
  page.scrollTo(4700);
  await page.advance(1000);
  assert.equal(sign.dataset.show, 'true');
  await page.advance(1000);
  assert.equal(sign.dataset.show, 'false');
  // While he falls the page may stand still
  page.scrollTo(6700);
  await page.advance(3000);
  away.fall(1);
  assert.equal(sign.textContent, 'Home again');
  assert.equal(sign.dataset.show, 'false');
});
