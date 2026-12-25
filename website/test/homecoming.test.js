// What there is to see over the sea (public/js/moon/morning.js, chute.js, capsule.js, afloat.js and descent.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';
import { CREST } from '../public/js/mascots.js';
import { BLUES, luminance, surrounds } from '../testkit/crest.js';
import { WIDTHS, dotOf, marginOf } from '../testkit/widths.js';
import { SEA, moonlet, morning } from '../public/js/moon/morning.js';
import { chute, spread } from '../public/js/moon/chute.js';
import { TALL, capsule, glow, trail } from '../public/js/moon/capsule.js';
import { afloat, duck, raft } from '../public/js/moon/afloat.js';
import { arrival, clears, comesFrom, fall, read, seaAt } from '../public/js/moon/descent.js';

const painted = (P) => [...P.d].filter(Boolean).length;
/** The box round everything on a sheet. */
function box(P) {
  const [xs, ys] = [[], []];
  P.d.forEach((c, i) => { if (c) { xs.push(i % P.w); ys.push(Math.floor(i / P.w)); } });
  return { left: Math.min(...xs), right: Math.max(...xs), top: Math.min(...ys), foot: Math.max(...ys) };
}
const as = (P) => ({ data: new Uint8ClampedArray(P.d.buffer), width: P.w, height: P.h });

test('the sky gets lighter down to the horizon, and the sea darker towards us', () => {
  for (const wide of [true, false]) {
    const [W, H, level] = wide ? [360, 330, 170] : [130, 420, 190];
    const P = new Pix(W, H);
    morning(P, { level, wide, clear: [] });
    assert.equal(painted(P), W * H, 'and all of it is painted');
    const bright = (y) => Array.from({ length: W }, (_, x) => luminance(P.at(x, y))).reduce((a, b) => a + b) / W;
    assert.ok(bright(level - 4) > bright(Math.round(level * 0.6)) * 3 && bright(Math.round(level * 0.6)) >= bright(Math.round(level * 0.3)));
    assert.ok(bright(level + 2) > bright(level + 10) * 2 && bright(level + 10) > bright(level + 30) * 2 && bright(level + 10) > bright(H - 1) * 2);
    // Up there is where he comes from
    assert.ok(bright(1) > bright(30) * 3);
  }
});

test('no star and no cloud is behind the words, and the water there is calm', () => {
  const [W, H, level] = [360, 330, 170];
  const clear = [[20, 40, 150, 60], [100, 150, 200, 16], [30, 200, 120, 90]];
  const [bare, P] = [new Pix(W, H), new Pix(W, H)];
  morning(bare, { level, wide: true, clear: [] });
  morning(P, { level, wide: true, clear });
  // High up only a star is brighter than the night
  const stars = (S) => {
    let n = 0;
    for (let y = 40; y < 84; y += 1) for (let x = 20; x < 170; x += 1) n += luminance(S.at(x, y)) > 0.03 ? 1 : 0;
    return n;
  };
  assert.ok(stars(bare) > 5);
  assert.equal(stars(P), 0);
  const lightest = (S, [x, y, w, h]) => {
    let most = 0;
    for (let j = y + 1; j < y + h; j += 1) for (let i = x + 1; i < x + w; i += 1) most = Math.max(most, luminance(S.at(i, j)));
    return most;
  };
  assert.ok(lightest(P, clear[2]) < lightest(bare, clear[2]));
});

test('far above, the other rocket stands on a small Moon', () => {
  const P = new Pix(60, 60);
  moonlet(P, 30, 40, 13);
  const { left, right, top, foot } = box(P);
  assert.deepEqual([left, right, foot], [16, 44, 54]);
  assert.equal(top, 40 - 13 - 14);
  assert.ok([...P.d].includes(INK.g), 'and its lamp is green now');
});

test('a parachute hangs from its rim, and lies on the water once it is wet', () => {
  const P = new Pix(80, 80);
  chute(P, 40, 30, 23, 18, [44, 70]);
  const { left, right, top, foot } = box(P);
  assert.deepEqual([left, right, foot], [17, 63, 70]);
  assert.ok(top >= 11 && top <= 12);
  const alone = new Pix(80, 80);
  chute(alone, 40, 30, 23, 18);
  assert.equal(box(alone).foot, 30, 'without anybody it has no lines');
  const wet = new Pix(80, 20);
  spread(wet, 40, 10, 18, { n: 1, t: 5000 });
  const flat = box(wet);
  assert.ok(flat.right - flat.left === 36 && flat.foot - flat.top <= 6);
});

