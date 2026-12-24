import test from 'node:test';
import assert from 'node:assert/strict';
import { BENCH } from '../public/js/facts.js';
import { announcer, clockAt } from '../public/js/stalls/derby.js';
import { climb } from '../public/js/stalls/striker.js';
import { TURN, inFront, mastFor, parking } from '../public/js/stalls/slide.js';
import { Pit } from '../public/js/stalls/bugs.js';
import { Claw, PRIZES, spot } from '../public/js/stalls/claw.js';
import { Sweeper } from '../public/js/stalls/night.js';

// The derby

test('the race is run to scale: the clock starts a moment after the bell, and stops when the last one is in', () => {
  const last = Math.max(...BENCH.startup.values);
  for (const slow of [1, 10]) {
    assert.equal(clockAt(0, slow), 0);
    assert.equal(clockAt(700, slow), 0);
    for (const ms of BENCH.startup.values) assert.equal(clockAt(700 + ms * slow, slow), ms);
    assert.equal(clockAt(1e9, slow), last);
  }
});

test('the announcer speaks up once Alter Zero is in, and again once everybody is', () => {
  const [ours, , , last] = BENCH.startup.values;
  const lines = [0, 700 + ours * 10 + 300, 700 + last * 10 + 400].map((age) => announcer(age, 10));
  assert.equal(lines[0], '');
  assert.match(lines[1], /^Alter Zero is in/);
  assert.match(lines[2], /^Measured from launch/);
  assert.equal(announcer(700 + ours + 100, 1), '');
  assert.match(announcer(3000, 1), /^That was all four/);
});

// The strength testers

test('a puck climbs its own share of the way to the highest score', () => {
  for (const [metric, { values }] of Object.entries(BENCH)) {
    const climbs = values.map((_, i) => climb(metric, i));
    assert.equal(Math.max(...climbs), 1);
    climbs.forEach((share, i) => assert.ok(Math.abs(share * Math.max(...values) - values[i]) < 1e-9));
  }
});

// The slide

test('there is a slide only where the page has a margin for it', () => {
  assert.equal(mastFor(999, 9000), null);
  const mast = mastFor(1440, 8000);
  assert.ok(mast.x * 4 > 1296 && mast.x * 4 < 1440 - 80);
  assert.ok(mast.base * 4 < 8000);
});

test('he never stops behind the tower, and never slides back up to avoid it', () => {
  const mast = mastFor(1440, 8000);
  const [first, last] = [mast.top * 4, (mast.top + TURN * 20) * 4];
  for (let y = first; y < last - TURN * 4; y += 1) {
    const stop = parking(y, mast, first, last);
    assert.ok(stop >= y && stop - y < TURN * 4, String(y));
    assert.ok(inFront(stop, mast), `${y} stops at ${stop}`);
  }
  assert.equal(parking(last, mast, first, last), last);
});

// The bug pit

test('hit one and two come up', () => {
  const pit = new Pit();
  pit.release(0);
  assert.equal(pit.count, 2);
  const at = pit.holes.findIndex(Boolean);
  assert.equal(pit.hit(at, 10), true);
  assert.equal(pit.count, 1);
  assert.equal(pit.spread(at, 20), 3);
});

test('an empty hole is a miss, and so is a bug that was hit already', () => {
  const pit = new Pit();
  pit.release(0);
  const full = pit.holes.findIndex(Boolean);
  assert.equal(pit.hit(pit.holes.indexOf(null), 10), false);
  assert.equal(pit.hit(full, 10), true);
  assert.equal(pit.hit(full, 11), false);
});

test('they come up somewhere else, until the pit is full and it is one for one', () => {
  const pit = new Pit();
  pit.release(0);
  for (let round = 1; round < 40; round += 1) {
    const before = pit.count;
    const at = pit.holes.findIndex((bug, i) => bug && (round % 3 || i > 3));
    pit.hit(at, round * 1000);
    const count = pit.spread(at, round * 1000 + 260);
    assert.equal(count, Math.min(9, before + 1));
    if (before < 8) assert.equal(pit.holes[at], null);
  }
  assert.equal(pit.count, 9);
});

test('a fix empties the pit, and letting them back in starts it over', () => {
  const pit = new Pit();
  pit.release(0);
  pit.clear();
  assert.equal(pit.count, 0);
  pit.release(5000);
  assert.equal(pit.count, 2);
});

