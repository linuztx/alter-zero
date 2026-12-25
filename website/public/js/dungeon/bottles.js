// The bottles and the two barrels that the oil comes in.
// See docs/distribution/website.md *The page*.
import { INK, ramp, shades } from '../paints.js';
import { pickInk } from '../pixels.js';
import { FIRES, ODD, OILS } from './oils.js';

/** Half of the width of each bottle, row by row, from its lip to its foot. */
const GLASS = {
  flask: [4, 4, 3, 3, 3, 3, 3, 4, 6, 8, 9, 10, 10, 10, 10, 10, 10, 9, 8, 7, 5],
  cone: [4, 4, 3, 3, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 9],
  tall: [3, 3, 2, 2, 2, 2, 2, 3, 4, 5, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 5],
  square: [4, 4, 3, 3, 3, 5, 8, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 8],
  drop: [3, 3, 2, 2, 2, 3, 3, 4, 5, 6, 7, 8, 9, 9, 9, 9, 8, 7, 5],
  jug: [4, 4, 3, 3, 4, 6, 8, 9, 10, 10, 10, 10, 10, 9, 9, 8, 7, 6],
};
const EMPTY = shades('#dfeaf2', '#9db2c4', '#61758c', '#3d4c62');
const HOOP = ramp('SsdD');
const WOOD = ramp('LBbn');

/** The bottle of an oil on a shelf at `y`, with its middle at `x`. An `open` one has lost its cork, and some of its oil. */
export function bottle(P, x, y, key, { open = false } = {}) {
  const { glass } = OILS[key];
  if (glass === 'keg') keg(P, x, y, FIRES[key].flame);
  else flask(P, x, y, GLASS[glass], FIRES[key].flame, { open, handle: glass === 'jug', label: { square: 6, tall: 4 }[glass] });
  if (ODD.includes(key)) tag(P, x, y - GLASS[glass].length);
}

function keg(P, x, y, flame) {
  const middle = y - 11;
  for (const foot of [-8, 5]) P.art(['.KKK.', 'KnnnK', 'KnnnK', 'KKKKK'], INK, x + foot, y - 3);
  P.disc(x, middle, 11, INK.K);
  P.disc(x, middle, 10, (a, b) => {
    const far = Math.hypot(a - x, b - middle);
    if (far > 8.6) return pickInk(HOOP, (a - x + b - middle) / 9 + 1.4, a, b);
    if (far > 7.6) return INK.K;
    return (a - x + 40) % 4 === 0 ? INK.N : pickInk(WOOD, 0.9 + (a - x + b - middle) / 12, a, b);
  });
  // The tap, and a drop of what is in it
  P.rect(x - 2, middle + 2, 5, 5, INK.K);
  P.rect(x - 1, middle + 3, 3, 3, flame[2]);
  P.dot(x - 1, middle + 3, INK.W);
  P.rect(x, middle + 6, 1, 3, INK.K);
  P.disc(x, middle - 4, 2, INK.K);
  P.disc(x, middle - 4, 1, flame[1]);
}

function flask(P, x, y, shape, flame, { open, handle, label }) {
  const tall = shape.length;
  const top = y - tall;
  const level = Math.round(tall * (open ? 0.74 : 0.4));
  if (handle) {
    const bend = (i) => Math.sin((i / 12) * Math.PI) * 6;
    for (let i = 0; i < 13; i += 1) P.rect(Math.floor(x + 5 + bend(i)), top + 2 + i, 4, 1, INK.K);
    for (let i = 1; i < 12; i += 1) P.rect(Math.floor(x + 6 + bend(i)), top + 2 + i, 2, 1, i < 6 ? INK.S : INK.s);
  }
  shape.forEach((half, j) => {
    const [above, below] = [shape[j - 1] ?? 0, shape[j + 1] ?? 0];
    for (let i = -half; i <= half; i += 1) {
      const out = Math.abs(i);
      const edge = out === half || j === 0 || j === tall - 1 || (out > above && j > 1) || out > below;
      const across = (i + half) / (2 * half);
      let dot = INK.K;
      if (!edge && j < level) dot = pickInk(EMPTY, 0.5 + across * 2.2, x + i, top + j);
      else if (!edge && j === level) [dot] = flame;
      else if (!edge) dot = pickInk(flame, 0.7 + across * 2.1 + ((j - level) / tall) * 1.1, x + i, top + j);
      P.dot(x + i, top + j, dot);
    }
    if (half > 5 && j > 6 && j < tall - 3) {
      P.dot(x - half + 2, top + j, INK.W);
      if (j < tall * 0.55) P.dot(x - half + 3, top + j, flame[0]);
    }
  });
  if (label) {
    P.rect(x - label, y - 9, label * 2 + 1, 6, INK.w);
    P.rect(x - label, y - 9, label * 2 + 1, 1, INK.W);
    P.rect(x - label + 2, y - 7, label * 2 - 3, 1, INK.e);
    P.rect(x - label + 2, y - 5, label * 2 - 5, 1, INK.e);
  }
  if (open) return;
  P.rect(x - 3, top - 4, 7, 5, INK.K);
  P.rect(x - 2, top - 3, 5, 3, INK.B);
  P.rect(x - 2, top - 3, 5, 1, INK.L);
}

/** A tag round the neck of one that needs some care. */
function tag(P, x, top) {
  P.rect(x + 3, top + 4, 9, 10, INK.K);
  P.rect(x + 4, top + 5, 7, 8, INK.y);
  P.rect(x + 7, top + 6, 1, 4, INK.K);
  P.dot(x + 7, top + 11, INK.K);
}

/** Lays one small sheet on another with its middle at `x`, `y`, turned by an angle, dot by dot. */
export function turned(P, sheet, x, y, angle) {
  const [across, down] = [Math.cos(angle), Math.sin(angle)];
  const reach = Math.ceil(Math.hypot(sheet.w, sheet.h) / 2);
  for (let j = -reach; j <= reach; j += 1) {
    for (let i = -reach; i <= reach; i += 1) {
      const dot = sheet.at(Math.round(i * across + j * down + sheet.w / 2), Math.round(j * across - i * down + sheet.h / 2));
      if (dot) P.dot(Math.round(x + i), Math.round(y + j), dot);
    }
  }
}