test('he is at the window of his capsule, until he has got out of it', () => {
  for (const hot of [true, false]) {
    const P = new Pix(60, 50);
    capsule(P, 30, 44, CREST.right, { hot });
    const { left, right, top, foot } = box(P);
    assert.deepEqual([top, foot], [5, 44]);
    assert.ok(left >= 3 && right <= 57);
    assert.ok(surrounds(as(P)) > 0.85, `he stands out: ${surrounds(as(P))}`);
  }
  const P = new Pix(60, 50);
  capsule(P, 30, 44, CREST.right, { empty: true });
  assert.ok([...P.d].every((c) => !BLUES.has(c)));
  // The air in front of it glows on its lower side only
  const air = new Pix(80, 80);
  glow(air, 40, 40, 27, 1000);
  assert.ok(painted(air) > 200 && box(air).top > 40 && box(air).foot <= 67);
});

test('what floats is wet up to the water, and there is foam round it', () => {
  const thing = new Pix(21, 20);
  thing.rect(0, 0, 21, 20, INK.o);
  const P = new Pix(40, 40);
  P.rect(0, 25, 40, 15, INK.K);
  afloat(P, thing, 10, 15, 10, { half: 10, still: true });
  assert.equal(P.at(20, 15), INK.o);
  assert.equal(P.at(20, 24), INK.o);
  const row = Array.from({ length: 21 }, (_, i) => P.at(10 + i, 25));
  assert.ok(row.every((c) => c === INK.w || c === SEA[2]), 'the line of the water');
  for (let y = 28; y < 40; y += 1) assert.notEqual(P.at(20, y), INK.o);
  // It goes round the foam while time goes by, and without motion it doesn't
  const drawn = (t, still) => { const S = new Pix(40, 40); afloat(S, thing, 10, 15, 10, { half: 10, t, still }); return S.d.join(); };
  assert.notEqual(drawn(0), drawn(800));
  assert.equal(drawn(0, true), drawn(800, true));
});

test('the raft has two passengers, and the one who fell asleep on the job', () => {
  const [asleep, jolted] = [{ t: 3000 }, { t: 3000, landed: 400 }].map((view) => { const P = new Pix(80, 100); raft(P, 37, 74, view); return P; });
  assert.notDeepEqual(asleep.d, jolted.d);
  for (const P of [asleep, jolted]) {
    const { left, right, top, foot } = box(P);
    assert.ok(left > 0 && right < 79 && top > 0 && foot === 80, `${left} ${right} ${top} ${foot}`);
    // The crate, the robot's yellow case, and somebody red who is not from here
    for (const ink of [INK.B, INK.y]) assert.ok([...P.d].includes(ink));
  }
  // He gets his sock back if somebody found it: that foot is white, and orange at the toe
  const [one, both] = [false, true].map((sock) => { const P = new Pix(80, 100); raft(P, 37, 74, { t: 0, sock }); return P.d.join(); });
  assert.notEqual(one, both);
  // And a duck was here first
  const P = new Pix(24, 18);
  duck(P, 12, 12);
  assert.ok([...P.d].includes(INK.y));
  assert.ok(box(P).foot > 12, 'and the water shows it again');
});

test('he burns, he hangs from his parachutes, and he is in the water', () => {
  for (const from of [[292, -12], [240, 60]]) {
    const at = { x: 200, level: 180, from };
    assert.deepEqual(fall(0, at), { burns: true, e: 0, x: from[0], y: from[1] });
    assert.deepEqual(fall(1, at), { burns: false, e: 1, x: 200, y: 180 });
    let last = -Infinity;
    for (let k = 0; k <= 1.0001; k += 0.02) {
      const { x, y } = fall(Math.min(1, k), at);
      assert.ok(y >= last, 'only ever down');
      assert.ok(Math.abs(x - 200) < 100);
      last = y;
    }
    // He opens them high enough to be seen under them
    assert.equal(fall(0.399, at).burns, true);
    assert.equal(fall(0.4, at).burns, false);
    assert.ok(fall(0.4, at).y > 100 && fall(0.4, at).y < 125);
  }
});

test('he comes from over the top where the words leave him room, and otherwise from behind the panel under them', () => {
  const at = { x: 140, level: 253, small: false };
  const [words, panel, moon] = [{ x: 14, y: 37, w: 140, h: 15 }, { x: 14, y: 58, w: 153, h: 45 }, [232, 120, 13]];
  assert.deepEqual(comesFrom(at, { words, panel, moon }).slice(0, 2), [232, -12]);
  // In a narrower window he would come down on the last of them
  const [x, y, roof] = comesFrom({ ...at, x: 82 }, { words, panel, moon: [173, 120, 13] });
  assert.ok(y - TALL >= panel.y && y >= panel.y + panel.h, `${y}`);
  assert.ok(x > 86 && x + 28 < 173 - 13, `${x}: not into the other one, either`);
  assert.equal(roof, 52);
  // The panel is higher than he is on a phone
  const phone = comesFrom({ x: 56, level: 330, small: true }, { words: { x: 7, y: 44, w: 117, h: 30 }, panel: { x: 4, y: 81, w: 122, h: 97 }, moon: [104, 202, 11] });
  assert.equal(phone[1], 178);
  // What burns goes no higher than the words are
  for (const small of [true, false]) {
    assert.equal(trail(100, small, 52).up, 43);
    assert.equal(trail(300, small, 52).up, small ? 46 : 74);
    assert.equal(trail(100, small).up, small ? 46 : 74);
  }
});

