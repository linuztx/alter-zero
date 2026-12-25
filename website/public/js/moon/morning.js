// The morning he comes home to: air again, so there is a sky with colours in it,
// and the sea under that. See docs/distribution/website.md *How it is drawn*.
import { DUST, INK, shades } from '../paints.js';
import { clamp, pickInk, rnd, smooth } from '../pixels.js';
import { skyline, star } from './ground.js';

const SKY = shades('#05050c', '#0a0a1c', '#15112d', '#251a46', '#412959', '#6e3a66', '#a9505e', '#e07a56', '#ffb47c', '#ffdca4');
/** The water, from the horizon to right in front of us. */
export const SEA = shades('#ffcf98', '#b98a80', '#5f7086', '#2a5a78', '#164260', '#0f324c', '#0a253b', '#081c2e');
const PUFF = shades('#fff3e0', '#ffd6b0', '#f0a58c', '#b8707c', '#74496e');
const SUN = shades('#ffffff', '#fff6d0', '#ffe49a');
const GLITTER = shades('#fff0c8', '#ffc98a', '#c98a76');
const ROCK = shades('#cfc6d2', '#a79eb4', '#857c98', '#645c7c', '#48415f', '#312b46', '#201c33');

/**
 * Where the `sun` comes up, as a share of the way across, how big it is and how
 * high its colours climb, and the clouds: [share of the way across, rows over
 * the water, wide, high].
 */
const WIDE = {
  sun: 0.53, size: 17, climb: 1.9,
  clouds: [[0.44, 9, 46, 9], [0.62, 24, 64, 12], [0.9, 12, 58, 12], [0.02, 6, 60, 8], [0.3, 3, 40, 6], [0.76, 38, 40, 7], [0.97, 34, 44, 8]],
};
const NARROW = {
  sun: 0.2, size: 13, climb: 3,
  clouds: [[0.42, 8, 40, 9], [0.7, 30, 46, 10], [-0.1, 24, 30, 7], [0.85, 6, 40, 8]],
};

/** A cloud that lies on the row `y`, with its light on the left. */
function cloud(P, x, y, w, h, seed) {
  const n = Math.ceil(w / 9);
  /** How high it is over each column. */
  const top = new Map();
  for (let k = 0; k <= n; k += 1) {
    const e = k / n;
    const r = (h * 0.42 + rnd(k, seed) * h * 0.5) * Math.sin(Math.PI * clamp(e, 0.12, 0.88));
    const mid = x + e * w;
    for (let i = Math.floor(mid - r * 1.5); i <= mid + r * 1.5; i += 1) {
      const high = Math.sqrt(Math.max(0, 1 - ((i - mid) / (r * 1.5)) ** 2)) * r;
      if (high > (top.get(i) ?? 0)) top.set(i, high);
    }
  }
  for (const [i, high] of top) {
    const slope = (top.get(i + 2) ?? 0) - (top.get(i - 2) ?? 0);
    for (let j = Math.round(y - high); j <= y; j += 1) P.dot(i, j, pickInk(PUFF, clamp(1 + ((j - y + high) / h) * 3.2 - slope * 0.3, 0, 4), i, j));
  }
}

/** The underside of where he comes from, along the top. */
function underside(P) {
  const deep = skyline(P.w, [[0, 8], [0.14, 13], [0.3, 7], [0.52, 10], [0.7, 5], [0.88, 9], [1, 12]], 2.6, 67);
  for (let x = 0; x < P.w; x += 1) {
    const foot = Math.round(deep[x]);
    for (let y = 0; y < foot; y += 1) {
      const v = 1 + y * 0.34 + Math.sin(x * 0.05 + y * 0.3) * 0.6 + rnd(x >> 1, y) - 0.5;
      P.dot(x, y, y === foot - 1 ? INK.K : pickInk(ROCK, v, x, y));
    }
  }
}

