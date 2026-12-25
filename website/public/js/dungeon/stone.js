// What the place is built of, painted by day; `light.js` makes it night.
// See docs/distribution/website.md *How it is drawn*.
import { INK, ramp, shades } from '../paints.js';
import { pickInk, rnd } from '../pixels.js';

/** Each floor has stone of its own, light to dark. */
export const STONE = {
  gate: shades('#b9b4c4', '#9a96ab', '#7f7c94', '#65637c', '#454459', '#2a2939'),
  hall: shades('#d3bba4', '#b39a88', '#937d76', '#74626a', '#51465a', '#2f2a3b'),
  vault: shades('#aebfae', '#8ca294', '#6d8480', '#53696d', '#3a4b56', '#242f3b'),
  pit: shades('#c6aecb', '#a18bb1', '#7e6b97', '#5f507d', '#43395f', '#2a2541'),
  ward: shades('#b4c0d4', '#919fb8', '#717f9c', '#566381', '#3d4764', '#272d44'),
  cellar: shades('#d6b79c', '#b4927d', '#907067', '#6f535a', '#4c3a4a', '#2c2433'),
};

/** A wall of blocks, `wide` by `high` dots each, some chipped and a few cracked. */
export function bricks(P, x0, y0, w, h, look, { wide = 20, high = 9, seed = 0 } = {}) {
  const stone = STONE[look];
  for (let y = y0; y < y0 + h; y += 1) {
    const row = Math.floor(y / high);
    const down = y - row * high;
    const shift = row & 1 ? wide >> 1 : 0;
    for (let x = x0; x < x0 + w; x += 1) {
      const block = Math.floor((x + shift) / wide);
      const across = x + shift - block * wide;
      const own = rnd(block + seed, row + seed * 3);
      let shade = 1.6 + own * 1.5;
      if (down === 0 || across === 0) shade = 5;
      else if (down === 1 || across === 1) shade -= 1.1;
      else if (down === high - 1 || across === wide - 1) shade += 1;
      if (rnd(x, y) > 0.965) shade += 0.9;
      if (own > 0.86 && Math.abs(across - wide * 0.45 - Math.sin(down * 1.4 + block) * 2) < 0.7) shade = 4.4;
      P.dot(x, y, pickInk(stone, shade, x, y));
    }
  }
}

/** Where each row of paving begins: they grow towards whoever is looking. */
const ROWS = [0, 5, 12, 21, 32, 45, 60, 77];

/** A paved floor from `y0` down, across the sheet or `w` dots of it. */
export function paving(P, y0, h, look, x0 = 0, w = P.w) {
  const stone = STONE[look];
  const middle = P.w / 2;
  for (let y = y0; y < Math.min(P.h, y0 + h); y += 1) {
    const down = y - y0;
    let row = 0;
    while (row < ROWS.length - 1 && down >= ROWS[row + 1]) row += 1;
    const wide = 24 + row * 5;
    for (let x = x0; x < x0 + w; x += 1) {
      const along = (x - middle) * (1 - down * 0.004) + middle + row * 13;
      const slab = Math.floor(along / wide);
      let shade = 1.2 + rnd(slab, row + 40) * 1.4;
      if (down === ROWS[row] || along - slab * wide < 1) shade = 4.6;
      else if (down === ROWS[row] + 1) shade = 0.5;
      if (rnd(x, y) > 0.96) shade += 1;
      P.dot(x, y, pickInk(stone, shade, x, y));
    }
  }
  P.rect(x0, y0 - 1, w, 1, stone[5]);
}

/** A fluted pillar round `middle`, with a foot and a head. */
export function pillar(P, middle, top, bottom, look, half = 9) {
  const stone = STONE[look];
  for (let y = top; y < bottom; y += 1) {
    for (let i = -half; i <= half; i += 1) {
      const flute = Math.abs(((i + 30) % 5) - 2) < 1 ? 0.8 : 0;
      const shade = (Math.abs(i) / half) * 2.8 + flute + (y % 26 === 0 ? 2 : 0) - 0.6;
      P.dot(middle + i, y, Math.abs(i) === half ? INK.k : pickInk(stone, shade, middle + i, y));
    }
  }
  for (const [y, h] of [[bottom - 7, 8], [top, 7]]) {
    const w = half + 3;
    P.rect(middle - w, y, w * 2 + 1, h, INK.k);
    P.rect(middle - w + 1, y + 1, w * 2 - 1, h - 2, stone[1]);
    P.rect(middle - w + 1, y + 1, w * 2 - 1, 1, stone[0]);
  }
}

/**
 * A round-topped hole in a wall, `half` dots to each side of `middle` and `tall`
 * high, with a rim of dressed stone. `behind` is the ink of what is seen through
 * it, or gives one for each place.
 */
export function arch(P, middle, base, half, tall, look, behind, rim = 6) {
  const stone = STONE[look];
  const spring = base - tall + half;
  for (let y = Math.floor(spring - half - rim); y < base; y += 1) {
    for (let x = middle - half - rim; x <= middle + half + rim; x += 1) {
      const out = y < spring ? Math.hypot(x - middle, y - spring) : Math.abs(x - middle);
      if (out <= half) {
        P.dot(x, y, typeof behind === 'function' ? behind(x, y) : behind);
      } else if (out < half + rim) {
        const round = y < spring ? (Math.atan2(y - spring, x - middle) * (half + rim)) / 6.5 : y / 8;
        const joint = round - Math.floor(round) < 0.12 || out < half + 1;
        const shade = 0.5 + rnd(Math.floor(round), 3 + (x > middle ? 1 : 0)) * 1.7;
        P.dot(x, y, joint ? stone[5] : out > half + rim - 1.6 ? stone[0] : pickInk(stone, shade, x, y));
      }
    }
  }
}

const MOSS = ramp('Gghi');

/** Tufts of moss in the joints of a wall. */
export function moss(P, x0, y0, w, h, count, seed = 0) {
  for (let i = 0; i < count; i += 1) {
    const left = x0 + rnd(i, 61 + seed) * w;
    const top = y0 + Math.floor((rnd(i, 62 + seed) * h) / 9) * 9;
    for (let k = 0; k < 4 + rnd(i, 63) * 7; k += 1) {
      P.dot(left + k, top + Math.round(rnd(i, k) * 2), pickInk(MOSS, rnd(k, i) * 2.6, left + k, top));
    }
  }
}
