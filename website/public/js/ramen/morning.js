// The next morning in the same street: the sky, the stall with its boards up, and
// the bill. See docs/distribution/website.md *The page*.
import { INK, shades } from '../paints.js';
import { Pix, ink, pickInk, rnd } from '../pixels.js';
import { caps, capsWide } from './letters.js';
import { halo, sky, towers } from './night.js';
import { stallFront } from './stall.js';

const SKY = shades('#a6dbea', '#c4e8ea', '#e6f1da', '#fbeec4', '#ffdca6', '#ffc391', '#ffab86');
const SUN = shades('#fffef2', '#fff3b8', '#ffdc7c', '#ffbe62');
const FAR = { wall: ink('#eda996'), edge: ink('#f6bfa4'), lights: shades('#fff3c0'), low: 16, high: 52, wide: 24, lit: 0.05 };
const NEAR = { wall: ink('#cf8f98'), edge: ink('#dfa5a4'), lights: shades('#ffe9a8', '#fff6e6'), low: 8, high: 30, wide: 30, lit: 0.07 };
const STONES = shades('#5a3f66', '#46305a', '#35254c', '#281b3c');
const PUDDLE = shades('#e0988a', '#b87488', '#8a5478');
const KERB = ink('#9a7090');
const [UNDER, SHADE] = shades('#ffd9c4', '#ffc4b0');

/** Each heap of a cloud: where along it, how far down, how wide, how tall. */
const HEAPS = [[0, 4, 1, 4], [0.12, 1, 0.5, 7], [0.36, -2, 0.34, 10], [0.6, 2, 0.28, 6]];
function cloud(P, x, y, wide) {
  for (const [along, down, w, h] of HEAPS) P.rect(x + along * wide, y + down, w * wide, h, INK.W);
  P.rect(x, y + 7, wide, 1, UNDER);
  P.rect(x + 2, y + 8, wide - 5, 1, SHADE);
}

/** The sky and the houses down to the street at `foot`, and the street itself. The stall is at `mid`, and on a `wide` page the sun is behind it. */
export function morning(W, H, { foot, mid, wide }) {
  const P = new Pix(W, H);
  sky(P, foot, SKY);
  const sun = wide ? { x: mid - 10, y: foot - 106, r: 23 } : { x: mid - 40, y: foot - 92, r: 17 };
  halo(P, sun.x, sun.y, sun.r * 3.4, ink('#fffbe0'), 0.9);
  P.oval(sun.x, sun.y, sun.r, sun.r, (x, y) => pickInk(SUN, ((y - sun.y + sun.r) / (2 * sun.r)) * 3, x, y));
  if (wide) cloud(P, W / 2 + 64, 30, 26);
  else if (W > 200) cloud(P, W * 0.72, foot - 96, 40);
  towers(P, foot, 101, FAR);
  towers(P, foot, 111, NEAR);
  for (let y = foot; y < H; y += 1) {
    const down = y - foot;
    for (let x = 0; x < W; x += 1) {
      const wet = wide && down < 9 && Math.abs(x - mid - 4) < 74 && Math.sin(x * 0.05 + down * 0.3) + Math.sin(x * 0.023 - down * 0.2 + 2) > 0.5;
      let dot = pickInk(STONES, 0.2 + down / 14, x, y);
      if (down === 0) dot = KERB;
      else if (wet) dot = pickInk(PUDDLE, down / 7, x, y);
      P.dot(x, y, dot);
    }
  }
  return P;
}

const PLASTER = shades('#fbf6e6', '#efeadb', '#e0e0d2');
const LINE = ink('#c3cfca');
const POST = shades('#b8693c', '#8a4a2c', '#6a3524');

/** The wall of the house next door, up to `right`. It is good to write on. */
function wall(P, right, foot) {
  const top = foot - 59;
  P.rect(-1, top, right + 2, 60, INK.K);
  P.rect(-1, top + 1, right + 1, 5, INK.n);
  P.rect(-1, top + 1, right + 1, 1, INK.b);
  P.rect(-1, top + 6, right + 1, 1, INK.K);
  for (let y = top + 7; y < foot; y += 1) {
    const plank = (y - top - 7) % 4;
    for (let x = 0; x < right - 7; x += 1) P.dot(x, y, plank === 3 ? LINE : pickInk(PLASTER, 0.4 + plank * 0.5 + (y - top) / 70, x, y));
    for (let x = right - 6; x < right; x += 1) P.dot(x, y, (y - top) % 6 === 0 ? INK.m : pickInk(POST, (x - right + 6) / 3, x, y));
  }
  P.rect(right - 7, top + 6, 1, 53, INK.K);
}

const BOARDS = shades('#d0874e', '#b8693c', '#96522e');
const LIT = ink('#e6a468');
const PAPER = shades('#e87a68', '#c04a4c', '#8e2f3c');

