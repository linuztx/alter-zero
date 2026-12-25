// The far side: a ball of dark ground that is code in the light (public/js/moon/orb.js),
// the ways round it (rounds.js) and what lies on it (finds.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { luminance } from '../testkit/crest.js';
import { DUST, INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';
import { LOST, SPOTS, flag, lost } from '../public/js/moon/finds.js';
import { code, darkSide, onBall } from '../public/js/moon/orb.js';
import { LAMP, ROUND, SCOUTS, lasts, team, way } from '../public/js/moon/rounds.js';

/** The balls there are on a phone, on a tablet and on a wide screen, in dots across. */
const RADII = [42, 58, 75, 78];

test('it is a dark ball with a little sun on its left edge', () => {
  for (const R of RADII) {
    const P = darkSide(R);
    const light = { left: [], middle: [], right: [] };
    for (let y = -R - 1; y <= R + 1; y += 1) {
      for (let x = -R - 1; x <= R + 1; x += 1) {
        const dot = P.at(x + R + 1, y + R + 1);
        assert.equal(Boolean(dot), onBall(R, x, y), `${x}, ${y} of ${R}`);
        if (!dot) continue;
        assert.ok(DUST.includes(dot));
        if (Math.abs(y) < R / 3) light[x < -R * 0.94 ? 'left' : x > 0 ? 'right' : 'middle'].push(luminance(dot));
      }
    }
    const mean = (list) => list.reduce((sum, v) => sum + v, 0) / list.length;
    assert.ok(mean(light.left) > mean(light.right) * 2, `${R}: ${mean(light.left)} and ${mean(light.right)}`);
    // Dark, but not one flat colour
    assert.ok(mean(light.right) < 0.08 && new Set(P.d).size > 4);
  }
});

test('in the light the same ground is code, and all of it is on the ball', () => {
  browser('<html><body></body></html>');
  for (const [R, s] of [[42, 3], [78, 4]]) {
    const canvas = code(R, s);
    const side = (R * 2 + 3) * s;
    assert.deepEqual([canvas.width, canvas.height], [side, side]);
    const letters = canvas.getContext('2d').written;
    assert.ok(letters.length > 500, `${letters.length} letters`);
    for (const { text, at: [x, y] } of letters) assert.ok(Math.hypot(x - side / 2, y - side / 2) <= R * s, `${text} at ${x}, ${y}`);
    // Every sort of it is about dates
    const all = letters.map(({ text }) => text).join('');
    assert.match(all, /datetime|strptime|date/);
  }
});

test('between them they read all of it, alone or four at once', () => {
  for (const run of ['one', 'four']) {
    for (const R of RADII) {
      const seen = new Set();
      for (const { from, to } of team(run)) {
        for (const [x, y] of way(R, from, to)) {
          for (let j = Math.ceil(y - R * LAMP); j <= y + R * LAMP; j += 1) {
            for (let i = Math.ceil(x - R * LAMP); i <= x + R * LAMP; i += 1) if (onBall(R, i, j) && Math.hypot(i - x, j - y) <= R * LAMP) seen.add(j * 1000 + i);
          }
        }
      }
      let all = 0;
      for (let y = -R; y <= R; y += 1) for (let x = -R; x <= R; x += 1) all += onBall(R, x, y);
      assert.ok(seen.size > all * 0.985, `${run} at ${R}: ${Math.round((seen.size / all) * 1000) / 10}%`);
      // And everything there is to find is well inside somebody's lamp
      for (const [fx, fy] of [...SPOTS, LOST]) {
        const near = Math.min(...team(run).flatMap(({ from, to }) => way(R, from, to).map(([x, y]) => Math.hypot(fx * R - x, fy * R - y))));
        assert.ok(near < R * LAMP - 1, `nobody comes near ${fx}, ${fy}`);
      }
    }
  }
});

test('four of them take a quarter of the time, and end up in four places', () => {
  assert.equal(lasts('one'), ROUND * 8);
  assert.equal(lasts('four') * 4, lasts('one'));
  assert.deepEqual(team('four').map(({ who }) => who), SCOUTS);
  assert.deepEqual(team('one').map(({ who }) => who), ['crest']);
  const seats = team('four').map(({ seat }) => [Math.cos(seat) * 60, Math.sin(seat) * 60]);
  seats.forEach((a, i) => seats.slice(i + 1).forEach((b) => assert.ok(Math.hypot(a[0] - b[0], a[1] - b[1]) > 28, 'two of them sit on each other')));
  // Every round goes on past the edge, where they turn, and comes back the other way
  const path = way(60, 0, 8);
  assert.ok(path.some(([x]) => x > 62) && path.some(([x]) => x < -62));
  assert.equal(new Set(path.map(([, , turn]) => turn)).size, 2);
  assert.equal(way(60, 0, 8), path, 'and it is only worked out once');
});

test('eight places and a sock lie apart from each other, on the ball', () => {
  assert.equal(SPOTS.length, 8);
  const all = [...SPOTS, LOST];
  for (const [x, y] of all) assert.ok(Math.hypot(x, y) < 0.92);
  // On a phone as well, where there are fewest dots between them
  all.forEach((a, i) => all.slice(i + 1).forEach((b) => assert.ok(Math.hypot(a[0] - b[0], a[1] - b[1]) * 42 > 12)));
  const P = new Pix(40, 40);
  flag(P, 20, 30);
  assert.ok([...P.d].includes(INK.o));
  const Q = new Pix(40, 40);
  lost(Q, 20, 30);
  assert.ok([...Q.d].includes(INK.w) && [...Q.d].includes(INK.o));
  // Newly stood up it is a little higher
  const top = (up) => { const R = new Pix(40, 60); flag(R, 20, 40, up); return R.d.findIndex(Boolean) / 40; };
  assert.ok(top(10) < top(0));
});
