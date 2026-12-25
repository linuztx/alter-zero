// Sixteen stations: a dial, a key for each, and somebody to hold the aerial (public/js/moon/radio.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { surrounds } from '../testkit/crest.js';
import { dotOf, marginOf } from '../testkit/widths.js';
import { Page } from '../public/js/page.js';
import { Stage } from '../public/js/stage.js';
import { Mission } from '../public/js/moon/mission.js';
import { Radio } from '../public/js/moon/radio.js';
import { STATIONS } from '../public/js/moon/stations.js';

const SECTION = `<html><body><section>
<div class="scene ground"><canvas class="dots"></canvas></div>
<div class="scene tuner"><canvas class="type"></canvas><canvas class="dots"></canvas><canvas class="type"></canvas><canvas class="type"></canvas></div>
<div class="words"><h2>Sixteen stations</h2><p class="intro">He does</p><p class="note" data-note></p></div>
<div class="set"><div class="window"><p class="rds"><span class="aloud"></span><span data-pay></span></p></div>
<div class="dial"><button type="button" data-nudge="-1"></button><input type="range" min="0" max="15" step="0.01"><button type="button" data-nudge="1"></button></div>
<div class="bank">${STATIONS.map(({ name }, i) => `<button class="key" type="button" data-station="${i}" aria-pressed="false">${name}</button>`).join('')}<span class="last"></span></div></div></section></body></html>`;

/** The set and everything on it in a window of this width, about as the style sheet has it. */
function laid(width) {
  const edge = marginOf(width);
  let [x, y, w] = [width - edge - 836, 120, 836];
  if (width < 760) [x, y, w] = [edge - 8, 460, width - edge * 2 + 16];
  else if (width <= 1350) [x, y, w] = [Math.max(edge, (width - 836) / 2), 430, Math.min(836, width - edge * 2)];
  const [phone, pad] = [width < 760, width < 760 ? 14 : 24];
  const high = phone ? 192 : 138;
  return {
    set: [x, y, w, phone ? 640 : 400],
    window: [x + pad, y + 20, w - pad * 2, high],
    rds: [x + pad, y + 20 + high - (phone ? 72 : 33), w - pad * 2, phone ? 62 : 22],
    input: [x + pad + 72, y + 20 + high + 14, w - pad * 2 - 144, 56],
    bank: [x + pad, y + high + 100, w - pad * 2, phone ? 420 : 130],
    last: [x + pad + 340, y + high + 170, 200, 60],
    high: y + (phone ? 700 : 480),
  };
}

/** `words` is how far down the words beside it go. */
function open({ width = 1440, words = 340, ...options } = {}) {
  const at = laid(width);
  const layout = (element) => {
    if (element.tagName === 'INPUT') return at.input;
    for (const name of ['rds', 'window', 'last', 'bank', 'set']) if (element.classList.contains(name)) return at[name];
    if (element.closest('.bank')) return at.bank;
    if (element.classList.contains('words') || element.closest('.words')) return [marginOf(width), 40, 380, words - 40];
    return [0, 0, width, at.high];
  };
  const page = browser(SECTION, { width, height: at.high, layout, ...options });
  const mission = new Mission();
  const root = new Page(page.find('section'), new Stage());
  const radio = new Radio(root, page.find('section'), mission);
  const [screen, sky, says] = page.findAll('.tuner .type');
  const slider = page.find('input');
  return {
    page, mission, radio, slider, at, s: dotOf(width),
    note: () => page.find('[data-note]').textContent,
    pay: () => page.find('[data-pay]').textContent,
    who: () => page.find('.aloud').textContent,
    pressed: () => page.findAll('.key').filter((key) => key.getAttribute('aria-pressed') === 'true').map((key) => key.textContent).join(),
    /** The visitor's hand moves the needle to a place on the scale, and holds it there or lets it go. */
    drag: (to, letGo = false) => { slider.value = String(to); slider.dispatch('input', {}); if (letGo) slider.dispatch('change', {}); },
    key: (key) => page.key(slider, key),
    dots: () => page.sheet(page.find('.tuner .dots')),
    screen: () => page.written(screen).join(''),
    sky: () => page.written(sky).join(''),
    speech: () => page.written(says).join(' '),
  };
}

test('it comes on with the first of them, and somebody holds the aerial', async () => {
  const at = open();
  await at.page.advance(1000);
  assert.equal(at.pressed(), 'ChatGPT');
  assert.equal(at.pay(), STATIONS[0].pay);
  assert.equal(at.who(), 'ChatGPT: ');
  assert.equal(at.slider.getAttribute('aria-valuetext'), 'ChatGPT');
  assert.equal(at.note(), 'Somebody has to hold the antenna.');
  assert.equal(at.mission.tuned, false);
  // The name comes out of the sky as well
  assert.match(at.sky().slice(0, 40), /^[CHATGP]+$/i);
  assert.equal(at.speech(), '');
});