/** The stall from `left` to `right` with its boards up and its lanterns out. */
function closed(P, left, right, foot) {
  const top = foot - 74;
  const mid = (left + right) / 2;
  for (let y = top; y < foot - 29; y += 1) {
    const row = (y - top) % 9;
    const plank = Math.floor((y - top) / 9);
    for (let x = left + 4; x < right - 4; x += 1) {
      let dot = pickInk(BOARDS, 0.3 + row / 7 + rnd(x >> 3, plank) * 0.7, x, y);
      if (row === 8) dot = INK.m;
      else if (row === 0) dot = LIT;
      P.dot(x, y, dot);
    }
  }
  stallFront(P, left, right, foot);
  const says = 'BACK TONIGHT';
  const wide = capsWide(says);
  const x = Math.round(mid - wide / 2);
  P.rect(x - 5, foot - 58, wide + 10, 13, INK.K);
  P.rect(x - 4, foot - 57, wide + 8, 11, INK.W);
  caps(P, says, x, foot - 54, INK.R);
  P.rect(mid - 1, foot - 59, 2, 2, INK.t);
  for (const at of [left + 10, right - 11]) {
    P.rect(at, top, 1, 4, INK.K);
    P.disc(at, foot - 65, 6, INK.K);
    P.disc(at, foot - 65, 5, (a, b) => pickInk(PAPER, (a - at + b - foot + 70) / 5, a, b));
    for (const down of [-2, 1]) P.rect(at - 4, foot - 65 + down, 9, 1, PAPER[2]);
    for (const down of [-6, 6]) P.rect(at - 2, foot - 65 + down, 5, 1, INK.K);
  }
}

/** A broom that leans where there is always something left to sweep, with his band hung up on it. */
function broom(P, x, foot) {
  [INK.K, INK.b, INK.K].forEach((c, i) => P.line(x + i, foot - 40, x - 5 + i, foot - 9, c));
  for (let y = 0; y < 10; y += 1) {
    const half = 3 + (y >> 1);
    let straw = y & 1 ? INK.z : INK.y;
    if (y === 0 || y === 9) straw = INK.K;
    P.rect(x - 5 - half, foot - 10 + y, half * 2 + 2, 1, straw);
    P.dot(x - 6 - half, foot - 10 + y, INK.K);
    P.dot(x - 3 + half, foot - 10 + y, INK.K);
  }
  P.rect(x - 4, foot - 32, 5, 10, INK.K);
  P.rect(x - 3, foot - 31, 3, 8, INK.W);
  P.rect(x - 1, foot - 31, 1, 8, INK.w);
  P.rect(x - 5, foot - 37, 10, 6, INK.K);
  P.rect(x - 4, foot - 36, 8, 4, INK.W);
  P.rect(x - 4, foot - 33, 8, 1, INK.w);
  P.rect(x - 1, foot - 36, 3, 4, INK.t);
}

/** What stands in the street all morning, as `closing.js` has planned it. */
export function shut(W, H, { left, right, broom: leans, wall: ends }) {
  const P = new Pix(W, H);
  const foot = H - 6;
  if (ends) wall(P, ends, foot);
  closed(P, left, right, foot);
  if (leans) broom(P, leans, foot);
  return P;
}

const TILL = shades('#ffffff', '#fffdf6', '#f8f1e2', '#ead9bd');
/** How far up the foot of it is torn, dot by dot. */
const TORN = [0, 1, 2, 3, 2, 1];
const PAW = [
  '....##...##....', '...####.####...', '...####.####...', '.#..##...##..#.', '###...###...###', '###..#####..###',
  '.#..#######..#.', '...#########...', '...#########...', '...####.####...', '....##...##....',
];
const [RED, FAINT] = shades('#e0504e', '#f0a09a');

/** Paper from a till, held by a clip and torn at its foot. The cat has signed it. */
export function receipt(W, H) {
  const P = new Pix(W, H);
  for (let x = 0; x < W; x += 1) {
    const foot = H - 2 - TORN[x % 6];
    for (let y = 2; y <= foot; y += 1) {
      const edge = x === 0 || x === W - 1 || y === 2 || y >= foot - (x % 6 === 3 ? 0 : 1);
      P.dot(x, y, edge ? INK.K : pickInk(TILL, 0.7 + rnd(x >> 1, y >> 1) * 0.6 + (y < 8 ? 0.8 : 0), x, y));
    }
  }
  const mid = W >> 1;
  P.rect(mid - 3, 0, 7, 6, INK.K);
  P.rect(mid - 2, 1, 5, 3, INK.t);
  P.dot(mid - 2, 1, INK.H);
  PAW.forEach((row, j) => [...row].forEach((mark, i) => {
    if (mark === '#') P.dot(W - 24 + i, 9 + j, rnd(i, j) > 0.12 ? RED : FAINT);
  }));
  return P;
}
