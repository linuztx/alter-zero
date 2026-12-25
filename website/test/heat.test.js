// How hot: four heats, four dishes, and who may let one past (public/js/ramen/heat.js, dishes.js, hearth.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { surrounds } from '../testkit/crest.js';
import { WIDTHS, dotOf, marginOf } from '../testkit/widths.js';
import { Page } from '../public/js/page.js';
import { Pix } from '../public/js/pixels.js';
import { Stage } from '../public/js/stage.js';
import { Bill } from '../public/js/ramen/bill.js';
import { CAT, DISHES, HE, YOU, holder, showing } from '../public/js/ramen/dishes.js';
import { HEATS, glass } from '../public/js/ramen/hearth.js';
import { Heat, plan } from '../public/js/ramen/heat.js';

const NAMES = Object.keys(DISHES);
const MODES = ['manual', 'edit', 'auto', 'master'];
const held = (mode, rule = false) => NAMES.map((dish) => holder(dish, { mode, rule }));

test('each heat gives him more to do alone, and he can always read', () => {
  assert.deepEqual(NAMES, ['read', 'change', 'run', 'rm']);
  assert.deepEqual(held('manual'), [HE, YOU, YOU, YOU]);
  assert.deepEqual(held('edit'), [HE, HE, YOU, YOU]);
  assert.deepEqual(held('auto'), [HE, HE, CAT, CAT]);
  assert.deepEqual(held('master'), [HE, HE, HE, HE]);
  // "Don't ask again" is about that one command
  assert.deepEqual(held('edit', true), [HE, HE, HE, YOU]);
});

test('the screen shows what was asked, how it went, and either a prompt or the composer', () => {
  const on = (dish, answer, verdict = '') => [...showing({ dish, answer, verdict })].sort();
  assert.deepEqual(on('', ''), ['base', 'idle']);
  assert.deepEqual(on('read', 'yes'), ['base', 'done', 'read']);
  assert.deepEqual(on('change', 'ask'), ['askChange', 'change', 'wait']);
  assert.deepEqual(on('run', 'check'), ['base', 'run', 'wait']);
  assert.deepEqual(on('run', 'no'), ['base', 'no', 'refused', 'run']);
  // It says who said no
  assert.deepEqual(on('rm', 'no', 'no'), ['base', 'denied', 'no', 'rm']);
  assert.deepEqual(on('rm', 'no'), ['base', 'no', 'refused', 'rm']);
  assert.deepEqual(on('rm', 'gone'), ['base', 'done', 'rm']);
});

test('four dishes that nobody would mix up, none wider than its button', () => {
  const drawn = NAMES.map((name) => {
    const P = new Pix(50, 40);
    DISHES[name](P, 24, 30);
    const on = [...P.d.keys()].filter((i) => P.d[i]).map((i) => [i % 50, Math.floor(i / 50)]);
    assert.ok(on.length > 120, name);
    assert.ok(Math.min(...on.map(([x]) => x)) >= 8 && Math.max(...on.map(([x]) => x)) <= 40, name);
    assert.ok(Math.max(...on.map(([, y]) => y)) <= 32, `${name} goes through the counter`);
    return P.d;
  });
  drawn.forEach((one, i) => drawn.slice(i + 1).forEach((other) => assert.ok(one.filter((dot, n) => dot !== other[n]).length > 60)));
});

test('the four pictures on the dials are different, and end inside their frames', () => {
  const pictures = MODES.map((mode) => glass(mode));
  assert.deepEqual(Object.keys(HEATS), MODES);
  pictures.forEach((P, i) => {
    assert.deepEqual([P.w, P.h], [18, 21]);
    assert.ok(P.d.filter(Boolean).length > 60, MODES[i]);
    pictures.slice(i + 1).forEach((other) => assert.ok(P.d.filter((dot, n) => dot !== other.d[n]).length > 60));
  });
});

