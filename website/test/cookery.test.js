// The pass he cooks behind (public/js/ramen/cookery.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { surrounds } from '../testkit/crest.js';
import { places } from '../testkit/signs.js';
import { WIDTHS, dotOf, marginOf } from '../testkit/widths.js';
import { INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';
import { cookery, plan } from '../public/js/ramen/cookery.js';

/** The room for the pass in a window of this width, in dots, and how big a dot is. */
const roomIn = (width) => {
  const inside = width - 2 * marginOf(width);
  const s = dotOf(width);
  const high = width < 760 ? 490 : width > 1240 ? 720 : 640;
  return [Math.ceil((width > 1240 ? inside - 752 : inside) / s), Math.ceil(high / s), s];
};

/** The pass as it is once everything has been cooked, or with something else in `now`. */
function look(now, [W, H, s] = [136, 180, 4]) {
  const P = new Pix(W, H);
  cookery(P, s, { order: 'cent', step: 8, cooking: false, asking: false, tip: 'whole', age: Infinity, won: Infinity, line: Infinity, t: 0, still: true, ...now });
  return P;
}

const MOMENTS = [
  { cooking: true, step: 3, still: false, age: 2000, t: 5000 }, { order: 'cent' }, { order: 'tour' }, { order: 'tour', won: 300, still: false },
  { order: 'tip' }, { order: 'tip', tip: undefined, asking: true, step: 3 },
];

test('he, his wok and three seats fit behind the pass, under the slips of paper', () => {
  for (const width of WIDTHS) {
    const [W, H, s] = roomIn(width);
    const { crest, wok, seats, pass, top } = plan(W, H, s);
    assert.ok(crest.x > 0 && crest.x + 54 < W && crest.y > top, `Crest at ${width}`);
    assert.ok(wok.x + 22 <= W && wok.x - 21 > crest.x + 9, `the wok at ${width}`);
    assert.ok(seats[0] - 16 >= 0 && seats[2] + 16 <= W && pass < H, `the seats at ${width}`);
    assert.ok(seats[1] - seats[0] >= 30, `they sit on each other's laps at ${width}`);
  }
});

test('he is easy to see there, whatever he is doing', () => {
  browser('<html><body></body></html>');
  for (const room of WIDTHS.map(roomIn)) {
    for (const now of MOMENTS) {
      const { d, w } = look(now, room);
      const share = surrounds({ data: d, width: w }, { band: true });
      assert.ok(share > 0.85, `${share} on ${room} with ${JSON.stringify(now)}`);
    }
  }
});

test('ten dumplings between three: the one left over goes to whoever pays the last cent', () => {
  browser('<html><body></body></html>');
  for (const room of WIDTHS.map(roomIn)) {
    const reading = look({ cooking: true, step: 3, still: false, age: 2000, t: 3000 }, room);
    assert.equal(places(reading, '3.33').length, 3, String(room));
    assert.equal(places(reading, '3.34').length, 0);
    const done = look({}, room);
    assert.equal(places(done, '3.33').length, 2);
    const [[x, y, c]] = places(done, '3.34');
    assert.ok(x < room[0] / 3 && y > plan(...room).pass);
    assert.equal(c, INK.R);
  }
  // It is in the air between the two
  const hop = (line) => look({ cooking: true, step: 7, still: false, age: 5000, line, t: 6000 });
  assert.notDeepEqual(hop(100).d, hop(300).d);
  assert.equal(places(hop(300), '3.34').length, 0);
  assert.equal(places(hop(600), '3.34').length, 1);
});

test('a newcomer gets a little of everything, one bowl after the other', () => {
  browser('<html><body></body></html>');
  const served = (now) => ['MENU', 'LINE', 'BILL'].filter((name) => places(look({ order: 'tour', ...now }), name).length);
  const cooking = { cooking: true, still: false, age: 3000, t: 4000 };
  assert.deepEqual(served({ ...cooking, step: 2 }), []);
  assert.deepEqual(served({ ...cooking, step: 3 }), ['MENU']);
  assert.deepEqual(served({ ...cooking, step: 4 }), ['MENU', 'LINE']);
  assert.deepEqual(served({ step: 6 }), ['MENU', 'LINE', 'BILL']);
});

test('the jar fills up with what was decided', () => {
  browser('<html><body></body></html>');
  const { pass } = plan(136, 180, 4);
  const gold = (now) => {
    const P = look({ order: 'tip', ...now });
    let count = 0;
    for (let y = pass - 20; y < pass + 3; y += 1) for (let x = 68; x < 90; x += 1) count += Number(P.at(x, y) === INK.y);
    return count;
  };
  const none = gold({ asking: true, tip: undefined, step: 3 });
  assert.equal(none, 0);
  assert.ok(gold({ tip: 'fixed' }) > none && gold({ tip: 'food' }) > gold({ tip: 'fixed' }) && gold({ tip: 'whole' }) > gold({ tip: 'food' }));
  // One coin after the other
  assert.equal(gold({ tip: 'whole', still: false, won: 0, t: 100 }), none);
  assert.ok(gold({ tip: 'whole', still: false, won: 500, t: 600 }) < gold({ tip: 'whole' }));
});

test('what he asks stays in the picture', () => {
  browser('<html><body></body></html>');
  for (const room of WIDTHS.map(roomIn)) {
    const asks = look({ order: 'tip', tip: undefined, asking: true, step: 3 }, room);
    const quiet = look({ order: 'tip', tip: undefined, asking: true, step: 2 }, room);
    const changed = [...asks.d.keys()].filter((i) => asks.d[i] !== quiet.d[i]).map((i) => i % room[0]);
    assert.ok(changed.length > 100 && Math.max(...changed) < room[0] - 1, String(room));
  }
});