test('the page tells how far he has come: all the way by its foot, and not at all before it is there', () => {
  for (const [window, section, sea] of [[900, 1340, 700], [844, 1900, 1100], [500, 1340, 700], [1600, 1340, 700], [2400, 1340, 700]]) {
    const how = (reading) => read(reading, { window, section, sea });
    assert.equal(how(-window * 0.5), 0, `${window}`);
    // The last line of the page is at the foot of the window
    assert.equal(how(section - window / 2), 1, `${window}`);
    for (let y = -window; y < section; y += 10) assert.ok(how(y + 10) >= how(y));
  }
  // From behind the panel, whose foot is at `top`: not before that has come up a little, and in the water while that is in sight
  for (const [window, section, sea, top] of [[844, 2004, 1056, 535], [1024, 1529, 1069, 397], [640, 2050, 1100, 578], [390, 1505, 1065, 403], [2400, 1505, 1065, 403]]) {
    const how = (reading) => read(reading, { window, section, sea, top });
    assert.equal(how(section - window / 2), 1, `${window}`);
    for (let y = -window; y < section; y += 10) assert.ok(how(y + 10) >= how(y));
    if (window > 2000) continue;
    /** The reading when that row of the section is so far down in the window. */
    const when = (row, share) => row + window * (0.5 - share);
    assert.equal(how(when(top, 0.85)), 0, `${window}`);
    assert.ok(how(when(top, 0.7)) > 0.05);
    assert.ok(how(when(sea, 0.9)) < 1 && how(when(sea, 0.6)) === 1, `${window}`);
  }
});

test('after him comes the last crate, and it has a parachute too', () => {
  const at = { x: 200, level: 180, W: 360, small: false };
  assert.equal(arrival(-1, at), undefined);
  assert.equal(arrival(2200, at), undefined, 'first he gets out');
  const [high, near, there] = [2400, 5000, 20000].map((age) => arrival(age, at));
  assert.ok(high.x > near.x && near.x > there.x && there.x > 200 + 30, 'it comes from the right and stays beside him');
  assert.ok(high.y < near.y && near.y <= there.y);
  assert.deepEqual([high.landed, there.landed], [-3000, 20000 - 5400]);
  // However narrow the page is, there is room on it for both of them, for his three parachutes, and on a wide one for a note
  for (const width of WIDTHS) {
    const s = dotOf(width);
    const [W, small] = [Math.ceil(width / s), s === 3];
    const edge = marginOf(width) / s;
    const drop = width > 1240 ? { x: W - edge - 160, w: 160 } : { x: edge, w: W - edge * 2 };
    const x = seaAt(drop, W, small, W - 56);
    const crate = arrival(1e6, { x, level: 180, W, small }).x;
    assert.ok(x - (small ? 36 : 50) >= 0, `his parachutes are at ${x} of ${W}`);
    assert.ok(crate - 21 > x + 25 - 1 && crate + 21 <= W, `the crate is at ${crate} of ${W}, and he at ${x}`);
  }
});

test('he is out of the way of a note once he is beside it or under it, and never while he burns', () => {
  const note = { x: 200, y: 40, w: 50, h: 12 };
  const wide = { burns: false, x: 140, y: 80, small: false };
  assert.ok(clears(wide, note));
  assert.ok(!clears({ ...wide, burns: true }, note));
  assert.ok(!clears({ ...wide, x: 141 }, note), 'his parachutes reach that far');
  assert.ok(clears({ ...wide, x: 141, y: 190 }, note));
  const phone = { burns: false, x: 20, y: 90, small: true };
  assert.ok(!clears(phone, note), 'on a phone he falls right past it');
  assert.ok(clears({ ...phone, y: 150 }, note));
  // Where there is room he comes down far enough to the left of it for that
  const drop = { x: 178, w: 164 };
  for (const x of [304, 320, 336]) assert.ok(clears({ ...wide, x: seaAt(drop, 360, false, x) }, { ...note, x }), `beside a note at ${x}`);
  assert.equal(seaAt(drop, 360, false), 260, 'and in the middle, when there is none');
  assert.equal(seaAt(drop, 360, false, 230), 222, 'but not into what stands to the left of him');
});
