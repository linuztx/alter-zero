// What is out there on the end of his rope: his logbook, a satellite with a wing
// hanging off, a test stand, and the drone that reads commands before he runs
// them. See docs/distribution/website.md *How it is drawn*.
import { FOIL, GLOW, HULL, INK } from '../paints.js';
import { grain, lerp, pickInk, rnd } from '../pixels.js';
import { lamp } from './robot.js';

const DRONE = [
  'KKKKK.KKKKKKKKK.KKKKK', 'KcucKKYyyyyyyyyKKcucK', 'KucuKyKKKKKKKKKyKucuK', 'KcucKyKMMMMMMMKyKcucK', 'KucuKyKMMMMMMMKyKucuK',
  'KcucKyKMMMMMMMKyKcucK', 'KucuKyKMMMMMMMKyKucuK', 'KcucKyKKKKKKKKKyKcucK', 'KKKKKKzyyyyyyyzKKKKKK', '......KKKKKKKKK......',
];
/** What it thinks, on the screen it has for a face. */
const FACES = {
  nap: ['.......', '.......', '.QQ.QQ.', '.......'],
  up: ['.......', '.QQ.QQ.', '.QQ.QQ.', '.......'],
  read: ['.......', '.QQ.QQ.', '.QQ.QQ.', '.......'],
  tick: ['.....G.', '....G..', '.G.G...', '..G....'],
  cross: ['.t...t.', '...t...', '...t...', '.t...t.'],
};

/** The drone, with its middle at `[x, y]`. While it reads, a line runs down its face. */
export function drone(P, x, y, face, t) {
  const [left, top] = [Math.round(x) - 10, Math.round(y) - 5];
  lamp(P, left + 10, top + 2, Math.floor(t / 420) % 2 === 0);
  P.art(DRONE, INK, left, top);
  P.art(FACES[face], INK, left + 7, top + 3);
  if (face === 'read') P.rect(left + 7, top + 3 + (Math.floor(t / 90) % 4), 7, 1, INK.w);
}

/** The light it reads by, from itself to whoever it reads, `u` dots to a dot. A bright line runs along it with `t`. */
export function beam(P, [x0, y0], [x1, y1], u, t) {
  const long = Math.hypot(x1 - x0, y1 - y0) || 1;
  const [ax, ay] = [-(y1 - y0) / long, (x1 - x0) / long];
  for (let q = 6 * u; q < long; q += 0.7) {
    const k = q / long;
    const half = (2 + k * 11) * u;
    const thick = Math.abs(q - ((t / 6) % long)) < 1.6 ? 0.9 : 0.26;
    for (let j = -half; j < half; j += 0.8) {
      const [x, y] = [Math.round(lerp(x0, x1, k) + ax * j), Math.round(lerp(y0, y1, k) + ay * j)];
      if (grain(x, y) < thick) P.dot(x, y, INK.Q);
    }
  }
}

/** His logbook, open somewhere in the middle. While he reads, letters come up out of it. */
export function logbook(P, x, y, t, read) {
  P.rect(x - 14, y - 15, 28, 15, INK.K);
  P.rect(x - 13, y - 14, 26, 13, INK.p);
  for (const side of [0, 1]) {
    const left = side ? x + 1 : x - 12;
    P.rect(left, y - 16, 11, 14, INK.K);
    P.rect(left, y - 15, 11, 12, INK.W);
    P.rect(side ? left : left + 10, y - 15, 1, 12, INK.l);
    for (let j = 0; j < 4; j += 1) P.rect(left + 2, y - 13 + j * 2.5, [7, 6, 7, 4][(j + side) & 3], 1, INK.D);
  }
  for (let i = 0; read && i < 9; i += 1) {
    const q = (t / 1300 + i / 9) % 1;
    if (q < 0.9) P.rect(x - 10 + rnd(i, 4) * 20 + Math.sin(q * 6 + i) * 3, y - 17 - q * 20, 2 + (i & 1), 1, i % 3 ? INK.U : INK.Y);
  }
}

