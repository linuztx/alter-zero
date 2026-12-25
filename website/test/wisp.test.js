import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { Wisp, scratch } from '../public/js/dungeon/wisp.js';
import { Page } from '../public/js/page.js';
import { Stage } from '../public/js/stage.js';

// A scene of 800 by 600 pixels, 100 below the top of the window
const open = () => {
  const page = browser('<html><body><div class="scene"><canvas></canvas></div></body></html>', {
    layout: (element) => (element.matches('.scene') ? [0, 100, 800, 600] : [0, 0, 1440, 900]),
  });
  const root = new Page(page.document.documentElement, new Stage());
  return { page, wisp: new Wisp(root, page.find('.scene')) };
};

test("the visitor's light goes to the mouse, and stays with it", async () => {
  const { page, wisp } = open();
  page.move(600, 500);
  for (let i = 0; i < 30; i += 1) wisp.fly(800, 600, i * 66, false);
  assert.ok(Math.hypot(wisp.x - 600, wisp.y - 400) < 1, `${wisp.x}, ${wisp.y}`);
  await page.advance(60000);
  wisp.fly(800, 600, 60000, false);
  assert.ok(Math.hypot(wisp.x - 600, wisp.y - 400) < 1);
});

test('with nobody there it wanders, and never leaves the room', () => {
  const { wisp } = open();
  const been = new Set();
  for (let t = 0; t < 90000; t += 66) {
    wisp.fly(800, 600, t, false);
    assert.ok(wisp.x > 0 && wisp.x < 800 && wisp.y > 0 && wisp.y < 600, `${wisp.x}, ${wisp.y}`);
    been.add(`${Math.floor(wisp.x / 100)} ${Math.floor(wisp.y / 100)}`);
  }
  assert.ok(been.size > 12, `${been.size} places`);
});

test('a finger that has gone lets it wander again', async () => {
  const { page, wisp } = open();
  page.tap(40, 140);
  for (let i = 0; i < 20; i += 1) wisp.fly(800, 600, i * 66, false);
  assert.ok(Math.hypot(wisp.x - 40, wisp.y - 40) < 2);
  await page.advance(4000);
  for (let i = 0; i < 90; i += 1) wisp.fly(800, 600, 4000 + i * 66, false);
  assert.ok(Math.hypot(wisp.x - 40, wisp.y - 40) > 100);
});

test('for a visitor who wants no motion it stays where it is', () => {
  const { page, wisp } = open();
  wisp.fly(800, 600, 0, true);
  const at = [wisp.x, wisp.y];
  page.move(600, 500);
  wisp.fly(800, 600, 9000, true);
  assert.deepEqual([wisp.x, wisp.y], at);
});

test('what is scratched into a wall can only be read where light falls', () => {
  const { page } = open();
  const g = page.find('canvas').getContext('2d');
  scratch(g, '// sorry', 100, 100, [{ x: 600, y: 400, reach: 90, strength: 1 }]);
  assert.equal(page.words.size, 0);
  scratch(g, '// sorry', 100, 100, [{ x: 130, y: 100, reach: 90, strength: 1 }]);
  assert.ok(['/', 's', 'o', 'r', 'y'].every((letter) => page.words.has(letter)));
});
