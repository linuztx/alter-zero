import test from 'node:test';
import assert from 'node:assert/strict';
import { LETTERS, Spin, ball, globe, letterAt } from '../public/js/moon/earth.js';

/** What is at a place on the map: 0 for the sea, and otherwise land, sand or ice. */
const at = (lon, lat) => {
  const { land } = globe();
  return land[Math.round((lat + 90) / 3) * 120 + (Math.round((lon + 180) / 3) % 120)];
};

test('it is the Earth: land where there is land, and the sea in between', () => {
  for (const [name, lon, lat] of [['Brazil', -54, -9], ['Congo', 24, 0], ['Siberia', 99, 60], ['Australia', 135, -24], ['Kansas', -99, 39]]) assert.ok(at(lon, lat), name);
  for (const [name, lon, lat] of [['the Pacific', -150, 0], ['the Atlantic', -36, 30], ['the Indian Ocean', 78, -30]]) assert.equal(at(lon, lat), 0, name);
  assert.equal(at(15, 24), 2, 'the Sahara is sand');
  assert.equal(at(0, -87), 3, 'the South Pole is ice');
  assert.equal(globe(), globe(), 'and it is only worked out once');
});

test('every letter has its place on the ball, inside its edge', () => {
  for (const R of [60, 130]) {
    const { cells } = ball(R);
    assert.ok(cells.length > 150, `${cells.length} at ${R}`);
    assert.ok(cells.every(({ x, y }) => Math.hypot(x, y) < R));
    // Night is on the right, where the sun is not
    const mean = (list) => list.reduce((sum, { x }) => sum + x, 0) / list.length;
    const [night, day] = [cells.filter((cell) => cell.night), cells.filter((cell) => !cell.night)];
    assert.ok(night.length > 10 && mean(night) > mean(day) + R / 3);
  }
  assert.equal(ball(60), ball(60));
});

test('it is made of the letters code is made of', () => {
  const { cells } = ball(130);
  const seen = new Set(cells.map((cell) => letterAt(cell, 18, 0).letter));
  for (const letter of seen) assert.ok(LETTERS.includes(letter), letter);
  assert.ok(seen.size > 8);
  // Half a turn later other land is up
  const land = (spin) => cells.filter((cell) => letterAt(cell, spin, 0).ink === cell.inks[1]).length;
  assert.notEqual(land(18), land(198));
  // And a whole one brings it all back
  assert.deepEqual(cells.map((cell) => letterAt(cell, 378, 0)), cells.map((cell) => letterAt(cell, 18, 0)));
});

test('it turns by itself, and is slowed down again after a push', () => {
  const spin = new Spin(18);
  spin.turn(0);
  spin.turn(1000);
  assert.ok(spin.at !== 18, 'by itself');
  const slow = Math.abs(spin.at - 18);
  spin.hold();
  spin.drag(-24, 60);
  spin.letGo();
  assert.ok(spin.busy);
  let before = spin.at;
  spin.turn(1100);
  assert.ok(Math.abs(spin.at - before) > slow, 'faster after a push');
  for (let t = 1200; t < 9000; t += 100) spin.turn(t);
  assert.ok(!spin.busy, 'and not for ever');
  // Held, it stays where the hand is
  spin.hold();
  before = spin.at;
  spin.turn(9900);
  assert.equal(spin.at, before);
  spin.drag(24, 100);
  assert.equal(spin.at, before - 24);
  // However hard it is pushed there is a limit, and it can say which way it faces
  spin.at = -30.2;
  assert.equal(spin.facing, 330);
  spin.drag(9000, 1);
  assert.ok(Math.abs(spin.speed) <= 0.5);
});
