import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { Layers, painting, show } from '../public/js/layers.js';
import { Page } from '../public/js/page.js';
import { Pix } from '../public/js/pixels.js';
import { Stage } from '../public/js/stage.js';

// A scene of 300 by 202 pixels, with two canvases of type between two sheets of dots
const open = ({ width = 1440 } = {}) => {
  const page = browser('<html><body><div class="scene"><canvas class="dots"></canvas><canvas class="type"></canvas><canvas class="type"></canvas><canvas class="dots"></canvas></div></body></html>', {
    width, layout: (element) => (element.matches('.scene') ? [40, 100, 300, 202] : [0, 0, width, 900]),
  });
  const root = new Page(page.document.documentElement, new Stage());
  const [back, front] = page.findAll('.dots');
  const [type, over] = page.findAll('.type');
  return { page, root, back, front, type, over, layers: new Layers(root, page.find('.scene')) };
};

test('a sheet is shown with one pixel to the dot, and the browser blows it up', () => {
  const { page, back } = open();
  const sheet = new Pix(5, 3);
  sheet.dot(4, 2, 9);
  show(back, sheet, 4);
  assert.deepEqual([back.width, back.height, back.style.width, back.style.height], [5, 3, '20px', '12px']);
  assert.equal(new Uint32Array(page.sheet(back).data.buffer)[14], 9);
  assert.equal(page.layers(back), 1);
});

test('a painting is as big as what it is in, and is painted again only for a new size or when it is asked for', async () => {
  let box = [40, 100, 301, 99];
  const page = browser('<html><body><div class="panel"><canvas></canvas></div></body></html>', { layout: (element) => (element.closest('.panel') ? box : [0, 0, 1440, 900]) });
  const root = new Page(page.document.documentElement, new Stage());
  const canvas = page.find('canvas');
  const asked = [];
  const again = painting(root, canvas, (W, H, s) => {
    asked.push([W, H, s]);
    return new Pix(W, H);
  });
  await page.advance(200);
  assert.deepEqual([asked, canvas.width, canvas.style.width], [[[75, 25, 4]], 75, '300px']);
  assert.ok(page.idle);
  again();
  await page.advance(200);
  box = [40, 100, 200, 99];
  page.resize(1200, 900);
  await page.advance(200);
  assert.deepEqual(asked.slice(1), [[75, 25, 4], [50, 25, 4]]);
  // With no room there is nothing to paint: a phone may not have the panel at all
  box = [0, 0, 0, 0];
  page.resize(390, 800);
  await page.advance(200);
  assert.equal(asked.length, 3);
  assert.deepEqual(page.errors, []);
});

test('a frame begins with clear sheets that cover the scene, and ends with all of them shown', () => {
  const { page, layers, back, front } = open();
  for (let frame = 0; frame < 2; frame += 1) {
    const { w, h, s, W, H, sheets } = layers.begin();
    assert.deepEqual([w, h, s, W, H], [300, 202, 4, 75, 51]);
    assert.deepEqual(sheets.map((sheet) => [sheet.w, sheet.h, sheet.d.some(Boolean)]), [[75, 51, false], [75, 51, false]]);
    sheets[0].dot(0, 0, 1);
    sheets[1].dot(0, 0, 2);
    layers.show();
  }
  assert.deepEqual([back, front].map((canvas) => page.sheet(canvas).data[0]), [1, 2]);
  assert.equal(page.layers(front), 1);
});

test('a scene can have dots of its own size, for something that has to fit', () => {
  const { layers } = open();
  const { s, W, H } = layers.begin(3);
  assert.deepEqual([s, W, H], [3, 100, 68]);
  layers.show();
  assert.equal(layers.dots[0].style.width, '300px');
});

