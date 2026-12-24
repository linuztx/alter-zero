import test from 'node:test';
import assert from 'node:assert/strict';
import { BENCH } from '../public/js/facts.js';
import { darkness } from '../public/js/dive.js';
import { berth, metres } from '../public/js/depths/bell.js';
import { droop } from '../public/js/depths/ropes.js';
import { PARTS, partAt } from '../public/js/depths/porthole.js';
import { Shoal } from '../public/js/depths/shoal.js';
import { SAYS } from '../public/js/depths/tether.js';
import { Lure, homes } from '../public/js/depths/cave.js';
import { SWAP, voyage } from '../public/js/depths/bottle.js';
import { drained, remark } from '../public/js/depths/seabed.js';

const steps = (from, to, by) => Array.from({ length: Math.floor((to - from) / by) + 1 }, (_, i) => from + i * by);

// The water

test('the water is lightest at the surface and darkest at the bottom, and never lightens on the way down', () => {
  for (const soon of [false, true]) {
    const at = (y) => darkness(y, 230, 8000, soon);
    assert.equal(at(230), 0);
    assert.equal(at(8000), 11);
    const down = steps(230, 8000, 10).map(at);
    down.slice(1).forEach((dark, i) => assert.ok(dark >= down[i], `lighter at ${230 + i * 10}`));
  }
});

test('under a narrow window it darkens sooner, since the words start right under the surface', () => {
  for (const y of [420, 800, 2000]) assert.ok(darkness(y, 230, 8000, true) > darkness(y, 230, 8000, false));
});

// The bell

test('the bell hangs under the boat at first, keeps beside what is read, and is on the seabed by the end', () => {
  const [page, high, first, last] = [8000, 900, 570, 7700];
  const at = (scroll) => berth(scroll + high / 2, scroll + high, page, first, last);
  assert.equal(at(0), first);
  assert.equal(at(3000), 3490);
  assert.equal(at(page - high), last);
  const down = steps(0, page - high, 20).map(at);
  down.slice(1).forEach((y, i) => assert.ok(y >= down[i], `back up at ${i * 20}`));
});

test('its gauge reads nothing at the surface and the depth of the deepest sea at the bottom', () => {
  assert.equal(metres(-0.2), 0);
  assert.equal(metres(0), 0);
  assert.equal(metres(1), 10935);
  const down = steps(0, 1, 0.01).map(metres);
  down.slice(1).forEach((deep, i) => assert.ok(deep >= down[i]));
});

// The ropes

test('a rope is as long as its agent\'s share of the highest figure', () => {
  for (const [metric, { values }] of Object.entries(BENCH)) {
    const ropes = values.map((_, i) => droop(metric, i));
    assert.equal(Math.max(...ropes), 1);
    ropes.forEach((share, i) => assert.ok(Math.abs(share * Math.max(...values) - values[i]) < 1e-9));
  }
});

// The shoal

test('the shoal swims in the shape of a zero, with nobody in the middle', () => {
  const shoal = new Shoal();
  for (const t of [0, 4000, 90000]) {
    for (const fish of shoal.fish) {
      const [x, y] = shoal.place(fish, t, 158, 212);
      const out = Math.hypot(x / 158, y / 212);
      assert.ok(out > 0.65 && out < 1.35, String(out));
    }
  }
});

test('it opens up around the pointer and closes again', () => {
  const shoal = new Shoal();
  const [fish] = shoal.fish;
  const near = () => Math.hypot(fish.x, fish.y);
  const [x, y] = shoal.place(fish, 0, 158, 212);
  for (let i = 0; i < 20; i += 1) shoal.flee(fish, x, y, x + 10, y);
  const away = near();
  assert.ok(away > 40, String(away));
  for (let i = 0; i < 60; i += 1) shoal.flee(fish, x, y, -9999, -9999);
  assert.ok(near() < 1);
});

// The porthole

