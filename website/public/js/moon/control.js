// Mission Control, painted once: a wall of wood under five lamps, a row of
// desks, and the ceiling sawn through like everything else up here. See
// docs/distribution/website.md *How it is drawn*.
import { INK, shades } from '../paints.js';
import { ink, pickInk, rnd } from '../pixels.js';
import { shadow } from './ground.js';

const WOOD = shades('#80492f', '#6c3c2a', '#583024', '#45251f', '#321a1a');
const RUG = shades('#2f6a60', '#275850', '#1f4742', '#183835');
const MINT = shades('#cfe6cf', '#a9cdb0', '#84b092', '#5f8c74', '#3f6656');
/** What stands on the rug has a shadow of this. */
export const SHADE = ink('#12302c');
const LAMPS = ['t', 'y', 'g', 'w', 'u'].map((letter) => INK[letter]);

/** Where the wall begins, under the ceiling. */
const TOP = 9;
/** A board of the wall is this wide, and so is a desk with its screen. */
const [BOARD, DESK] = [15, 23];

export function control(P, small) {
  const foot = P.h - (small ? 48 : 52);
  const lamps = P.w < 160 ? 2 : 5;
  wall(P, foot, P.w / lamps);
  for (let y = foot; y < P.h; y += 1) {
    for (let x = 0; x < P.w; x += 1) P.dot(x, y, pickInk(RUG, 0.4 + (y - foot) / 26 + (rnd(x, y) - 0.5) * 0.5, x, y));
  }
  sawn(P, 1, 2);
  P.rect(0, 0, P.w, 1, INK.K);
  P.rect(0, 6, P.w, 3, INK.K);
  for (let i = 0; i < lamps; i += 1) {
    const x = Math.round((P.w / lamps) * (i + 0.5));
    P.rect(x - 9, 8, 18, 3, INK.K);
    P.rect(x - 8, 8, 16, 2, INK.Y);
    P.rect(x - 8, 9, 16, 1, INK.w);
  }
  desks(P, foot + 4);
  P.rect(0, P.h - 9, P.w, 9, INK.K);
  sawn(P, P.h - 7, 5);
}

/** The orange edge of a cut, with its bolts. */
function sawn(P, y, from) {
  P.rect(0, y, P.w, 5, INK.o);
  P.rect(0, y, P.w, 1, INK.O);
  for (let x = from; x < P.w; x += 8) P.dot(x, y + 2, INK.P);
}

function wall(P, foot, apart) {
  for (let y = TOP; y < foot; y += 1) {
    for (let x = 0; x < P.w; x += 1) {
      const [board, across] = [Math.floor(x / BOARD), x % BOARD];
      const aside = Math.abs(((x + apart / 2) % apart) - apart / 2);
      const lit = Math.max(0, 1 - Math.hypot(aside / 1.1, y - TOP) / 60);
      const grown = (Math.round(rnd(board, 3) * 3) / 3) * 0.7 + (rnd(x * 7 + board, y >> 4) > 0.86 ? 0.45 : 0);
      const seam = across === 0 ? 1.6 : across === 1 ? -0.5 : 0;
      P.dot(x, y, pickInk(WOOD, 1.45 + grown + ((y - TOP) / (foot - TOP)) * 1.1 - lit * 1.7 + seam, x, y));
    }
  }
  P.rect(0, foot - 6, P.w, 6, INK.K);
  P.rect(0, foot - 5, P.w, 1, INK.B);
  P.rect(0, foot - 4, P.w, 3, INK.b);
}

/** Their little screens are for show. */
function desks(P, top) {
  shadow(P, 0, top + 25, P.w, 3, SHADE);
  for (let y = 0; y < 22; y += 1) {
    for (let x = 0; x < P.w; x += 1) {
      const front = 1.4 + (y - 6) / 12 + (x % (DESK * 2) === 0 ? 2 : 0);
      P.dot(x, top + y, y === 0 || y === 5 || y === 21 ? INK.K : pickInk(MINT, y < 5 ? 0.2 + y * 0.2 : front, x, y));
    }
  }
  for (let x = 6; x < P.w - 14; x += DESK) {
    const i = Math.floor(x / DESK);
    P.rect(x, top - 7, 15, 11, INK.K);
    P.rect(x + 1, top - 6, 13, 9, MINT[2]);
    P.rect(x + 2, top - 5, 11, 7, INK.M);
    for (let j = 0; j < 3; j += 1) P.rect(x + 3, top - 4 + j * 2, 2 + rnd(i, j) * 7, 1, [INK.Q, INK.y, INK.o][(i + j) % 3]);
    for (let j = 0; j < 5; j += 1) P.rect(x + j * 3, top + 9, 2, 2, LAMPS[Math.floor(rnd(i, j + 9) * 5)]);
    P.rect(x + 1, top + 14, 12, 1, MINT[4]);
    P.rect(x + 1, top + 16, 12, 1, MINT[4]);
  }
}
