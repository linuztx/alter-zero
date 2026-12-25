import test from 'node:test';
import assert from 'node:assert/strict';
import { local, lurker, lurking, reach } from '../public/js/moon/local.js';
import { DUST, INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';

function painted(w, h, paint) {
  const P = new Pix(w, h);
  paint(P);
  return P;
}
const dots = (P, ...inks) => [...P.d.keys()].filter((i) => (inks.length ? inks.includes(P.d[i]) : P.d[i])).map((i) => [i % P.w, Math.floor(i / P.w)]);
const him = (pose) => painted(60, 60, (P) => local(P, 30, 55, pose));
/** The runs of columns that something is in: one for every foot. */
function runs(list) {
  const xs = [...new Set(list.map(([x]) => x))].sort((a, b) => a - b);
  return xs.filter((x, i) => x !== xs[i - 1] + 1).length;
}

test('he is tall and thin, with three feet and two socks', () => {
  const P = him();
  const on = dots(P);
  const [xs, ys] = [on.map(([x]) => x), on.map(([, y]) => y)];
  assert.ok(Math.max(...ys) - Math.min(...ys) > (Math.max(...xs) - Math.min(...xs)) * 1.3);
  assert.ok(Math.abs(Math.max(...ys) - 55) <= 2);
  assert.equal(runs(on.filter(([, y]) => y === 52)), 3);
  // White socks with orange stripes, but not on the third foot
  const socks = (pose) => dots(him(pose), INK.o, INK.p).length;
  assert.ok(socks({ socks: [1, 1, 1] }) > socks() && socks() > socks({ socks: [1, 0, 0] }) && socks({ socks: [0, 0, 0] }) === 0);
});

test('sat down he is a rock like any other', () => {
  for (const sheet of [him({ up: 0, hue: 0, eyes: 'none' }), painted(60, 60, (P) => lurker(P, 30, 55, { up: 0, hue: 0, eyes: 'none' }))]) {
    assert.ok(dots(sheet).length > 60);
    assert.ok(sheet.d.every((dot) => !dot || DUST.includes(dot)));
  }
});

test('nothing of him shows through the ground', () => {
  for (const up of [0, 0.1, 0.24, 0.5, 0.9]) {
    for (const [name, sheet] of [['local', him({ up })], ['lurker', painted(60, 90, (P) => lurker(P, 30, 55, { up }))]]) {
      assert.ok(Math.max(...dots(sheet).map(([, y]) => y)) <= 55, `${name} at ${up}`);
    }
  }
  const top = (up) => Math.min(...dots(him({ up })).map(([, y]) => y));
  assert.ok(top(0) > top(0.5) && top(0.5) > top(1));
});

test('he has one big eye and one small one, and shut they are thin lines', () => {
  const eyes = (pose) => dots(him(pose), INK.w).filter(([, y]) => y < 30);
  const [open, one, none] = ['open', 'one', 'none'].map((kind) => eyes({ eyes: kind, socks: [0, 0, 0] }));
  assert.ok(open.length > one.length && one.length > 6 && none.length === 0);
  const [bare, shut] = ['none', 'shut'].map((kind) => him({ eyes: kind }));
  const lids = [...shut.d.keys()].filter((i) => shut.d[i] !== bare.d[i]);
  assert.ok(lids.every((i) => shut.d[i] === INK.K));
  assert.ok(new Set(lids.map((i) => Math.floor(i / 60))).size <= 2);
  assert.throws(() => him({ eyes: 'crossed' }), /crossed/);
});

test('his eyes go where he is looking', () => {
  // The pupils are the dark dots inside the white
  const middle = (look) => {
    const [P, bare] = [him({ look }), him({ eyes: 'none' })];
    const pupils = [...P.d.keys()].filter((i) => P.d[i] === INK.K && bare.d[i] !== INK.K);
    return [pupils.reduce((sum, i) => sum + (i % 60), 0) / pupils.length, pupils.reduce((sum, i) => sum + Math.floor(i / 60), 0) / pupils.length];
  };
  assert.ok(middle([-1, 0])[0] < middle([1, 0])[0]);
  assert.ok(middle([0, -1])[1] < middle([0, 1])[1]);
});

test('his hands go where he holds them', () => {
  const [folded, up] = [him(), him({ right: [10, -19] })];
  const more = [...up.d.keys()].filter((i) => up.d[i] !== folded.d[i]).map((i) => [i % 60, Math.floor(i / 60)]);
  assert.ok(more.some(([x, y]) => x >= 39 && y < 20), 'over his head');
  assert.ok(!more.some(([x]) => x < 24));
});

test('an arm out of a hole ends at what it is after, and closes round it', () => {
  const at = (shut) => painted(60, 40, (P) => reach(P, [50, 10], [40, 25], [14, 20], shut));
  const [open, shut] = [at(false), at(true)].map((P) => dots(P).filter(([x]) => x < 14));
  assert.ok(open.length > 4 && shut.length > 4);
  const spread = (list) => Math.max(...list.map(([, y]) => y)) - Math.min(...list.map(([, y]) => y));
  assert.ok(spread(open) > spread(shut));
});

test('in the dark there are only his eyes', () => {
  const [open, shut] = [false, true].map((blink) => painted(30, 20, (P) => lurking(P, 15, 10, [1, 0], blink)));
  assert.ok(dots(open, INK.w).length > 12);
  assert.equal(new Set(dots(shut).map(([, y]) => y)).size, 1);
  assert.equal(runs(dots(shut)), 2);
});

test('he says where his shoulder is, for an arm that goes further than his own', () => {
  const P = new Pix(60, 60);
  const [x, y] = local(P, 30, 55);
  assert.ok(P.at(Math.round(x), Math.round(y)), 'it is not on him');
  const own = dots(him({ left: [-7, 6] })).filter(([a]) => a < 26);
  assert.ok(own.some(([, b]) => Math.abs(b - y) < 9), 'and it is where his own begins');
});

test('his arm goes right across his world, and none of it is missing', () => {
  // On the biggest ball there is
  const P = new Pix(200, 200);
  reach(P, [20, 20], [36, 128], [100, 166], true);
  const on = dots(P);
  assert.ok(Math.max(...on.map(([, y]) => y)) >= 166 && Math.max(...on.map(([x]) => x)) >= 100);
  for (let y = 20; y <= 160; y += 1) assert.ok(on.some(([, b]) => b === y), `nothing of it is on row ${y}`);
});
