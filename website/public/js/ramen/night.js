// The night the stall stands in: lamplight, sky, moon, and the town with its
// wires. See docs/distribution/website.md *How it is drawn*.
import { INK, shades } from '../paints.js';
import { grain, ink, mixInk, pickInk, rnd } from '../pixels.js';

/** How many steps a light falls off in. They are woven into each other. */
const STEPS = 7;

/** Lets a lamp shine on whatever is painted within `r` dots of it. Its light is flattened by `squash`. */
export function halo(P, cx, cy, r, c, strength = 0.6, squash = 1) {
  const [top, bottom] = [Math.max(0, Math.floor(cy - r * squash)), Math.min(P.h - 1, cy + r * squash)];
  const [left, right] = [Math.max(0, Math.floor(cx - r)), Math.min(P.w - 1, cx + r)];
  for (let y = top; y <= bottom; y += 1) {
    for (let x = left; x <= right; x += 1) {
      const far = Math.hypot(x - cx, (y - cy) / squash) / r;
      const own = P.at(x, y);
      if (far >= 1 || !own) continue;
      const lit = Math.floor(strength * (1 - far) ** 2 * STEPS + grain(x, y) * 0.9) / STEPS;
      if (lit > 0) P.dot(x, y, mixInk(own, c, Math.min(lit, 0.95)));
    }
  }
}

const DUSK = shades('#0c0b22', '#15133a', '#241b52', '#3d2768', '#613379', '#8c4080', '#b35580');

/** The sky, from the top of a sheet down to `foot`. */
export function sky(P, foot, tones = DUSK) {
  for (let y = 0; y < Math.min(P.h, foot); y += 1) {
    for (let x = 0; x < P.w; x += 1) P.dot(x, y, pickInk(tones, (y / foot) * (tones.length - 0.6) - 0.5, x, y));
  }
}

/** `count` stars in the upper half of it, where `free` says there is room for one. */
export function stars(P, foot, count, seed = 0, free = () => true) {
  for (let i = 0; i < count; i += 1) {
    const [x, y] = [rnd(i, 1 + seed) * P.w, rnd(i, 2 + seed) * foot * 0.5];
    if (free(x, y)) P.dot(x, y, mixInk(INK.W, DUSK[1], rnd(i, 3) * 0.7));
  }
}

const MOON = shades('#fff6da', '#ffe9b4', '#f6cf90', '#d9a274');
const MARE = ink('#c78a68');

export function moon(P, x, y, r) {
  const k = r / 22;
  halo(P, x, y, r * 2.7, ink('#ffd9a0'), 0.5);
  P.oval(x, y, r, r, (a, b) => pickInk(MOON, ((b - y + r) / (2 * r)) * 2.4 + (a - x) / 40 / k, a, b));
  for (const [a, b, size] of [[-8, -6, 4], [8, 6, 5], [2, -12, 2], [-10, 10, 3]]) {
    P.oval(x + a * k, y + b * k, size * k, size * 0.8 * k, (i, j) => mixInk(P.at(i, j), MARE, 0.35));
  }
}

/** Lamps behind windows: warm, a television, and somebody's pink one. */
export const LIT = shades('#ffd98a', '#8fe0ff', '#ffb0c8');

/**
 * A row of houses that stand on `foot`, from `from` to `to`. They are between `low` and `high`
 * dots tall and about `wide` dots wide, and a window is lit as often as `lit` says, which can depend on where it is.
 */
export function towers(P, foot, seed, { wall, edge, lights, low, high, wide, lit, from = -6, to = P.w }) {
  let x = from;
  for (let i = 0; x < to; i += 1) {
    const w = Math.round(wide * (0.6 + rnd(i, seed) * 0.8));
    const top = foot - Math.round(low + rnd(i, seed + 1) * (high - low));
    P.rect(x, top, w, foot - top, wall);
    P.rect(x, top, 1, foot - top, edge);
    P.rect(x, top, w, 1, edge);
    if (rnd(i, seed + 2) > 0.5) {
      P.rect(x + (w >> 1), top - 6, 1, 6, edge);
      if (rnd(i, 9) > 0.4) P.dot(x + (w >> 1), top - 7, INK.t);
    }
    for (let wy = top + 4; wy < foot - 3; wy += 4) {
      for (let wx = x + 3; wx < x + w - 2; wx += 3) {
        const chance = typeof lit === 'function' ? lit(wx, wy) : lit;
        if (rnd(wx * 3 + seed, wy) < chance) P.rect(wx, wy, 1, 2, lights[Math.floor(rnd(wx, wy + seed) * lights.length)]);
      }
    }
    // Now and then there is an alley
    x += w + (rnd(i, seed + 3) > 0.7 ? 3 : 0);
  }
}

/** A box of light in the ink `c`, dark inside, that shines on the wall round it. */
export function sign(P, x, y, w, h, c, inside, strength = 0.62) {
  halo(P, x + w / 2, y + h / 2, Math.max(w, h) * 0.95, c, strength);
  P.rect(x - 1, y - 1, w + 2, h + 2, INK.K);
  P.rect(x, y, w, h, c);
  P.rect(x + 1, y + 1, w - 2, h - 2, inside);
}

const WIRE = ink('#0b0a1c');

/** Wires across a whole sheet, each as [height at the left, height at the right, sag]. */
export function wires(P, list) {
  for (const [from, to, sag] of list) {
    for (let x = 0; x < P.w; x += 1) {
      const k = x / P.w;
      P.dot(x, from + (to - from) * k + sag * 4 * k * (1 - k), WIRE);
    }
  }
}