// The claw machine

test('the claw takes the prize it hangs nearest to', () => {
  for (let x = 0; x <= 1; x += 0.01) {
    const claw = new Claw();
    claw.x = x;
    claw.drop(0);
    const nearest = Math.min(...PRIZES.map((_, i) => Math.abs(spot(i) - x)));
    assert.equal(Math.abs(spot(PRIZES.indexOf(claw.prize)) - x), nearest, String(x));
  }
});

test('it is not rigged: every round ends with that prize in the tray', () => {
  PRIZES.forEach((prize, i) => {
    const claw = new Claw();
    claw.x = spot(i);
    claw.drop(1000);
    let won = 0;
    for (let now = 1000; now < 6000; now += 40) if (claw.step(now, -0.2).won) won += 1;
    assert.equal(won, 1);
    assert.equal(claw.tray, prize);
  });
});

test('the claw goes down, closes, comes up and carries the prize to the chute', () => {
  const claw = new Claw();
  claw.drop(0);
  const at = (now) => claw.step(now, -0.2);
  assert.deepEqual([at(100).low, at(1300).low > 0.99, at(1300).held], [0, true, null]);
  assert.equal(at(2000).held, claw.prize);
  assert.ok(claw.gone.has(claw.prize));
  at(3390);
  assert.ok(Math.abs(claw.x + 0.2) < 0.01);
  assert.ok(at(3600).fall > 0);
});

test('one round at a time: pressing again while it is busy changes nothing', () => {
  const claw = new Claw();
  assert.equal(claw.drop(0), true);
  const { prize } = claw;
  assert.equal(claw.drop(900), false);
  claw.nudge(1);
  claw.aim(0.9);
  assert.equal(claw.prize, prize);
  assert.equal(claw.at, new Claw().at);
});

test('the machine is filled up again for the next round', () => {
  const claw = new Claw();
  claw.drop(0);
  for (let now = 0; now < 8000; now += 40) claw.step(now, -0.2);
  assert.equal(claw.gone.size, 0);
  assert.equal(claw.drop(8000), true);
  assert.equal(claw.tray, null);
});

test('the claw stays inside the case however it is steered', () => {
  const claw = new Claw();
  for (let i = 0; i < 20; i += 1) claw.nudge(1);
  assert.ok(claw.at < 1);
  claw.aim(-5);
  assert.ok(claw.at > 0);
});

// The night sweeper

test('he sweeps while nobody moves, and the litter only ever goes ahead of him', () => {
  const sweeper = new Sweeper(360, 0);
  const from = sweeper.x;
  for (let now = 0; now < 5000; now += 50) {
    const before = sweeper.litter.map((bit) => bit.x);
    sweeper.step(now, 50, now);
    sweeper.litter.forEach((bit, i) => assert.ok(bit.x >= before[i]));
  }
  assert.ok(sweeper.x > from + 30);
});

test('he stands still the moment somebody moves, and starts again once they hold still', () => {
  const sweeper = new Sweeper(360, 0);
  sweeper.notice(1000, 1000);
  const { x } = sweeper;
  for (let now = 1000; now < 2400; now += 50) sweeper.step(now, 50, now);
  assert.equal(sweeper.x, x);
  assert.equal(sweeper.watched(2400), true);
  for (let now = 2600; now < 3600; now += 50) sweeper.step(now, 50, now);
  assert.ok(sweeper.x > x);
});

test('he looks caught only when he is noticed anew', () => {
  const sweeper = new Sweeper(360, 0);
  sweeper.notice(1000, 1000);
  sweeper.notice(1800, 1800);
  assert.equal(sweeper.caught, 1000);
  sweeper.notice(9000, 9000);
  assert.equal(sweeper.caught, 9000);
});

test('at the far end he takes a break, then starts over on a fresh floor', () => {
  const sweeper = new Sweeper(360, 0);
  const { litter, x } = sweeper;
  let rested = false;
  for (let now = 0; now < 60000 && sweeper.litter === litter; now += 50) {
    sweeper.step(now, 50, now);
    rested ||= sweeper.resting;
  }
  assert.ok(rested);
  assert.notEqual(sweeper.litter, litter);
  assert.ok(sweeper.x < x + 1);
});
