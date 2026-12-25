import test from 'node:test';
import assert from 'node:assert/strict';
import { AIR, Jump, Posts, Walk, height } from '../public/js/moon/legs.js';

test('a jump takes three seconds, and is highest half way', () => {
  assert.equal(AIR, 3000);
  assert.equal(height(-1, 90), 0);
  assert.equal(height(AIR, 90), 0);
  assert.equal(height(AIR / 2, 90), 90);
  assert.ok(height(400, 90) > height(200, 90));
  assert.equal(height(700, 90), height(AIR - 700, 90));
});

test('whoever jumps in the air turns head over heels, three times and no more', () => {
  const jump = new Jump();
  assert.equal(jump.age(1e6), Infinity);
  assert.equal(jump.go(1000), 'jumps');
  assert.equal(jump.turns(1500), 0);
  assert.equal(jump.go(1500), 'flips');
  assert.equal(jump.turns(1500), 0);
  assert.equal(jump.turns(1500 + 700), 4, 'one whole turn');
  for (let i = 0; i < 5; i += 1) assert.equal(jump.go(2300), 'flips');
  assert.equal(jump.turns(3900), 12);
  // He lands on his feet
  assert.equal(jump.turns(4001), 0);
  // Just before he lands it is too late for another turn, and he jumps again
  assert.equal(jump.go(3600), 'jumps');
  assert.equal(jump.turns(3700), 0);
});

test('he walks in hops of about the same length, and every landing leaves a print', () => {
  const walk = new Walk();
  assert.equal(walk.at(0), undefined);
  walk.go({ x: 20, y: 100 }, { x: 80, y: 100 }, 1000);
  assert.deepEqual(walk.landed(900), []);
  assert.deepEqual([walk.at(900).x, walk.at(900).hop], [20, 0], 'he waits until he has landed');
  const half = walk.at(1180);
  assert.ok(half.hop > 7 && half.x > 20 && half.x < 36 && half.way === 1);
  assert.deepEqual(walk.landed(1000 + 360 * 2 + 10).map(({ x, y, way }) => [x, y, way]), [[35, 100, 1], [50, 100, 1]]);
  assert.deepEqual(walk.landed(1000 + 360 * 2 + 20), [], 'each of them only once');
  assert.equal(walk.landed(1e6).length, 2);
  assert.equal(walk.at(1e6), undefined, 'and he is there');
  assert.deepEqual(walk.to, { x: 80, y: 100 });
});

test('his feet take turns', () => {
  const walk = new Walk();
  walk.go({ x: 100, y: 60 }, { x: 40, y: 60 }, 0);
  const prints = walk.landed(1e6);
  assert.deepEqual(prints.map(({ foot }) => foot), [0, 1, 0, 1]);
  assert.ok(prints.every(({ way }) => way === -1));
  walk.go({ x: 40, y: 60 }, { x: 42, y: 60 }, 0);
  assert.deepEqual(walk.landed(1e6).map(({ foot }) => foot), [0], 'even a small step is one');
});

test('whoever has to make room sets off one after the other, and stays there', () => {
  const [home, away] = [[{ x: 10, y: 50 }, { x: 40, y: 60 }], [{ x: 10, y: 50 }, { x: 70, y: 64 }]];
  const posts = new Posts(home);
  assert.deepEqual([posts.at(0, 5000), posts.at(1, 5000)], [{ x: 10, y: 50, hop: 0 }, { x: 40, y: 60, hop: 0 }]);
  posts.send(away, 1000, 900);
  assert.equal(posts.at(1, 1100).x, 40, 'the second waits for the first');
  const half = posts.at(1, 1000 + 130 + 160);
  assert.ok(half.x > 40 && half.x < 70 && half.hop > 5);
  assert.equal(posts.at(0, 1200).hop, 0, 'who stays where he is does not hop');
  assert.deepEqual(posts.at(1, 9000), { x: 70, y: 64, hop: 0 });
  // Sent off again half way, he starts from where he is
  posts.send(home, 1500, 1450);
  assert.ok(posts.at(1, 1500).x > 40 && posts.at(1, 1500).x < 70);
});
