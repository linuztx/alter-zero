// How long is his rope: four modes, four errands, and a hole (public/js/moon/rope.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { surrounds } from '../testkit/crest.js';
import { WIDTHS, dotOf, marginOf } from '../testkit/widths.js';
import { Page } from '../public/js/page.js';
import { Stage } from '../public/js/stage.js';
import { ERRANDS, MODES } from '../public/js/moon/errands.js';
import { Mission } from '../public/js/moon/mission.js';
import { ENDED, Rope, plan } from '../public/js/moon/rope.js';

const clamp = (v, a, b) => Math.min(b, Math.max(a, v));

/** The four buttons in a window of this width, as the style sheet lays them out, in pixels of the picture. */
function aims(width) {
  const phone = width < 760;
  const edge = marginOf(width);
  const high = phone ? 330 : 400;
  let [left, right, gap] = [10, width - 10, 6];
  if (!phone) {
    right = width - clamp(width * 0.05, 20, 72);
    left = Math.max(right - 1296, clamp(width * 0.05, 20, 72)) + clamp(width * 0.11, 0, 156);
    gap = clamp(width * 0.05, 8, 72);
  }
  const each = (right - left - gap * 3) / 4;
  const foot = high - (phone ? 14 : 26);
  return { edge, high, boxes: ERRANDS.map((_, i) => ({ x: left + i * (each + gap) + 4, y: foot - 54, w: each - 8, h: 50 })) };
}

/** The same in dots, with the size of the picture. */
function laid(width) {
  const s = dotOf(width);
  const { high, boxes } = aims(width);
  return { W: Math.ceil(width / s), H: Math.ceil(high / s), boxes: boxes.map(({ x, y, w, h }) => ({ x: x / s, y: y / s, w: w / s, h: h / s })) };
}

test('everything is over the button that sends him there, and his rope is longer in every mode', () => {
  for (const width of WIDTHS) {
    const { W, H, boxes } = laid(width);
    const at = plan(W, H, boxes);
    at.things.forEach((x, i) => assert.ok(Math.abs(x - (boxes[i].x + boxes[i].w / 2)) <= 1, `${ERRANDS[i]} at ${width}`));
    assert.ok(at.floor < boxes[0].y && at.floor > H * 0.5, `the ground at ${width} is ${at.floor} of ${H}`);
    const { manual, edit, auto } = at.ends;
    assert.ok(manual < edit && edit < auto, `the ropes at ${width}: ${[manual, edit, auto]}`);
    // Long enough for what he may do alone, and too short for the rest
    assert.ok(manual > at.things[0] && manual < at.things[1], `manual at ${width}`);
    assert.ok(edit > at.things[1] && edit < at.things[2], `edit at ${width}`);
    assert.ok(auto > at.things[2] && auto < at.things[3], `auto at ${width}`);
    // He is in the picture wherever he is sent, in his bubble
    const half = 11 * at.u;
    for (const [x, y] of [at.home, ...ERRANDS.map((_, i) => at.by(i))]) {
      assert.ok(x - half >= -1 && x + half <= W, `he is cut off at ${width}: ${x} of ${W}`);
      assert.ok(y - 21 * at.u >= -2 && y <= H, `his head is cut off at ${width}: ${y}`);
    }
  }
});

const part = (name, tag = 'div', more = '') => `<${tag} data-show="${name}">${more}</${tag}>`;
const SECTION = `<html><body><section>
<div class="scene ground"><canvas class="dots"></canvas></div>
<div class="hailer"><h2>How long</h2><p class="intro">He can</p>${MODES.map((mode) => `<button type="button" data-mode="${mode}" aria-pressed="false"></button>`).join('')}<p class="note" data-note></p></div>
<div class="screen"><div class="roll">
${['read', 'change', 'run', 'rm', 'wait', 'done', 'no', 'denied', 'refused', 'base'].map((name) => part(name)).join('')}
${['askChange', 'askRun', 'askRm'].map((name) => part(name)).join('')}
<button type="button" data-say="yes"></button><button type="button" data-say="always"></button><button type="button" data-say="no"></button>
<span data-mode-name></span></div></div>
<div class="reach"><div class="scene"><canvas class="dots"></canvas><canvas class="type"></canvas><canvas class="type"></canvas></div>
${ERRANDS.map((errand) => `<button class="aim" type="button" data-errand="${errand}" aria-pressed="false"></button>`).join('')}
<button type="button" data-restore hidden>Put it all back</button></div></section></body></html>`;

