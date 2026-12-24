// Park signs: planks nailed to posts, with a heading or the install command on
// them. See docs/distribution/website.md *How it is drawn*.
import { lay } from '../page.js';
import { INK, ramp } from '../paints.js';
import { pickInk, rnd } from '../pixels.js';

const PLAIN = ramp('bnNNmM');
/** Darker wood, for a sign with more to read on it. */
const DARK = ramp('nNNmmM');
const POST = ramp('BbnNm');
/** How wide a post is, in dots. */
const THICK = 7;

export class Signs {
  constructor(camp) {
    camp.root.querySelectorAll('.sign canvas, .board canvas').forEach((canvas, i) => {
      const sign = canvas.parentNode;
      const wood = sign.matches('.board') ? DARK : PLAIN;
      camp.stage.play(canvas, 0, () => {
        const { g, s, P } = camp.paper(canvas);
        // As much of the picture as hangs below the sign is posts
        planks(P, Math.round((canvas.clientHeight - sign.clientHeight) / s), wood, 2 + i * 3);
        lay(g, P, s);
      });
    });
  }
}

/** Covers a sheet with planks, down to `foot` dots of posts at its bottom. No two seeds have the same grain. */
export function planks(P, foot, wood, seed) {
  const bottom = P.h - foot;
  const n = Math.max(1, Math.round(bottom / 17));
  if (foot) for (const x of [Math.round(P.w * 0.1), Math.round(P.w * 0.9) - THICK]) post(P, x, bottom, seed);
  for (let i = 0; i < n; i += 1) {
    const top = Math.round((bottom * i) / n);
    const end = Math.round((bottom * (i + 1)) / n);
    const left = i % 2;
    const right = P.w - 1 - (rnd(i, seed) > 0.5 ? 1 : 0);
    plank(P, { i, left, right, top, end, bottom, wood, seed });
    for (const x of [left + 4, right - 5]) {
      const y = Math.round((top + end) / 2);
      P.rect(x, y - 1, 2, 2, INK.s);
      P.dot(x + 1, y, INK.D);
    }
  }
}

function post(P, x, bottom, seed) {
  for (let y = 0; y < P.h; y += 1) {
    // Darkest right under the planks
    const shade = y > bottom && y < bottom + 4 ? 1.4 : 0;
    for (let i = 0; i < THICK; i += 1) {
      const c = pickInk(POST, i * 0.55 + (rnd(i + seed, y >> 2) - 0.5) * 0.9 + shade, x + i, y);
      P.dot(x + i, y, i === 0 || i === THICK - 1 ? INK.K : c);
    }
  }
}

function plank(P, { i, left, right, top, end, bottom, wood, seed }) {
  const knotX = Math.round(P.w * (0.12 + rnd(i, seed + 4) * 0.76));
  const knotY = Math.round((top + end) / 2);
  for (let y = top; y < end; y += 1) {
    const edge = (y === top || (i === 0 && y === 1) ? -1.7 : 0) + (y === end - 1 ? 2.4 : 0);
    // The ends are splintered, but not at the corners
    const splinters = y > top + 1 && y < end - 1;
    for (let x = left; x <= right; x += 1) {
      const chipped = (x < left + 2 && rnd(y, i + seed) > 0.72) || (x > right - 2 && rnd(y, i + 9 + seed) > 0.72);
      if (chipped && splinters) {
        P.dot(x, y, x === left || x === right ? 0 : INK.K);
        continue;
      }
      if (x === left || x === right || y === 0 || y === bottom - 1) {
        P.dot(x, y, INK.K);
        continue;
      }
      const dx = (x - knotX) / 5;
      const dy = (y - knotY) / 2.2;
      const off = dx * dx + dy * dy;
      // The grain runs along the plank and bends round its knot
      const bend = Math.exp(-off * 0.35) * 2.4 * Math.sign(dy || 1);
      const line = Math.sin((y + bend) * 1.9 + i * 7 + Math.sin(x * 0.05 + i) * 1.5);
      let c = pickInk(wood, 1.9 + line * 0.55 + (rnd(x >> 3, y + i * 40) - 0.5) * 0.8 + edge, x, y);
      if (off < 1.1) c = INK.n;
      if (off < 0.5) c = INK.m;
      P.dot(x, y, c);
    }
  }
}
