import test from 'node:test';
import assert from 'node:assert/strict';
import { plan as entrance, timing } from '../public/js/dungeon/entrance.js';
import { depthOf } from '../public/js/dungeon/bridges.js';
import { GONE } from '../public/js/dungeon/code.js';
import { bays } from '../public/js/dungeon/doors.js';
import { heat } from '../public/js/dungeon/fires.js';
import { LAST, raised } from '../public/js/dungeon/gates.js';
import { SPACE } from '../public/js/dungeon/ladybird.js';
import { RELICS } from '../public/js/dungeon/relics.js';
import { Passage, TUNNELS, Walker } from '../public/js/dungeon/tunnels.js';
import { STONE } from '../public/js/dungeon/stone.js';
import { AGENTS, BENCH } from '../public/js/facts.js';

/** Every width a window is likely to have, from a small phone to a wide screen. */
const WIDTHS = [320, 360, 390, 430, 600, 759, 760, 900, 1180, 1181, 1280, 1366, 1440, 1680, 1920, 2560];
const dotOf = (width) => (width < 760 ? 3 : 4);
/** Where the page's text begins. */
const marginOf = (width) => Math.max(20, Math.min(72, width * 0.05), (width - 1296) / 2);

test('entrance: everybody stands whole inside the picture, at every width', () => {
  for (const width of WIDTHS) {
    const s = dotOf(width);
    const height = width < 760 ? 1480 : width < 1181 ? 1500 : 868;
    const iron = { x: marginOf(width), y: 560, w: Math.min(560, width - 40), h: 160 };
    const at = entrance(width, height, s, iron);
    const [W, H] = [Math.ceil(width / s), Math.ceil(height / s)];
    assert.ok(at.crest.x - 23 >= 0 && at.crest.x + 29 <= W, `Crest is cut off at ${width}`);
    assert.ok(at.crest.y + 2 < H && at.crest.y > at.ground, `Crest floats at ${width}`);
    for (const friend of at.friends) assert.ok(friend.x >= 2 && friend.x + 18 < at.crest.x && friend.y < H, `${friend.who} at ${width}`);
    // The bug ends at the right edge and stands on the ground
    assert.ok(at.bug.x >= 0 && Math.abs(at.bug.x + SPACE.w * at.bug.k - width) < 1, `the bug at ${width}`);
    assert.ok(at.bug.y + 45 * at.bug.k > 0, `its feelers are cut off at ${width}`);
    assert.ok(Math.abs((at.ground + 11) * s - at.bug.y - SPACE.h * at.bug.k) < 1);
    for (const { text, x, y } of at.words) assert.ok(x > 0 && x + text.length * 9.2 < width && y > 20 && y < height - 10, `"${text}" at ${width}`);
    // The words beside the button begin this far above the scene's foot, and up to 1180 pixels they run in under him
    const words = height - (width < 760 ? 144 : 125);
    if (width < 1181) assert.ok((at.crest.y + 2) * s <= words, `Crest stands on the words at ${width}`);
    assert.ok((at.sorry.y + 2) * s <= words, `the semicolon stands on the words at ${width}`);
    assert.ok(at.sorry.x - 7 > at.crest.x + 25 && at.sorry.x + 7 < W, `the semicolon is in his torch, or gone, at ${width}`);
  }
});

test('entrance: the semicolon flies first, then the bug falls apart, then something small walks out', () => {
  const fixed = (age) => timing(true, age);
  assert.deepEqual([fixed(0).shot, fixed(0).fall <= 0, fixed(0).walk], [0, true, undefined]);
  assert.equal(fixed(520).shot, 1);
  assert.ok(fixed(700).fall > 0 && fixed(700).fall < GONE);
  assert.ok(fixed(2100).walk > 0 && fixed(2100).walk < 1);
  assert.deepEqual([fixed(Infinity).fall >= GONE, fixed(Infinity).walk], [true, 1]);
  // Put back, its pieces return to where they were
  assert.ok(timing(false, 0).fall > timing(false, 400).fall);
  assert.equal(timing(false, 900).fall, 0);
});

