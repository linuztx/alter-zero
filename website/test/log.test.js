import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { Log, score } from '../public/js/dungeon/log.js';
import { CHESTS, FLOORS, Run } from '../public/js/dungeon/run.js';
import { Page } from '../public/js/page.js';
import { Stage } from '../public/js/stage.js';

/** The page with a passage every 1000 pixels, in a window 900 high: the reading line is in the middle of it. */
function open() {
  const page = browser('index.html', {
    layout: (element) => {
      if (!element.matches('.slab')) return [0, 0, 1440, element.matches('.dungeon') ? 9000 : 100];
      return [0, 1000 * (page?.findAll('.slab').indexOf(element) + 1), 1440, 200];
    },
  });
  const run = new Run();
  const dungeon = new Page(page.find('.dungeon'), new Stage());
  const log = new Log(dungeon, run);
  const says = (selector) => page.find(selector).textContent.replace(/\s+/g, ' ').trim();
  return { page, run, log, says };
}

test('the bar at the foot says which floor they are on, and what was said last', async () => {
  const { page, run, says } = open();
  assert.deepEqual([says('.where'), says('.says')], ['Entrance', FLOORS[0]]);
  page.scrollTo(1100 - 450 - 5);
  await page.advance(400);
  assert.equal(says('.where'), 'Entrance');
  page.scrollTo(1100 - 450 + 5);
  await page.advance(400);
  assert.deepEqual([says('.where'), says('.says')], ['Floor 1', FLOORS[1]]);
  run.say('You pull the lever.');
  assert.equal(says('.says'), 'You pull the lever.');
  page.scrollTo(6900);
  await page.advance(400);
  assert.deepEqual([says('.where'), says('.says')], ['Outside', FLOORS[7]]);
  run.beat('one');
  run.unlock('cat');
  assert.equal(says('.tallies'), 'Bugs 1/4 Chests 2/14');
  assert.ok(page.idle, 'the bar keeps the page awake');
});

test('a long scroll is followed on the way, without asking for the floor at every step', async () => {
  const { page, says } = open();
  let asked = 0;
  const root = page.find('.dungeon');
  const measure = root.getBoundingClientRect;
  root.getBoundingClientRect = () => { asked += 1; return measure.call(root); };
  for (let y = 0; y <= 3000; y += 10) {
    page.scrollTo(y);
    await page.advance(4);
    if (y === 2000) assert.equal(says('.where'), 'Floor 2');
  }
  await page.advance(400);
  assert.equal(says('.where'), 'Floor 3');
  assert.ok(asked < 20, `it asked ${asked} times`);
});

test('the score sheet outside adds up', async () => {
  const { page, run, says } = open();
  const sheet = () => Object.fromEntries(page.findAll('[data-run]').map((cell) => [cell.dataset.run, cell.textContent]));
  const first = { bugs: '0 of 4', chests: '1 of 14', map: '0%', homes: '0', clock: '0:00', rank: 'Took the stairs.', again: 'Go back down for the rest' };
  assert.deepEqual(sheet(), first, 'the page as it is served');
  assert.deepEqual(score(run), first);
  await page.advance(74000);
  page.scrollTo(6900);
  await page.advance(1000);
  for (const bug of ['semicolon', 'one', 'two', 'three']) run.beat(bug);
  for (let i = 1; i < CHESTS; i += 1) run.unlock(`chest ${i}`);
  run.explore(100);
  run.ruin();
  assert.deepEqual(sheet(), { bugs: '4 of 4', chests: '14 of 14', map: '100%', homes: '1', clock: '1:14', rank: 'Keeper of the main branch.', again: 'Go round again' });
  assert.equal(says('.tallies'), 'Bugs 4/4 Chests 14/14');
});
