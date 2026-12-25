// Outside: a sunrise in woven steps, hills with pines on them, and the mouth of the
// cave that they come out of. See docs/distribution/website.md *The page*.
import { INK, ramp, shades } from '../paints.js';
import { clamp, grain, mixInk, pickInk, rnd } from '../pixels.js';
import { STONE } from './stone.js';

/** From the night to the sun. */
const SKY = shades('#1f1a44', '#2c2459', '#40306f', '#5c3f7f', '#7f4f86', '#a8627f', '#cf7c72', '#ec9d69', '#f9c377', '#ffe3a0', '#fff3cc');
/** The hills, the farthest first: how far each is from the horizon, how long its waves are and how high. */
const RIDGES = [
  { inks: shades('#a8688a', '#8f5a86', '#74507e'), down: -15, wave: 0.013, high: 9 },
  { inks: shades('#6c5590', '#564782', '#423a72'), down: -4, wave: 0.021, high: 7 },
  { inks: shades('#45608a', '#365078', '#293f66'), down: 5, wave: 0.03, high: 5 },
];
const PINE = shades('#5f8a86', '#33586a', '#223f56');
const TURF = shades('#b6d86a', '#86b854', '#579650', '#36764d', '#235848', '#173f3d');
const EARTH = shades('#8a6048', '#6d4a3c', '#523833', '#3b2a2b', '#291e23', '#1b151b');
const WOOD = ramp('LBbn');
const IRON = ramp('SsdD');

/** The sky, down to the `horizon`. */
export function sky(P, { horizon, sun, small, meadow }) {
  const far = (x, y) => Math.hypot((x - sun) * 0.62, y - horizon);
  const reach = Math.min(horizon * 1.05, small ? 128 : 165);
  for (let y = 0; y < horizon + 6; y += 1) {
    for (let x = 0; x < P.w; x += 1) {
      const near = 1 - clamp(far(x, y) / reach, 0, 1);
      P.dot(x, y, pickInk(SKY, near * 10.4 + (rnd(x >> 1, y) - 0.5) * 0.25, x, y));
    }
  }
  const night = Math.min(horizon * 0.62, 100);
  for (let i = 0; i < P.w / 5; i += 1) {
    const [x, y] = [rnd(i, 1) * P.w, rnd(i, 2) * horizon * 0.5];
    if (far(x, y) > night) P.dot(x, y, i % 3 ? INK.v : INK.W);
  }
  const [left, wide] = small ? [0, P.w] : [meadow.x, meadow.w];
  for (let i = 0; i < 9; i += 1) cloud(P, left + rnd(i, 7) * wide, horizon * (0.42 + rnd(i, 8) * 0.4), 16 + rnd(i, 9) * 34);
}

function cloud(P, x, y, long) {
  for (let k = 0; k < 3; k += 1) {
    for (let i = Math.abs(k - 1) * 5; i < long - k * 3; i += 1) if (grain(Math.floor(x + i), k) > 0.3) P.dot(x + i, y + k, SKY[k ? 6 : 9]);
  }
}

/** Everything in front of the sky. What the sky shows through stays clear. */
export function country(P, at) {
  for (const ridge of RIDGES) hills(P, at, ridge);
  for (let i = 0; i < P.w / 9; i += 1) pine(P, Math.floor(rnd(i, 31) * P.w), Math.floor(at.horizon + 6 + rnd(i, 32) * 14), Math.floor(9 + rnd(i, 33) * 9));
  ground(P, at);
  rock(P, at);
  const { small, meadow } = at;
  if (!small && meadow.w > 150) box(P, Math.round(meadow.x + meadow.w) - 24, P.h - 15);
}

function hills(P, { horizon, sun, ground: foot }, { inks, down, wave, high }) {
  const n = RIDGES.findIndex((ridge) => ridge.inks === inks);
  for (let x = 0; x < P.w; x += 1) {
    const swell = Math.abs(Math.sin(x * wave + n * 2)) * high + Math.abs(Math.sin(x * wave * 2.7 + n)) * high * 0.4;
    // The farthest one dips where the sun comes up
    const dip = n === 0 ? Math.max(0, 12 - Math.abs(x - sun) * 0.3) : 0;
    const top = Math.round(horizon + down - swell + dip);
    for (let y = top; y < foot + 4; y += 1) P.dot(x, y, y === top ? mixInk(inks[0], INK.W, 0.3) : pickInk(inks, (y - top) / 13 + rnd(x >> 2, y >> 1) * 0.4, x, y));
  }
}

function pine(P, x, y, tall) {
  const [light, own, shade] = PINE;
  for (let j = 0; j < tall; j += 1) {
    const half = Math.round(((j % 5) + 1) * 0.55 + j * 0.34);
    for (let i = -half; i <= half; i += 1) {
      let dot = i > half * 0.4 ? shade : own;
      if (i === -half || (i < 0 && j % 5 < 2)) dot = light;
      P.dot(x + i, y - tall + j, dot);
    }
  }
  P.rect(x, y, 1, 3, shade);
}

