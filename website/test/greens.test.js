// Five vegetables made of code (public/js/ramen/greens.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { GREENS, cuts, grow, letters } from '../public/js/ramen/greens.js';

/** How big one is on the counter, in dots, and how big a dot is: wide windows, narrower ones, and the narrow ones where they lie longer. */
const SIZES = [[45, 20, 4], [45, 20, 3], [67, 19, 4], [67, 19, 3], [59, 19, 3], [46, 19, 3]];

test('seven places in five folders read a date, and none of them is in the docs', () => {
  assert.deepEqual(GREENS.map(({ folder }) => folder), ['src/', 'tests/', 'web/', 'jobs/', 'docs/']);
  assert.deepEqual(GREENS.map(({ hits }) => hits.length), [2, 2, 2, 1, 0]);
  for (const { folder, code, hits } of GREENS) {
    for (const [, , call] of hits) assert.match(call, /^(strptime\(|parse\(|new Date\(|Date\.parse\(|date -d)$/);
    // Nothing else in there could pass for an eighth
    assert.doesNotMatch(code, /strptime|parse\(|new Date|date -d/, folder);
  }
});

test('each of them has a shape of its own, whole, with a dark line round it', () => {
  for (const [W, H, s] of SIZES) {
    const grown = GREENS.map((_, i) => grow(i, W, H));
    grown.forEach(({ sheet, long, inside }, i) => {
      const where = `${GREENS[i].folder} at ${W} by ${s}`;
      assert.deepEqual([sheet.w, sheet.h], [W, H]);
      assert.ok(long < W && long > W * 0.6, where);
      let body = 0;
      for (let y = 0; y < H; y += 1) {
        for (let x = 0; x < W; x += 1) if (inside(x, y)) { body += 1; assert.ok(sheet.at(x, y), where); }
      }
      assert.ok(body > W * H * 0.3, `${where} is thin: ${body}`);
      grown.slice(i + 1).forEach((other) => assert.ok(sheet.d.filter((dot, n) => dot !== other.sheet.d[n]).length > 200, where));
    });
  }
});

test('its code is written on it, with the calls that read a date all there to be found', () => {
  for (const [W, H, s] of SIZES) {
    GREENS.forEach(({ folder, hits }, i) => {
      const { inside, long } = grow(i, W, H);
      const all = letters(i, { inside, long, h: H * s, s });
      assert.ok(all.length > 20, `${folder}: ${all.length} letters`);
      const found = all.filter(({ hit }) => hit !== undefined);
      hits.forEach(([, , call], n) => {
        const word = found.filter(({ hit }) => hit === n);
        assert.equal(word.map(({ c }) => c).join(''), call, `${folder} at ${W} by ${s}`);
        assert.equal(new Set(word.map(({ y }) => y)).size, 1);
        for (const { x } of word) assert.ok(x > 0 && x < long * s + 8, `${call} runs off at ${W} by ${s}`);
      });
      assert.equal(found.length, hits.reduce((sum, [, , call]) => sum + call.length, 0));
    });
  }
});

test('a knife goes through it from end to end, and never through what was looked for', () => {
  for (const [W, H, s] of SIZES) {
    GREENS.forEach(({ folder }, i) => {
      const { inside, long } = grow(i, W, H);
      const at = cuts(i, { long, w: W * s, h: H * s, s });
      assert.deepEqual([at[0], at.at(-1)], [0, W * s]);
      at.slice(1).forEach((x, n) => assert.ok(x > at[n] && x % s === 0, `${folder}: ${at}`));
      assert.ok(at.length >= 4, `${folder} is cut into ${at.length - 1}`);
      const words = letters(i, { inside, long, h: H * s, s }).filter(({ hit }) => hit !== undefined);
      for (const x of at.slice(1, -1)) {
        for (const n of new Set(words.map(({ hit }) => hit))) {
          const xs = words.filter(({ hit }) => hit === n).map((letter) => letter.x);
          assert.ok(x <= Math.min(...xs) - 1 || x >= Math.max(...xs) + 1, `${folder} is cut through a word at ${W} by ${s}`);
        }
      }
    });
  }
});
