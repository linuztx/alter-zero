// The ship round its rooms: a lander like his, only sawn through from top to
// bottom. What was cut is orange. See docs/distribution/website.md *How it is
// drawn*.
import { FOIL, HULL, INK } from '../paints.js';
import { pickInk } from '../pixels.js';
import { HIGH, WIDE } from './indoors.js';

/** How thick the cut is, in dots. */
const CUT = 5;

/** Paints the ship round `rooms`, which are boxes in dots: two at the top and the others below them. It stands on the row `foot`. */
export function hull(P, rooms, foot, small) {
  const [left, right] = [Math.min(...rooms.map(({ x }) => x)) - CUT, Math.max(...rooms.map(({ x, w }) => x + w)) + CUT];
  const [first, second, below] = rooms;
  const last = rooms.at(-1);
  const top = { from: first.x - CUT, to: second.x + second.w + CUT, y: first.y - 4 };
  const belly = { from: left, to: right, y: below.y - CUT };
  const floor = last.y + last.h;

  legs(P, { left, right, floor, foot, small });
  engine(P, Math.round((left + right) / 2), floor + 6, foot - 3);
  foil(P, left, right, floor);
  skin(P, belly.from, belly.y, right - left, floor - belly.y);
  for (let x = left; x < right; x += 1) for (const y of [belly.y, floor - 1]) if ((x + y) % 4 === 0) P.dot(x, y + 1, INK.P);
  skin(P, top.from, top.y, top.to - top.from, below.y - top.y - 2);
  for (let y = top.y; y < floor; y += 1) {
    const { from, to } = y < belly.y ? top : belly;
    if (y % 4 === 0) for (const x of [from + 1, to - 2]) P.dot(x, y, INK.P);
    P.dot(from, y, INK.O);
  }
  roof(P, top, small);
  for (const { x, y, h } of rooms) {
    P.rect(x - 1, y - 1, WIDE + 2, h + 2, INK.K);
    // The sign under the room, where its name goes
    P.rect(x, y + HIGH + 1, WIDE, h - HIGH - 1, INK.W);
    P.rect(x, y + h - 1, WIDE, 1, INK.l);
  }
}

function skin(P, x, y, w, h) {
  P.rect(x - 1, y - 1, w + 2, h + 2, INK.K);
  P.rect(x, y, w, h, INK.o);
}

function legs(P, { left, right, floor, foot, small }) {
  const mid = Math.round((left + right) / 2);
  const places = small
    ? [[left + 12, left - 1], [right - 13, right]]
    : [[left + 16, left + 2], [mid - 30, mid - 36], [mid + 30, mid + 36], [right - 17, right - 3]];
  const inks = [INK.K, INK.Y, INK.y, INK.y, INK.z, INK.K];
  for (const [from, to] of places) {
    inks.forEach((c, i) => P.line(from + i - 2, floor + 6, to + i - 2, foot - 3, c));
    P.rect(to - 7, foot - 4, 16, 5, INK.K);
    P.rect(to - 6, foot - 4, 14, 2, INK.y);
    P.rect(to - 6, foot - 2, 14, 1, INK.Z);
  }
}

function engine(P, mid, y, foot) {
  for (let j = 0; y + j < foot; j += 1) {
    const half = 9 + j * 0.8;
    for (let i = -Math.round(half) - 1; i <= half + 1; i += 1) P.dot(mid + i, y + j, Math.abs(i) > half ? INK.K : pickInk(HULL, (i / half + 1) * 1.9, mid + i, j));
  }
}

/** The crumpled skirt all round the foot of the ship. */
function foil(P, left, right, y) {
  P.rect(left - 2, y, right - left + 4, 9, INK.K);
  for (let j = 0; j < 7; j += 1) {
    for (let i = -1; i <= right - left; i += 1) {
      const crease = Math.sin(i * 0.7 + j * 1.4) + Math.sin(i * 0.27 - j * 0.8);
      P.dot(left + i, y + 1 + j, pickInk(FOIL, 0.9 + crease * 0.6 + i / (right - left), left + i, j));
    }
  }
}

/** A round roof with an aerial and a dish on it. */
function roof(P, { from, to, y }, small) {
  const [mid, half, tall] = [Math.round((from + to) / 2), (to - from) / 2, small ? 9 : 14];
  for (let j = 0; j < tall; j += 1) {
    const wide = half * Math.sqrt(1 - (1 - (j + 1) / tall) ** 2 * 0.82);
    for (let i = Math.round(-wide); i < wide; i += 1) {
      const edge = i < 1 - wide || i > wide - 2 || j === 0;
      P.dot(mid + i, y - tall + j, edge ? INK.K : pickInk(HULL, (i / wide + 1) * 1.7 + 0.1, mid + i, j));
    }
  }
  P.rect(from - 1, y - 1, to - from + 2, 1, INK.K);
  P.rect(mid - Math.round(half * 0.55), y - tall - (small ? 5 : 10), 1, small ? 8 : 14, INK.K);
  const [x, up] = [mid + Math.round(half * 0.5), y + 4 - tall - (small ? 4 : 7)];
  for (let i = -5; i <= 5; i += 1) {
    const bend = Math.round((1 - (i / 5) ** 2) * 4);
    [INK.S, INK.d, INK.K].forEach((c, j) => P.dot(x + i, up + bend - 3 + j, c));
  }
  P.line(x, up + 1, x + 2, up - 4, INK.K);
  P.dot(x + 2, up - 5, INK.t);
  P.rect(x - 1, up + 3, 3, tall >> 1, INK.K);
}
