// The last way across: it has stopped raining, so the washing goes out. See
// docs/distribution/website.md *The page*.
import { INK, shades } from '../../paints.js';
import { ease, ink, lerp, mixInk } from '../../pixels.js';
import { sky, towers } from '../night.js';
import { strand } from '../noodle.js';
import { MITTEN } from '../strangers.js';

const DAWN = shades('#3a2a6a', '#6b3f86', '#a8578f', '#e07f86', '#ffb084', '#ffd9a0');
const [WALL, EDGE] = shades('#5a3372', '#7a4484');
const EARLY = shades('#ffd98a', '#ffb0a0');
const POLES = [0.12, 0.88];

/** What hangs on it: colour, width, height, and what it is, if it is more than a cloth. */
const WASHING = [
  ['#ff5a52', 13, 14], ['#a9ec5e', 11, 14, 'shirt'], ['#cdb3f0', 21, 13, 'mittens'], ['#2a3a86', 16, 14, 'curtain'],
  ['#fff6e6', 10, 11, 'shorts'], ['#fff6e6', 14, 14, 'towel'], ['#53b8ff', 11, 11, 'shorts'], ['#fff6e6', 9, 10],
].map(([c, w, h, what]) => ({ own: ink(c), shade: mixInk(ink(c), INK.R, 0.35), w, h, what }));

export class Washing {
  alley(P) {
    const { w: W, h: H } = P;
    sky(P, H + 14, DAWN);
    towers(P, H, 91, { wall: WALL, edge: EDGE, lights: EARLY, low: 4, high: 14, wide: 26, lit: 0.08 });
    for (const pole of POLES) {
      const x = Math.round(W * pole);
      P.rect(x - 1, 5, 4, H, INK.K);
      P.rect(x, 6, 2, H, INK.b);
      P.rect(x - 5, 6, 12, 2, INK.K);
    }
  }

  play(P, { t, foot, from, to, pointer, eaten }) {
    const [a, b] = POLES.map((pole) => Math.round(P.w * pole));
    const line = (x) => {
      const k = (x - a) / (b - a);
      return 7 + 24 * k * (1 - k);
    };
    const count = Math.min(WASHING.length, Math.floor((b - a - 10) / 24));
    const hung = WASHING.slice(0, count).map((cloth, i) => {
      const x = Math.round(a + 10 + ((i + 0.3) * (b - a - 14)) / count);
      return { cloth, x, y: line(x + cloth.w / 2) };
    });
    hung.forEach(({ cloth, x, y }, i) => {
      if (eaten) {
        // It has come down
        P.rect(x, foot - 4, cloth.w + 3, 5, INK.K);
        P.rect(x + 1, foot - 3, cloth.w + 1, 4, cloth.own);
      } else {
        hang(P, cloth, x, Math.round(y) + 1, (down) => Math.round((Math.sin(t / 420 + i + down * 0.2) * (pointer ? 2.4 : 1) * down) / cloth.h));
      }
    });
    if (eaten) return;
    const path = [[from, 0]];
    for (let i = 1; i <= 5; i += 1) path.push([lerp(from, b, i / 5), lerp(0, 7, i / 5)]);
    for (let i = 1; i <= 20; i += 1) path.push([lerp(b, a, i / 20), line(lerp(b, a, i / 20))]);
    for (let i = 1; i <= 6; i += 1) path.push([lerp(a, to, ease(i / 6)), lerp(7, P.h, (i / 6) ** 1.4)]);
    strand(P, path, 1.1);
    // The pegs
    for (const { cloth, x, y } of hung) for (const at of [x + 2, x + cloth.w - 3]) P.rect(at, Math.round(y) - 2, 1, 4, INK.p);
  }
}

/** One piece of it. `sway` says how far a row is blown to the side. */
function hang(P, { own, shade, w, h, what }, x, y, sway) {
  for (let j = 0; j < h; j += 1) {
    const left = x + sway(j);
    if (what === 'mittens') {
      P.art([MITTEN[j]], INK, left, y + j);
      P.art([MITTEN[j]], INK, left + 11, y + j, true);
      continue;
    }
    for (let i = -1; i <= w; i += 1) {
      if (what === 'shorts' && j > h - 4 && Math.abs(i - w / 2) < 2) continue;
      let c = own;
      if (i < 0 || i === w || j === h - 1) c = INK.K;
      else if (what === 'shirt' && j % 4 === 1) c = INK.W;
      else if (i > w - 4) c = shade;
      P.dot(left + i, y + j, c);
    }
    // It belongs to somebody with four arms
    if (what === 'shirt' && (j === 1 || j === 7)) {
      sleeve(P, left - 1, y + j, -1, own);
      sleeve(P, left + w, y + j, 1, shade);
    }
    if (what === 'curtain' && j > 4 && j < 10) for (const i of [4, 5, w - 6, w - 5]) P.dot(left + i, y + j, INK.W);
    if (what === 'towel') for (let i = 0; i < w; i += 1) if (Math.hypot(i - w / 2 + 0.5, j - 6.5) < 3.4) P.dot(left + i, y + j, INK.t);
  }
}

function sleeve(P, x, y, side, c) {
  for (let j = 0; j < 5; j += 1) for (let i = 0; i < 5; i += 1) P.dot(x + side * i, y + j + (i >> 1), i === 4 || j === 0 || j === 4 ? INK.K : c);
}
