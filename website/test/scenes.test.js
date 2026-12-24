import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { luminance, surrounds } from '../testkit/crest.js';
import { AGENTS, BENCH } from '../public/js/facts.js';
import { CREST } from '../public/js/mascots.js';
import { INK } from '../public/js/paints.js';
import { Pix } from '../public/js/pixels.js';
import { packedBy, squashedBy } from '../public/js/camp/bag.js';
import { cutCliff } from '../public/js/camp/cliff.js';
import { LINE, gap, lineUp } from '../public/js/camp/crew.js';
import { CALM_AGAIN, TRAIN, blown, bundlesOf, caravan, windAt } from '../public/js/camp/mules.js';
import { FIRES, verdict } from '../public/js/camp/fire.js';
import { Blaze } from '../public/js/camp/blaze.js';
import { SHOTS } from '../public/js/camp/shots.js';
import { TAKES } from '../public/js/camp/photo.js';
import { TABS, figure, pitched, snores, toScale } from '../public/js/camp/pitches.js';
import { planks } from '../public/js/camp/signs.js';
import { GASES, cupNote, howAwake } from '../public/js/camp/stove.js';
import { THING, THINGS } from '../public/js/camp/things.js';
import { HEADROOM, hiker, pathOn } from '../public/js/camp/trail.js';
import { bundle, flames, hankie, lantern, logs, mule, raccoon, ring, tent, CLOTH } from '../public/js/camp/props.js';

// What the scenes' own rules are, apart from how they look.
browser('<html><body></body></html>');

test('the mules carry a bundle for every 12.3 MiB, so a visitor can count them', () => {
  const loads = [];
  for (const { x, load } of TRAIN.mules) {
    const agent = TRAIN.flags.filter((flag) => flag.x + 4 >= x).length;
    loads[agent] = (loads[agent] || 0) + load;
    assert.ok(load >= 1 && load <= 6);
  }
  assert.deepEqual(loads.slice(1), [24, 16, 36]);
  for (const agent of [1, 2, 3]) {
    assert.equal(loads[agent], bundlesOf(agent));
    assert.ok(Math.abs(loads[agent] * BENCH.memory.values[0] - BENCH.memory.values[agent]) <= BENCH.memory.values[0] / 2);
  }
  assert.equal(bundlesOf(0), 1);
});

test('the wind rises, blows and dies down', () => {
  assert.deepEqual([windAt(-5), windAt(0), windAt(300), windAt(2000), windAt(3600), windAt(Infinity)], [0, 0, 1, 1, 0, 0]);
  assert.ok(windAt(150) > 0 && windAt(150) < 1 && windAt(3000) > 0 && windAt(3000) < 1);
});

test('the wind takes every bundle off its mule, and every one is brought back', () => {
  for (let id = 0; id < 120; id += 1) {
    const at = (age) => blown(age, id, 50, 40, 60);
    assert.deepEqual([at(0), at(CALM_AGAIN), at(Infinity)], [[50, 40], [50, 40], [50, 40]]);
    assert.ok(at(2300)[0] > 65, `bundle ${id} never left`);
    // No jump at the end, and none falls through the road
    const [x, y] = at(CALM_AGAIN - 1);
    assert.ok(Math.hypot(x - 50, y - 40) < 1, `bundle ${id} was still ${Math.hypot(x - 50, y - 40)} dots away`);
    for (let age = 0; age < CALM_AGAIN; age += 50) assert.ok(at(age)[1] <= 60, `bundle ${id} fell through the road`);
  }
});

test('the road goes round: an agent leaves on the right, comes in on the left, and one is always there to be read', () => {
  const flags = (W, walked) => new Map(caravan(new Pix(W, 230), { road: 180, walked, t: 0, age: Infinity, wind: 0 }));
  for (const W of [130, 360, 640]) {
    let before = flags(W, 0);
    for (let walked = 1; walked < 2 * (TRAIN.long + W); walked += 1) {
      const now = flags(W, walked);
      if (W > 200) assert.ok(now.size >= 1, `nobody is named after ${walked} dots`);
      for (const [label, x] of now) assert.ok(before.has(label) ? Math.abs(x - before.get(label)) < 1.01 : x < -28, `${label} popped up at ${x} of ${W}`);
      for (const [label, x] of before) assert.ok(now.has(label) || x > W, `${label} was gone at ${x} of ${W}`);
      before = now;
    }
  }
});

