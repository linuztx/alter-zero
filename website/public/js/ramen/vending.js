// The ticket machine outside the door: the cabinet, the lights on top of it, and
// what comes out at the bottom. See docs/distribution/website.md *The page*.
import { INK, shades } from '../paints.js';
import { Pix, clamp, ink, lerp, pickInk, rnd } from '../pixels.js';
import { raccoon } from './folk.js';
import { caps, capsWide } from './letters.js';

const STEEL = shades('#f4f8fb', '#cfd9e4', '#a3b0c2', '#76849b', '#4d5a72');
const GLASS = shades('#241f4c', '#1b173c', '#13102d');
const FRAME = shades('#cfd9e4', '#8d9ab0', '#4d5a72');
const PAPER = shades('#ffffff', '#fffaf0', '#fbedd2', '#efd8b0');
const HOLE = shades('#05040c', '#120f28', '#241f4c');

/** How high the board with its name on it stands over the cabinet, and how much of the picture is feet, in dots. */
const [TOP, FEET] = [21, 5];
/** How far a corner is cut away, row by row. */
const ROUND = [4, 2, 1, 1];

/** The whole machine, `W` by `H` dots, with nothing on its buttons yet. */
export function cabinet(W, H) {
  const P = new Pix(W, H);
  const mid = W >> 1;
  name(P, mid, Math.min(118, W - 20));
  const foot = H - FEET;
  for (let y = TOP; y < H; y += 1) {
    const down = Math.min(y - TOP, foot - y);
    const cut = ROUND[down] ?? 0;
    for (let x = 0; x < W; x += 1) {
      const across = Math.min(x, W - 1 - x);
      if (y > foot) {
        if (across > 10 && across < 22) P.dot(x, y, y === H - 1 || across === 11 || across === 21 ? INK.K : STEEL[4]);
        continue;
      }
      if (across < cut) continue;
      const edge = across === cut || down === 0 || (down < 4 && across < (ROUND[down - 1] ?? 0));
      let dot = pickInk(STEEL, 0.9 + ((y - TOP) / (H - TOP)) * 1.3 + (x > W - 5 ? 1 : 0) + (rnd(x >> 1, y) - 0.5) * 0.25, x, y);
      if (edge) dot = INK.K;
      else if ((down === 1 && y < H / 2) || x < 3) [dot] = STEEL;
      P.dot(x, y, dot);
    }
  }
  // The dark window behind the buttons
  const [top, bottom] = [TOP + 4, H - 13];
  P.rect(5, top, W - 10, bottom - top + 4, INK.K);
  for (let y = top + 1; y < bottom + 3; y += 1) {
    for (let x = 6; x < W - 6; x += 1) P.dot(x, y, pickInk(GLASS, 0.4 + ((y - top) / (bottom - top)) * 1.4, x, y));
  }
  P.rect(6, bottom + 3, W - 12, 1, STEEL[0]);
  for (const x of [2, W - 4]) for (const y of [TOP + 3, H - 9]) P.rect(x, y, 2, 2, STEEL[4]);
  for (let x = 8; x < W * 0.36; x += 3) P.rect(x, H - 8, 1, 2, STEEL[4]);
  return P;
}

function name(P, mid, wide) {
  const left = mid - (wide >> 1);
  P.rect(left, 4, wide, 18, INK.K);
  P.rect(left + 1, 5, wide - 2, 16, INK.z);
  P.rect(left + 2, 6, wide - 4, 14, INK.y);
  P.rect(left + 2, 6, wide - 4, 1, INK.Y);
  caps(P, 'TICKETS', mid - capsWide('TICKETS', 2) / 2, 8, INK.R, 2);
  for (const x of [left + 5, left + wide - 7]) {
    for (const y of [9, 15]) {
      P.rect(x, y, 2, 2, INK.T);
      P.dot(x, y, INK.H);
    }
  }
}

/** Where the coins go, which nobody has ever needed. */
export function slot(W, H) {
  const P = new Pix(W, H);
  const mid = W >> 1;
  P.box(0, 0, W, H, FRAME, INK.K);
  P.rect(mid - 7, 3, 14, 4, INK.K);
  P.rect(mid - 6, 4, 12, 1, ink('#2f6f4a'));
  P.rect(mid - 1, H - 9, 2, 6, INK.K);
  P.disc(mid + 6, H - 6, 2.4, INK.K);
  P.disc(mid + 6, H - 6, 1.5, INK.y);
  P.rect(mid - 8, H - 7, 3, 3, INK.K);
  P.dot(mid - 7, H - 6, INK.G);
  return P;
}

/** A lamp of the sign that is off, and the ones that ask somebody to choose. */
const OFF = ink('#2c141c');
export const INVITES = ink('#ffb84a');
/** For how long the sign shows what was sold, and how long it blinks before that, in ms. */
export const SOLD = 4200;
const BLINKS = 700;
const ASKS = 'PICK WHO DOES THE THINKING  ~  SIXTEEN TO CHOOSE FROM  ~  ';