/** Grass with flowers in it, and the earth below with its stones. */
function ground(P, { land, sun, ground: foot }) {
  for (let x = 0; x < P.w; x += 1) {
    const top = land(x) - 9;
    const thick = 24 + rnd(x >> 1, 3) * 3;
    const tuft = 2 + rnd(x, 9) * 2;
    const lit = (Math.abs(x - sun) / P.w) * 1.6;
    for (let y = top; y < P.h; y += 1) {
      const deep = y - top;
      let dot;
      if (deep < tuft) {
        dot = pickInk(TURF, rnd(x, y) * 1.6, x, y);
      } else if (deep < thick) {
        dot = pickInk(TURF, 0.8 + deep * 0.15 + rnd(x >> 1, y >> 1) * 0.9 + lit, x, y);
      } else {
        const layer = Math.floor(deep * 0.1 + Math.sin(x * 0.03) * 0.9);
        dot = pickInk(EARTH, 1.2 + rnd(layer, 5) * 1.2 + deep * 0.012 + (rnd(x >> 1, y) - 0.5) * 0.8 + (deep < 28 ? 1.4 : 0), x, y);
      }
      P.dot(x, y, dot);
    }
  }
  for (let i = 0; i < P.w / 7; i += 1) {
    const x = Math.floor(rnd(i, 41) * P.w);
    const y = Math.floor(land(x) - 6 + rnd(i, 42) * 19);
    if (i % 3) {
      P.art(['g.g', '.g.'], INK, x, y);
    } else {
      P.dot(x, y + 1, INK.g);
      P.art(['.1.', '1y1', '.1.'], { ...INK, 1: i % 2 ? INK.H : INK.W }, x, y - 1);
    }
  }
  for (let i = 0; i < P.w / 10; i += 1) {
    const [x, y, r] = [rnd(i, 51) * P.w, foot + 26 + rnd(i, 52) * (P.h - foot - 30), 1 + rnd(i, 53) * 3];
    P.disc(x, y, r, EARTH[4]);
    P.disc(x - 0.5, y - 0.5, r - 0.8, EARTH[1]);
  }
}

/** The mouth of the cave: a roof with roots hanging from it, and a wall down each side. */
function rock(P, { small, ground: foot }) {
  const { w: W } = P;
  const roof = (x) => {
    const off = Math.abs(x - W / 2) / (W / 2);
    const corner = small ? 18 : x > W / 2 ? 74 : 40;
    return Math.round((small ? 7 : 11) + rnd(x >> 3, 19) * 5 + Math.sin(x * 0.06) * 3 + off ** 6 * corner);
  };
  const wall = (y, seed) => {
    const spread = Math.max(0, y - foot + 30) * 0.12;
    return Math.round((small ? 3 : 9) + rnd(y >> 3, seed) * (small ? 3 : 7) + Math.sin(y * 0.05 + seed) * (small ? 1 : 4) + spread);
  };
  // `inside` is how far a dot is from the edge
  const dot = (x, y, inside) => {
    const layer = Math.floor(y * 0.19 + Math.sin(x * 0.05) * 1.2);
    const edge = inside < 3 ? 1.1 - inside * 0.4 : 0;
    const shade = 1.5 + Math.min(2.9, inside * 0.17) + rnd(layer, 7) * 1.1 + (rnd(x >> 1, y) - 0.5) * 0.8 - edge;
    const own = inside <= 0 ? INK.K : pickInk(STONE.cellar, shade, x, y);
    // It is still dark in there
    const dark = y < 10 ? clamp(Math.ceil((1 - y / 10) * 4 - grain(x, y)) / 4, 0, 1) * 0.9 : 0;
    P.dot(x, y, dark ? mixInk(own, INK.K, dark) : own);
  };
  for (let x = 0; x < W; x += 1) {
    const low = roof(x);
    for (let y = 0; y <= low; y += 1) dot(x, y, low - y);
    if (rnd(x, 21) <= 0.93) continue;
    for (let k = 0; k < 3 + rnd(x, 22) * 11; k += 1) P.dot(x + Number(k % 5 === 3), low + k, k % 4 ? INK.g : INK.G);
  }
  for (let y = 0; y < foot - 4; y += 1) {
    for (const side of [0, 1]) {
      const thick = wall(y, side + 3);
      for (let k = 0; k <= thick; k += 1) {
        const x = side ? W - 1 - k : k;
        if (y > roof(x)) dot(x, y, thick - k);
      }
    }
  }
}

/** Something heavy that somebody buried, and that has put down roots. Its middle is at `x`, and it stands at `y`. */
function box(P, x, y) {
  const [half, high] = [23, 25];
  for (let i = 0; i < 11; i += 1) {
    let across = x + (i - 5) * 5;
    for (let k = 0; k < 4 + rnd(i, 61) * 8; k += 1) {
      P.dot(across, y + k, INK.K);
      if (rnd(i, k) > 0.45) across += Math.sign(i - 5);
    }
  }
  P.rect(x - half, y - high, half * 2 + 1, high + 1, INK.K);
  for (let j = 1; j < high; j += 1) {
    if (j % 8 === 0) continue;
    for (let i = 1 - half; i < half; i += 1) P.dot(x + i, y - high + j, pickInk(WOOD, 0.9 + (i + half) / 60 + rnd(i >> 2, j) * 0.7 - (j % 8 === 1 ? 0.8 : 0), i, j));
  }
  for (const i of [1 - half, half - 4]) {
    P.rect(x + i - 1, y - high, 6, high, INK.K);
    for (let j = 0; j < high - 1; j += 1) P.rect(x + i, y - high + 1 + j, 4, 1, pickInk(IRON, 0.4 + j / 14, i, j));
    for (const j of [3, high - 5]) P.rect(x + i + 1, y - high + j, 2, 2, INK.W);
  }
  P.rect(x - 18, y - 17, 37, 9, INK.K);
  P.rect(x - 17, y - 16, 35, 7, INK.w);
}
