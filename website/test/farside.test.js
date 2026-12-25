// The far side: a lamp, two ways of sending somebody, and a sock (public/js/moon/farside.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { surrounds } from '../testkit/crest.js';
import { WIDTHS, dotOf, marginOf } from '../testkit/widths.js';
import { Page } from '../public/js/page.js';
import { Stage } from '../public/js/stage.js';
import { Farside, ballIn } from '../public/js/moon/farside.js';
import { LOST, SPOTS } from '../public/js/moon/finds.js';
import { Mission } from '../public/js/moon/mission.js';

const PLACES = SPOTS.map((_, i) => `src/place_${i}.py:${i + 1}`);

/** Where the ball's box is in a window of this width, as the style sheet has it, and how high the section is. */
function orb(width) {
  const edge = marginOf(width);
  if (width < 760) return { box: [edge - 12, 300, width - edge * 2 + 24, 390], high: 1300 };
  const wide = Math.min(700, width - edge * 2);
  return width <= 1240 ? { box: [(width - wide) / 2, 320, wide, 640], high: 1500 } : { box: [width - edge - 640 + 44, 60, 640, 640], high: 900 };
}

const SECTION = `<html><body><section>
<div class="scene ground"><canvas class="dots"></canvas></div>
<div class="scene rounds"><canvas class="type"></canvas><canvas class="dots"></canvas><canvas class="type"></canvas><canvas class="type"></canvas></div>
<h2>The far side</h2><div class="orb"></div>
<div class="more"><button type="button" data-send="one">Send one</button><button type="button" data-send="four">Send four</button><p class="note" data-note></p>
<ul class="finds">${PLACES.map((place) => `<li data-found="false"><span>${place}</span></li>`).join('')}</ul></div></section></body></html>`;

function open({ width = 1440, ...options } = {}) {
  const { box, high } = orb(width);
  const s = dotOf(width);
  const layout = (element) => {
    if (element.classList.contains('orb')) return box;
    if (element.closest('.more')) return [marginOf(width), high - 300, 500, 200];
    return element.tagName === 'H2' ? [marginOf(width), 60, 300, 60] : [0, 0, width, high];
  };
  const page = browser(SECTION, { width, height: high, layout, ...options });
  const mission = new Mission();
  const root = new Page(page.find('section'), new Stage());
  const far = new Farside(root, page.find('section'), mission);
  const [x, y, w, h] = box.map((v) => v / s);
  const ball = ballIn({ x, y, w, h }, s);
  const [lit, names, says] = page.findAll('.rounds .type');
  /** The pointer goes to a place on the ball, given as shares of its radius from the middle. */
  const point = async ([fx, fy], how = 'move') => {
    // What the ball hears of first, the window hears of too
    page.find('.orb').dispatch(how === 'tap' ? 'pointerdown' : 'pointermove', {});
    page[how]((ball.x + fx * ball.R) * s, (ball.y + fy * ball.R) * s);
    await page.advance(120);
  };
  return {
    page, mission, far, ball, point, W: Math.ceil(width / s), H: Math.ceil(high / s),
    note: () => page.find('[data-note]').textContent,
    found: () => page.findAll('.finds li').map((row) => row.dataset.found === 'true'),
    send: (run) => page.press(`[data-send="${run}"]`),
    dots: () => page.sheet(page.find('.rounds .dots')),
    lit: () => page.drawn(lit),
    names: () => page.written(names),
    speech: () => page.written(says).join(' '),
  };
}
const count = (list) => list.filter(Boolean).length;

test('the ball is whole in every window, and there is room over it for whoever sits there', () => {
  for (const width of WIDTHS) {
    const s = dotOf(width);
    const { box, high } = orb(width);
    const [x, y, w, h] = box.map((v) => v / s);
    const ball = ballIn({ x, y, w, h }, s);
    assert.ok(ball.R > 40, `${ball.R} dots at ${width}`);
    assert.ok(ball.x - ball.R >= -1 && ball.x + ball.R <= width / s + 1, `it is cut off at ${width}`);
    assert.ok(ball.y - ball.R - 10 >= y && ball.y + ball.R <= high / s, `it is cut off at ${width}`);
    // The one who lives there is 36 dots tall, and as far round it as the top left
    assert.ok(ball.y - Math.sin(2.085) * ball.R - 36 > 0, `his head is out of the picture at ${width}`);
  }
});

