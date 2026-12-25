// What the sea does when something falls into it, and when nothing does. See
// docs/distribution/website.md *How it is drawn*.
import { INK } from '../paints.js';
import { rnd } from '../pixels.js';
import { SEA } from './morning.js';

/**
 * Drops, `age` ms after something as big as `size` hit the water at `x`, `y`: 1 is
 * his capsule. They fly for half a second or more, highest in the middle.
 */
export function spray(P, x, y, age, size, seed) {
  const lasts = size < 1 ? 600 : 700;
  for (let i = 0; i < 64 * size; i += 1) {
    const q = age / (lasts + rnd(i, seed + 1) * lasts);
    if (q > 1) continue;
    const side = (rnd(i, seed + 2) - 0.5) * 2;
    const up = (30 + rnd(i, seed + 3) * 34) * size * 4 * q * (1 - q) * (1.1 - Math.abs(side) * 0.5);
    const drop = q < 0.5 ? 2 : 1;
    P.rect(x + side * (26 + 34 * q) * size, y - up, drop, drop, i % 3 ? INK.w : SEA[2]);
  }
}

/** The rings that go out from it for as long as it lies there, up to `far` dots further than it is wide. */
export function rings(P, x, y, age, far) {
  for (let n = 0; n < 3; n += 1) {
    const q = (age / 2600 + n / 3) % 1;
    const r = 28 + q * far;
    for (let a = 0.1; a < 3.1; a += 0.05) {
      if (rnd(Math.round(a * 20), n) > q) P.dot(x + Math.cos(a) * r, y + Math.sin(a) * r * 0.12, SEA[q < 0.4 ? 1 : 2]);
    }
  }
}

/** Glints on the water under the row `level`, `many` of them, each for a moment, and none on the `words`. */
export function glints(P, level, t, many, words) {
  for (let i = 0; i < many; i += 1) {
    const at = t / 1300 + rnd(i, 7) * 9;
    const n = Math.floor(at);
    if (at - n >= 0.6) continue;
    const x = rnd(i, n) * P.w;
    const d = 4 + rnd(i, n + 5) ** 1.5 * (P.h - level - 8);
    const y = level + d;
    const hidden = words.some((box) => x > box.x - 4 && x < box.x + box.w + 2 && y > box.y - 2 && y < box.y + box.h + 2);
    if (!hidden) P.rect(x, y, 2 + d * 0.05, 1, SEA[d < 24 ? 2 : 3]);
  }
}
