// The plain that the four pads are on, and what the flames have done to it.
// See docs/distribution/website.md *The page*.
import { DUST } from '../paints.js';
import { grain, rnd } from '../pixels.js';
import { boulder, dust, hills, shadow, skyline, space } from './ground.js';
import { slab } from './rockets.js';

/** Craters of [how far across, how far away, how wide], as `dust` takes them. */
const CRATERS = [[-11.2, 17, 1.7], [10.4, 21, 2], [1.6, 30, 2.2], [-4, 12, 0.6], [4.8, 11.4, 0.55]];
const RIDGE = [[0, 16], [0.14, 7], [0.3, 12], [0.44, 5], [0.6, 10], [0.74, 5], [0.88, 15], [1, 9]];

/** Everything that stands still: `pads` and `card` are boxes in dots, and so are the `words`, which get no stars behind them. */
export function plain(P, { pads, card, words }) {
  const { w: W, h: H } = P;
  const far = pads[0].y - 26;
  space(P, 0, H, { seed: 7, tall: far + 4, clear: words });
  // The horizon of something small is round
  const top = Float32Array.from({ length: W }, (_, x) => far + ((x - W / 2) / (W / 2)) ** 2 * 5);
  hills(P, top, skyline(W, RIDGE, 1.8, 11));
  const taken = pads.map(({ x, y, w, h }) => [x - 8, y - 14, w + 16, h + 22]);
  if (card) taken.push([card.x - 4, card.y - 4, card.w + 8, card.h + 8]);
  dust(P, { top, clear: taken, seed: 21, craters: 170, big: CRATERS });

  for (let i = 0; i < W / 16; i += 1) {
    const [x, y] = [rnd(i, 80) * W, far + 12 + rnd(i, 81) ** 0.7 * (H - far - 18)];
    const near = 0.7 + (y - far) / 90;
    if (taken.some(([left, up, w, h]) => x > left - 10 && x < left + w + 2 && y > up - 2 && y < up + h + 8)) continue;
    boulder(P, x, y, (3 + rnd(i, 82) * 5) * near, (2 + rnd(i, 83) * 3) * near);
  }
  pads.forEach((pad, i) => {
    scorch(P, pad, i);
    slab(P, pad, i === 0);
  });
  if (card) shadow(P, card.x + card.w - 10, card.y + card.h - 1, 60, 3);
}

/** Black rays round a pad. */
function scorch(P, { mid, y, w }, seed) {
  const reach = w * 0.72;
  for (let j = -9; j < 10; j += 1) {
    for (let i = -Math.round(reach); i < reach; i += 1) {
      const ray = 0.62 + 0.38 * Math.abs(Math.sin(Math.atan2(j * 4, i) * 5 + seed));
      const out = Math.hypot(i / reach, j / 9);
      if (out < ray && grain(mid + i, y + j) < (ray - out) * 1.25) P.dot(mid + i, y + j, DUST[6]);
    }
  }
}
