import test from 'node:test';
import assert from 'node:assert/strict';
import { COMMANDS } from '../public/js/facts.js';
import { surrounds } from '../testkit/crest.js';
import { PHONE, WIDE, go, home, pressed, says, shown, there, visit } from '../testkit/visit.js';

/** Everything on the page that has something moving in it, by what goes round its canvases. */
const SCENES = '.scene, .lane, .doze, .lights, .tray, .line, .lift';

for (const [name, place] of [['a wide window', WIDE], ['a phone', PHONE]]) {
  test(`on ${name}, every scene plays all the way down the page`, async () => {
    const page = await visit({ place });
    for (let y = 0; y < page.find('.ramen').clientHeight; y += place.size[1] * 0.7) {
      page.scrollTo(y);
      page.move(place.size[0] * 0.4, place.size[1] * 0.5);
      await page.advance(1500);
    }
    assert.deepEqual(page.errors, []);
  });

  test(`on ${name}, no frame covers a scene more than twice from one canvas, whatever is pressed`, async () => {
    const page = await visit({ place });
    for (const part of page.findAll('.hero, .gap, section')) {
      page.scrollTo(part.getBoundingClientRect().top + page.scrollY - 100);
      await page.advance(1200);
      for (const button of part.querySelectorAll('button')) {
        if (!there(button)) continue;
        await page.press(button);
        await page.advance(300);
      }
    }
    for (const scene of page.findAll(SCENES)) {
      for (const canvas of scene.children) {
        // Type may have a canvas that is smaller than the scene; dots are blown up to cover it
        const share = canvas.matches('.type') ? (canvas.width * canvas.height) / (scene.clientWidth * scene.clientHeight) : 1;
        const layers = page.layers(canvas) * share;
        assert.ok(layers <= 2, `${layers.toFixed(1)} layers in ${home(canvas)}`);
      }
    }
    for (const canvas of page.findAll('canvas')) {
      if (canvas.parentNode.clientWidth) assert.ok(page.drawn(canvas) > 0, `nothing was ever drawn on a canvas in ${home(canvas)}`);
    }
    assert.deepEqual(page.errors, []);
  });

  test(`on ${name} with less motion, the page rests, and still answers every button`, async () => {
    const page = await visit({ place, calm: true });
    // Each picture that is off the screen waits for a frame of its own, and here there are ten a second
    await page.advance(page.findAll('canvas').length * 100 + 1000);
    assert.ok(page.idle, 'something is still running');
    for (const button of page.findAll('button')) {
      if (!there(button)) continue;
      await page.press(button);
      await page.advance(4000);
      assert.ok(page.idle, `still running after "${button.textContent.trim()}"`);
    }
    assert.deepEqual(page.errors, []);
  });

  test(`on ${name}, Crest stands out wherever he turns up`, async () => {
    const page = await visit({ place });
    const dark = async (selector, looked = 12) => {
      const looks = [];
      for (let i = 0; i < looked; i += 1) {
        await page.advance(300);
        const shares = page.findAll(`${selector} .dots`).map((canvas) => surrounds(page.sheet(canvas), { band: true })).filter((share) => share !== undefined);
        if (shares.length) looks.push(Math.min(...shares));
      }
      assert.ok(looks.length > looked / 2, `he was hardly in ${selector}`);
      const usual = looks.sort((a, b) => a - b)[looks.length >> 1];
      assert.ok(usual > 0.85, `${selector}: only ${Math.round(usual * 100)}% of what is round him is dark`);
    };
    await dark('.hero');
    await page.press('[data-bell]');
    await dark('.hero');
    await go(page, '.front');
    for (const metric of ['startup', 'memory', 'idle', 'editing']) {
      await page.press(`[data-metric=${metric}]`);
      await dark('.front');
    }
    await go(page, '.soup');
    await dark('.soup');
    await page.press('[data-everything]');
    await page.advance(4000);
    await dark('.soup');
    await go(page, '.pass');
    for (const slip of ['cent', 'tour', 'tip']) {
      await page.press(`[data-slip=${slip}]`);
      await dark('.pass', 20);
    }
    await go(page, '.range');
    for (const mode of ['manual', 'edit', 'auto', 'master']) {
      await page.press(`[data-mode=${mode}]`);
      await dark('.range');
    }
    await go(page, '.chops');
    for (const hands of ['one', 'five']) {
      await page.press(`[data-hands=${hands}]`);
      await dark('.chops', 20);
    }
    await go(page, '.pot');
    await dark('.pot');
    // There is no room for the door beside the machine on a phone
    if (page.find('.line').clientWidth) {
      await go(page, '.line');
      await dark('.line');
    }
    await go(page, '.last');
    await dark('.last');
    await page.press('[data-slurp]');
    await dark('.last', 30);
    assert.deepEqual(page.errors, []);
  });
}

