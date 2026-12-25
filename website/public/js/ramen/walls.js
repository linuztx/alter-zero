// What each room is made of, quiet enough to write on, and the fires in them.
// See docs/distribution/website.md *How it is drawn*.
import { shades } from '../paints.js';
import { pickInk, rnd } from '../pixels.js';

/** From light to dark, with the ink of the joints last. */
export const ROOMS = {
  night: shades('#2a2352', '#221c46', '#1a1539', '#130f2c', '#0c0b22'),
  honey: shades('#ffe6b0', '#f8d596', '#efc27c', '#dfa861', '#c98d4a', '#9c6331'),
  tile: shades('#2f7d7a', '#25696a', '#1d5659', '#164347', '#0e2f35'),
  red: shades('#8e1a2c', '#7c1628', '#6a1124', '#560d1e', '#380814'),
  pale: shades('#fffdf6', '#fbf3e0', '#f6ead0', '#efdfc0', '#e3cfa8'),
};

/** Bricks down to `foot`, each `wide` by `high` dots. `k` is how dark they are. */
export function bricks(P, room, { foot = P.h, wide = 18, high = 8, k = 1.2, seed = 0 } = {}) {
  for (let y = 0; y < foot; y += 1) {
    const row = Math.floor(y / high);
    const down = y - row * high;
    const off = row & 1 ? wide >> 1 : 0;
    for (let x = 0; x < P.w; x += 1) {
      const brick = Math.floor((x + off) / wide);
      const joint = down === 0 || x + off === brick * wide;
      P.dot(x, y, joint ? room[4] : pickInk(room, k + rnd(brick + seed, row) * 1.1 - (down === 1 ? 0.4 : 0) + (rnd(x, y) - 0.5) * 0.5, x, y));
    }
  }
}

/** Boards that lie one above another, each `tall` dots high. */
export function planks(P, room, tall = 26, seed = 0) {
  for (let y = 0; y < P.h; y += 1) {
    const board = Math.floor(y / tall);
    const down = y % tall;
    const cut = Math.floor(rnd(board, seed) * 90 + 40);
    for (let x = 0; x < P.w; x += 1) {
      const n = Math.floor((x + cut) / 130);
      let c;
      if (down === 0 || (x + cut) % 130 === 0) c = room[4];
      else if (down === 1) c = room[0];
      else if (down === tall - 1) c = room[3];
      else c = pickInk(room, 1.1 + Math.sin(down * 0.8 + Math.sin(x * 0.03 + board * 2 + n) * 2.4) * 0.34 + rnd(board, n + seed) * 0.9 + (rnd(x >> 2, y) - 0.5) * 0.5, x, y);
      P.dot(x, y, c);
    }
  }
}

/** Square tiles, `size` dots to a side. */
export function tiles(P, room, size = 10) {
  for (let y = 0; y < P.h; y += 1) {
    for (let x = 0; x < P.w; x += 1) {
      const [u, v] = [x % size, y % size];
      let c;
      if (u === 0 || v === 0) c = room[4];
      else if (u === 1 || v === 1) c = room[0];
      else c = pickInk(room, 1.4 + rnd(Math.floor(x / size), Math.floor(y / size)) * 1.3 + ((u + v) / size) * 0.3, x, y);
      P.dot(x, y, c);
    }
  }
}

/** From the heart of a flame to its tips. */
export const FLAME = {
  gas: shades('#e8fbff', '#8fe0ff', '#3f8cff', '#2a4fd0', '#1c2a80'),
  wok: shades('#fff6d0', '#ffd23f', '#ff9a4a', '#f2661f', '#a02038'),
};

/** Tongues of fire up to `tall` dots high over `foot`, `half` dots to either side of `cx`, hottest in the middle. */
export function fire(P, cx, foot, tall, half, t, flame, seed = 0) {
  const lean = Math.sin(t / 210 + seed) * tall * 0.05;
  for (let i = -half; i <= half; i += 1) {
    const out = Math.abs(i / (half + 0.5));
    const lick = 0.72 + 0.28 * Math.sin(t / 130 + i * 1.7 + seed) + 0.16 * Math.sin(t / 71 + i * 2.9);
    const high = tall * Math.max(0, 1 - out ** 1.7) * Math.min(1, lick);
    for (let j = 0; j < high; j += 1) {
      const k = j / Math.max(1, tall);
      P.dot(cx + i + Math.round(lean * k * k), foot - j, pickInk(flame, ((k * 2.6 + out * 1.7) * (flame.length - 1)) / 3.3, cx + i, foot - j));
    }
  }
}