test('a key runs the needle there, past everybody in between', async () => {
  const at = open();
  await at.page.advance(1000);
  await at.page.press('[data-station="11"]');
  assert.equal(at.pressed(), 'OpenRouter');
  assert.equal(at.pay(), STATIONS[11].pay);
  assert.equal(at.mission.tuned, true);
  assert.match(at.note(), /^There it is, clear as anything/);
  const passed = [];
  for (let i = 0; i < 20; i += 1) {
    await at.page.advance(100);
    passed.push(Number(at.slider.value));
  }
  assert.ok(passed[0] > 0 && passed[0] < 11, `${passed}`);
  assert.equal(passed.at(-1), 11);
  // He says something about it once it is there
  await at.page.press('[data-station="12"]');
  await at.page.advance(900);
  assert.equal(at.speech(), 'Nobody move.');
  await at.page.advance(2500);
  assert.equal(at.speech(), '');
});

test('the ones on your own machine need no aerial, and the unofficial ones come and go', async () => {
  const at = open();
  await at.page.press('[data-station="4"]');
  await at.page.advance(1500);
  assert.match(at.note(), /from inside the house/);
  assert.equal(at.speech(), 'Look, no hands.');
  assert.equal(at.sky(), '');
  await at.page.press('[data-station="14"]');
  await at.page.advance(1500);
  assert.match(at.note(), /^It comes and goes/);
  assert.equal(at.speech(), 'Hold on. No. Yes!');
});

test('a hand on the dial finds nobody between two stations', async () => {
  const at = open();
  await at.page.advance(1000);
  at.drag(6.5);
  await at.page.advance(200);
  assert.equal(at.pressed(), '');
  assert.equal(at.who(), 'Static: ');
  assert.equal(at.pay(), 'Nobody you know. That is the rest of the universe.');
  assert.equal(at.note(), 'He is looking for it.');
  assert.equal(at.slider.value, '6.5', 'and the needle stays in it');
  // Near one it is as good as there, and let go it is
  at.drag(8.2);
  await at.page.advance(100);
  assert.equal(at.pressed(), 'Cline');
  at.drag(8.8, true);
  await at.page.advance(1000);
  assert.equal(at.pressed(), 'Meta');
  assert.equal(Number(at.slider.value), 9);
});

test('the keyboard and the two buttons go one station at a time', async () => {
  const at = open();
  await at.page.advance(1000);
  assert.equal(at.key('ArrowRight'), true);
  assert.equal(at.pressed(), 'GitHub Copilot');
  at.key('End');
  assert.equal(at.pressed(), 'Meta Muse');
  at.key('PageUp');
  assert.equal(at.pressed(), 'Meta Muse', 'there is nothing after the last one');
  at.key('Home');
  assert.equal(at.pressed(), 'ChatGPT');
  assert.equal(at.key('Tab'), false, 'and no other key is taken');
  // The buttons go round
  await at.page.press('[data-nudge="-1"]');
  assert.equal(at.pressed(), 'Meta Muse');
  await at.page.press('[data-nudge="1"]');
  assert.equal(at.pressed(), 'ChatGPT');
});

test('somebody who wants no motion reads the name at once', async () => {
  const at = open({ calm: true });
  await at.page.advance(200);
  await at.page.press('[data-station="5"]');
  await at.page.advance(50);
  assert.equal(Number(at.slider.value), 5);
  assert.ok([...'LMSTUDIO'].every((letter) => at.screen().includes(letter)));
  await at.page.advance(2000);
  assert.ok(at.page.idle);
});

test('he stands out on his radio, and the names fit in its window', async () => {
  for (const width of [320, 390, 768, 1100, 1440]) {
    const at = open({ width, calm: true });
    for (const i of [0, 4, 11, 14]) {
      await at.page.press(`[data-station="${i}"]`);
      await at.page.advance(60);
      assert.ok(surrounds(at.dots()) > 0.85, `${STATIONS[i].name} at ${width}: ${surrounds(at.dots())}`);
      const [x, , w] = at.at.window;
      const lit = at.page.find('.tuner .type');
      const left = parseFloat(lit.style.left);
      for (const { text, at: [X] } of lit.context.written) {
        assert.ok(left + X > x && left + X < x + w, `"${text}" of ${STATIONS[i].name} at ${width} is at ${left + X}, and the window is ${x} to ${x + w}`);
      }
    }
    assert.deepEqual(at.page.errors, []);
  }
});

test('the hills begin under the words, however many lines those take', async () => {
  for (const words of [340, 400, 440, 460]) {
    const { page } = open({ calm: true, words });
    await page.advance(100);
    const { data, width: W } = page.sheet(page.find('.ground .dots'));
    const dots = new Uint32Array(data.buffer);
    const [left, right, top, foot] = [marginOf(1440), marginOf(1440) + 380, 40, words].map((v) => Math.round(v / 4));
    const inks = new Set();
    for (let y = top; y < foot; y += 1) for (let x = left; x < right; x += 1) inks.add(dots[y * W + x]);
    assert.equal(inks.size, 1, `there is more than the night behind them, down to ${words}`);
  }
});
