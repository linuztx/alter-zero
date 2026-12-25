import test from 'node:test';
import assert from 'node:assert/strict';
import { surrounds } from '../testkit/crest.js';
import { PHONE, WIDE, go, home, says, shown, there, visit } from '../testkit/visit.js';

for (const [name, place] of [['a wide window', WIDE], ['a phone', PHONE]]) {
  test(`on ${name}, every scene plays all the way down the page`, async () => {
    const page = await visit({ place });
    for (let y = 0; y < page.find('.dungeon').clientHeight; y += place.size[1] * 0.7) {
      page.scrollTo(y);
      page.move(place.size[0] * 0.4, place.size[1] * 0.5);
      await page.advance(1500);
    }
    assert.deepEqual(page.errors, []);
  });

  test(`on ${name}, no frame covers a scene more than twice from one canvas, whatever is pressed`, async () => {
    const page = await visit({ place });
    for (const scene of page.findAll('.scene')) {
      const part = scene.parentNode;
      page.scrollTo(part.getBoundingClientRect().top + page.scrollY - 100);
      await page.advance(1200);
      for (const button of part.querySelectorAll('button')) {
        if (!there(button)) continue;
        await page.press(button);
        await page.advance(300);
      }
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
    await page.advance(5000);
    assert.ok(page.idle, 'something is still running');
    for (const button of page.findAll('button')) {
      if (!there(button)) continue;
      await page.press(button);
      await page.advance(2500);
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
    await dark('#top');
    await go(page, '.slab');
    await dark('.slab');
    await go(page, '.stage');
    // Out from behind his bars
    await page.press('[data-pull=real]');
    await page.advance(1000);
    await dark('#doors');
    for (const metric of ['memory', 'idle', 'editing']) {
      await page.press(`[data-tab=${metric}]`);
      await dark('#doors');
    }
    // There is no room for him beside the chests on a phone
    if (page.find('.heap').clientWidth) {
      await go(page, '.chest');
      await dark('#chests');
    }
    await go(page, '.ring');
    for (const foe of ['one', 'two', 'three']) {
      await page.press(`[data-foe=${foe}]`);
      await dark('#fights');
      await page.press('[data-fight]');
      await dark('#fights', 30);
    }
    await go(page, '.keys');
    for (const mode of ['manual', 'edit', 'auto', 'master']) {
      await page.press(`[data-mode=${mode}]`);
      await dark('#keys');
    }
    await go(page, '.map');
    await dark('#party');
    await go(page, '.hearth');
    for (const oil of ['ollama', 'anthropic', 'zero']) {
      await page.press(`[data-oil=${oil}]`);
      await dark('#oil');
    }
    await go(page, '.meadow');
    await dark('#out');
    assert.deepEqual(page.errors, []);
  });
}

test('a window that changes its size keeps everything going', async () => {
  const page = await visit();
  await go(page, '.map', 1000);
  await page.press('[data-send=alone]');
  await page.advance(2000);
  for (const place of [PHONE, WIDE]) {
    page.become(place);
    for (const part of ['.hero', '.stage', '.chest', '.ring', '.keys', '.map', '.hearth', '.meadow']) await go(page, part, 1500);
  }
  assert.deepEqual(page.errors, []);
  // The map is another one on a phone, so whoever was out looking begins again
  assert.equal(says(page, '[data-turns=alone]'), '–');
  await page.press('[data-send=split]');
  await page.advance(30000);
  assert.equal(shown(page, '.finds li', 'find').length, 8);
  assert.deepEqual(page.errors, []);
});