test('the cliff is cut where the words are, has grass on every top, and keeps a place for the last full stop', () => {
  const words = [{ text: 'Pack', x: 10, y: 20, h: 48 }, { text: 'light.', x: 100, y: 20, h: 48 }];
  const { P, base, stop, tops } = cutCliff(220, 90, words, 40);
  const line = 20 + 40 * 0.9;
  assert.equal(base, Math.round(line));
  // Six letters of twenty dots, and the campfire in the middle of the seventh place
  assert.deepEqual(stop, [100 + 5 * 20 + 10, Math.round(line)]);
  assert.deepEqual([...new Set(tops.map(([, y]) => y))], [Math.round(line - 28)]);
  assert.equal(tops.length, 80 + 100);
  for (const [x, y] of tops) assert.equal(P.at(x, y), INK.G);
  assert.equal(P.at(10 - 1, 40), INK.K);
  assert.equal(P.at(5, 40), 0);
});

test('a tent is up when its agent is ready, and not a moment before', () => {
  assert.equal(pitched(1), 1);
  for (let share = 0; share < 1; share += 0.01) assert.ok(pitched(share) > 0 && pitched(share) < 0.95);
  // It slips once, just when it looked as if it would stand
  assert.ok(pitched(0.61) > 0.7 && pitched(0.71) < 0.3);
});

test('on every tab the four are drawn to one scale, and the worst of them fills the room there is', () => {
  for (const metric of Object.keys(TABS)) {
    const { values } = BENCH[metric];
    values.forEach((value, agent) => {
      const high = toScale(metric, agent, 100);
      assert.ok(Math.abs(high / 100 - value / Math.max(...values)) < 1e-9);
      assert.match(TABS[metric].seen(metric), new RegExp(`${AGENTS[agent]} (in )?${figure(metric, agent).replace('.', '[.]')}[,.]`));
    });
  }
  assert.deepEqual([figure('startup', 0), figure('idle', 0), figure('memory', 0), figure('editing', 0)], ['19 ms', '0.000%', '12.30 MiB', '0.417%']);
});

test('at night whoever does nothing makes no sound, and the busiest snores the highest', () => {
  assert.deepEqual(snores(toScale('idle', 0, 60)), []);
  const top = [1, 2, 3].map((agent) => {
    const zs = snores(toScale('idle', agent, 60));
    assert.ok(zs.length >= 1, `${AGENTS[agent]} makes no sound`);
    return Math.max(...zs.map(({ up, size }) => up + size));
  });
  assert.ok(top[0] < top[1] && top[1] < top[2]);
  assert.ok(top[2] <= 63);
});

test('everything he packed is a picture of its own, whole on its sheet', () => {
  const [w, h] = THING;
  const seen = new Set();
  for (const [name, paint] of Object.entries(THINGS)) {
    const P = new Pix(w, h);
    paint(P);
    seen.add(P.d.join());
    assert.ok(P.d.filter(Boolean).length > 20, name);
    // Nothing runs off the sheet: whatever touches its edge ends in an outline
    for (let x = 0; x < w; x += 1) for (const y of [0, h - 1]) assert.ok([0, INK.K, INK.t, INK.T].includes(P.at(x, y)), `${name} is cut off at ${x}, ${y}`);
  }
  assert.equal(seen.size, 14);
});

test('until the visitor comes, a board as solid as everybody else stands in for them', () => {
  for (const small of [false, true]) {
    const lined = (came) => {
      const P = new Pix(small ? LINE.narrow : LINE.wide, LINE.high);
      lineUp(P, { small, came, still: true });
      return P;
    };
    /** The inks in the middle of the gap, from light to dark. Clear is 0, the darkest. */
    const inks = (P) => {
      const found = new Set();
      for (let y = LINE.high - 34; y < LINE.high - 24; y += 1) for (let x = gap(small) - 11; x < gap(small) + 11; x += 1) found.add(P.at(x, y));
      return [...found].sort((a, b) => luminance(b) - luminance(a));
    };
    const [board, word, ...rest] = inks(lined());
    assert.ok(word && !rest.length, 'a board and the word on it, and nothing showing through');
    assert.ok((luminance(board) + 0.05) / (luminance(word) + 0.05) > 7, 'the word can be read');

    // Whoever comes lands right in front of it
    assert.ok(lined(100).d.includes(board));
    assert.ok(!inks(lined(600)).includes(board));
  }
});