test('pointing at a part of the picture names it, and pointing between them names nothing', () => {
  for (const [part, [left, top, right, bottom]] of Object.entries(PARTS)) {
    assert.equal(partAt((left + right) / 2, (top + bottom) / 2), part);
    assert.ok(left >= 0 && top >= 0 && right <= 914 && bottom <= 948, part);
  }
  assert.equal(partAt(400, 40), undefined);
  assert.equal(partAt(-60, 300), undefined);
});

// How much line

test('what he says fits the line he is on', () => {
  const asks = (line) => /^May I/.test(line);
  assert.deepEqual(Object.keys(SAYS), ['manual', 'edit', 'auto', 'master']);
  assert.ok(SAYS.manual.every(asks));
  assert.ok(SAYS.edit.some(asks) && SAYS.edit.some((line) => /^Edited/.test(line)));
  // The reviewer is asked, not you
  assert.ok(!SAYS.auto.some(asks) && SAYS.auto.some((line) => /^Reviewer/.test(line)));
  assert.ok(!SAYS.master.some((line) => line.includes('?')));
});

// The dark

test('everybody has a place of their own, inside the picture', () => {
  for (const [W, H, small] of [[360, 145, false], [290, 145, false], [130, 194, true]]) {
    const places = Object.entries(homes(W, H, small));
    assert.equal(places.length, 6);
    for (const [who, [x, y]] of places) {
      assert.ok(x > 9 && x < W - 9 && y > 5 && y < H - 6, `${who} at ${x}, ${y} of ${W} by ${H}`);
      for (const [other, [X, Y]] of places) if (who !== other) assert.ok(Math.hypot(X - x, Y - y) > 20, `${who} and ${other}`);
    }
  }
});

test('the light goes where it is wanted, with the fish behind it, facing it', () => {
  for (const [x, way] of [[300, 1], [20, -1]]) {
    const lure = new Lure(160, 70);
    for (let i = 0; i < 300; i += 1) lure.follow(x, 90, false);
    assert.ok(Math.hypot(lure.x - x, lure.y - 90) < 1);
    assert.equal(lure.way, way);
    assert.ok((lure.x - (lure.fishX + 15)) * way > 0, 'the fish is in front of its own light');
  }
});

test('it hurries after a pointer and drifts after everything else', () => {
  const after = (quick) => {
    const lure = new Lure(0, 0);
    for (let i = 0; i < 5; i += 1) lure.follow(100, 0, quick);
    return lure.x;
  };
  assert.ok(after(true) > 80);
  assert.ok(after(false) < 40);
});

// The bottle

test('a letter is only swapped for the next while it is rolled up', () => {
  assert.equal(voyage(SWAP).open, 0);
  assert.equal(voyage(0).open, 1);
  assert.equal(voyage(1e9).open, 1);
});

test('the bottle goes down empty, comes back up with a letter in it, and ends where it started', () => {
  assert.equal(voyage(0).down, 0);
  assert.equal(voyage(0).full, false);
  assert.ok(voyage(1400).down > 0.8 && !voyage(1400).full);
  assert.ok(voyage(2400).full);
  assert.deepEqual(voyage(1e9), { open: 1, down: 0, full: false, corked: false });
});

// The plug

test('pull the plug and the whole sea goes, and comes back by itself', () => {
  assert.equal(drained(-1), 0);
  assert.equal(drained(0), 0);
  for (const age of [3100, 5000, 6800]) assert.equal(drained(age), 1, String(age));
  assert.equal(drained(9000), 0);
  assert.equal(drained(1e9), 0);
  const out = steps(0, 3000, 50).map(drained);
  const back = steps(6900, 9000, 50).map(drained);
  out.slice(1).forEach((share, i) => assert.ok(share >= out[i]));
  back.slice(1).forEach((share, i) => assert.ok(share <= back[i]));
});

test('somebody asks for it back while it is gone, and says thank you once it is there', () => {
  for (const age of steps(0, 12000, 100)) {
    const said = remark(age);
    if (said === 'Put it back.') assert.equal(drained(age), 1, String(age));
    else if (said === 'Thank you.') assert.ok(age > 9000 && drained(age) === 0, String(age));
    else assert.equal(said, '');
  }
  assert.equal(remark(5000), 'Put it back.');
  assert.equal(remark(10000), 'Thank you.');
});