test('both boards hand out the command, and how to leave is said for the system that was picked', async () => {
  const page = await visit();
  const [unix, windows] = page.findAll('.leave [data-os]');
  assert.deepEqual([unix.hidden, windows.hidden], [false, true]);
  for (const board of page.findAll('[data-install]')) {
    await page.press(board.querySelector('button[data-os=windows]'));
    assert.deepEqual([unix.hidden, windows.hidden], [true, false]);
    await page.press(board.querySelector('[data-copy]'));
    assert.equal(board.querySelector('[data-copy]').textContent.trim(), 'Copied');
    await page.press(board.querySelector('button[data-os=unix]'));
    await page.advance(1000);
  }
  assert.deepEqual(page.copied, [COMMANDS.repository.windows, COMMANDS.repository.windows]);
  assert.deepEqual(page.errors, []);
});

test('a whole evening goes on one bill, and everybody who was served is in the picture', async () => {
  const page = await visit();
  const count = (what) => says(page, `[data-count="${what}"]`);
  const line = says(page, '[data-line]');
  for (let i = 0; i < 3; i += 1) {
    await page.press('[data-bell]');
    await page.advance(2500);
  }
  await go(page, '.strip');
  await page.press('[data-top=chashu]');
  await page.press('[data-top=pine]');
  assert.deepEqual(shown(page, '.card', 'card'), ['pine']);
  await page.press('[data-everything]');
  await page.advance(4000);
  await go(page, '.pass');
  for (const slip of ['tour', 'tip']) {
    await page.press(`[data-slip=${slip}]`);
    await page.advance(9000);
  }
  await page.press('[data-tip=food]');
  await page.advance(6000);
  await go(page, '.range');
  await page.press('[data-mode=master]');
  assert.deepEqual(pressed(page, 'mode'), ['master']);
  await go(page, '.key');
  await page.press('[data-ticket=ollama]');
  await go(page, '.last', 3000);
  assert.deepEqual(['bowls', 'toppings', 'cooked', 'tickets', 'burnt'].map(count), ['3', '12', '2', '1', '0']);
  assert.notEqual(says(page, '[data-line]'), line);
  await page.press('[data-slurp]');
  await page.advance(20000);
  assert.deepEqual(page.errors, []);
});

test('a scene that can\'t open doesn\'t close the others', async () => {
  const page = await visit({ before: ({ find }) => { find('#bowl').nodes = []; } });
  assert.equal(page.errors.length, 1);
  await go(page, '.pass', 1000);
  await page.press('[data-slip=tour]');
  await page.press('[data-copy]');
  await page.advance(1000);
  assert.equal(page.copied.length, 1);
  assert.equal(says(page, '[data-count="cooked"]'), '1');
  assert.equal(page.errors.length, 1);
});

test('a window that changes its size keeps everything going', async () => {
  const page = await visit();
  await go(page, '.pass', 1000);
  await page.press('[data-slip=tour]');
  await page.advance(2000);
  for (const place of [PHONE, WIDE]) {
    page.become(place);
    for (const part of ['.hero', '.front', '.soup', '.pass', '.range', '.chops', '.pot', '.casing', '.last']) await go(page, part, 1500);
  }
  await page.press('[data-slurp]');
  await page.advance(15000);
  assert.deepEqual(page.errors, []);
});
