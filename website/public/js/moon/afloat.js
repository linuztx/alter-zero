// What floats: his capsule, a duck that was here first, and the last crate of all
// with the two who would not stay behind. See docs/distribution/website.md *The page*.
import { INK } from '../paints.js';
import { chute } from './chute.js';
import { caps } from './letters.js';
import { local } from './local.js';
import { SEA } from './morning.js';
import { robot } from './robot.js';

/**
 * Lays a `thing` on the water with its corner at `x`, `y`. Its first `dry` rows
 * can be seen, and foam runs round it, `half` dots to either side of its middle
 * and `sag` dots higher there, since it is round.
 */
export function afloat(P, thing, x, y, dry, { half, sag = 0, t = 0, still = false }) {
  const mid = thing.w >> 1;
  const runs = still ? 0 : Math.floor(t / 400);
  for (let i = 0; i < thing.w; i += 1) {
    const from = i - mid;
    const wet = Math.abs(from) <= half;
    const wave = still ? 0 : Math.round(Math.sin(t / 300 + from * 0.4) * 0.8);
    const line = dry + wave - (wet ? Math.round(Math.sqrt(1 - (from / (half + 0.5)) ** 2) * sag) : 0);
    for (let j = 0; j < line; j += 1) {
      const c = thing.at(i, j);
      if (c) P.dot(x + i, y + j, c);
    }
    if (!wet) continue;
    P.dot(x + i, y + line, (Math.abs(from) + runs) % 6 < 4 ? INK.w : SEA[2]);
    if (Math.abs(from) < half * 0.8 && from % 4) P.dot(x + i, y + line + 2, SEA[3]);
  }
}

const DUCK = [
  '......KKKKK.......',
  '.....KyyyyyK......',
  '....KyyyyKKyK.....',
  '....KyyyyKKyKKK...',
  '....KyyyyyyyoooK..',
  '....KyyyyyyKKKK...',
  'KK...KyyyyyK......',
  'KyKKKyyyyyyyKK....',
  'KyyyyyyyyyyyyyK...',
  'KyyyyzzzzyyyyyK...',
  '.KyyyyyzzzyyyK....',
];

/** With its middle over `x`, on the row `y` of the water, which shows it again. It swims to the right, or `back`. */
export function duck(P, x, y, back = false) {
  P.art(DUCK, INK, x - 9, y - DUCK.length, back);
  for (let i = -10; i <= 10; i += 1) {
    P.dot(x + i, y, Math.abs(i) % 5 < 3 ? SEA[1] : SEA[2]);
    if (Math.abs(i) < 7 && i % 3) P.dot(x + i, y + 2, INK.z);
  }
}

/** Long and flat, so that it floats. */
const [LONG, HIGH] = [42, 17];

function crate(P, x, y) {
  P.rect(x + 1, y, LONG - 2, HIGH, INK.K);
  P.rect(x, y + 1, LONG, HIGH - 2, INK.K);
  for (let j = 1; j < HIGH - 1; j += 1) {
    let board = INK.B;
    if (j === 1) board = INK.L;
    else if (j === 9 || j === 15) board = INK.b;
    else if (j === 10) board = INK.n;
    for (let i = 1; i < LONG - 1; i += 1) P.dot(x + i, y + j, board === INK.B && (i * 7 + j * 3) % 23 === 0 ? INK.b : board);
  }
  for (const strap of [1, LONG - 4]) {
    P.rect(x + strap, y + 1, 3, HIGH - 2, INK.L);
    P.rect(x + strap + 2, y + 2, 1, HIGH - 3, INK.b);
    for (const nail of [4, 12]) P.dot(x + strap + 1, y + nail, INK.n);
  }
  caps(P, 'LAST ONE', x + 6, y + 2, INK.n);
}

/** How deep the crate lies in the water. */
const DEEP = 10;

/**
 * The crate with its middle over `x` and the water on the row `y`, once it is
 * there. It `landed` so many ms ago, or will in so many. The robot sleeps on it
 * until it lands. The other one holds the parachute, and waves; he has his
 * `sock` on if somebody found that.
 */
export function raft(P, x, y, { t = 0, still = false, landed = Infinity, sock = false, small = false } = {}) {
  const [mid, top] = [Math.round(x), Math.round(y) - DEEP];
  const [falls, jolted, dry] = [landed < 0, landed >= 0 && landed < 1100 && !still, landed > 700];
  const blow = still ? 0 : Math.round(Math.sin(t / 1100) * 1.4);
  const hand = [mid + 1, top - 36];
  chute(P, mid + 1 + blow, hand[1] - 5, small ? 17 : 20, 9, [hand[0], hand[1] + 1]);
  crate(P, mid - LONG / 2, top);
  const snores = jolted || still ? 0 : Math.round((Math.sin(t / 900) + 1) * 0.5);
  robot(P, mid + 11, top + 1, { face: jolted ? 'oh' : 'nap', lit: jolted, tip: jolted ? 0 : 1, up: snores });

  const beat = Math.floor(t / 1000) % 7;
  let left = [-1, 8, -13, 0];
  if (falls) left = [-11, -3 + (still ? 0 : Math.round(Math.sin(landed / 170) * 1.5)), -1, 4];
  else if (dry && (still || beat < 4)) left = [-10 + (still ? 0 : Math.round(Math.sin(t / 130) * 3)), -11, -3, 2];
  let eyes = 'open';
  if (dry && beat < 2) eyes = 'glad';
  else if (!jolted && !still && Math.floor(t / 130) % 31 === 0) eyes = 'shut';
  local(P, mid - 9, top + 1, { socks: [1, sock ? 1 : 0, 1], eyes, look: falls ? [-0.8, 1] : [-1, -0.4], right: [10, -19, 5, 3], left });
}
