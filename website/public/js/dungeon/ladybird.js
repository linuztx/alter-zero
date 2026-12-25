// The biggest bug in the codebase, and what it was all along.
// See docs/distribution/website.md *The page*.
import { INK } from '../paints.js';
import { clamp } from '../pixels.js';
import { CELL, along, bend, unit } from './code.js';
import { under } from './folk.js';

/** It is drawn in a space of its own, this big, in pixels. */
export const SPACE = { w: 684, h: 606 };
/** Where its floor is in that, and where it is hit. */
export const FLOOR = 604;
export const HEART = [226, 440];

const SPOTS = [[-0.5, -0.32, 0.17], [-0.1, -0.52, 0.16], [-0.12, 0.02, 0.18], [0.34, -0.34, 0.18], [0.34, 0.2, 0.17], [-0.52, 0.16, 0.13], [0.72, -0.02, 0.16]];
/** Each leg from the body to its knee to its foot. */
const LEGS = [[306, 470, 248, 396, 224, 590], [380, 500, 356, 420, 330, 604], [470, 512, 526, 430, 498, 606], [560, 500, 640, 410, 630, 600]];
const SKIN = {
  leg: [150, 70, 130], seam: [60, 18, 36], spot: [62, 26, 66], back: [244, 66, 62], belly: [104, 50, 100], ring: [140, 66, 122],
  collar: [176, 54, 92], head: [146, 66, 132], jaw: [250, 206, 140], feeler: [200, 96, 140],
};

/** Prints the ladybird on `bug`, a creature of 76 by 37 characters, by the light of a torch. Returns its eyes: x, y and how big. */
export function ladybird(bug, t, torch) {
  const breath = Math.sin(t / 900);
  const wag = Math.sin(t / 700) * 12;
  const snap = Math.max(0, Math.sin(t / 820)) * 12;
  const head = { x: 196 + Math.sin(t / 1300) * 5, y: 424 + breath * 4 };
  const body = { x: 480, y: 326 + breath * 3, w: 262 + breath * 3, h: 212 + breath * 4 };
  const collar = { x: 286, y: 382 + breath * 3 };
  const at = (x, y) => [head.x + x, head.y + y];
  const feelers = [
    bend([at(-34, -52), at(-46, -150), at(-110, wag - 186), at(-158, wag - 112)]),
    bend([at(12, -62), at(6, -178), at(-40, -262 - wag), at(-122, -236 - wag)]),
  ];
  const jaws = [
    bend([at(-58, 10), at(-128, -6 - snap), at(-158, 48 - snap), at(-116, 76 - snap / 2)]),
    bend([at(-44, 44), at(-76, 86 + snap), at(-116, 118 + snap), at(-84, 78 + snap / 2)]),
  ];

  /** What is at a place: which way it faces, its skin and how it shines. */
  const part = (x, y) => {
    const h = [(x - head.x) / 84, (y - head.y) / 72];
    if (x < head.x - 20 && y > head.y - 60) {
      for (const jaw of jaws) if (jaw.some(([a, b], k) => Math.hypot(x - a, y - b) < 14 - k * 0.62)) return [unit(-0.4, -0.4, 0.8), SKIN.jaw];
    }
    const inHead = h[0] ** 2 + h[1] ** 2;
    if (inHead < 1) return [unit(...h, Math.sqrt(1 - inHead)), SKIN.head];
    const c = [(x - collar.x) / 82, (y - collar.y) / 104];
    const inCollar = c[0] ** 2 + c[1] ** 2;
    if (inCollar < 1) return [unit(...c, Math.sqrt(1 - inCollar)), SKIN.collar];
    const [u, v] = [(x - body.x) / body.w, (y - body.y) / body.h];
    const inBody = u * u + v * v;
    if (inBody < 1 && v < 0.72) return [unit(u, v, Math.sqrt(1 - inBody)), shell(u, v), 0.9];
    if (y > 380) {
      for (const [a, b, c1, d, e, f] of LEGS) {
        if (Math.abs(x - (a + e) / 2) > 90) continue;
        if (Math.abs(y - f + 4) < 10 && Math.abs(x - e + 14) < 26) return [unit(-0.2, -0.8, 0.5), SKIN.leg];
        for (const [from, to, wide] of [[[c1, d], [e, f], 14], [[a, b], [c1, d], 19]]) {
          const [far, k] = along(x, y, ...from, ...to);
          if (far < wide - k * 5) return [unit(-0.55 + (far / wide) * 0.5, -0.4, 0.8), SKIN.leg];
        }
      }
    }
    if (x < 240 && y < 400) {
      for (const feeler of feelers) {
        for (let k = 0; k < feeler.length - 1; k += 1) {
          if (along(x, y, ...feeler[k], ...feeler[k + 1])[0] < 5.8) return [unit(-0.3, 0.3, 0.9), SKIN.feeler];
        }
      }
    }
    return null;
  };

  bug.clear();
  for (let j = 0; j < bug.rows; j += 1) {
    for (let i = 0; i < bug.cols; i += 1) {
      const x = bug.x + i * CELL.w;
      const found = part(x, bug.y + j * CELL.h);
      if (!found) continue;
      const [normal, skin, gloss] = found;
      bug.shade(i, j, normal, skin, torch, t, { gloss, fill: clamp(1.24 - (x - 180) / 760, 0.34, 1) });
    }
  }
  return { eyes: [[...at(-42, -14), 6], [...at(24, -20), 7], [...at(-6, -52), 3]] };
}

/** Its wing cases, with a seam between them and spots on both, over a striped belly. */
function shell(u, v) {
  if (v > 0.5) return Math.floor((v + u * 0.05) * 15) & 1 ? SKIN.belly : SKIN.ring;
  if (Math.abs(v + 0.72 - (u + 0.15) ** 2 * 0.5) < 0.035) return SKIN.seam;
  return SPOTS.some(([a, b, r]) => Math.hypot(u - a, (v - b) * 0.84) < r) ? SKIN.spot : SKIN.back;
}

const SEMICOLON = [
  '..KKKKK..', '.KYYYYyK.', '.KYKyKyK.', '.KyKyKyK.', '.KyyyyzK.', '.KyyzzzK.', '..KKKKK..', '.........',
  '..KKKKK..', '.KYYYYyK.', '.KyyyyzK.', '.KyyyyzK.', '..KKyyzK.', '..KyyzK..', '.KzzzK...', '.KKKK....',
];

/** One semicolon, on foot. `hop` is how high it jumps for joy. */
export function semicolon(P, x, y, t, { still = false, hop = 1 } = {}) {
  const up = still ? 0 : Math.floor(Math.abs(Math.sin(t / 150)) * hop);
  const left = Math.round(x) - 4;
  const top = Math.round(y) - 18 - up;
  const step = !still && Math.floor(t / 150) % 2;
  under(P, left + 4, Math.round(y), 7);
  P.rect(left + 2, top + 15, 1, step ? 3 : 2, INK.Y);
  P.rect(left + 6, top + 13, 1, step ? 4 : 5, INK.Y);
  P.art(SEMICOLON, INK, left, top);
  if (!still && Math.floor(t / 260) % 13 === 0) P.rect(left + 2, top + 2, 5, 1, INK.y);
}
