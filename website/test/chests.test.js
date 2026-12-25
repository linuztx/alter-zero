import test from 'node:test';
import assert from 'node:assert/strict';
import { CHEST, chest } from '../public/js/dungeon/chests.js';
import { CHESTS, LOOT } from '../public/js/dungeon/loot.js';
import { CHESTS as COUNT } from '../public/js/dungeon/run.js';
import { ledges, rise } from '../public/js/dungeon/vault.js';
import { INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';

const drawn = (what, lid, { t = 0, still = true, peek = false } = {}) => {
  const P = new Pix(80, 80);
  chest(P, 40, 60, what, lid, t, { still, peek });
  return P;
};

test('there are fourteen chests: twelve with something in them, a cat, and one that bites', () => {
  assert.equal(CHESTS.length, COUNT);
  assert.equal(CHESTS.filter((what) => !['cat', 'mimic'].includes(what)).length, 12);
  for (const what of CHESTS) {
    const { name, art, wood } = LOOT[what];
    assert.ok(name && wood.length === 3, what);
    if (!art) continue;
    // A picture is a block of inks we have, small enough to float over a chest
    assert.ok(art.every((row) => row.length === art[0].length && row.length <= 14) && art.length <= 14, what);
    assert.ok([...art.join('')].every((letter) => letter === '.' || INK[letter]), what);
  }
});

test('a chest is drawn whole on its ledge, and nobody could take an open one for a shut one', () => {
  for (const what of CHESTS) {
    const [shut, open] = [drawn(what, 0), drawn(what, 1)];
    for (const P of [shut, open]) {
      const on = [...P.d.keys()].filter((i) => P.d[i]).map((i) => [i % P.w, Math.floor(i / P.w)]);
      const left = Math.min(...on.map(([x]) => x));
      const right = Math.max(...on.map(([x]) => x));
      const top = Math.min(...on.map(([, y]) => y));
      assert.ok(left >= 40 - CHEST.w && right <= 40 + CHEST.w && top >= 60 - CHEST.h, `${what}: ${[left, right, top]}`);
    }
    const differ = shut.d.filter((dot, i) => dot !== open.d[i]).length;
    assert.ok(differ > 200, `${what}: ${differ} dots differ`);
  }
});

test('two of the shut ones give themselves away to whoever watches', () => {
  for (const what of ['mimic', 'cat']) assert.notDeepEqual(drawn(what, 0, { peek: true }).d, drawn(what, 0).d, what);
});

test('the one that bites has its tongue out', () => {
  assert.ok(drawn('mimic', 1).d.includes(INK.H));
  assert.ok(!drawn('mimic', 0).d.includes(INK.H));
});

test('each row of chests stands on a ledge of its own, as long as the row', () => {
  const places = [[30, 50], [90, 50], [150, 50], [30, 120], [90, 120]].map(([x, y]) => ({ x, y }));
  assert.deepEqual(ledges(places), [{ y: 50, left: 6, right: 174 }, { y: 120, left: 6, right: 174 }]);
  assert.deepEqual(ledges([]), []);
});

test('nothing that is out of its chest reaches the name of the chest above it', () => {
  // How far down in its box a chest stands, in dots of so many pixels, and how far over the box the name above ends
  for (const [small, down, dot, over] of [[true, 34, 3, 13], [false, 38, 4, 32]]) {
    for (const what of CHESTS.filter((one) => one !== 'mimic')) {
      const P = new Pix(60, 90);
      rise(P, what, 30, 80, 1, { small });
      const top = Math.floor([...P.d.keys()].find((i) => P.d[i]) / 60);
      // It bobs up and down by a dot
      if (what !== 'cat') assert.ok(80 - top + 1 <= down + over / dot, `${what} is ${80 - top} dots high`);
    }
  }
});
