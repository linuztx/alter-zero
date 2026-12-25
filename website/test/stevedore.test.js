import test from 'node:test';
import assert from 'node:assert/strict';
import { ROUND, Stevedore, shift } from '../public/js/moon/stevedore.js';

test('he fetches a crate, takes it up the ramp, stows it and comes back for the next', () => {
  const at = (ms) => shift(ms);
  assert.equal(at(100).up, 0);
  assert.ok(!at(100).pose.crate, 'he begins with empty hands');
  assert.ok(at(1500).pose.crate && at(1500).up > 0 && at(1500).up < 1);
  assert.equal(at(3600).up, 1);
  assert.ok(at(3300).open > 0.9, 'the door is open when he gets there');
  assert.ok(!at(4200).pose.crate && at(4200).load, 'and then it is behind the door');
  assert.equal(at(4490).open, 0);
  assert.ok(at(6299).up < 0.01);
  // He never carries one down again
  for (let ms = 4500; ms < ROUND; ms += 50) assert.ok(!at(ms).pose.crate, String(ms));
  // Nor does he jump from one place to another
  for (let ms = 0; ms < ROUND; ms += 40) assert.ok(Math.abs(at(ms + 40).up - at(ms).up) < 0.06, String(ms));
});

test('he stops to look when somebody jumps, and goes on where he was', () => {
  const robot = new Stevedore();
  robot.work(0);
  robot.work(100);
  const before = robot.at;
  robot.work(200, { gawks: true });
  robot.work(300, { gawks: true });
  assert.equal(robot.at, before);
  robot.work(400);
  assert.ok(robot.at > before);
});

test('somebody who pokes him while his hands are full gets a crate on the ground', () => {
  const robot = new Stevedore();
  let t = 0;
  const go = (ms, now = t + ms) => {
    for (; t < now; t += 50) robot.work(t);
  };
  go(500);
  assert.ok(robot.pose.crate);
  assert.equal(robot.poke(t), 'drops');
  assert.equal(robot.poke(t), 'busy', 'one at a time');
  const up = robot.up;
  go(1000);
  assert.equal(robot.up, up, 'he looks at what he has done');
  assert.ok(!robot.pose.crate && robot.pose.face !== 'up');
  go(3000);
  assert.ok(robot.up < up || robot.up === 0, 'and goes for another');
  go(9000);
  assert.ok(!robot.dropped);
});

test('with his hands free he waves back', () => {
  const robot = new Stevedore();
  robot.at = 5000;
  robot.work(0);
  assert.equal(robot.poke(0), 'waves');
  robot.work(50);
  assert.equal(robot.pose.face, 'glad');
  robot.work(2000);
  assert.notEqual(robot.pose.face, 'glad');
});
