import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { Stage, fit, interval, within } from '../public/js/stage.js';
import { Page, kept, lay } from '../public/js/page.js';
import { Pix } from '../public/js/pixels.js';

// Two canvases a screen and a half apart, on a page 900 high
const open = (options) => {
  const page = browser('<html><body></body></html>', { layout: (element) => element.box, ...options });
  const canvas = (top) => Object.assign(page.document.createElement('canvas', {}), { box: [0, top, 300, 200] });
  return { page, stage: new Stage(), near: canvas(100), far: canvas(1500) };
};

test('a scene is drawn at its own rate while it is on screen', async () => {
  const { page, stage, near } = open();
  let frames = 0;
  stage.play(near, 20, () => { frames += 1; });
  await page.advance(2000);
  assert.ok(frames >= 36 && frames <= 42, `${frames} frames in two seconds`);
});

test('a scene off screen is painted once, so it is there to scroll to, and then left alone', async () => {
  const { page, stage, near, far } = open();
  let frames = 0;
  stage.play(near, 20, () => {});
  stage.play(far, 20, () => { frames += 1; });
  await page.advance(2000);
  assert.equal(frames, 1);
  page.scrollTo(1000);
  await page.advance(1000);
  assert.ok(frames > 15, `${frames} frames once it was scrolled to`);
});

test('with motion reduced, every scene shows one finished frame and the page goes quiet', async () => {
  const { page, stage, near, far } = open({ calm: true });
  const stills = [];
  for (const canvas of [near, far]) stage.play(canvas, 20, (_, still) => stills.push(still));
  await page.advance(1000);
  assert.deepEqual(stills, [true, true]);
  assert.ok(page.idle);
});

test('with motion reduced, a change asks for the next finished frame', async () => {
  const { page, stage, near } = open({ calm: true });
  let frames = 0;
  stage.play(near, 20, () => { frames += 1; });
  await page.advance(1000);
  stage.changed();
  stage.changed();
  await page.advance(1000);
  assert.equal(frames, 2);
  assert.ok(page.idle);
});

test('with motion reduced, a change leaves the paintings alone, which show none of it', async () => {
  const { page, stage, near } = open({ calm: true });
  let painted = 0;
  stage.play(near, 0, () => { painted += 1; });
  await page.advance(1000);
  stage.changed();
  await page.advance(1000);
  assert.equal(painted, 1);
});

test('turning Reduce Motion on stops the page where it is, and off starts it again', async () => {
  const { page, stage, near } = open();
  const stills = [];
  stage.play(near, 20, (_, still) => stills.push(still));
  await page.advance(500);
  page.setCalm(true);
  stills.length = 0;
  await page.advance(500);
  assert.deepEqual(stills, [true]);
  page.setCalm(false);
  await page.advance(500);
  assert.ok(stills.length > 5 && stills.at(-1) === false);
});

test('every typeface is fetched, even one that is only written on a canvas, and what was written before is drawn again', async () => {
  const { page, stage, near } = open({ faces: ['Dela Gothic One', 'DotGothic16'] });
  const looks = [];
  stage.play(near, 0, () => looks.push(stage.lettered));
  await page.advance(100);
  assert.deepEqual(page.fetched, ['Dela Gothic One', 'DotGothic16']);
  assert.deepEqual([stage.lettered, looks.at(-1)], [true, true]);

  // One that never comes doesn't keep the others waiting
  const other = open({ faces: ['Dela Gothic One', 'missing'] });
  await other.page.advance(100);
  assert.equal(other.stage.lettered, true);
});

test('a painting is done once for each size of its canvas, and keeps no clock running', async () => {
  const { page, stage, near } = open();
  let painted = 0;
  stage.play(near, 0, () => { painted += 1; });
  await page.advance(1000);
  assert.equal(painted, 1);
  assert.ok(page.idle);
  page.resize(1200, 900);
  await page.advance(1000);
  assert.equal(painted, 2);
});