/**
 * All of it, with the horizon on the row `level`. Where words go, in the `clear`
 * boxes, there are no stars and no clouds, and the water is calm.
 */
export function morning(P, { level, wide, clear }) {
  const { w: W, h: H } = P;
  const { sun, size, climb, clouds } = wide ? WIDE : NARROW;
  const mid = Math.round(W * sun);
  const inside = (x, y) => clear.some(([left, top, w, h]) => x > left && x < left + w && y > top && y < top + h);

  for (let y = 0; y < level; y += 1) {
    for (let x = 0; x < W; x += 1) {
      const far = Math.hypot((x - mid) * 0.62, y - level);
      P.dot(x, y, pickInk(SKY, 9.4 * (y / level) ** climb + Math.max(0, 1 - far / 74) * 1.4, x, y));
    }
  }
  for (let i = 0; i < (W * level) / 260; i += 1) {
    const [x, y] = [rnd(i, 501) * W, rnd(i, 502) ** 1.6 * level * 0.56];
    if (!inside(x, y)) star(P, x, y, 0.3 + rnd(i, 503) * 0.5, i, level);
  }
  underside(P);

  P.disc(mid, level + 2, size, (x, y) => (y >= level ? P.at(x, y) : pickInk(SUN, (level - y) / 9, x, y)));
  // The clouds are the first to know
  clouds.forEach(([share, up, w, h], i) => {
    const [x, y] = [W * share, level - up];
    const hides = clear.some(([left, top, across, down]) => x + w > left && x < left + across && y > top && y - h < top + down);
    if (!hides) cloud(P, x, y, w, h, i + 3);
  });

  for (let y = level; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) {
      const d = y - level;
      const calm = inside(x, y);
      const path = Math.abs(x - mid + Math.sin(y * 1.7) * 3) < 8 + d * 0.16;
      if (path && !calm && d < 26 && rnd(x >> 2, y) > 0.3 + d * 0.024) {
        P.dot(x, y, pickInk(GLITTER, d / 11, x, y));
        continue;
      }
      const n = smooth(x / (5 + d * 0.22) + d * 3.1, y * 0.9, 81);
      const swell = n > 0.7 ? -1.1 : n < 0.24 ? 0.7 : 0;
      P.dot(x, y, pickInk(SEA, 7.1 * (1 - Math.exp(-(d + 1) / 9.5)) + swell * (calm ? 0.35 : 1), x, y));
    }
  }
}

/** Its craters, as [across, down, radius] in radii of it. */
const CRATERS = [[-0.3, -0.2, 0.26], [0.25, 0.3, 0.32], [0.4, -0.4, 0.2], [-0.4, 0.45, 0.18]];

/** The Moon as it looks from here, `r` dots about `x`, `y`, and on it the other rocket. It is ready. */
export function moonlet(P, x, y, r) {
  P.disc(x, y, r + 1, INK.K);
  P.disc(x, y, r, (i, j) => {
    const [a, b] = [(i - x) / r, (j - y) / r];
    let v = 2.3 + a * 2.6 + a * a + b * b;
    for (const [across, down, wide] of CRATERS) if (Math.hypot(a - across, b - down) < wide) v += 1.5 - (a - across) * 3;
    return pickInk(DUST, clamp(v, 0, 6.5), i, j);
  });
  const foot = y - r;
  P.rect(x - 3, foot - 14, 7, 16, INK.K);
  P.rect(x - 2, foot - 10, 5, 12, INK.S);
  P.rect(x + 1, foot - 10, 2, 12, INK.s);
  P.rect(x - 2, foot - 13, 5, 3, INK.o);
  P.rect(x - 2, foot - 6, 5, 1, INK.K);
  P.rect(x - 2, foot - 4, 5, 2, INK.g);
  P.rect(x - 5, foot - 2, 2, 5, INK.p);
  P.rect(x + 4, foot - 2, 2, 5, INK.P);
}