test('things go into the bag one after another, all of them do, and they come out the other way round', () => {
  const ends = 2600;
  for (let turn = 0; turn < 14; turn += 1) {
    assert.equal(packedBy(0, turn, true), 0);
    assert.equal(packedBy(ends, turn, true), 1);
    assert.equal(packedBy(0, turn, false), 1);
    assert.equal(packedBy(ends, turn, false), 0);
    if (turn) assert.ok(packedBy(700, turn, true) <= packedBy(700, turn - 1, true));
  }
  // Long before and long after, nothing is in the air
  assert.deepEqual([packedBy(Infinity, 13, true), packedBy(Infinity, 13, false)], [1, 0]);
  assert.equal(squashedBy(0), 0);
  assert.ok(squashedBy(450) > 2);
  assert.equal(squashedBy(Infinity), 0);
});

test('the fire is as big as he is trusted, and burns as fast', () => {
  assert.deepEqual(Object.keys(FIRES), ['manual', 'edit', 'auto', 'master']);
  const sizes = Object.values(FIRES);
  assert.equal(sizes[0].high, 0);
  for (const key of ['high', 'wide', 'burn']) for (let i = 1; i < 4; i += 1) assert.ok(sizes[i][key] > sizes[i - 1][key]);
});

test('a marshmallow goes from cold to golden to charcoal, and in Manual it stays raw', () => {
  const said = [0, 0.4, 0.7, 1, 1.5].map((heat) => verdict(heat, 'auto'));
  assert.equal(new Set(said).size, 5);
  assert.match(verdict(0.7, 'auto'), /^Golden/);
  assert.match(verdict(5, 'edit'), /^Charcoal/);
  // Nobody has the patience to get one done over nothing
  assert.match(verdict(FIRES.manual.burn * 20, 'manual'), /^Raw/);
  // There is time to be right in the ordinary mode, and hardly any in the last
  assert.ok((0.9 - 0.58) / FIRES.auto.burn > 1.5);
  assert.ok((0.9 - 0.58) / FIRES.master.burn < 0.5);
});

test('heat rises through the letters as high as the fire is tall, and no fire is dark', () => {
  const top = (tall, wide) => {
    const blaze = new Blaze();
    for (let k = 0; k < 90; k += 1) blaze.step(k * 55, wide, tall);
    return blaze.height;
  };
  const [edit, auto, master] = ['edit', 'auto', 'master'].map((mode) => top(FIRES[mode].high * 4, FIRES[mode].wide * 4));
  assert.equal(top(0, 0), 0);
  assert.ok(edit > 0 && edit < auto && auto < master, `${edit}, ${auto}, ${master} rows`);
});

test('the trail camera took four different pictures, in the order of the night', () => {
  assert.deepEqual(Object.keys(SHOTS), ['up', 'tests', 'thief', 'report']);
  const times = Object.values(SHOTS).map(({ time }) => time);
  assert.deepEqual(times, times.toSorted());
  const pictures = Object.values(SHOTS).map(({ paint }) => {
    const P = new Pix(176, 96);
    paint(P);
    assert.equal(P.d.filter(Boolean).length, 176 * 96, 'a corner of the picture was left out');
    return P.d.join();
  });
  assert.equal(new Set(pictures).size, 4);
});

test('every cup wakes him a little more, until somebody takes the pot away', () => {
  const faces = Array.from({ length: 10 }, (_, cups) => howAwake(cups));
  assert.equal(faces[0], CREST.asleep);
  assert.equal(faces[1], CREST.left);
  assert.equal(faces[3], CREST.wide);
  assert.equal(faces[9], CREST.flare);
  const said = Array.from({ length: 10 }, (_, cups) => cupNote(cups));
  assert.equal(new Set(said).size, 7);
  assert.equal(said[9], said[6]);
});

