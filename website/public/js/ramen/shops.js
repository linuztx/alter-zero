// The four shops of the comparison, before anybody cooks in them: each has its
// owner's taste. See docs/distribution/website.md *The page*.
import { INK, shades } from '../paints.js';
import { pickInk, rnd } from '../pixels.js';
import { bowl } from './bowls.js';
import { JARS, WALL } from './stall.js';

const WALLS = [
  WALL,
  shades('#a9cfd6', '#86b3c2', '#6793a8', '#4c748c', '#35556e'),
  shades('#f0b98e', '#dd9c70', '#c07f58', '#9b6146', '#744638'),
  shades('#c7b6ea', '#a593d2', '#8371b4', '#645493', '#483b72'),
];
const AWNINGS = [['#ff5a52', '#a02038'], ['#6fe3c4', '#2f8f7c'], ['#ffb06b', '#b8693c'], ['#cba6f7', '#7a58b8']].map((pair) => shades(...pair));
const CHINA = [
  ['#ff6a58', '#d8323c', '#a02038', '#6c1430'], ['#a5e39a', '#6fbf52', '#3f8f4c', '#1c4238'],
  ['#ffe08a', '#f0a02c', '#b0641c', '#6a3524'], ['#cdb3f0', '#8f6ec4', '#5b4290', '#37285c'],
].map((four) => shades(...four));

const [NIGHT, WOOD, BOARD] = shades('#0c0b26', '#f0b06a', '#85452d');
const PACKETS = shades('#53e0ff', '#ff8fb4', '#ffd23f');

/** How deep an awning hangs, in dots, and the wave along its hem. */
const HEM = 9;
const WAVE = [0, 1, 2, 2, 2, 1, 0];

/** The back wall of shop `i` down to the floor at `foot`, with its shelves. The counter's top is at `top`. */
export function shopWall(P, i, { foot, top, dark }) {
  const { w: W } = P;
  const joint = [
    () => 0,
    (x, y) => (x % 9 === 0 || y % 9 === 0 ? 0.8 : 0),
    (x, y) => (y % 7 === 0 || (x + (Math.floor(y / 7) & 1) * 7) % 14 === 0 ? 0.8 : 0),
    (x) => (x % 12 === 0 ? 0.7 : 0),
  ][i];
  for (let y = 10; y < foot; y += 1) {
    for (let x = 2; x < W - 2; x += 1) P.dot(x, y, pickInk(WALLS[i], Math.hypot((x - W * 0.5) / (W * 0.62), (y - 34) / 52) * 3 + joint(x, y), x, y));
  }
  SHELVES[i](P, W, top);
  if (dark) P.dim(NIGHT, 0.76);
}

const SHELVES = [
  // Crest's: one shelf of jars
  (P, W) => {
    P.rect(5, 32, W - 10, 1, INK.n);
    P.rect(5, 33, W - 10, 1, INK.N);
    for (let k = 0; k < (W - 14) / 7; k += 1) {
      const h = 3 + Math.floor(rnd(k, 9) * 5);
      P.rect(8 + k * 7, 32 - h, 4, h, JARS[Math.floor(rnd(k, 8) * 5)]);
      P.dot(8 + k * 7, 32 - h, INK.W);
    }
  },
  // The robot's: pans on a rail
  (P, W) => {
    P.rect(4, 20, W - 8, 1, INK.K);
    for (let k = 0; k < (W - 10) / 10; k += 1) {
      const x = 8 + k * 10;
      const h = 5 + Math.floor(rnd(k, 3) * 6);
      P.rect(x, 21, 1, h, INK.K);
      P.disc(x, 24 + h, 3.4, INK.K);
      P.disc(x, 24 + h, 2.4, k % 2 ? INK.s : INK.B);
    }
  },
  // The alien's: two shelves, full
  (P, W) => {
    for (const y of [24, 38]) {
      P.rect(4, y, W - 8, 2, INK.K);
      P.rect(4, y, W - 8, 1, INK.B);
      for (let k = 0; k < (W - 12) / 6; k += 1) {
        if (rnd(k, y) < 0.2) continue;
        const h = 3 + Math.floor(rnd(k, y + 1) * 5);
        P.rect(7 + k * 6, y - h, 4, h, INK.K);
        P.rect(8 + k * 6, y - h + 1, 2, h - 1, [INK.W, INK.B, INK.g, INK.T][Math.floor(rnd(k, y + 2) * 4)]);
      }
    }
  },
  // The yeti's: a fridge
  (P, W, top) => {
    P.rect(W - 27, 18, 22, top - 18, INK.K);
    P.rect(W - 26, 19, 20, top - 20, INK.s);
    P.rect(W - 26, 19, 3, top - 20, INK.S);
    P.rect(W - 26, 36, 20, 1, INK.K);
    P.rect(W - 10, 28, 1, 6, INK.K);
    P.rect(W - 10, 40, 1, 8, INK.K);
    PACKETS.forEach((packet, k) => {
      P.rect(8 + k * 12, 20, 9, 12, INK.K);
      P.rect(9 + k * 12, 21, 7, 10, packet);
    });
  },
];

/** What is in front of the cook: posts, counter and awning. */
export function shopFront(P, i, { foot, top, dark }) {
  const { w: W } = P;
  for (const x of [0, W - 4]) {
    P.rect(x, 8, 4, foot - 6, INK.K);
    P.rect(x + 1, 8, 2, foot - 7, INK.n);
  }
  P.rect(0, top, W, 5, INK.K);
  P.rect(1, top + 1, W - 2, 2, WOOD);
  P.rect(1, top + 3, W - 2, 1, INK.b);
  P.rect(2, top + 5, W - 4, foot - top - 5, INK.K);
  P.rect(3, top + 5, W - 6, foot - top - 6, INK.q);
  for (let x = 3; x < W - 3; x += 8) {
    P.rect(x, top + 5, 1, foot - top - 6, INK.m);
    P.rect(x + 1, top + 5, 1, foot - top - 6, BOARD);
  }
  const [light, shade] = AWNINGS[i];
  for (let x = 0; x < W; x += 1) {
    const hem = HEM + WAVE[(x + 3) % 7];
    const [own, under] = Math.floor((x + 3) / 7) & 1 ? [light, shade] : [INK.W, INK.v];
    for (let y = 0; y <= hem; y += 1) P.dot(x, y, y === 0 || y === hem || x === 0 || x === W - 1 ? INK.K : y > 7 ? under : own);
  }
  if (dark) P.dim(NIGHT, 0.6);
}

/** The order, on its slip from the rail. */
export function slip(P, x, y) {
  P.rect(x + 4, 0, 1, y, INK.K);
  P.rect(x - 1, y - 1, 12, 15, INK.K);
  P.rect(x, y, 10, 13, INK.W);
  P.rect(x, y, 10, 2, INK.t);
  for (let k = 0; k < 3; k += 1) P.rect(x + 2, y + 4 + k * 3, 6 - k, 1, INK.d);
}

/** What comes of it, in shop `i`'s own china. */
export function served(P, i, x, y, r) {
  bowl(P, x, y - 3, r, { tilt: 0.24, deep: 0.6, fill: INK.z, paint: CHINA[i] });
  P.rect(x - 5, y - 4, 5, 2, INK.W);
  P.dot(x - 3, y - 3, INK.y);
  P.rect(x + 2, y - 5, 4, 2, INK.H);
  P.dot(x + 3, y - 4, INK.W);
  P.rect(x - 1, y - 2, 6, 1, INK.L);
  P.dot(x + 6, y - 3, INK.g);
  P.dot(x - 7, y - 3, INK.g);
}