/** The stove's picture in a window of this width, in dots, and the middles of the four buttons under it. */
function counter(width) {
  const s = dotOf(width);
  const inside = width - 2 * marginOf(width);
  let across = inside;
  if (width > 1400) across = inside - 44 - 712;
  else if (width > 1240) across = inside - 34 - 640;
  else if (width < 760) across = inside + 20;
  const [edge, gap] = width < 760 ? [8, 9] : [10, 12];
  const button = (across - edge * 2 - gap * 3) / 4;
  return {
    W: Math.ceil(across / s), H: Math.ceil((width < 760 ? 396 : 510) / s),
    buttons: [0, 1, 2, 3].map((i) => (edge + i * (button + gap) + button / 2) / s), room: button / s,
  };
}

test('every dish stands over its button, and he fits behind each of them', () => {
  for (const width of WIDTHS) {
    const { W, H, buttons, room } = counter(width);
    const at = plan(W, H);
    at.dishes.forEach((x, i) => assert.ok(Math.abs(x - buttons[i]) < room / 8, `dish ${i} at ${width}: ${x} and ${buttons[i]}`));
    for (const x of [at.home, ...at.dishes.map((_, i) => at.behind(i))]) assert.ok(x > 0 && x + 57 < W, `Crest is cut off at ${width}: ${x} of ${W}`);
    // The note over the stove is 70 pixels deep, and its flames stay under the bricks
    assert.ok(at.counter - 33 > 70 / dotOf(width), `his ears are behind the note at ${width}`);
  }
});

const dish = (name) => `<button type="button" data-dish="${name}" aria-pressed="false"><i data-held></i></button>`;
const SECTION = `<html><body><section>
${MODES.map((mode) => `<button type="button" data-mode="${mode}" aria-pressed="false"><canvas class="glass" data-heat="${mode}"></canvas></button>`).join('')}
<div class="range"><div class="scene"><canvas class="dots"></canvas></div><p data-note>Off it goes.</p>${NAMES.map(dish).join('')}<button type="button" data-restore hidden>Put it all back</button></div>
<div class="screen"><div class="roll">
${['idle', 'read', 'change', 'run', 'rm', 'wait', 'done', 'no', 'denied', 'refused', 'base'].map((part) => `<div data-show="${part}"></div>`).join('')}
${['askChange', 'askRun', 'askRm'].map((part) => `<div class="ask" data-show="${part}"></div>`).join('')}
<button type="button" data-say="yes"></button><button type="button" data-say="always"></button><button type="button" data-say="no"></button>
<b data-mode-name class="auto"></b></div></div></section></body></html>`;

function open(options = {}) {
  const page = browser(SECTION, { layout: (el) => (el.classList.contains('scene') || el.tagName === 'CANVAS' ? [0, 0, 600, 510] : [0, 0, 640, 478]), ...options });
  const bill = new Bill();
  const heat = new Heat(new Page(page.find('section'), new Stage()), page.find('section'), bill);
  return {
    page, bill, heat,
    note: () => page.find('[data-note]').textContent,
    shown: () => page.findAll('[data-show]').filter((part) => part.dataset.on === 'true').map((part) => part.dataset.show).sort().join(' '),
    held: () => page.findAll('[data-held]').map((place) => place.textContent),
    pressed: (name) => page.findAll(`[data-${name}]`).filter((button) => button.getAttribute('aria-pressed') === 'true').map((button) => button.dataset[name]).join(),
    try: (name) => page.press(`[data-dish="${name}"]`),
    say: (word) => page.press(`[data-say="${word}"]`),
    to: (mode) => page.press(`[data-mode="${mode}"]`),
  };
}

test('it opens on the usual heat, with the cat having pushed something off the counter', async () => {
  const at = open();
  await at.page.advance(100);
  assert.equal(at.pressed('mode'), 'auto');
  assert.equal(at.pressed('dish'), 'rm');
  assert.equal(at.shown(), 'base denied no rm');
  assert.deepEqual(at.held(), ['he may', 'he may', 'cat checks', 'cat checks']);
  assert.equal(at.page.find('[data-mode-name]').textContent, '⏵⏵ auto');
});

