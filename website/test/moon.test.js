import test from 'node:test';
import assert from 'node:assert/strict';
import { COMMANDS } from '../public/js/facts.js';
import { ROOMS } from '../public/js/moon/rooms.js';
import { surrounds } from '../testkit/crest.js';
import { PHONE, WIDE, go, home, pressed, says, shown, there, visit } from '../testkit/visit.js';

for (const [name, place] of [['a wide window', WIDE], ['a phone', PHONE]]) {
  test(`on ${name}, every scene plays all the way down the page`, async () => {
    const page = await visit({ place });
    for (let y = 0; y < page.find('.moon').clientHeight; y += place.size[1] * 0.7) {
      page.scrollTo(y);
      page.move(place.size[0] * 0.4, place.size[1] * 0.5);
      await page.advance(1500);
    }
    assert.deepEqual(page.errors, []);
  });

  test(`on ${name}, no frame covers a scene more than twice from one canvas, whatever is pressed`, async () => {
    const page = await visit({ place });
    for (const part of page.findAll('.hero, .strip, section')) {
      page.scrollTo(part.getBoundingClientRect().top + page.scrollY - 100);
      await page.advance(1200);
      for (const button of part.querySelectorAll('button')) {
        if (!there(button)) continue;
        await page.press(button);
        await page.advance(300);
      }
    }
    for (const scene of page.findAll('.scene')) {
      for (const canvas of scene.children) {
        // Type may have a canvas that is smaller than the scene; dots are blown up to cover it
        const share = canvas.matches('.type') ? (canvas.width * canvas.height) / (scene.clientWidth * scene.clientHeight || 1) : 1;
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
        const shares = page.findAll(`${selector} .dots`).map((canvas) => surrounds(page.sheet(canvas))).filter((share) => share !== undefined);
        if (shares.length) looks.push(Math.min(...shares));
      }
      assert.ok(looks.length > looked / 2, `he was hardly in ${selector}`);
      const usual = looks.sort((a, b) => a - b)[looks.length >> 1];
      assert.ok(usual > 0.85, `${selector}: only ${Math.round(usual * 100)}% of what is round him is dark`);
    };
    await dark('.yard');
    await page.press('[data-jump]');
    await dark('.yard');
    for (const strip of ['ball', 'cow', 'pizza']) {
      await go(page, `[data-odd=${strip}]`);
      await dark(`[data-odd=${strip}]`);
    }
    await go(page, '.stage');
    // When it is about memory, he sits in a rocket so small that a phone has no room for his own colours
    for (const metric of ['startup', 'idle', 'editing', ...(place === WIDE ? ['memory'] : [])]) {
      await page.press(`[data-metric=${metric}]`);
      await dark('.air');
    }
    // Nor is there room for a guide beside the ship
    if (place === WIDE) {
      await go(page, '.hold');
      for (const room of ROOMS) {
        await page.press(`[data-room=${room}]`);
        await dark('.guide', 5);
      }
    }
    await go(page, '#houston .screen');
    await dark('.wall');
    await go(page, '.orb');
    for (const some of ['one', 'four']) {
      await page.press(`#far [data-send=${some}]`);
      await dark('.rounds');
    }
    await go(page, '.reach');
    for (const errand of ['read', 'change', 'run', 'rm']) {
      await page.press(`[data-errand=${errand}]`);
      await dark('.reach');
    }
    await go(page, '.set');
    await dark('.tuner');
    await go(page, '.seagrid', 6000);
    await dark('.water');
    assert.deepEqual(page.errors, []);
  });
}

test('both boards hand out the command, and how to leave is said for the system that was picked', async () => {
  const page = await visit();
  const [unix, windows] = page.findAll('.seagrid [data-os]');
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

test('what they did up there is read out when they are down again', async () => {
  const page = await visit();
  const run = (what) => says(page, `[data-run=${what}]`);
  const all = () => ['prints', 'problems', 'rooms', 'homes', 'socks'].map(run);
  assert.deepEqual(all(), ['0', '0 of 3', '1 of 14', '0', '0 of 1']);
  assert.equal(says(page, '[data-rank]'), 'Passenger.');

  await page.press('[data-jump]');
  await page.advance(3000);
  // Somebody points at the dust to his right
  await page.press('#top', [1080, 810]);
  await page.advance(5000);
  await go(page, '.stage');
  await page.press('[data-launch=slow]');
  await go(page, '.hold');
  for (const room of ROOMS) await page.press(`[data-room=${room}]`);
  assert.deepEqual(page.findAll('[data-card]').filter((card) => !card.hidden).map((card) => card.dataset.card), [ROOMS.at(-1)]);
  await go(page, '#houston .screen');
  for (const tale of ['planet', 'day']) {
    await page.press(`[data-tale=${tale}]`);
    await page.press('#houston [data-send]');
    await page.advance(16000);
  }
  await go(page, '.reach');
  await page.press('[data-mode=manual]');
  assert.deepEqual(pressed(page, 'mode'), ['manual']);
  await page.press('[data-errand=change]');
  await page.advance(300);
  assert.ok(shown(page, '.guard [data-show]', 'show').includes('askChange'));
  await page.press(page.findAll('[data-say=yes]').find(there));
  await page.press('[data-mode=master]');
  await page.press('[data-errand=rm]');
  await page.advance(8000);
  await page.press('[data-restore]');
  await go(page, '.orb');
  await page.press('#far [data-send=four]');
  await page.advance(12000);
  assert.equal(page.findAll('.finds [data-found=true]').length, 8);
  await go(page, '.set');
  await page.press('[data-station="4"]');
  await go(page, '.seagrid', 8000);
  assert.deepEqual(all(), ['5', '2 of 3', '14 of 14', '1', '1 of 1']);
  assert.equal(says(page, '[data-rank]'), 'Commander.');
  assert.deepEqual(page.errors, []);
});

test('a scene that can\'t open doesn\'t close the others', async () => {
  const page = await visit({ before: ({ find }) => { find('#ship').nodes = []; } });
  assert.equal(page.errors.length, 1);
  await go(page, '.reach', 1000);
  await page.press('[data-errand=change]');
  await page.press('[data-copy]');
  await page.advance(1000);
  assert.equal(page.copied.length, 1);
  assert.deepEqual(pressed(page, 'errand'), ['change']);
  assert.equal(page.errors.length, 1);
});

test('a window that changes its size keeps everything going', async () => {
  const page = await visit();
  await go(page, '.stage', 1000);
  await page.press('[data-launch=slow]');
  await page.advance(2000);
  for (const place of [PHONE, WIDE]) {
    page.become(place);
    for (const part of ['.yard', '.strip', '.stage', '.hold', '#houston .screen', '.reach', '.orb', '.set', '.seagrid']) await go(page, part, 1500);
  }
  assert.deepEqual(page.errors, []);
});