test('a visitor finds the places with a lamp of their own', async () => {
  const at = open();
  await at.page.advance(100);
  assert.equal(count(at.found()), 0);
  assert.match(at.note(), /^Eight places down there/);
  assert.equal(at.mission.searched, false);
  await at.point(SPOTS[0]);
  assert.deepEqual(at.found(), PLACES.map((_, i) => i === 0));
  assert.match(at.note(), /^You found 1 of the eight yourself\./);
  // Its name stands over it for a moment
  assert.deepEqual(at.names(), [PLACES[0]]);
  assert.equal(at.mission.searched, true);
  assert.equal(at.mission.charted, false);
  await at.page.advance(2000);
  assert.deepEqual(at.names(), []);
  for (const spot of SPOTS.slice(1)) await at.point(spot, 'tap');
  assert.equal(count(at.found()), 8);
  assert.match(at.note(), /^All eight, by hand/);
  assert.equal(at.mission.charted, true);
  // Beside the ball the lamp lights nothing, and what is lit stays lit
  const before = at.lit();
  await at.point([-1.4, 0]);
  await at.point([-1.3, 0.1]);
  assert.equal(at.lit(), before);
});

test('one goes round eight times, and four go round twice each', async () => {
  for (const [run, long, going, home] of [['one', 8400, /^Round he goes, alone/, /^Eight times round\./], ['four', 2100, /^Four go at once\./, /^Twice round each/]]) {
    const at = open();
    await at.page.advance(100);
    await at.send(run);
    assert.match(at.note(), going);
    await at.page.advance(long / 2);
    const half = count(at.found());
    assert.ok(half > 0 && half < 8, `${half} after half of it`);
    await at.page.advance(long / 2 + 100);
    assert.equal(count(at.found()), 8, run);
    assert.match(at.note(), home);
    assert.ok(at.mission.searched && at.mission.charted);
    // He keeps the visitor company while the others are out, and talks to them
    assert.deepEqual(at.page.errors, []);
  }
  const at = open();
  await at.send('four');
  await at.page.advance(700);
  assert.equal(at.speech(), 'So.');
  await at.page.advance(1000);
  assert.equal(at.speech(), 'How are you?');
  // Sent out again in the middle of it, they begin again
  await at.send('one');
  await at.page.advance(60);
  assert.equal(count(at.found()), 0);
  assert.equal(at.speech(), '');
  await at.page.advance(2200);
  assert.ok(count(at.found()) < 8, 'the four came home after all');
});

test('the one who lives there gets his sock back, and has it for good', async () => {
  const at = open();
  await at.page.advance(100);
  await at.point(LOST);
  // It is not one of the eight
  assert.equal(count(at.found()), 0);
  assert.match(at.note(), /^Eight places down there/);
  assert.deepEqual(at.names(), ['a sock']);
  assert.equal(at.mission.sock, false);
  await at.page.advance(1500 + 2050 + 200);
  assert.equal(at.mission.sock, true);
  // The next ones to go round find nothing there, and don't tell of it
  await at.send('four');
  await at.page.advance(2300);
  assert.equal(at.note(), 'Twice round each, all at once. They only bring back what matters.');
  const other = open();
  await other.send('four');
  await other.page.advance(2300);
  assert.match(other.note(), / And a sock, and somebody wanted that\.$/);
  await other.page.advance(5000);
  assert.equal(other.mission.sock, true);
});

test('somebody who wants no motion can send them too, or point', async () => {
  const at = open({ calm: true });
  await at.page.advance(100);
  // Every place they point at is lit, one frame for each
  await at.point(SPOTS[2]);
  assert.equal(count(at.found()), 1);
  await at.send('four');
  await at.page.advance(20);
  assert.equal(count(at.found()), 8);
  assert.match(at.note(), /^Twice round each/);
  assert.equal(at.mission.sock, true);
  const drawn = at.page.drawn(at.page.find('.rounds .dots'));
  await at.page.advance(3000);
  assert.equal(at.page.drawn(at.page.find('.rounds .dots')), drawn);
  assert.ok(at.page.idle);
});

test('he stands out wherever he is, and nobody leaves the picture', async () => {
  for (const width of [390, 768, 1440]) {
    for (const calm of [true, false]) {
      const at = open({ width, calm });
      await at.page.advance(100);
      assert.ok(surrounds(at.dots()) > 0.85, `at home at ${width}: ${surrounds(at.dots())}`);
      await at.send('one');
      await at.page.advance(calm ? 100 : 9600);
      assert.ok(surrounds(at.dots()) > 0.85, `back at ${width}: ${surrounds(at.dots())}`);
      assert.deepEqual(at.page.errors, []);
    }
  }
});

test('another window size keeps what has been found', async () => {
  const at = open();
  await at.page.advance(100);
  await at.point(SPOTS[4]);
  at.page.resize(1300, 900);
  await at.page.advance(200);
  assert.equal(count(at.found()), 1);
  await at.send('four');
  await at.page.advance(2300);
  at.page.resize(1440, 900);
  await at.page.advance(200);
  assert.equal(count(at.found()), 8);
  assert.deepEqual(at.page.errors, []);
});