test('a painting can be asked for again when what it shows has changed', async () => {
  const { page, stage, near } = open();
  let painted = 0;
  const again = stage.play(near, 0, () => { painted += 1; });
  await page.advance(1000);
  again();
  again();
  await page.advance(1000);
  assert.equal(painted, 2);
});

test('a canvas with no size is left alone until it has one', async () => {
  const { page, stage, near } = open();
  let painted = 0;
  near.box = [0, 100, 0, 0];
  stage.play(near, 20, () => { painted += 1; });
  await page.advance(500);
  assert.equal(painted, 0);
  near.box = [0, 100, 300, 200];
  page.resize(1200, 900);
  await page.advance(500);
  assert.ok(painted > 5);
});

test('a scene that breaks is taken off, and the rest of the page plays on', async () => {
  const { page, stage, near } = open();
  let broken = 0, frames = 0;
  stage.play(near, 20, () => { broken += 1; throw new Error('the bulb blew'); });
  stage.play(near, 20, () => { frames += 1; });
  await page.advance(1000);
  assert.equal(broken, 1);
  assert.ok(frames > 15);
  assert.match(String(page.errors[0]), /the bulb blew/);
});

test('scenes too heavy for the machine all slow down together', () => {
  assert.equal(interval(20, 0.1), 50);
  assert.equal(interval(20, 0.3), 50);
  assert.equal(interval(20, 0.6), 100);
  assert.equal(interval(30, 1.2) / interval(30, 0), 4);
});

test('a canvas is fitted to its box in real pixels, two to a CSS pixel at most', () => {
  const { near } = open();
  globalThis.devicePixelRatio = 1.5;
  const [, w, h] = fit(near);
  assert.deepEqual([w, h, near.width, near.height], [300, 200, 450, 300]);
  globalThis.devicePixelRatio = 3;
  fit(near);
  assert.deepEqual([near.width, near.height], [600, 400]);
});

test('the pointer is read from the canvas\'s own corner, wherever the page is scrolled', () => {
  const { page, far } = open();
  page.scrollTo(1000);
  assert.deepEqual(within(far, { x: 40, y: 520 }), [40, 20]);
});

test('a tap counts as pointing there, since a finger has no pointer to move', () => {
  const { page, stage } = open();
  const root = new Page(page.document.documentElement, stage);
  page.tap(120, 340);
  assert.deepEqual([root.pointer.x, root.pointer.y], [120, 340]);
  page.move(60, 70);
  assert.deepEqual([root.pointer.x, root.pointer.y], [60, 70]);
});

test('a mouse stays where it was left, and the page knows it from a finger', () => {
  const { page, stage } = open();
  const root = new Page(page.document.documentElement, stage);
  page.move(60, 70);
  assert.equal(root.pointer.mouse, true);
  page.tap(120, 340);
  assert.equal(root.pointer.mouse, false);
});

test('a timer set again forgets the time it was set before', async () => {
  const { page, stage } = open();
  const root = new Page(page.document.documentElement, stage);
  const rang = [];
  root.later('bell', 100, () => rang.push('first'));
  root.later('bell', 300, () => rang.push('second'));
  root.later('horn', 100, () => rang.push('horn'));
  await page.advance(200);
  assert.deepEqual(rang, ['horn']);
  await page.advance(200);
  assert.deepEqual(rang, ['horn', 'second']);
});

test('what was painted once is kept until something it depends on changes', () => {
  const backdrop = kept();
  let painted = 0;
  const paint = () => { painted += 1; return painted; };
  assert.deepEqual([backdrop([4, 'a'], paint), backdrop([4, 'a'], paint), backdrop([5, 'a'], paint)], [1, 1, 2]);
});

test('a sheet can be laid as it is, or as the canvas it was made into', () => {
  const { page } = open();
  const sheet = new Pix(3, 2);
  sheet.dot(1, 1, 7);
  const made = sheet.canvas();
  for (const what of [sheet, made]) {
    const canvas = page.document.createElement('canvas', {});
    lay(canvas.getContext('2d'), what, 4);
    assert.equal(new Uint32Array(page.sheet(canvas).data.buffer)[4], 7);
    assert.equal(page.drawn(canvas), 1);
  }
});
