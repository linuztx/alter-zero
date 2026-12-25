import test from 'node:test';
import assert from 'node:assert/strict';
import { FLOORS, OUTSIDE, RANKS, Run, clock, rankFor } from '../public/js/dungeon/run.js';

test('a run starts with a map, and nothing else to show', () => {
  const run = new Run();
  assert.deepEqual([run.bugs, run.chests, run.mapped, run.ruined], [0, 1, 0, 0]);
  assert.equal(rankFor(run), 'Took the stairs');
});

test('whoever does everything keeps the main branch', () => {
  const run = new Run();
  for (const bug of ['semicolon', 'one', 'two', 'three']) run.beat(bug);
  for (let i = 0; i < 13; i += 1) run.unlock(`chest ${i}`);
  assert.deepEqual([run.bugs, run.chests, run.everything], [4, 14, true]);
  run.explore(100);
  assert.equal(rankFor(run), 'Keeper of the main branch');
  // The same bug twice is one bug
  run.beat('one');
  assert.equal(run.bugs, 4);
  run.revive('semicolon');
  assert.deepEqual([run.bugs, run.everything], [3, false]);
});

test('every rank can be reached, and losing somebody a home folder costs', () => {
  const seen = new Set();
  for (let bugs = 0; bugs <= 4; bugs += 1) {
    for (let chests = 1; chests <= 14; chests += 1) {
      for (const mapped of [0, 40, 100]) seen.add(rankFor({ bugs, chests, mapped, ruined: 0 }));
    }
  }
  assert.deepEqual([...seen].sort(), RANKS.map(([, rank]) => rank).sort());
  const good = { bugs: 2, chests: 1, mapped: 0, ruined: 0 };
  assert.notEqual(rankFor(good), rankFor({ ...good, ruined: 3 }));
});

test('everybody who listens hears what changes, and not what stays the same', () => {
  const run = new Run();
  const heard = [];
  run.listen(() => heard.push([run.message, run.bugs]));
  run.say('A door closes.');
  run.say('A door closes.');
  run.beat('one');
  run.beat('one');
  assert.deepEqual(heard, [['A door closes.', 0], ['A door closes.', 1]]);
});

test('time below ground is told in minutes and seconds', () => {
  assert.deepEqual([0, 999, 61000, 754321, 3600000].map(clock), ['0:00', '0:00', '1:01', '12:34', '60:00']);
});

test('each floor has its own line, and what was said last stays on the way back up', () => {
  const run = new Run(FLOORS[0]);
  assert.equal(FLOORS.length, OUTSIDE + 1);
  assert.equal(new Set(FLOORS).size, FLOORS.length);
  run.reach(1, 9000);
  assert.equal(run.message, FLOORS[1]);
  run.say('The key turns.');
  run.reach(2, 9000);
  assert.equal(run.message, FLOORS[2], 'a new floor is worth a line');
  run.say('He is very pleased with himself.');
  run.reach(1, 9000);
  assert.equal(run.message, 'He is very pleased with himself.');
  // ... unless it was about a floor, which would now be the wrong one
  run.reach(2, 9000);
  run.reach(1, 9000);
  assert.equal(run.message, FLOORS[1]);
  run.reach(0, 9000);
  assert.equal(run.message, FLOORS[0]);
  // The line about the bug makes no sense once it is gone
  run.reach(1, 9000);
  run.beat('semicolon');
  run.reach(0, 9000);
  assert.doesNotMatch(run.message, /has not seen you/);
});

test('the clock stops when they come out, and goes on if they go back down', () => {
  const run = new Run();
  let heard = 0;
  run.listen(() => { heard += 1; });
  run.reach(6, 61000);
  assert.equal(run.spent, 0);
  run.reach(OUTSIDE, 75000);
  assert.equal(clock(run.spent), '1:15');
  run.reach(OUTSIDE, 99000);
  assert.equal(clock(run.spent), '1:15');
  assert.equal(heard, 2);
  run.reach(6, 99000);
  run.reach(OUTSIDE, 130000);
  assert.equal(clock(run.spent), '2:10');
});
