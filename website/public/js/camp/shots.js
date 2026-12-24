// What the trail camera saw, painted small. `camera.js` develops each one in
// letters. See docs/distribution/website.md *The page*.
import { CREST } from '../mascots.js';
import { INK, SEAM, ramp } from '../paints.js';
import { grain, ink, pickInk, rnd } from '../pixels.js';
import { swell } from './nature.js';
import { CLOTH, LUNCH, RACCOON, large, tent } from './props.js';
import { fillLoops } from './shadows.js';

/** How big a negative is, in dots. */
export const NEGATIVE = [176, 96];

const PALE = ink('#f2fff2');
const NIGHT = ink('#0c1a14');
const WOOD = ramp('DxXK');

/** Lights up whatever `where` reaches, more the nearer it is: that gives a share from 0 to 1. */
const light = (P, c, where) => (x, y) => (where(x, y) > grain(x, y) ? c : P.at(x, y));

function wood(P, seed) {
  for (let x = 0; x < P.w; x += 1) {
    const ground = 78 + swell(x, 0.06, 1.4, seed);
    for (let y = 0; y < P.h; y += 1) {
      P.dot(x, y, y > ground ? pickInk(WOOD, 0.3 + (y - 78) * 0.06 + rnd(x >> 1, y) * 1.5, x, y) : NIGHT);
    }
  }
  for (let i = 0; i < 11; i += 1) {
    const x = rnd(i, seed) * P.w;
    const wide = 3 + rnd(i, seed + 1) * 7;
    const near = rnd(i, seed + 2);
    for (let y = 0; y < 80; y += 1) {
      for (let j = 0; j < wide; j += 1) {
        P.dot(x + j, y, pickInk(WOOD, 1 + near * 1.3 + j / wide + (rnd(Math.floor(x + j), y >> 2) - 0.5), x + j, y));
      }
    }
  }
}

const LAMP = ['.KKKK.', 'KWWWWK', 'KWWWWK', 'KWWWWK', '.KKKK.'];
const TICK = ['...K', '..KK', 'K.K.', '.K..'];
const CROSS = ['K..K', '.KK.', '.KK.', 'K..K'];
const BIG_TICK = ['....K', '...KK', 'K.KK.', 'KKK..', '.K...'];
const MUG = ['KKKKK..', 'KWWWKK.', 'KWWWK.K', 'KWWWKK.', 'KKKKK..'];

/** By the name on its button (`data-shot`): when it was taken, what is said about it, and what it shows. */
export const SHOTS = {
  up: {
    time: '03:15',
    note: 'Up he gets. Nobody had to ask.',
    seen: 'Crest leaves his tent with a lantern.',
    paint(P) {
      wood(P, 3);
      tent(P, { x: 42, base: 82, half: 30, high: 50, deep: 40, cloth: CLOTH.gold, lit: true });
      P.disc(156, 62, 26, light(P, INK.d, (x, y) => (1 - Math.hypot(x - 156, y - 62) / 26) * 1.3));
      P.mascot(CREST.right, 100, 56, 2, PALE, SEAM);
      P.rect(136, 62, 14, 2, PALE);
      large(P, LAMP, 148, 58, 3);
    },
  },
  tests: {
    time: '03:16',
    note: 'One test is red. He has seen it.',
    seen: 'Crest reads a long list of test results by headlamp.',
    paint(P) {
      wood(P, 8);
      const beam = light(P, INK.d, (x) => (1.25 - (x - 78) / 150) * 0.62);
      fillLoops(P, [[[78, 40], [176, 2], [176, 92]]], (x, y) => (y > 86 ? P.at(x, y) : beam(x, y)));
      P.mascot(CREST.right, 36, 54, 2, PALE, SEAM);
      P.rect(42, 58, 34, 3, INK.x);
      P.box(70, 53, 9, 9, ramp('WWs'), INK.K);
      P.rect(106, 8, 46, 80, INK.K);
      P.rect(108, 8, 42, 78, PALE);
      for (let i = 0; i < 9; i += 1) {
        const red = i === 5;
        const y = 13 + i * 8;
        P.rect(124, y + 1, red ? 22 : 12 + rnd(i, 4) * 10, 3, red ? INK.K : INK.D);
        large(P, red ? CROSS : TICK, 112, y - 1, 2);
      }
    },
  },
  thief: {
    time: '03:31',
    note: 'Not ours.',
    seen: 'A raccoon looks straight into the lens with a sandwich.',
    paint(P) {
      wood(P, 5);
      P.disc(88, 50, 62, light(P, INK.x, (x, y) => 1 - Math.hypot(x - 88, y - 50) / 62));
      large(P, RACCOON, 25, -3, 7, { Y: PALE, X: PALE, S: PALE, D: INK.x });
      large(P, LUNCH, 53, 72, 5, { L: PALE, l: INK.s, b: INK.s, t: INK.D, G: INK.x, g: INK.D });
      for (const x of [38, 120]) P.rect(x, 78, 18, 15, INK.K);
    },
  },
  report: {
    time: '04:02',
    note: 'Report on the table. Back to bed.',
    seen: 'A report lies on a table, and Crest is asleep.',
    paint(P) {
      wood(P, 12);
      P.rect(6, 66, 88, 6, INK.s);
      P.rect(6, 72, 88, 3, INK.x);
      for (const x of [14, 80]) P.rect(x, 75, 6, 18, INK.D);
      P.rect(20, 28, 48, 40, INK.K);
      P.rect(22, 26, 44, 41, PALE);
      [28, 20, 32, 24].forEach((long, i) => P.rect(27, 32 + i * 5, long, 2, INK.D));
      large(P, BIG_TICK, 44, 52, 3);
      large(P, MUG, 72, 51, 3);
      P.mascot(CREST.asleep, 116, 60, 2, PALE, SEAM);
      for (const [x, y, u] of [[152, 50, 1], [160, 36, 2], [148, 14, 3]]) zed(P, x, y, u);
    },
  },
};

/** A Z heavy enough to be read in letters. */
function zed(P, x, y, u) {
  P.rect(x, y, 5 * u, u, PALE);
  for (const i of [0, 1]) P.line(x + 5 * u - 1 - i, y + u, x + i, y + 4 * u, PALE);
  P.rect(x, y + 4 * u, 5 * u, u, PALE);
}
