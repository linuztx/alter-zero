// The patch everybody goes home with. It is sewn from what they did up there, so
// no two are alike. See docs/distribution/website.md *The page*.
import { CREST } from '../mascots.js';
import { DUST, INK, SEAM, TINT, shades } from '../paints.js';
import { mixInk, pickInk } from '../pixels.js';
import { ROOMS } from './rooms.js';

/** Dots from one side of it to the other. */
export const PATCH = 58;
const MID = PATCH / 2;
const [NIGHT, UNLIT] = shades('#1b1a44', '#38366a');
/** Where there is a star for each problem, from the middle. */
const STARS = [[-10, -9], [0, -14], [10, -9]];

/** Cloth: every other thread is a little darker. */
const weave = (c, x, y) => ((x + y * 2) % 4 < 2 ? c : mixInk(c, INK.K, 0.13));

function cloth(x, y) {
  const [dx, dy] = [x + 0.5 - MID, y + 0.5 - MID];
  const d = Math.hypot(dx, dy);
  if (d > 27.8) return INK.K;
  // Thread goes round the edge at a slant
  if (d > 24.6) return Math.floor((Math.atan2(dy, dx) * 26) / Math.PI + d * 0.4 + 90) % 2 ? INK.o : INK.O;
  if (d > 23.6) return INK.P;
  const ground = 7 + Math.sin(dx * 0.22) * 1.2;
  if (dy <= ground) return weave(NIGHT, x, y);
  return weave(pickInk(DUST, 1 + (dx + 20) / 18 - (dy < ground + 1.6 ? 1 : 0), x, y), x, y);
}

function star(P, x, y, lit) {
  const c = lit ? INK.y : UNLIT;
  P.rect(x - 1, y, 3, 1, c);
  P.rect(x, y - 1, 1, 3, c);
  if (lit) for (const [i, j] of [[0, -2], [0, 2], [-2, 0], [2, 0]]) P.dot(x + i, y + j, c);
}

export function sew(P, { rooms, mended, homes, charted, tuned, prints }) {
  for (let y = 0; y < PATCH; y += 1) {
    for (let x = 0; x < PATCH; x += 1) if (Math.hypot(x + 0.5 - MID, y + 0.5 - MID) <= 28.8) P.dot(x, y, cloth(x, y));
  }
  // A light for every room, in an arch
  ROOMS.forEach((room, i) => {
    const a = -2.75 + (i * 2.36) / (ROOMS.length - 1);
    P.rect(Math.round(MID + Math.cos(a) * 21.2) - 1, Math.round(MID + Math.sin(a) * 21.2) - 1, 2, 2, rooms.has(room) ? INK.Y : UNLIT);
  });
  STARS.forEach(([x, y], i) => star(P, MID + x, MID + y, mended.size > i));
  if (homes) {
    P.disc(MID - 17, MID - 1, 3.6, INK.o);
    P.disc(MID - 17, MID - 1, 2.2, INK.K);
    P.rect(MID - 22, MID - 1, 11, 1, INK.Y);
  }
  if (charted) {
    P.rect(MID + 15, MID - 1, 1, 10, INK.w);
    P.rect(MID + 16, MID - 1, 5, 3, INK.o);
  }
  if (tuned) {
    P.line(MID - 14, MID + 9, MID - 11, MID + 1, INK.w);
    P.dot(MID - 11, MID, INK.t);
  }
  for (let i = 0; i < Math.min(9, prints); i += 1) P.rect(MID - 13 + i * 3.2, MID + 13 + (i % 2) * 2, 1, 2, DUST[6]);
  P.mascot(CREST.right, MID - 9, MID - 3, 1, TINT.crest, SEAM);
}