/** One wing of the satellite, `k` dots long, `hung` by its inner end or straight. */
function wing(P, x, y, k, hung) {
  for (let i = 0; i < k; i += 1) {
    const [X, Y] = [x + i, y + (hung ? Math.round(i * 0.42) : 0)];
    const end = i === 0 || i === k - 1;
    P.rect(X, Y, 1, 11, end ? INK.K : INK.c);
    P.dot(X, Y, INK.K);
    P.dot(X, Y + 10, INK.K);
    if (end) continue;
    P.dot(X, Y + 1, INK.U);
    P.dot(X, Y + 5, INK.u);
    P.dot(X, Y + 9, INK.V);
    if (i === k >> 1) P.rect(X, Y + 1, 1, 9, INK.u);
  }
}

/** A satellite with wings `k` dots long, one of which hangs until it is `mended`. */
export function bird(P, x, y, k, mended, { t, still }) {
  P.rect(x - 9, y - 10, 18, 2, INK.K);
  wing(P, x - 8 - k, y - 14, k, false);
  wing(P, x + 8, y - (mended ? 14 : 12), k, !mended);
  P.rect(x - 6, y - 17, 13, 16, INK.K);
  for (let j = 0; j < 14; j += 1) {
    for (let i = 0; i < 11; i += 1) P.dot(x - 5 + i, y - 16 + j, pickInk(FOIL, 0.8 + (i / 11) * 1.6 + Math.sin(i * 1.3 + j * 0.9) * 0.6, i, j));
  }
  P.rect(x - 3, y - 13, 7, 5, INK.K);
  const blinks = still || Math.floor(t / 420) % 2 ? INK.t : INK.T;
  P.rect(x - 2, y - 12, 5, 3, mended ? INK.h : blinks);
  // Its dish, and what sticks out of that
  for (let i = -4; i <= 4; i += 1) P.dot(x + i, y - 21 - Math.round((1 - (i / 4) ** 2) * -2.6), INK.S);
  P.rect(x, y - 20, 1, 3, INK.K);
  P.dot(x, y - 23, INK.t);
}

/** An engine bolted to a stand, with three lamps that are green once the tests have `passed`. It burns while it `runs`. */
export function rig(P, x, y, { t, still, runs = false, passed = false }) {
  const HALF = 10;
  P.rect(x - HALF, y - 4, HALF * 2, 4, INK.K);
  P.rect(x - HALF + 1, y - 3, HALF * 2 - 2, 2, INK.d);
  for (const leg of [3 - HALF, 2]) {
    P.rect(x + leg, y - 9, 3, 6, INK.K);
    P.rect(x + leg + 1, y - 9, 1, 6, INK.s);
  }
  P.rect(x - HALF, y - 18, HALF + 5, 11, INK.K);
  for (let j = 0; j < 9; j += 1) P.rect(x - HALF + 1, y - 17 + j, HALF + 3, 1, HULL[Math.min(4, j >> 1)]);
  for (let i = 0; i < 3; i += 1) {
    P.rect(x - HALF + 3 + i * 4, y - 15, 3, 3, INK.K);
    P.rect(x - HALF + 3 + i * 4, y - 15, 2, 2, passed ? INK.G : INK.D);
  }
  // The bell it burns out of
  for (let i = 0; i < 6; i += 1) {
    const half = 3 + i * 0.5;
    const metal = i % 2 ? INK.d : INK.D;
    P.rect(x + 5 + i, y - 12 - half, 1, half * 2, i === 5 ? INK.K : metal);
    P.dot(x + 5 + i, y - 13 - half, INK.K);
    P.dot(x + 5 + i, y - 12 + half, INK.K);
  }
  if (!runs) return;
  const long = 12 + (still ? 0 : Math.sin(t / 40) * 2.5);
  for (let i = 0; i < long; i += 1) {
    const half = 4.4 * (1 - i / long) ** 0.7;
    for (let j = -5; j <= 5; j += 1) {
      if (Math.abs(j) >= half) continue;
      const flicker = still ? 0 : rnd(i + Math.floor(t / 50), j) * 0.6;
      P.dot(x + 11 + i, y - 12 + j, pickInk(GLOW, (i / long) * 2.6 + Math.abs(j) / 5 + flicker, x + i, j));
    }
  }
}
