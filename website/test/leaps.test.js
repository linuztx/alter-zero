// Between two places: one long leap, past something that somebody lost
// (public/js/moon/leaps.js, public/js/moon/oddities.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { Leap, arc, sill } from '../public/js/moon/leaps.js';
import { ODDITIES, Thief } from '../public/js/moon/oddities.js';
import { Page } from '../public/js/page.js';
import { NIGHT } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';
import { Stage } from '../public/js/stage.js';
import { browser } from '../testkit/browser.js';
import { BLUES, surrounds } from '../testkit/crest.js';
import { WIDTHS, dotOf } from '../testkit/widths.js';

const names = Object.keys(ODDITIES);

test('every strip is the underside of the ground, with black space under it and no star behind its caption', () => {
  browser('<html><body></body></html>');
  for (const width of WIDTHS) {
    const s = dotOf(width);
    const [W, H] = [Math.ceil(width / s), Math.ceil((width < 760 ? 150 : 156) / s)];
    for (const name of names) {
      const P = new Pix(W, H);
      const { x, y, w, h } = sill(P, name, s);
      assert.ok(P.d.every(Boolean), `${name} has a hole at ${width}`);
      for (let i = 0; i < W; i += 1) {
        assert.ok(!NIGHT.includes(P.at(i, 0)), `no ground at ${i} of ${width}`);
      }
      // What it says is on the page, and there is only black behind it
      assert.ok(x >= 0 && x + w <= W && y > 0, `${name}: ${[x, y, w, h]} of ${W} at ${width}`);
      const behind = new Set(Array.from({ length: w * Math.min(h, H - y) }, (_, i) => P.at(x + (i % w), y + Math.floor(i / w))));
      assert.ok([...behind].every((dot) => NIGHT.includes(dot)), `${name} at ${width}`);
    }
  }
});

test('he leaps from one side of the page to the other, and up over the middle', () => {
  for (const west of [false, true]) {
    const size = { W: 360, H: 53, west };
    const [from, mid, to] = [0, 0.5, 1].map((k) => arc(k, size));
    assert.ok(west ? from[0] > 360 && to[0] < 0 : from[0] < 0 && to[0] > 360, 'he starts and lands off the page');
    assert.equal(from[1], to[1]);
    assert.ok(mid[1] < from[1] - 15 && mid[1] > 20, `${mid}`);
  }
});

test('the thief lets go of the ball while Crest comes by, and has it when he has gone', () => {
  const P = new Pix(200, 60);
  const thief = new Thief();
  let t = 0;
  const wait = (ms, along, by) => { for (const end = t + ms; t < end; t += 50) thief.move(P, 100, 25, { t, along, by }); };
  wait(1500, 0, [-14, 50]);
  assert.ok(thief.out > 0.95, 'he reaches for it');
  assert.equal(thief.has, false);
  wait(400, 0.5, [100, 25]);
  assert.ok(thief.out < 0.05, 'nobody is reaching for anything');
  assert.equal(thief.has, false);
  wait(3000, 0.95, [190, 50]);
  assert.ok(thief.has && thief.out < 0.05, 'the ball is in the hole');
  // Whoever scrolls back up finds it where it was
  wait(200, 0.1, [-10, 50]);
  assert.equal(thief.has, false);
});

/** A strip of the page: the picture of the ground, and the one with him in it, which goes on over the next section. */
function strip(name, { width = 1440, calm = false } = {}) {
  const page = browser(`<html><body><div class="moon"><div class="strip" data-odd="${name}">
    <div class="scene sill"><canvas class="dots"></canvas></div><div class="scene hop"><canvas class="dots"></canvas><canvas class="type"></canvas></div></div></div></body></html>`, {
    width, calm, layout: (element) => {
      if (element.closest('.hop')) return [0, 900, width, 212];
      if (element.closest('.strip')) return [0, 900, width, 156];
      return [0, 0, width, 3000];
    },
  });
  const leap = new Leap(new Page(page.find('.moon'), new Stage()), page.find('.strip'));
  return { page, leap, sheet: () => page.sheet(page.find('.hop .dots')) };
}
const blue = (sheet) => new Uint32Array(sheet.data.buffer).filter((dot) => BLUES.has(dot)).length;
const across = (sheet) => {
  const dots = new Uint32Array(sheet.data.buffer);
  const xs = [...dots.keys()].filter((i) => BLUES.has(dots[i])).map((i) => i % sheet.width);
  return xs.reduce((sum, x) => sum + x, 0) / xs.length;
};

test('the scroll drives him: over from the left, or from the right past the cow', async () => {
  for (const name of names) {
    const { page, sheet } = strip(name);
    page.scrollTo(150);
    await page.advance(3000);
    assert.equal(blue(sheet()), 0, `${name}: he is there already`);
    page.scrollTo(450);
    await page.advance(3000);
    const early = across(sheet());
    page.scrollTo(650);
    await page.advance(3000);
    const late = across(sheet());
    assert.ok(ODDITIES[name].west ? early > late + 50 : late > early + 50, `${name}: from ${early} to ${late}`);
    page.scrollTo(930);
    await page.advance(3000);
    assert.equal(blue(sheet()), 0, `${name}: he is still there`);
    assert.ok(page.words.has(ODDITIES[name].note));
    assert.deepEqual(page.errors, []);
  }
});

test('he can be seen against space from end to end', async () => {
  for (const name of names) {
    for (const width of [1440, 390]) {
      const { page, sheet } = strip(name, { width });
      for (let y = 300; y < 800; y += 100) {
        page.scrollTo(y);
        await page.advance(2000);
        // Space is clear on this canvas: it is on the one below
        const own = sheet();
        if (!blue(own)) continue;
        const dots = new Uint32Array(own.data.buffer).map((dot) => dot || NIGHT[0]);
        assert.ok(surrounds({ data: new Uint8ClampedArray(dots.buffer), width: own.width }) > 0.85, `${name} at ${width}, ${y}`);
      }
    }
  }
});

test('the cow sees him coming', async () => {
  const { page, sheet } = strip('cow');
  const cow = async (y) => {
    page.scrollTo(y);
    await page.advance(3000);
    return [...new Uint32Array(sheet().data.buffer)];
  };
  const [before, after] = [await cow(150), await cow(930)];
  assert.ok(before.some((dot, i) => dot !== after[i]), 'and looks after him');
});

test('with Reduce Motion he hangs where he can be seen, and nothing else is booked', async () => {
  for (const name of names) {
    const { page, sheet } = strip(name, { calm: true });
    await page.advance(500);
    assert.ok(blue(sheet()) > 40);
    assert.ok(page.idle);
  }
});