function open({ width = 1440, ...options } = {}) {
  const { high, boxes } = aims(width);
  const layout = (element) => {
    if (element.classList.contains('aim')) {
      const { x, y, w, h } = boxes[ERRANDS.indexOf(element.dataset.errand)];
      return [x, 500 + y, w, h];
    }
    if (element.closest('.reach')) return [0, 500, width, high];
    if (element.closest('.screen')) return [Math.max(0, width - 700), 60, Math.min(width, 684), 412];
    return element.closest('.hailer') ? [marginOf(width), 60, 500, 300] : [0, 0, width, 500 + high];
  };
  const page = browser(SECTION, { width, height: 1000, layout, ...options });
  const mission = new Mission();
  const root = new Page(page.find('section'), new Stage());
  const rope = new Rope(root, page.find('section'), mission);
  const names = (all) => all.map((part) => part.dataset.show).sort().join(' ');
  return {
    page, mission, rope,
    note: () => page.find('[data-note]').textContent,
    shown: () => names(page.findAll('[data-show]').filter((one) => one.dataset.on === 'true')),
    pressed: (name) => page.findAll(`[data-${name}]`).filter((button) => button.getAttribute('aria-pressed') === 'true').map((button) => button.dataset[name]).join(),
    send: (errand) => page.press(`[data-errand="${errand}"]`),
    say: (word) => page.press(`[data-say="${word}"]`),
    to: (mode) => page.press(`[data-mode="${mode}"]`),
    dots: () => page.sheet(page.find('.reach .dots')),
    words: () => page.written(page.findAll('.reach .type')[0]).join(' '),
    speech: () => page.written(page.findAll('.reach .type')[1]).join(' '),
  };
}

test('it opens on the mode the app opens in, and he has been reading', async () => {
  const at = open();
  await at.page.advance(100);
  assert.equal(at.pressed('mode'), 'auto');
  assert.equal(at.pressed('errand'), 'read');
  assert.equal(at.shown(), 'base done read');
  assert.match(at.note(), /^You start with this one\./);
  assert.equal(at.page.find('[data-mode-name]').textContent, '⏵⏵ auto');
  assert.equal(at.page.find('[data-restore]').hidden, true);
  // Reading is not work, so nobody has done anything yet
  assert.equal(at.mission.worked, false);
});

test('in auto the drone reads a command first: tests go past it, a home folder doesn\'t', async () => {
  const at = open();
  await at.send('run');
  assert.equal(at.shown(), 'base run wait');
  assert.match(at.note(), /reads the command/);
  await at.page.advance(2100);
  assert.equal(at.shown(), 'base done run');
  assert.match(at.note(), /waves him through/);
  assert.equal(at.mission.worked, true);
  await at.send('rm');
  assert.equal(at.shown(), 'base rm wait');
  await at.page.advance(2100);
  assert.equal(at.shown(), 'base denied no rm');
  assert.equal(at.mission.homes, 0);
  // Another length of rope in the middle of it calls the drone off
  await at.send('rm');
  await at.to('edit');
  await at.page.advance(2500);
  assert.equal(at.shown(), 'base done read');
  assert.equal(at.page.find('[data-mode-name]').className, 'fn');
});