test('tunnels: every passage leads down, and only the last one up and out', () => {
  assert.equal(TUNNELS.length, 7);
  assert.deepEqual(TUNNELS.map(({ how }) => how === 'up'), [false, false, false, false, false, false, true]);
  for (const { how, look, find, year } of TUNNELS) {
    assert.ok(STONE[look] && RELICS[find] && year, year);
    for (const width of WIDTHS) {
      const s = dotOf(width);
      const [W, H] = [Math.ceil(width / s), Math.ceil((width < 760 ? 222 : 268) / s)];
      const way = new Passage(how, true, W, H);
      const floor = Array.from({ length: W }, (_, q) => way.floorAt(q));
      // Room for him and his flame above, and rock below
      assert.ok(floor.every((y) => y >= 32 && y <= H - 5), `${year} at ${width}`);
      assert.equal(Math.sign(floor.at(-1) - floor[0]), how === 'up' ? -1 : 1);
      for (let q = 1; q < W; q += 1) assert.ok(Math.abs(floor[q] - floor[q - 1]) <= 4, `a jump of ${floor[q] - floor[q - 1]} at ${width}`);
    }
  }
  // They wind back and forth, the older the further down
  assert.deepEqual(TUNNELS.slice(0, 6).map(({ year }) => Number(year)), [2023, 2019, 2014, 2009, 2004, 1998]);
});

test('tunnels: he keeps up with whoever reads, at a walk, and rests when they do', () => {
  const him = new Walker();
  him.follow(0, 0, 0.5, 200);
  let t = 0;
  let last = him.at;
  for (; t < 6000; t += 50) {
    him.follow(1, t, 0.5, 200);
    assert.ok(him.at >= last && him.at - last <= 0.5 * 0.081, `a leap of ${him.at - last}`);
    last = him.at;
  }
  assert.equal(him.at, 1);
  assert.ok(him.resting(t) > 1000 && him.turned === 1);
  const walked = him.walked;
  assert.ok(walked > 190 && walked < 210);
  him.follow(0.5, t + 50, 0.5, 200);
  assert.deepEqual([him.turned, him.resting(t + 50)], [-1, 0]);
  // Somebody who jumps to the middle of the page finds him there already
  const other = new Walker();
  other.follow(0.7, 9000, 0.5, 200);
  assert.deepEqual([other.at, other.walked], [0.7, 0]);
});

/** The box the doors stand in, in dots, for a window of this width. */
const stageOf = (width) => {
  const s = dotOf(width);
  const margin = marginOf(width);
  return { x: margin / s, y: 60, w: (width - 2 * margin) / s, h: (width < 760 ? 636 : 528) / s };
};

test('doors: a door for every agent, in their order, side by side and none cut off', () => {
  for (const width of WIDTHS) {
    const stage = stageOf(width);
    const all = bays(stage, width < 760);
    assert.deepEqual(all.map(({ agent }) => agent), AGENTS.map((_, i) => i));
    all.forEach(({ mid, top, floor, half, tall }, i) => {
      assert.ok(mid - half - 7 >= stage.x - 1 && mid + half + 7 <= stage.x + stage.w + 1, `door ${i} at ${width}`);
      assert.ok(floor - tall - 7 >= top && floor + 35 <= stage.y + stage.h + 1, `door ${i} is too tall at ${width}`);
      const next = all[i + 1];
      // with a pillar's width between them
      if (next?.floor === floor) assert.ok(next.mid - next.half - (mid + half) >= 12, `doors ${i} and ${i + 1} touch at ${width}`);
    });
  }
});

test('doors: a door is up at the very moment its agent is ready, and the last one is the slowest', () => {
  for (const value of BENCH.startup.values) {
    assert.equal(raised(value * 0.5, value), 0.5);
    assert.ok(raised(value - 1, value) < 1);
    assert.equal(raised(value, value), 1);
    assert.ok(value < LAST);
  }
  assert.equal(raised(-1, 19), 0);
});

test('doors: a fire burns as high as the agent needs, on one scale for all four', () => {
  for (const metric of ['idle', 'editing']) {
    const { values } = BENCH[metric];
    const highs = values.map((value) => heat(metric, value, 64));
    assert.equal(Math.max(...highs), 58);
    highs.forEach((high, i) => assert.ok(Math.abs(high / 58 - values[i] / Math.max(...values)) < 1e-9, `${AGENTS[i]} ${metric}`));
  }
  assert.equal(heat('idle', BENCH.idle.values[0], 64), 0);
});

test('doors: a bridge hangs as deep as its agent is heavy, and nobody gets their feet burned', () => {
  const { values } = BENCH.memory;
  for (const small of [true, false]) {
    const depths = values.map((value) => depthOf(value, small));
    depths.forEach((depth, i) => assert.ok(Math.abs(depth / depths[0] - values[i] / values[0]) < 1e-9));
  }
  for (const width of WIDTHS) {
    for (const bay of bays(stageOf(width), width < 760)) {
      const feet = bay.top + (width < 760 ? 32 : 37) + depthOf(values[bay.agent], width < 760);
      assert.ok(feet < bay.floor - 12, `${AGENTS[bay.agent]} stands in the lava at ${width}`);
    }
  }
});
