import test from 'node:test';
import assert from 'node:assert/strict';
import { country, sky } from '../public/js/dungeon/sky.js';
import { plan } from '../public/js/dungeon/dawn.js';
import { Pix } from '../public/js/pixels.js';

/** The last scene at a window's width, with its meadow where the page puts it. */
function outside(width) {
  const small = width < 760;
  const s = small ? 3 : 4;
  const margin = Math.max(20, Math.min(72, width * 0.05), (width - 1296) / 2);
  // Beside the way out on a wide page, under it on any other
  const wide = width > 1180;
  const left = wide ? margin + 560 + 56 : margin;
  const meadow = wide
    ? { x: left / s, y: 24, w: (width - margin - left) / s, h: 150 }
    : { x: left / s, y: 170, w: (width - margin * 2) / s, h: (small ? 300 : 480) / s };
  const W = Math.ceil(width / s);
  const H = Math.ceil(meadow.y + meadow.h + (wide ? 110 : 330));
  return { W, H, small, at: plan(meadow, small, W, H) };
}
const WIDTHS = [320, 390, 600, 760, 981, 1180, 1181, 1440, 1920, 2560];

test('everybody who came out is in the picture, and nobody stands in another', () => {
  for (const width of WIDTHS) {
    const { W, small, at } = outside(width);
    const { crest, friends, post } = at;
    assert.ok(crest - 18 >= 0, `Crest is cut off at ${width}`);
    assert.ok(friends.length >= 2, `${friends.length} friends at ${width}`);
    for (const { who, x } of friends) assert.ok(x >= 0 && x + 18 <= W, `${who} is cut off at ${width}`);
    const right = friends.filter(({ x }) => x > crest).map(({ x }) => x).sort((a, b) => a - b);
    assert.ok(right[0] >= crest + 24, `a friend stands in Crest at ${width}`);
    assert.ok(post + 3 <= W && right.at(-1) + 9 < post, `the post is in the way at ${width}`);
    // The lower sign hangs at their height on a phone, where the post is short
    if (small) assert.ok(right.at(-1) + 18 <= post - 9, `somebody is behind the sign at ${width}`);
  }
});

test('the rock leaves the sun in sight, and the land has no holes', () => {
  for (const width of [390, 768, 1440, 2560]) {
    const { W, H, at } = outside(width);
    const land = new Pix(W, H);
    country(land, at);
    // Nothing is painted where the sun comes up
    for (const up of [18, 30, 44]) assert.equal(land.at(at.sun, at.horizon - up), 0, `${width}: something ${up} dots over the hills`);
    for (let x = 0; x < W; x += 1) for (const y of [at.ground + 6, H - 1]) assert.ok(land.at(x, y), `a hole at ${x}, ${y}`);
    // ... and it is the brightest part of the sky
    const air = new Pix(W, H);
    sky(air, at);
    const bright = (x, y) => [0, 8, 16].reduce((sum, shift) => sum + ((air.at(x, y) >> shift) & 255), 0);
    assert.ok(bright(at.sun, at.horizon - 3) > 640, 'the sun has no light');
    assert.ok(bright(at.sun, 2) < 400, 'it is not night any more at the top');
    for (let x = 0; x < W; x += 1) assert.ok(air.at(x, at.horizon), 'the sky ends too early');
  }
});