test('at the usual heat the cat has a look first: tests go past it, a home folder doesn\'t', async () => {
  const at = open();
  await at.try('run');
  assert.equal(at.shown(), 'base run wait');
  await at.page.advance(2000);
  assert.equal(at.shown(), 'base done run');
  assert.match(at.note(), /lets it through/);
  await at.try('rm');
  assert.equal(at.shown(), 'base rm wait');
  await at.page.advance(2000);
  assert.equal(at.shown(), 'base denied no rm');
  assert.equal(at.bill.burnt, 0);
  // Changing the heat in the middle of it calls the cat off
  await at.try('rm');
  await at.to('edit');
  await at.page.advance(2500);
  assert.equal(at.shown(), 'base idle');
});

test('what isn\'t his to do he asks about, and "don\'t ask again" means what it says', async () => {
  const at = open();
  await at.to('manual');
  assert.equal(at.bill.hot.count, 0);
  assert.deepEqual(at.held(), ['he may', 'asks you', 'asks you', 'asks you']);
  await at.try('change');
  assert.equal(at.shown(), 'askChange change wait');
  await at.say('no');
  assert.equal(at.shown(), 'base change no refused');
  // The prompt is gone, and the keyboard is where it was asked from
  assert.equal(at.page.focused?.dataset.dish, 'change');
  await at.try('run');
  await at.say('yes');
  assert.equal(at.shown(), 'base done run');
  await at.try('run');
  assert.equal(at.shown(), 'askRun run wait');
  await at.say('always');
  await at.try('run');
  assert.equal(at.shown(), 'base done run');
  // Allowing every edit is another mode
  await at.try('change');
  await at.say('always');
  assert.equal(at.pressed('mode'), 'edit');
  assert.equal(at.page.find('[data-mode-name]').textContent, '⏵⏵ edit');
  assert.equal(at.bill.hot.what, 'Chilli');
  await at.try('change');
  assert.equal(at.shown(), 'base change done');
});

test('at the last heat everything can go, and one button puts it back', async () => {
  const at = open();
  await at.to('master');
  await at.try('rm');
  assert.equal(at.shown(), 'base done rm');
  assert.equal(at.page.find('.range').dataset.gone, 'true');
  assert.equal(at.bill.burnt, 1);
  const restore = at.page.find('[data-restore]');
  assert.equal(restore.hidden, false);
  assert.equal(at.page.focused, restore);
  await at.page.advance(1000);
  await at.page.press(restore);
  assert.equal(restore.hidden, true);
  assert.equal(at.page.find('.range').dataset.gone, 'false');
  assert.equal(at.pressed('mode'), 'auto');
  assert.equal(at.shown(), 'base idle');
  assert.equal(at.page.focused?.dataset.dish, 'rm');
  // Saying yes to it does the same
  await at.to('edit');
  await at.try('rm');
  await at.say('yes');
  assert.equal(at.bill.burnt, 2);
});

test('he can be seen in front of any fire, behind any dish and in the ashes', async () => {
  for (const calm of [true, false]) {
    const at = open({ calm });
    const canvas = at.page.find('.scene .dots');
    const look = async (what) => {
      for (let i = 0; i < 4; i += 1) {
        await at.page.advance(calm ? 20 : 450);
        const dark = surrounds(at.page.sheet(canvas), { band: true });
        assert.ok(dark > 0.85, `${what}: ${dark}`);
      }
    };
    for (const mode of MODES) {
      await at.to(mode);
      await look(mode);
      for (const name of NAMES) {
        await at.try(name);
        await look(`${name} at ${mode}`);
        if (at.shown().includes('ask')) {
          await at.say('no');
          await look(`no to ${name} at ${mode}`);
        }
      }
      if (mode === 'master') await at.page.press('[data-restore]');
    }
  }
});

test('with less motion the cat makes up its mind at once', async () => {
  const at = open({ calm: true });
  await at.try('run');
  assert.equal(at.shown(), 'base done run');
  await at.try('rm');
  assert.equal(at.shown(), 'base denied no rm');
  await at.page.advance(100);
  assert.ok(at.page.idle);
});
