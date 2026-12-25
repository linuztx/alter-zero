// What all the rooms of the ship have: walls, a lamp, and somebody who has taken
// their suit off. See docs/distribution/website.md *How it is drawn*.
import { CAST, DOZE, blocks } from '../mascots.js';
import { INK, SEAM, TINT } from '../paints.js';
import { Pix, grain, ink, mixInk } from '../pixels.js';

/** How big a room is, in dots. */
export const [WIDE, HIGH] = [38, 26];

const DARK = ink('#17142c');

/** Where a wall has its second paint: planks, dots, boards, slanted lines or tiles. */
const PAPERS = [
  (u, v) => ((u + 1) >> 2) & 1,
  (u, v) => u % 6 === 2 && v % 6 === 2,
  (u, v) => v % 8 === 7,
  (u, v) => (u + v) % 9 === 0,
  (u, v) => u % 9 === 8 || v % 9 === 8,
];

/** The room as its builders left it, with walls of two `paints`: dark, `lit`, or with somebody looking in `now`. */
export function walls([light, own], paper, { lit, now }) {
  const P = new Pix(WIDE, HIGH);
  const floor = HIGH - 5;
  for (let v = 0; v < HIGH; v += 1) {
    for (let u = 0; u < WIDE; u += 1) {
      let c = PAPERS[paper % PAPERS.length](u, v) ? own : light;
      if (v > floor) c = mixInk(own, INK.n, 0.25);
      if (v === floor) c = mixInk(own, INK.K, 0.4);
      // How far it is from the lamp
      const far = Math.hypot((u - WIDE / 2) / 1.5, v) / 22;
      if (!lit) c = mixInk(c, DARK, far > 0.8 && grain(u, v) < 0.5 ? 0.78 : 0.7);
      else if (far > 0.75 && grain(u, v) < (far - 0.75) * 1.5) c = mixInk(c, INK.n, 0.3);
      if (lit && now && far < 0.4 && grain(u, v) > far * 2.4) c = mixInk(c, INK.w, 0.6);
      P.dot(u, v, c);
    }
  }
  const mid = WIDE / 2;
  P.rect(mid - 3, 0, 6, 2, INK.K);
  P.rect(mid - 2, 0, 4, 1, lit ? INK.w : INK.D);
  if (lit) P.rect(mid - 2, 1, 4, 1, INK.y);
  return P;
}

const tall = (art) => blocks(art).reduce((most, [, y, , h]) => Math.max(most, y + h), 0);

/** Somebody with their feet on the row `floor`, and their left side at `x`. */
export function standing(P, who, art, x, floor = HIGH) {
  P.mascot(art, x, floor - tall(art), 1, TINT[who], SEAM);
}

/** Their face at `t`: they blink now and then, and never two of them at once. */
export const awake = (who, t, turn) => (Math.floor(t / 300 + turn * 5) % 13 === 0 ? DOZE : CAST)[who];