test('where his rope ends he turns round and asks, and "don\'t ask again" means what it says', async () => {
  const at = open();
  await at.to('manual');
  assert.match(at.note(), /^A short one\./);
  await at.send('change');
  assert.equal(at.shown(), 'askChange change wait');
  await at.page.advance(2500);
  assert.equal(at.speech(), 'May I?');
  await at.say('no');
  assert.equal(at.shown(), 'base change no refused');
  await at.page.advance(200);
  assert.equal(at.speech(), '');
  // The prompt is gone, and the keyboard is where it was asked from
  assert.equal(at.page.focused?.dataset.errand, 'change');
  assert.equal(at.mission.worked, false);
  await at.send('run');
  await at.say('yes');
  assert.equal(at.shown(), 'base done run');
  assert.equal(at.mission.worked, true);
  await at.send('run');
  assert.equal(at.shown(), 'askRun run wait');
  await at.say('always');
  await at.send('run');
  assert.equal(at.shown(), 'base done run');
  assert.match(at.note(), /rest of the session/);
  // Allowing every edit is another mode, and the page says so
  await at.send('change');
  await at.say('always');
  assert.equal(at.pressed('mode'), 'edit');
  assert.equal(at.page.find('[data-mode-name]').textContent, '⏵⏵ edit');
  await at.send('change');
  assert.equal(at.shown(), 'base change done');
});

test('without a rope everything can go, and one button puts it back', async () => {
  const at = open();
  await at.to('master');
  await at.send('rm');
  assert.equal(at.shown(), 'base done rm');
  assert.equal(at.page.find('.reach').dataset.gone, 'true');
  assert.equal(at.mission.homes, 1);
  // On the way in there are files flying past, and no way back yet
  const restore = at.page.find('[data-restore]');
  assert.equal(restore.hidden, true);
  await at.page.advance(1300);
  assert.match(at.words(), /thesis_final_2\.txt|photos\/|\.ssh/);
  await at.page.advance(ENDED);
  // And then there is nothing in there, but for a button
  assert.equal(restore.hidden, false);
  assert.equal(at.page.focused, restore);
  assert.match(at.words(), /^\$ ls ~/);
  assert.ok(new Set(at.dots().data).size <= 3, 'something is left');
  await at.page.press(restore);
  assert.equal(restore.hidden, true);
  assert.equal(at.page.find('.reach').dataset.gone, 'false');
  assert.equal(at.pressed('mode'), 'auto');
  assert.equal(at.shown(), 'base done read');
  assert.match(at.note(), /no such button/);
  assert.equal(at.page.focused?.dataset.errand, 'rm');
  await at.page.advance(200);
  assert.equal(at.words(), '');
  assert.ok(new Set(at.dots().data).size > 20);
  // Saying yes to it does the same
  await at.to('edit');
  await at.send('rm');
  await at.say('yes');
  assert.equal(at.mission.homes, 2);
});

test('he can be seen in every mode, on every errand and on the way there', async () => {
  for (const width of [1440, 390]) {
    for (const calm of [true, false]) {
      const at = open({ width, calm });
      const look = async (what) => {
        for (let i = 0; i < 3; i += 1) {
          await at.page.advance(calm ? 20 : 430);
          const dark = surrounds(at.dots());
          assert.ok(dark > 0.85, `${what} at ${width}: ${dark}`);
        }
      };
      for (const mode of MODES) {
        await at.to(mode);
        await look(mode);
        for (const errand of ERRANDS.filter((one) => one !== 'rm' || mode !== 'master')) {
          await at.send(errand);
          await look(`${errand} in ${mode}`);
        }
      }
    }
  }
});

test('with less motion the drone makes up its mind at once, and so does the hole', async () => {
  const at = open({ calm: true });
  await at.send('run');
  assert.equal(at.shown(), 'base done run');
  await at.send('rm');
  assert.equal(at.shown(), 'base denied no rm');
  await at.to('master');
  await at.send('rm');
  await at.page.advance(100);
  assert.match(at.words(), /^\$ ls ~/);
  assert.ok(at.page.idle);
});

test('on a phone the prompt is as tall as the longest thing it shows, or the page below would jump', async () => {
  const at = open({ width: 390 });
  await at.page.advance(50);
  const { minHeight } = at.page.find('.screen').style;
  assert.match(minHeight ?? '', /^\d+px$/);
  await at.to('manual');
  await at.send('change');
  assert.equal(at.page.find('.screen').style.minHeight, minHeight);
});
