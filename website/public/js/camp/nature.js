// What grows round the camp, and what it stands on.
// See docs/distribution/website.md *How it is drawn*.
import { INK, ramp } from '../paints.js';
import { Pix, clamp, grain, ink, lerp, pickInk, rnd } from '../pixels.js';

/** Firs by the light they stand in. */
export const FIR = { day: ramp('gghiijJ'), mid: ramp('hiijJJq'), dusk: ramp('ijJJqqQ'), night: ramp('JJqqQQQ') };

/** A fir `h` dots tall with its foot at `x`, `base`: lit from the left, its tiers ragged. */
export function fir(P, x, base, h, shades, seed) {
  const tier = Math.max(5, Math.round(h / (h > 40 ? 7 : 5)));
  const reach = h * 0.24 + 2;
  const trunk = Math.max(2, Math.round(h * 0.07));
  P.rect(x - (trunk >> 1), base - Math.round(h * 0.12), trunk, Math.round(h * 0.12) + 1, shades.at(-1));
  for (let y = 0; y < h * 0.92; y += 1) {
    const inTier = (y % tier) / tier;
    const half = Math.max(0.5, reach * ((y / h) * 0.72 + 0.06) * (0.45 + inTier * 0.75) + (rnd(y, seed) - 0.5) * 1.6);
    const left = Math.round(half + rnd(seed, y * 3) * 0.9);
    const right = Math.round(half + rnd(y * 5, seed) * 0.9);
    const shade = 1 + (inTier > 0.72 ? 1.1 : 0) + (inTier < 0.22 && y > tier ? 1.5 : 0);
    for (let i = -left; i <= right; i += 1) {
      const across = (i + left) / (left + right + 1);
      const v = shade + across * 3.2 + (rnd(x + i, y + seed) - 0.5) * 1.3;
      P.dot(x + i, base - h + y, pickInk(shades, v, x + i, y));
    }
  }
}

/** A clear sky, from overhead to the horizon. */
export const CLEAR = ['#78c5c6', '#93d2c8', '#b4dfc9', '#d5eac8', '#f2efc4', '#ffe9b0', '#ffd99a'].map(ink);
const SUN = ['#fffbe0', '#fff0a8', '#ffe07a'].map(ink);
const HALO = ink('#fff0b8');

/** The sun, with three rings of haze round it, each `ring` dots wider. */
export function sun(P, x, y, r, ring) {
  for (let i = 3; i; i -= 1) P.disc(x, y, r + i * ring, (a, b) => (grain(a, b) > 0.52 + i * 0.13 ? HALO : P.at(a, b)));
  P.disc(x, y, r, (a, b) => pickInk(SUN, ((b - y + r) / r) * 1.1, a, b));
}

/** Broad ground: how far it rises at `x`, `high` at most, by waves `often` long. */
export const swell = (x, often, high, seed) =>
  Math.sin(x * often + seed) * high + Math.sin(x * often * 2.3 + seed * 1.7) * high * 0.45;

/** The heights of a rough skyline, one a dot, through `points` of [share of the way across, height]. */
export function skyline(W, points, rough, seed) {
  const heights = new Float32Array(W);
  let n = 0;
  for (let x = 0; x < W; x += 1) {
    const k = x / W;
    while (n < points.length - 2 && k > points[n + 1][0]) n += 1;
    const [from, low] = points[n];
    const [to, high] = points[n + 1];
    let v = lerp(low, high, clamp((k - from) / (to - from || 1), 0, 1));
    for (let octave = 0, often = 0.045, by = rough; octave < 4; octave += 1, often *= 2.3, by *= 0.52) {
      const at = x * often + seed * 17;
      const i = Math.floor(at);
      v += (lerp(rnd(i, seed + octave), rnd(i + 1, seed + octave), at - i) - 0.5) * by * 2;
    }
    heights[x] = v;
  }
  return heights;
}

/** Two ranges on such a day, one behind the other. */
export const PEAKS = { far: ['#cfe6cc', '#a5d2c3', '#86bdb6'], near: ['#8cc3ae', '#69a797', '#559285'] };

/** Mountains as a sheet, their feet in the haze at `foot`; where one is higher than `cold`, snow lies on it. */
export function mountains(W, H, foot, points, rough, seed, shades, cold) {
  const P = new Pix(W, H);
  const heights = skyline(W, points, rough, seed);
  const rock = shades.map(ink);
  const snow = [INK.W, rock[0]];
  for (let x = 0; x < W; x += 1) {
    const top = Math.round(foot - heights[x]);
    const lit = heights[Math.max(0, x - 3)] < heights[Math.min(W - 1, x + 3)];
    const deep = cold && heights[x] > cold ? (heights[x] - cold) * 0.5 + rnd(x, seed) * 4 : 0;
    for (let y = top; y < foot + 12; y += 1) {
      const down = y - top;
      P.dot(x, y, down < deep
        ? pickInk(snow, lit ? 0.1 : 0.85, x, y)
        : pickInk(rock, (lit ? 0.25 : 1.3) + down / 40 + (rnd(x >> 1, y >> 1) - 0.5) * 0.5, x, y));
    }
  }
  return P;
}

const STONE = ramp('sdDx');

/** A boulder with its foot at `y`. */
export function stone(P, x, y, w, h) {
  for (let j = 0; j < h; j += 1) {
    const down = (j + 0.5) / h;
    const half = (w / 2) * Math.sqrt(1 - (1 - down) ** 2 * 0.9);
    const left = Math.round(-half);
    for (let i = left; i < half; i += 1) {
      const v = 1 + (i / w + down * 0.7) * 2.1;
      P.dot(x + i, y - h + j, i === left || j === 0 ? INK.s : pickInk(STONE, v, x + i, y + j));
    }
  }
}

export function tuft(P, x, y, c, tall) {
  P.dot(x, y, c);
  P.dot(x - 1, y - 1, c);
  P.dot(x + 1, y - 1, c);
  if (!tall) return;
  P.dot(x, y - 1, c);
  P.dot(x - 2, y - 2, c);
  P.dot(x + 2, y - 2, c);
  P.dot(x, y - 2, c);
}

export function flower(P, x, y, petal) {
  P.rect(x, y - 1, 1, 2, INK.h);
  for (const [i, j] of [[-1, -3], [1, -3], [0, -4], [0, -2]]) P.dot(x + i, y + j, petal);
  P.dot(x, y - 3, INK.Y);
}
