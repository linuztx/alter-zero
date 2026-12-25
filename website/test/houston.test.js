// Three problems, told on the app's own screen (public/js/moon/houston.js, public/js/moon/screen.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { Page } from '../public/js/page.js';
import { Stage } from '../public/js/stage.js';
import { Houston, TALES, progress } from '../public/js/moon/houston.js';
import { Mission } from '../public/js/moon/mission.js';
import { gravity, tidy } from '../public/js/moon/screen.js';

const ASKED = { planet: "It runs on Dave's laptop and nowhere else.", day: 'Reports written before breakfast in Tokyo are dated yesterday.', signal: 'Run the tests.' };
const lines = (first, count) => Array.from({ length: count }, (_, i) => `<p class="ln">${i ? `line ${i + 1}` : first}</p>`).join('');
const dots = (count) => '<i></i>'.repeat(count);
const SECTION = `<html><body><section>
<div class="scene ground"><canvas class="dots"></canvas></div>
<button type="button" data-tale="planet"></button><button type="button" data-tale="day"></button><button type="button" data-tale="signal"></button>
<button type="button" class="go" data-send></button><p data-note></p>
<div class="wall left"><canvas class="dots"></canvas></div>
<div class="screen"><div class="roll"><div class="hello">hello</div>
${Object.entries(ASKED).map(([tale, first]) => `<div class="tale" data-told="${tale}">${lines(first, 8)}</div>`).join('')}
<p class="busy" data-is="busy"><i class="ball">${dots(8)}</i><b data-verb></b><i data-took></i></p>
<p class="busy" data-is="lost"><i class="ball">${dots(8)}</i><i data-took></i><i data-away></i><i data-tries></i></p>
<span data-is="testing">Run the tests</span><span data-is="tested">Ran</span>
<p class="prompt"><span data-draft></span></p></div></div>
<div class="wall right"><canvas class="dots"></canvas></div>
<div class="scene crew"><canvas class="dots"></canvas></div>
</section></body></html>`;

/** The section, further down the page than the window reaches, with what a visitor can see of its screen. */
function open({ width = 1440, scrollY = 900, ...options } = {}) {
  const page = browser(SECTION, {
    width, height: 900,
    layout: (el) => {
      if (el.classList.contains('screen')) return [300, 1500, 700, 640];
      if (el.classList.contains('wall')) return [20, 1500, 240, 660];
      if (el.classList.contains('crew')) return [0, 1900, width, 436];
      return [0, 1000, width, 1300];
    },
    ...options,
  });
  if (scrollY) page.scrollTo(scrollY);
  const mission = new Mission();
  const houston = new Houston(new Page(page.find('body'), new Stage()), page.find('section'), mission);
  const on = (name) => page.find(`[data-is=${name}]`).dataset.on === 'true';
  return {
    page, mission, houston,
    get state() {
      return {
        step: page.find('.screen').dataset.step,
        tale: page.findAll('.tale').filter((tale) => tale.dataset.on === 'true').map((tale) => tale.dataset.told).join(),
        busy: on('busy'), lost: on('lost'), tested: on('tested'),
      };
    },
    says: (name) => page.find(`[data-${name}]`).textContent,
  };
}

test('a story puts its lines on the screen one by one, and counts the seconds the app says it took', () => {
  const { planet, day, signal } = TALES;
  assert.deepEqual(progress(planet, 0), { step: 1, took: 0, away: 0 });
  assert.deepEqual(progress(planet, 2100), { step: 3, took: 6, away: 0 });
  assert.deepEqual(progress(planet, Infinity), { step: 8, took: 19, away: 0 });
  assert.deepEqual(progress(day, 1e6), { step: 8, took: 26, away: 0 });
  assert.deepEqual(progress(signal, 1e6), { step: 8, took: 11, away: 0 });
  // The signal is gone from the fourth line to the sixth
  const away = (ms) => progress(signal, ms).away;
  assert.deepEqual([2600, 2700, 3300, 4400, 6400, 6500].map(away), [0, 1, 2, 4, 6, 0]);
  for (const tale of Object.values(TALES)) {
    assert.equal(tale.lines.length, 8);
    let last = { step: 0, took: 0 };
    for (let ms = 0; ms < 9000; ms += 90) {
      const now = progress(tale, ms);
      assert.ok(now.step >= last.step && now.took >= last.took);
      last = now;
    }
  }
});