/** The lights along the top, `age` ms after `maker` was picked. */
export function lights(P, { maker, age, t, still }) {
  const { w: W, h: H } = P;
  P.rect(0, 0, W, H, INK.K);
  P.rect(1, 1, W - 2, H - 2, ink('#1a0d14'));
  for (let y = 2; y < H - 1; y += 2) for (let x = 2; x < W - 1; x += 2) P.dot(x, y, OFF);
  const y = (H >> 1) - 5;
  if (age < SOLD || still) {
    // As big as it fits, and without the count if it only just does
    const full = `1 X ${maker.name.toUpperCase()}`;
    const said = capsWide(full) > W - 8 ? maker.name.toUpperCase() : full;
    const u = capsWide(said, 2) > W - 8 ? 1 : 2;
    if (still || age > BLINKS || Math.floor(age / 110) % 2 === 0) caps(P, said, (W - capsWide(said, u)) / 2, y + (u === 1 ? 2 : 0), ink(maker.colour), u);
    return;
  }
  const long = capsWide(ASKS, 2) + 2;
  for (let x = -((t / 42) % long); x < W; x += long) caps(P, ASKS, x, y, INVITES, 2);
  for (const x of [0, W - 1]) P.rect(x, 0, 1, H, INK.K);
}

/** Where the flap is at the bottom, in dots. */
const FLAP = { x: 4, y: 7, h: 17 };
/** When a ticket comes out, and when it has gone, in ms. */
const [COMES, GOES] = [120, 900];

/** The part of the tray that never moves. */
function opening(W, H, wide) {
  const P = new Pix(W, H);
  const { x, y, h } = FLAP;
  caps(P, 'YOUR TICKET', x + 1, 0, INK.d);
  P.rect(x, y, wide, h, INK.K);
  P.box(x + 1, y + 1, wide - 2, h - 2, FRAME, INK.K);
  P.rect(x + 5, y + 4, wide - 10, h - 7, INK.K);
  for (let j = y + 5; j < y + h - 4; j += 1) {
    for (let i = x + 6; i < x + wide - 6; i += 1) P.dot(i, j, pickInk(HOLE, (j - y - 4) / 5, i, j));
  }
  return P;
}

/** The tray, `age` ms after a ticket was sold, and the raccoon who hopes for one that nobody takes. */
export function tray(P, { colour, age, t, still, keep = (paint) => paint() }) {
  const { w: W, h: H } = P;
  const wide = Math.min(70, W - 36);
  P.copy(keep(() => opening(W, H, wide)));
  const { x, y } = FLAP;
  if (age > COMES && age < GOES) {
    const falls = clamp((age - COMES) / 260, 0, 1);
    const flies = clamp((age - 520) / 380, 0, 1);
    const top = lerp(y - 4, y + 9, falls * falls) - flies * 16;
    if (top > y + 3 || flies) {
      const left = x + 14 + flies * flies * (W + 20);
      P.rect(left - 1, top - 1, 15, 7, INK.K);
      P.rect(left, top, 13, 5, INK.W);
      P.rect(left, top, 3, 5, colour);
      P.rect(left + 5, top + 2, 6, 1, INK.v);
    }
  }
  // Its arm goes in after it, all the way to the shoulder
  const shoulder = W - 24;
  const reach = age < 1500 ? Math.sin((age / 1500) * Math.PI) * 16 : Math.sin((still ? 0 : t) / 900) * 2;
  const [hx, hy] = [clamp(shoulder - 14 - reach, x + 8, shoulder), y + 11];
  [INK.K, INK.d, INK.d, INK.K].forEach((c, i) => P.line(shoulder + 5, hy + 7 + i, hx, hy + i, c));
  P.rect(hx - 3, hy - 1, 5, 5, INK.K);
  P.rect(hx - 2, hy, 3, 3, INK.x);
  raccoon(P, shoulder, H - 29, { asleep: age > GOES && age < 1700 });
}

/** The paper itself, in the colour of whatever was picked: a notch on either side at `cut`, where it is torn off, and a torn foot. */
export function paper(W, H, cut, colour) {
  const P = new Pix(W, H);
  const notch = (x, y) => Math.hypot(x, y - cut) < 3 || Math.hypot(x - W + 1, y - cut) < 3;
  const tooth = (x) => (x % 4 < 2 ? 1 : 0);
  for (let y = 0; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) {
      if (notch(x, y) || y >= H - tooth(x)) continue;
      const edge = x === 0 || x === W - 1 || y === 0 || y >= H - 1 - tooth(x)
        || notch(x - 1, y) || notch(x + 1, y) || notch(x, y - 1) || notch(x, y + 1);
      let dot = pickInk(PAPER, 0.8 + rnd(x >> 1, y >> 1) * 0.6, x, y);
      if (edge) dot = INK.K;
      else if (y < 4) dot = colour;
      else if (y === cut && tooth(x) && x > 4 && x < W - 5) dot = INK.v;
      P.dot(x, y, dot);
    }
  }
  return P;
}
