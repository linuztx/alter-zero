import test from 'node:test';
import assert from 'node:assert/strict';
import { bayOf, footing, makeRoom, plan } from '../public/js/moon/yard.js';
import { rampAt } from '../public/js/moon/bay.js';

/** The yard as the page lays it out in windows of so many pixels: across, down and dots of how many pixels, with its panel and its sign. */
const YARDS = [
  [320, 107, 172, 3, [4, -109, 99, 106], [7, 135, 93, 31]],
  [360, 120, 172, 3, [4, -109, 112, 106], [7, 143, 107, 23]],
  [390, 130, 172, 3, [4, -101, 122, 98], [7, 143, 117, 23]],
  [480, 160, 172, 3, [5, -87, 149, 83], [7, 146, 147, 20]],
  [600, 200, 172, 3, [7, -64, 185, 61], [7, 146, 187, 20]],
  [700, 234, 172, 3, [9, -57, 199, 53], [7, 146, 220, 20]],
  [768, 192, 150, 4, [10, -48, 153, 42], [10, 122, 113, 20]],
  [900, 225, 150, 4, [11, -48, 153, 42], [11, 122, 113, 20]],
  [1024, 256, 150, 4, [13, -48, 153, 42], [13, 122, 113, 20]],
  [1180, 295, 150, 4, [15, -48, 153, 42], [15, 122, 113, 20]],
  [1181, 296, 220, 4, [15, 110, 153, 42], [15, 192, 113, 20]],
  [1240, 310, 220, 4, [16, 110, 153, 42], [16, 192, 113, 20]],
  [1440, 360, 220, 4, [18, 118, 153, 42], [18, 192, 113, 20]],
  [1920, 480, 220, 4, [78, 118, 153, 42], [78, 192, 113, 20]],
  [2560, 640, 220, 4, [158, 118, 153, 42], [158, 192, 113, 20]],
].map(([window, W, H, s, ...boxes]) => {
  const [panel, sign] = boxes.map(([x, y, w, h]) => ({ x, y, w, h }));
  return { window, W, H, s, panel, sign };
});
const named = (yard, run) => {
  try {
    run(yard);
  } catch (error) {
    error.message = `in a window of ${yard.window}: ${error.message}`;
    throw error;
  }
};

test('everybody is on the ground and in the picture, in every window', () => {
  for (const yard of YARDS) {
    named(yard, ({ W, H }) => {
      const at = plan(yard);
      const spots = [at.crest, at.flag, at.rock, at.tin, ...at.pals];
      for (const { x, y } of spots) assert.ok(x > 10 && x < W && y > at.horizon && y < H, `${x}, ${y} in ${W} by ${H}`);
      assert.ok(at.pals.length >= 1);
      assert.ok(at.rocket.x + at.rocket.w / 2 < W, 'and more than half of the rocket is');
    });
  }
});

test('nobody stands in anybody else', () => {
  for (const yard of YARDS) {
    named(yard, () => {
      const { crest, pals } = plan(yard);
      pals.forEach((a, i) => {
        assert.ok(Math.abs(a.x - crest.x) >= 34 || Math.abs(a.y - crest.y) > 24, `${a.who} and Crest`);
        for (const b of pals.slice(i + 1)) assert.ok(Math.abs(a.x - b.x) >= 20 || Math.abs(a.y - b.y) >= 16, `${a.who} and ${b.who}`);
      });
    });
  }
});

test('nothing stands in front of him', () => {
  for (const yard of YARDS) {
    named(yard, () => {
      const { crest, flag } = plan(yard);
      // The flag hangs from its pole to the right, no lower than his ears, and his bubble is round
      assert.ok(crest.x - 20 >= flag.x + 29 || crest.x + 20 < flag.x || crest.y > flag.y || crest.y - 30 > flag.y - 21, `${crest.x}, ${crest.y} behind the flag at ${flag.x}, ${flag.y}`);
    });
  }
});

test('he stands where he was sent, or as near to it as there is room', () => {
  for (const yard of YARDS) {
    named(yard, ({ W, H, panel, sign }) => {
      const at = plan(yard);
      const bay = bayOf(at);
      const free = footing(yard, at, at.crest.x, at.crest.y);
      assert.ok(Math.hypot(free.x - at.crest.x, free.y - at.crest.y) <= 4, 'he may stay where he is');
      for (const [x, y] of [[0, 0], [W, H], [W / 2, H], [at.rock.x, at.rock.y], [bay.foot[0], bay.foot[1]], [20, H - 30]]) {
        const to = footing(yard, at, x, y);
        assert.ok(to.x >= 24 && to.x <= W - 20 && to.y > at.horizon && to.y < H, `${to.x}, ${to.y}`);
        assert.ok(Math.abs(to.x - at.rock.x) >= 34 || to.y <= at.rock.y - 14 || to.y > at.rock.y, 'not on the rock');
        assert.ok(to.x + 24 <= bay.top[0] - 11 || to.y - 33 >= rampAt(bay, to.x + 24), 'not on the ramp');
        for (const box of [panel, sign]) {
          assert.ok(to.x + 22 <= box.x || to.x - 22 >= box.x + box.w || to.y <= box.y - 6 || to.y - 30 >= box.y + box.h, 'not behind the words');
        }
      }
    });
  }
});

test('whoever is where he is going makes room, and goes home again when he has left', () => {
  for (const yard of YARDS) {
    named(yard, () => {
      const at = plan(yard);
      for (const pal of at.pals) {
        const to = footing(yard, at, pal.x, pal.y);
        const posts = makeRoom(yard, at, to);
        assert.equal(posts.length, at.pals.length);
        const near = posts.filter(({ x, y }) => Math.abs(x - to.x) < 38 && y > to.y - 30 && y < to.y + 17);
        // At its narrowest the wide layout has places where only three of the four have room
        assert.ok(near.length <= (yard.window === 1181 ? 1 : 0), `${pal.who}: ${JSON.stringify(near)} beside ${to.x}, ${to.y}`);
      }
      assert.deepEqual(makeRoom(yard, at, at.crest), at.pals.map(({ x, y }) => ({ x, y })));
    });
  }
});