test('a problem waits in the prompt until somebody sends it up', async () => {
  const at = open({ scrollY: 0 });
  const { page, mission } = at;
  await page.advance(300);
  assert.deepEqual(at.state, { step: '0', tale: 'planet', busy: false, lost: false, tested: false });
  assert.equal(at.says('draft'), ASKED.planet);
  assert.equal(at.says('send'), 'Send it up');
  const before = at.says('note');

  await page.press('[data-send]');
  assert.deepEqual(at.state, { step: '1', tale: 'planet', busy: true, lost: false, tested: false });
  assert.equal(at.says('draft'), '');
  assert.equal(at.says('verb'), 'Skittering…');
  await page.advance(2200);
  assert.equal(at.state.step, '3');
  assert.equal(page.find('[data-took]').textContent, '7s');
  assert.equal(mission.mended.size, 0);
  await page.advance(4300);
  assert.deepEqual(at.state, { step: '8', tale: 'planet', busy: false, lost: false, tested: true });
  assert.equal(at.says('send'), 'Send it again');
  assert.notEqual(at.says('note'), before);
  assert.deepEqual([...mission.mended], ['planet']);

  // The next one waits again
  await page.press('[data-tale=day]');
  assert.deepEqual(at.state, { step: '0', tale: 'day', busy: false, lost: false, tested: false });
  assert.equal(at.says('draft'), ASKED.day);
  assert.equal(page.find('[data-tale=day]').getAttribute('aria-pressed'), 'true');
  assert.equal(page.find('[data-tale=planet]').getAttribute('aria-pressed'), 'false');
  await page.advance(9000);
  assert.equal(at.state.step, '0');
  // Choosing another in the middle of one stops it
  await page.press('[data-send]');
  await page.advance(1000);
  await page.press('[data-tale=signal]');
  await page.advance(9000);
  assert.deepEqual(at.state, { step: '0', tale: 'signal', busy: false, lost: false, tested: false });
  assert.deepEqual([...mission.mended], ['planet']);
  assert.deepEqual(page.errors, []);
});

test('behind the Moon he waits for the signal, counts, and picks up where he was', async () => {
  const at = open({ scrollY: 0 });
  const { page, mission } = at;
  await page.press('[data-tale=signal]');
  await page.press('[data-send]');
  const early = at.says('note');
  await page.advance(2900);
  assert.deepEqual(at.state, { step: '4', tale: 'signal', busy: false, lost: true, tested: false });
  assert.equal(at.says('away'), '1s');
  assert.equal(at.says('tries'), '1 attempt');
  assert.notEqual(at.says('note'), early);
  await page.advance(1700);
  assert.equal(at.says('tries'), '3 attempts');
  await page.advance(2100);
  assert.deepEqual(at.state, { step: '6', tale: 'signal', busy: true, lost: false, tested: true });
  await page.advance(1500);
  assert.equal(at.state.step, '8');
  assert.deepEqual([...mission.mended], ['signal']);
  assert.deepEqual(page.errors, []);
});

test('the first story plays by itself once, when half of the screen is in view, and that is nobody’s work but his', async () => {
  const at = open({ scrollY: 0 });
  const { page, mission } = at;
  // A corner of it is not enough
  page.scrollTo(700);
  await page.advance(2000);
  assert.equal(at.state.step, '0');
  page.scrollTo(1000);
  await page.advance(200);
  assert.equal(at.state.step, '1');
  await page.advance(7000);
  assert.equal(at.state.step, '8');
  assert.equal(mission.mended.size, 0);
  page.scrollTo(0);
  await page.advance(500);
  page.scrollTo(1000);
  await page.press('[data-tale=day]');
  await page.advance(3000);
  assert.equal(at.state.step, '0');

  // It doesn't start over the head of somebody who has chosen
  const other = open({ scrollY: 0 });
  await other.page.press('[data-tale=day]');
  other.page.scrollTo(1000);
  await other.page.advance(3000);
  assert.equal(other.state.step, '0');
});

