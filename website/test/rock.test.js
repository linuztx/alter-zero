import test from 'node:test';
import assert from 'node:assert/strict';
import { Rock } from '../public/js/moon/rock.js';

/** Lets `ms` go by, a frame at a time, and says how he is then. */
function wait(rock, ms, seen = {}) {
  for (let i = 0; i < ms; i += 50) rock.watch(rock.t + 50, { near: false, jumping: false, ...seen });
  return rock.pose({ x: 50, y: 0 });
}

test('one of the rocks has a look when nobody is near', () => {
  const rock = new Rock(0);
  assert.equal(wait(rock, 500).eyes, 'none');
  const kinds = new Set();
  for (let i = 0; i < 180; i += 1) kinds.add(wait(rock, 50).eyes);
  assert.ok(kinds.has('one') && kinds.has('none'));
  assert.ok(wait(rock, 50).up < 0.02);
});

test('he shuts his eyes when somebody comes near', () => {
  const rock = new Rock(0);
  wait(rock, 3000);
  assert.equal(wait(rock, 100, { near: true }).eyes, 'none');
});

test('he forgets himself when somebody jumps, and turns out not to be a rock', () => {
  const rock = new Rock(0);
  assert.equal(wait(rock, 500).hue, 0);
  const { up, hue, eyes, look } = wait(rock, 1500, { jumping: true });
  assert.ok(up > 0.2 && hue === 1 && ['open', 'shut'].includes(eyes));
  assert.ok(look[0] > 0, 'he looks at who jumped');
  assert.ok(wait(rock, 2500).up < 0.02);
});

test('startled, he is gone for a while', () => {
  const rock = new Rock(0);
  wait(rock, 3000);
  rock.startle();
  assert.equal(wait(rock, 500, { jumping: true }).eyes, 'none');
  assert.ok(rock.up < 0);
  assert.ok(wait(rock, 3500, { jumping: true }).up > 0.2, 'and then he can not help it');
});

test('where nothing moves he is a rock with one eye open, or with none', () => {
  const rock = new Rock(0);
  assert.deepEqual([rock.stillPose({ x: 50, y: 0 }).eyes, rock.stillPose({ x: 50, y: 0 }).up], ['one', 0]);
  rock.startle();
  assert.equal(rock.stillPose({ x: 50, y: 0 }).eyes, 'none');
});
