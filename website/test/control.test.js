// Mission Control: the room, its screens and who sits in front of them (public/js/moon/control.js, monitors.js, clocks.js, crew.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { BLUES, surrounds } from '../testkit/crest.js';
import { INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';
import { SEATS, crew, visit } from '../public/js/moon/crew.js';
import { hands } from '../public/js/moon/clocks.js';
import { SHADE, control } from '../public/js/moon/control.js';
import { caps } from '../public/js/moon/letters.js';
import { BESIDE, leftWall, rightWall } from '../public/js/moon/monitors.js';

/** The walls as they hang beside the screen, under it, and on a phone, down to the smallest. */
const WALLS = [[BESIDE, 165], [75, 54], [57, 56], [51, 56], [44, 56]];
const NOON = new Date('2026-07-20T20:17:00Z');

/** What is going on, `sent` ms after somebody sent the problem up. */
const view = (tale, step, more = {}) => ({
  t: 4300, still: false, tale, step, lost: tale === 'signal' && (step === 4 || step === 5), sent: step ? 4500 : undefined, fixed: step > 5 ? 9000 : undefined,
  won: step === 8 ? 5000 : Infinity, visiting: visit(0), date: NOON, dave: false, ...more,
});
const paint = (painter, [w, h], what) => {
  const P = new Pix(w, h);
  painter(P, what);
  return P;
};
const count = (P, ...letters) => P.d.filter((dot) => letters.some((letter) => INK[letter] === dot)).length;
const same = (a, b) => a.d.every((dot, i) => dot === b.d[i]);

test('the room is painted from edge to edge, and nothing hangs where the words go', () => {
  for (const [w, h, small] of [[360, 270, false], [130, 330, true]]) {
    const P = new Pix(w, h);
    control(P, small);
    assert.ok(P.d.every(Boolean), 'there is a hole in it');
    // From under the lamps down to the desks it is only wood
    const inks = new Set();
    for (let y = 14; y < h - 70; y += 1) for (let x = 0; x < w; x += 1) inks.add(P.at(x, y));
    assert.ok(inks.size < 9, `${inks.size} inks on the wall`);
  }
});

test('the left wall shows what is wrong until it is mended', () => {
  for (const size of WALLS) {
    for (const tale of ['planet', 'day', 'signal']) {
      const [before, after] = [0, 8].map((step) => paint(leftWall, size, view(tale, step)));
      assert.ok(before.d.some(Boolean) && !same(before, after), `${tale} looks mended before it is`);
    }
    // On one machine, and then all over the world, one after another
    const marks = (step, fixed) => count(paint(leftWall, size, view('planet', step, { fixed })), 'G');
    const label = marks(6, 0);
    assert.equal(marks(0), 0);
    assert.ok(marks(6, 500) > label && marks(6, 1000) > marks(6, 500) && marks(6, 9000) > marks(6, 1000));
    // The report is a day behind
    assert.equal(count(paint(leftWall, size, view('day', 0)), 'G'), 0);
    assert.ok(count(paint(leftWall, size, view('day', 6)), 'G') > 20);
  }
});

test('he goes behind the Moon when the signal is lost, and comes out again', () => {
  for (const size of WALLS) {
    const blues = (step, sent) => paint(leftWall, size, view('signal', step, { sent })).d.filter((dot) => BLUES.has(dot)).length;
    assert.ok(blues(0) > 10 && blues(1, 100) > 10);
    assert.equal(blues(5, 4700), 0);
    assert.ok(blues(8, 9000) > 10);
  }
});

test('the camera shows him well enough to see him, and nothing at all while the signal is gone', () => {
  for (const size of WALLS) {
    const [w] = size;
    const shot = (what) => {
      const P = paint(rightWall, size, what);
      const high = size[1] > 90 ? 66 : size[1];
      return { data: new Uint8ClampedArray(P.d.buffer, 0, w * high * 4), width: w, d: P.d.subarray(0, w * high) };
    };
    for (const what of [view('planet', 0), view('planet', 3, { t: 700 }), view('planet', 8, { won: 400 }), view('day', 8), view('signal', 8, { still: true, visiting: visit(0, true) })]) {
      const picture = shot(what);
      assert.ok(picture.d.filter((dot) => BLUES.has(dot)).length > 40, 'he is not in the picture');
      const edge = surrounds(picture);
      assert.ok(edge > 0.85, `${edge} at ${size}`);
    }
    const snow = shot(view('signal', 5));
    assert.equal(snow.d.filter((dot) => BLUES.has(dot)).length, 0);
    assert.ok(!same(snow, shot(view('signal', 5, { t: 4500 }))), 'snow that stands still');
  }
});

test('the board says who is ready, and Dave comes last', () => {
  const board = (what) => {
    const P = paint(rightWall, WALLS[0], what);
    return Array.from({ length: 5 }, (_, i) => ({ [INK.h]: 'go', [INK.y]: 'wait', [INK.Z]: 'wait', [INK.T]: 'no go' })[P.at(33, 66 + 13 + 4 + i * 15 + 1)]);
  };
  assert.deepEqual(board(view('planet', 0)), ['no go', 'no go', 'go', 'no go', 'no go']);
  assert.deepEqual(board(view('planet', 5)), ['go', 'no go', 'go', 'no go', 'no go']);
  assert.deepEqual(board(view('planet', 8, { dave: true })), ['go', 'go', 'go', 'go', 'go']);
  assert.deepEqual(board(view('day', 8)), ['go', 'go', 'go', 'go', 'no go']);
  assert.deepEqual(board(view('signal', 4)), ['go', 'no go', 'wait', 'no go', 'no go']);
});

test('nothing on a wall runs over the edge of its screen, or under what is beside it', () => {
  for (const [w, h] of WALLS) {
    const high = h > 90 ? 66 : h;
    for (const tale of ['planet', 'day', 'signal']) {
      for (const step of [0, 4, 8]) {
        const P = paint(leftWall, [w, h], view(tale, step));
        for (let y = 3; y < high - 3; y += 1) {
          assert.deepEqual([0, 1, 2, w - 3, w - 2, w - 1].map((x) => P.at(x, y)), [INK.K, INK.s, INK.K, INK.K, INK.d, INK.K], `${tale} is on the frame of a wall of ${w}`);
        }
      }
    }
  }
  // Every letter of who is ready is there to read beside the lamp, and so is where each clock hangs
  const letters = (text, x, y) => {
    const P = new Pix(...WALLS[0]);
    caps(P, text, x, y, INK.W);
    return P;
  };
  const board = paint(rightWall, WALLS[0], view('planet', 0));
  ['CODE', 'TESTS', 'RADIO', 'LUNCH', 'DAVE'].forEach((name, i) => {
    letters(name, 6, 66 + 13 + 4 + i * 15 + 3).d.forEach((dot, at) => assert.ok(!dot || board.d[at] === dot, `${name} is cut`));
  });
  const names = ['HOU', 'TYO', 'MOON'].map((name) => letters(name, 0, 0).d.reduce((most, dot, at) => (dot ? Math.max(most, (at % BESIDE) + 1) : most), 0));
  for (const wide of names) assert.ok(wide + 2 <= BESIDE / 3, `${names}`);
});

test('the clocks tell the time in Houston and in Tokyo', () => {
  assert.deepEqual(hands(NOON, 'America/Chicago'), [15, 17]);
  assert.deepEqual(hands(NOON, 'Asia/Tokyo'), [5, 17]);
  // A browser that knows no time zones shows some time
  assert.deepEqual(hands(NOON, 'Moon/Tranquility'), [10, 10]);
  const morning = view('planet', 0, { date: new Date('2026-07-20T09:00:00Z') });
  assert.ok(!same(paint(leftWall, WALLS[0], view('planet', 0)), paint(leftWall, WALLS[0], morning)));
  // They have no room under the screen
  assert.ok(same(paint(leftWall, WALLS[1], view('planet', 0)), paint(leftWall, WALLS[1], morning)));
});

test('a clock looks up its time zone once, and not for every picture', () => {
  const { DateTimeFormat } = Intl;
  let asked = 0;
  Intl.DateTimeFormat = class extends DateTimeFormat {
    constructor(...options) {
      asked += 1;
      super(...options);
    }
  };
  try {
    for (const zone of ['Europe/Lisbon', 'Moon/Copernicus']) for (let i = 0; i < 9; i += 1) hands(NOON, zone);
  } finally {
    Intl.DateTimeFormat = DateTimeFormat;
  }
  assert.equal(asked, 2);
});

test('somebody walks into the picture every quarter of a minute, waves, and is gone again', () => {
  const seen = Array.from({ length: 150 }, (_, i) => visit(i * 100));
  assert.ok(seen.some(({ near }) => near === 1) && seen.some(({ near }) => near === 0) && seen.some(({ waves }) => waves));
  for (const { near, waves } of seen) assert.ok(near >= 0 && near <= 1 && (!waves || near > 0.9));
  assert.deepEqual(visit(15000 + 700), visit(700));
  const ms = seen.findIndex(({ waves }) => waves) * 100 + 200;
  const at = (visiting) => paint(rightWall, WALLS[0], view('planet', 0, { visiting }));
  assert.ok(!same(at(visit(ms)), at(visit(0))));
});

test('everybody has a seat with room round it, and looks at the screens', () => {
  for (const [w, h, seats] of [[360, 109, 5], [107, 130, 3], [130, 130, 3], [156, 130, 3], [160, 130, 5], [190, 109, 5], [250, 109, 5]]) {
    assert.equal(SEATS[seats].length, seats);
    const P = paint(crew, [w, h], view('planet', 0));
    // Nobody is cut off at the sides, and nobody covers half of his neighbour
    const own = [0, w - 1].flatMap((x) => Array.from({ length: h }, (_, y) => P.at(x, y))).filter((dot) => dot && dot !== SHADE);
    assert.equal(own.length, 0, `somebody is cut off at ${w}`);
    const columns = Array.from({ length: w }, (_, x) => { for (let y = 0; y < h - 14; y += 1) if (P.at(x, y)) return true; return false; });
    const groups = columns.filter((on, x) => on && !columns[x - 1]).length;
    if (w > 220) assert.equal(groups, seats, `at ${w}`);
  }
});

test('only the robot sees who is waving up there, and turns round to ask', () => {
  const face = (visiting, more = {}) => count(paint(crew, [360, 109], view('planet', 0, { visiting, ...more })), 'Q');
  const waving = Array.from({ length: 150 }, (_, i) => visit(i * 100)).find(({ waves, since }) => waves && since > 9400);
  assert.equal(face(visit(0)), 0);
  assert.ok(face(waving) > 8);
  // Not while everybody holds their breath
  assert.equal(count(paint(crew, [360, 109], view('signal', 5, { visiting: waving })), 'Q'), 0);
});

test('when it works out they throw paper, and all of it comes down again', () => {
  const paper = (won, still = false) => count(paint(crew, [360, 109], view('planet', 8, { won, still })), 'w');
  const rest = paper(5000);
  assert.ok(paper(900) > rest + 40);
  assert.equal(paper(2700), rest);
  assert.ok(paper(900, true) > rest, 'the floor is clean');
  // While nobody can hear him nobody moves
  const held = (t) => paint(crew, [360, 109], view('signal', 5, { t }));
  assert.ok(same(held(420 * 4 + 10), held(420 * 10 + 10)));
});

test('nothing in the room moves in a still', () => {
  const still = (painter, size, tale, step, t) => paint(painter, size, view(tale, step, { t, still: true, visiting: visit(t, true) }));
  for (const [painter, size] of [[leftWall, WALLS[0]], [leftWall, WALLS[2]], [rightWall, WALLS[0]], [rightWall, WALLS[1]], [crew, [360, 109]]]) {
    for (const tale of ['planet', 'day', 'signal']) for (const step of [0, 8]) assert.ok(same(still(painter, size, tale, step, 4000), still(painter, size, tale, step, 9130)), `${painter.name} ${tale} ${step}`);
  }
});