test('dots that are still are painted once, and again when something about them changes', () => {
  const page = browser('<main><div class="scene"><canvas class="dots still"></canvas><canvas class="dots"></canvas></div></main>', {
    layout: (element) => (element.matches('.scene') ? [0, 0, 400, 200] : [0, 0, 1440, 900]),
  });
  const [still, dots] = page.findAll('canvas');
  const layers = new Layers(new Page(page.find('main'), new Stage()), page.find('.scene'));
  let painted = 0;
  const frame = (thing) => {
    const { sheets } = layers.begin();
    assert.equal(sheets.length, 1, 'a frame has nothing to do with what is still');
    layers.paint(0, [thing], (P) => { painted += 1; P.dot(0, 0, 7); });
    layers.show();
  };
  frame('dawn');
  frame('dawn');
  assert.equal(painted, 1);
  assert.deepEqual([still.width, still.height, still.style.width], [100, 50, '400px']);
  assert.equal(page.drawn(dots), 2);
  frame('noon');
  assert.equal(painted, 2);
});

test('the dots are finer on a phone', () => {
  const { layers } = open({ width: 390 });
  const { s, W, H } = layers.begin();
  assert.deepEqual([s, W, H], [3, 100, 68]);
});

test('type is set on a canvas no bigger than the part of the scene that has some', () => {
  const { page, layers, type } = open();
  layers.begin();
  globalThis.devicePixelRatio = 3;
  const part = { x: 100.4, y: 50, w: 120, h: 80 };
  const g = layers.type(0, part);
  // Two pixels to a CSS pixel are enough for anybody
  assert.deepEqual([type.width, type.height], [242, 160]);
  assert.deepEqual([type.style.left, type.style.top, type.style.width, type.style.height], ['100px', '50px', '121px', '80px']);
  // ... and what is written on it is still placed from the scene's own corner
  assert.deepEqual(page.transform(type), [2, 0, 0, 2, -200, -100]);
  assert.equal(g, layers.type(0, part));
  layers.type();
  assert.deepEqual([type.width, type.height, type.style.left], [600, 404, '0px']);
});

test('a scene can leave what it wrote before and wipe one box to write it again', () => {
  const { layers, type } = open();
  globalThis.devicePixelRatio = 1.5;
  layers.begin();
  const part = { x: 10, y: 20, w: 200, h: 100 };
  assert.equal(layers.open(0, part).fresh, true);
  const cleared = [];
  type.getContext('2d').clearRect = (...box) => cleared.push(box);
  const { g, fresh, wipe } = layers.open(0, part);
  assert.equal(fresh, false);
  assert.deepEqual(cleared, []);
  // Whole pixels of the bitmap, whatever the box
  wipe({ x: 20.3, y: 30, w: 14.1, h: 21.5 });
  assert.deepEqual(cleared, [[15, 15, 22, 32]]);
  assert.deepEqual(g.transform, [1.5, 0, 0, 1.5, -15, -30]);
  wipe();
  assert.deepEqual(cleared[1], [0, 0, 300, 150]);
  assert.equal(layers.open(0, { ...part, w: 240 }).fresh, true);
});

test('what changes often and what seldom does are set on canvases of their own', () => {
  const { page, layers, type, over } = open();
  layers.begin();
  layers.type(0).fillText('a creature', 5, 5);
  layers.type(1, { x: 10, y: 10, w: 50, h: 50 }).fillText('a spark', 5, 5);
  const before = page.drawn(type);
  layers.begin();
  layers.type(1).fillText('a spark', 6, 5);
  assert.equal(page.drawn(type), before);
  assert.equal(over.width, 300);
});

test('type stays inside the scene, and with none the canvas is left clear', () => {
  const { layers, type } = open();
  layers.begin();
  layers.type(0, { x: -50, y: 150, w: 400, h: 400 });
  assert.deepEqual([type.style.left, type.style.top, type.style.width, type.style.height], ['0px', '150px', '300px', '52px']);
  layers.type(0, { x: 0, y: 0, w: 0, h: 0 });
  assert.deepEqual([type.width, type.height], [1, 1]);
});

test('type that stays as it is is set once, and once more when the typefaces are in', async () => {
  const { page, root, layers, type } = open();
  let set = 0;
  const words = (things) => {
    layers.begin();
    layers.keep(0, things, (g) => { set += 1; g.fillText('2009', 10, 10); });
  };
  words(['a']);
  words(['a']);
  assert.equal(set, 1);
  await page.advance(10);
  assert.equal(root.stage.lettered, true);
  words(['a']);
  words(['a']);
  assert.equal(set, 2);
  words(['b']);
  assert.equal(set, 3);
  assert.equal(type.width, 300);
});