test('with less motion a story is told at once, and the page is still after it', async () => {
  const at = open({ calm: true, scrollY: 0 });
  const { page, mission } = at;
  await page.advance(200);
  assert.deepEqual(at.state, { step: '8', tale: 'planet', busy: false, lost: false, tested: true });
  assert.equal(mission.mended.size, 0);
  await page.press('[data-tale=signal]');
  assert.equal(at.state.step, '0');
  await page.press('[data-send]');
  assert.deepEqual(at.state, { step: '8', tale: 'signal', busy: false, lost: false, tested: true });
  assert.deepEqual([...mission.mended], ['signal']);
  page.scrollTo(1000);
  await page.advance(3000);
  assert.ok(page.idle);
  assert.deepEqual(page.errors, []);
});

test('lines that no longer fit leave a screen from the top, whole, and the banner goes first', () => {
  const high = { hello: 70, ln: 30, prompt: 80 };
  const shown = (el) => !el.hidden && (el.closest('.tale')?.dataset.on ?? 'true') === 'true';
  let room = 640;
  const page = browser(SECTION, {
    layout: (el) => {
      if (el.classList.contains('screen')) return [0, 0, 700, room];
      if (!el.classList.contains('roll')) return undefined;
      const parts = Object.entries(high).flatMap(([name, h]) => [...el.querySelectorAll(`.${name}`)].map((part) => [part, h]));
      return [0, 0, 700, Math.max(room, parts.filter(([part]) => shown(part)).reduce((sum, [, h]) => sum + h, 0))];
    },
  });
  const screen = page.find('.screen');
  for (const tale of page.findAll('.tale')) tale.dataset.on = String(tale.dataset.told === 'planet');
  const gone = () => [screen.querySelector('.hello'), ...screen.querySelector('[data-told=planet]').querySelectorAll('.ln')].map((el) => Number(el.hidden)).join('');
  for (const [size, left] of [[640, '000000000'], [370, '100000000'], [280, '111000000'], [640, '000000000']]) {
    room = size;
    tidy(screen);
    assert.equal(gone(), left, `${size}`);
  }
});

test('on a phone the screen is as tall as the whole story before it starts', async () => {
  // As tall as the lines it shows
  const tall = (el) => 100 + Number(el.dataset.step ?? 0) * 50 + (el.querySelector('[data-told=day]').dataset.on === 'true' ? 300 : 0);
  const at = open({
    width: 390, scrollY: 0,
    layout: (el) => (el.classList.contains('screen') ? [0, 1500, 380, tall(el)] : [0, 1000, 390, 400]),
  });
  const { page } = at;
  const screen = page.find('.screen');
  await page.advance(100);
  assert.equal(screen.style.minHeight, '500px');
  assert.equal(screen.dataset.step, '0');
  await page.press('[data-tale=day]');
  assert.equal(screen.style.minHeight, '800px');
  await page.press('[data-send]');
  await page.advance(900);
  assert.equal(screen.style.minHeight, '800px');
  assert.equal(screen.dataset.step, '2');
  // A big screen has room for all of them
  const wide = open({ scrollY: 0 });
  await wide.page.advance(100);
  assert.ok(!wide.page.find('.screen').style.minHeight);
});

test("the app's ball hops from one end of its eight cells to the other and back", () => {
  const page = browser(`<html><body><i class="ball">${dots(8)}</i></body></html>`);
  const ball = page.find('.ball');
  /** Where it is, in half cells, and how high: 0 is the bottom. */
  const at = (t) => {
    gravity(ball, t);
    const cells = [...ball.children].map((cell) => cell.textContent.codePointAt(0) - 0x2800);
    assert.equal(cells.length, 8);
    assert.ok(cells.every((bits) => bits >= 0 && bits < 256 && (bits & 192)), 'the floor has a gap');
    const lit = [...ball.children].map((cell, i) => (cell.style.color ? i : -1)).filter((i) => i >= 0);
    const [, high] = [0, Math.max(...lit.map((i) => (cells[i] & 9 ? 3 : cells[i] & 18 ? 2 : cells[i] & 36 ? 1 : 0)))];
    return { left: lit[0], cells: lit.length, high };
  };
  assert.equal(at(0).left, 0);
  assert.equal(at(1190).left, 6);
  assert.equal(at(2390).left, 0);
  assert.ok(at(300).high > at(0).high, 'it does not leave the floor');
  for (let t = 0; t < 2400; t += 40) {
    const { left, cells } = at(t);
    assert.ok(left >= 0 && cells >= 1 && cells <= 2);
  }
});