test('a model of your own burns as wood, and everything else comes in a can', () => {
  const wood = Object.entries(GASES).filter(([, { can }]) => !can).map(([gas]) => gas);
  assert.deepEqual(wood, ['ollama', 'studio']);
  for (const { how } of Object.values(GASES)) assert.match(how, /\.$/);
});

test('something goes wrong in every picture but the last, and each has its own words', () => {
  assert.equal(TAKES.length, 5);
  assert.equal(new Set(TAKES.map(({ note }) => note)).size, 5);
  assert.deepEqual(TAKES.at(-1), { note: 'That one goes on the fridge.', cheer: true });
});

test('a sign fills its canvas with planks and leaves only its posts below them', () => {
  const P = new Pix(160, 50);
  planks(P, 10, [1, 2, 3], 2);
  const across = (y) => Array.from({ length: P.w }, (_, x) => P.at(x, y)).filter(Boolean).length;
  assert.ok(across(20) >= 156);
  assert.ok(across(39) >= 156);
  assert.equal(across(41), 14);
});

test('on any page he is whole all the way along every path, his pack too', () => {
  for (const dot of [3, 4]) {
    for (const width of dot === 3 ? [320, 390, 759] : [760, 1024, 1440, 2560]) {
      const [W, H, top] = [Math.ceil(width / dot), Math.ceil(188 / dot), HEADROOM / dot];
      for (let n = 1; n <= 6; n += 1) {
        const path = pathOn(n, W, H);
        for (let x = 0; x < W; x += 1) {
          const feet = Math.round(top + path(x));
          // His mat is the highest thing he carries: 25 dots over his feet, and one more when he steps
          assert.ok(feet - 26 >= 0, `${width} wide, stretch ${n}: ${26 - feet} dots of him are cut off at ${x}`);
          assert.ok(path(x) < H * 0.75, 'the path runs into the trees');
        }
      }
    }
  }
});

test('whoever stands on the grass leaves no hole in it', () => {
  const all = {
    'a mule on its way': (P) => mule(P, 40, 70, 0.3, { t: 300 }),
    'a mule that blinks': (P) => mule(P, 40, 70, undefined, { blink: true }),
    'a mule that drops an ear': (P) => mule(P, 40, 70, undefined, { ear: true }),
    'the raccoon': (P) => raccoon(P, 40, 40, { food: true }),
    'his head': (P) => raccoon(P, 40, 40, { head: true, shut: true, flipped: true }),
    'a tent': (P) => tent(P, { x: 50, base: 70, half: 18, high: 29, deep: 24, cloth: CLOTH.orange, up: 0.6, sway: 2, lit: true }),
    'a lantern': (P) => lantern(P, 40, 40, true, 500),
    'a fire': (P) => { ring(P, 50, 70, 13); logs(P, 50, 70, 10); flames(P, 50, 68, 8, 24, 500, 1); },
    'a load': (P) => { bundle(P, 40, 40, 3); hankie(P, 60, 40); },
    'Crest, walking': (P) => hiker(P, 40, 70, { facing: 1, walked: 7, dark: true }),
    'Crest, asleep': (P) => hiker(P, 40, 70, { facing: -1, rested: 9000, t: 3000 }),
  };
  for (const [who, draw] of Object.entries(all)) {
    const P = new Pix(120, 90);
    P.rect(0, 0, P.w, P.h, INK.g);
    draw(P);
    assert.ok(P.d.some((c) => c !== INK.g), `${who} was not drawn`);
    assert.ok(P.d.every(Boolean), `${who} left a hole`);
  }
});

test('he stands out on the path by day and by night, whatever he is doing', () => {
  for (const dark of [false, true]) {
    for (const facing of [1, -1]) {
      for (const [walked, rested] of [[0, 0], [7, 0], [30, 500], [30, 2000], [30, 9000]]) {
        const P = new Pix(90, 60);
        P.rect(0, 0, 90, 60, INK.U);
        hiker(P, 30, 50, { facing, walked, rested, t: 800, dark });
        const share = surrounds({ data: new Uint8ClampedArray(P.d.buffer), width: P.w, height: P.h });
        assert.ok(share > 0.85, `${share} of what is round him is dark`);
      }
    }
  }
});
