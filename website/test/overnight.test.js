// A quarter past three at night (public/js/ramen/overnight.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { BLUES, surrounds } from '../testkit/crest.js';
import { Page } from '../public/js/page.js';
import { Stage } from '../public/js/stage.js';
import { Overnight } from '../public/js/ramen/overnight.js';

const SECTION = '<html><body><section><div class="pot"><div class="scene"><canvas class="dots"></canvas><canvas class="type"></canvas></div></div></section></body></html>';

test('the pot simmers and he sleeps beside it, whole, however narrow the picture is', async () => {
  for (const [width, across] of [[1440, 400], [820, 706], [760, 652], [390, 318], [320, 248]]) {
    for (const calm of [false, true]) {
      const page = browser(SECTION, { calm, width, layout: (el) => (el.tagName === 'SECTION' ? [0, 0, width, 700] : [0, 0, across, 180]) });
      new Overnight(new Page(page.find('section'), new Stage()), page.find('section'));
      await page.advance(300);
      const sheet = page.sheet(page.find('.dots'));
      const his = [...new Uint32Array(sheet.data.buffer).keys()].filter((i) => BLUES.has(new Uint32Array(sheet.data.buffer)[i])).map((i) => i % sheet.width);
      assert.ok(Math.max(...his) - Math.min(...his) === 31 && Math.max(...his) < sheet.width - 1, `cut off at ${width}`);
      assert.ok(surrounds(sheet, { band: true }) > 0.85, `${width}: ${surrounds(sheet, { band: true })}`);
      // The steam comes out of the pot
      assert.ok(page.words.size > 0);
      if (calm) assert.ok(page.idle);
    }
  }
});
