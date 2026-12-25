// Who is at the stall: the cook with his band, his guests, a raccoon that pays
// next week and a cat, and the lanterns and umbrellas they stand under.
// See docs/distribution/website.md *How it is drawn*.
import { CAST, CREST } from '../mascots.js';
import { INK, SEAM, TINT, ramp, shades } from '../paints.js';
import { Pix, ink, lerp, mixInk, pickInk } from '../pixels.js';
import { halo } from './night.js';

/** The cloth round his head: white, with a red dot over his nose and a knot at the back. */
function band(P, x, y, u) {
  if (u < 2) {
    P.rect(x + 1, y + 2, 16, 1, INK.W);
    P.rect(x + 8, y + 2, 2, 1, INK.t);
    P.rect(x + 17, y + 2, 2, 1, INK.W);
    P.dot(x + 18, y + 3, INK.w);
    return;
  }
  P.rect(x + 0.5 * u, y + 2 * u, 17 * u, 1.5 * u, INK.W);
  P.rect(x + 0.5 * u, y + 3 * u, 17 * u, 0.5 * u, INK.w);
  P.rect(x + 8 * u, y + 2 * u, 2 * u, 1.5 * u, INK.t);
  P.rect(x + 17.5 * u, y + 1.5 * u, 1.5 * u, u, INK.W);
  P.rect(x + 18 * u, y + 2.5 * u, u, 1.5 * u, INK.w);
}

/** Crest at work, `u` dots to a dot of his. */
export function cook(P, x, y, u, art = CREST.rest) {
  const [left, top] = [Math.round(x), Math.round(y)];
  P.mascot(art, left, top, u, TINT.crest, SEAM);
  band(P, left, top, u);
}

export const guest = (P, who, x, y, u = 1, art = CAST[who]) => P.mascot(art, x, y, u, TINT[who], SEAM);

/** Crest by himself, as he stands beside his name at the top of the page. */
export function portrait() {
  const P = new Pix(20, 14);
  P.mascot(CREST.right, 1, 1, 1, TINT.crest, SEAM);
  return P;
}

/** The cloth of an umbrella, `half` dots to either side of `x` and `tall` high, over what `hem` says its edge is like. */
export function canopy(P, x, y, light, dark, half, tall, shine, hem) {
  for (let j = 0; j < tall; j += 1) {
    const h = Math.round(Math.sqrt(1 - ((tall - j) / (tall + 0.6)) ** 2) * half);
    for (let i = -h; i <= h; i += 1) {
      let c = light;
      if (Math.abs(i) === h || j === 0) c = INK.K;
      else if (i < -h / 3) c = mixInk(light, INK.W, shine);
      else if (i > h / 2) c = dark;
      P.dot(x + i, y + j, c);
    }
  }
  for (let i = -half; i <= half; i += 1) P.dot(x + i, y + tall, hem(i) ? INK.K : dark);
}

/** An umbrella on its stick. */
export function brolly(P, x, y, light, dark, half = 11, tall = 7) {
  canopy(P, x, y, light, dark, half, tall, 0.28, (i) => Math.abs(i % 6) < 2);
  P.rect(x, y - 2, 1, 2, INK.K);
  P.rect(x, y + tall + 1, 1, half + 3, INK.K);
}

const PAPER = shades('#fff0a8', '#ffb84a', '#ff6a3c', '#d8323c');
const RIB = mixInk(INK.T, ink('#ffb84a'), 0.25);

/** A red paper lantern that hangs from above `x`, `y`, blown `sway` dots to the side. */
export function lantern(P, x, y, sway = 0, r = 7) {
  const mid = x + sway;
  halo(P, mid, y, r * 3.4, ink('#ff7a3c'), 0.7);
  P.rect(x, y - r - 3, 1, 4, INK.K);
  P.oval(mid, y, r, r + 0.4, INK.K);
  P.oval(mid, y, r - 1, r - 0.6, (a, b) => pickInk(PAPER, (Math.hypot(a - mid, (b - y) * 0.7) * 0.62 * 7) / r, a, b));
  for (const down of [-3, 0, 3]) P.rect(mid - r + 2, y + down, r * 2 - 3, 1, RIB);
  for (const down of [-r, r]) P.rect(mid - 3, y + down, 7, 1, INK.K);
  P.rect(mid, y + r + 1, 1, 3, INK.t);
}

const COON = [
  '..KK..........KK..', '.KddK........KddK.', '.KdDdKKKKKKKKdDdK.', '.KddddddddddddddK.', 'KdddsssddddsssdddK', 'KdssKKKKddKKKKssdK', 'KdKKKYXKssKYXKKKdK',
  'KdKKKKKKssKKKKKKdK', 'KdsKKKKSSSSKKKKsdK', '.KdsSSSSKKSSSSsdK.', '..KdSSSSKKSSSSdK..', '...KKdSSSSSSdKK...', '.....KKKKKKKK.....',
];
const [BACK, BELLY] = [ramp('dDx'), ramp('Ss')];

/** Its tail, from the root to the tip: rings on a dark line that is `wide` dots thick. Each point is [x, y, how thick it is there]. */
function tail(P, points, wide, stripe) {
  points.forEach(([x, y, r]) => P.disc(x, y, r + wide, INK.K));
  points.forEach(([x, y, r], i) => P.disc(x, y, r, Math.floor(i / stripe) % 2 ? INK.K : INK.d));
}

/** Sits up, 29 dots tall. */
export function raccoon(P, x, y, { flipped = false, asleep = false } = {}) {
  const side = flipped ? -1 : 1;
  const root = x + (flipped ? 0 : 17);
  tail(P, Array.from({ length: 14 }, (_, i) => {
    const k = i / 13;
    return [root + side * (3 + k * 9), y + 24 - Math.sin(k * 2.1) * 11, 3.4 - k * 1.1];
  }), 1, 3);
  P.disc(x + 8.5, y + 19, 9.2, INK.K);
  P.disc(x + 8.5, y + 19, 8.2, (a, b) => pickInk(BACK, 0.4 + (a - x) / 14 + (b - y - 16) / 14, a, b));
  P.disc(x + 8.5, y + 22, 4.6, (a, b) => pickInk(BELLY, 0.2 + (b - y - 18) / 9, a, b));
  P.rect(x + 2, y + 27, 5, 2, INK.K);
  P.rect(x + 11, y + 27, 5, 2, INK.K);
  P.art(COON, INK, x, y, flipped);
  if (asleep) for (const eye of [5, 11]) P.rect(x + eye, y + 6, 2, 1, INK.K);
}

/** Rolled up on the ground at `foot` with its tail round it, `up` or down with its breath. */
export function curled(P, x, foot, up = 0) {
  const [mid, by] = [x + 26, foot - 8 - up * 0.5];
  P.oval(mid, by, 16.5, 8.6, INK.K);
  P.oval(mid, by, 15.5, 7.6, (a, b) => pickInk(BACK, 0.3 + (a - mid + 15) / 30 + (b - by + 6) / 11, a, b));
  tail(P, Array.from({ length: 27 }, (_, i) => {
    const k = i / 26;
    return [lerp(mid + 13, x + 15, k), foot - 3.5 - Math.sin((1 - k) * 1.5) * 3, 3.2 - k * 1.2];
  }), 1, 4);
  P.art(COON, INK, x, foot - 13);
  for (const eye of [5, 11]) P.rect(x + eye, foot - 7, 2, 1, INK.K);
}

const CAT = [
  'K........K......', 'KoK....KoK......', 'KooKKKKooK......', 'KoooooooooK.....', 'KoKyooKyooK.....', 'KoKKooKKooK.....', 'KooopHooooKKKK..', 'KWoWKKWoWooooooK',
  '.KWWWWWWoooPooPK', '.KoWWWWooPooPooK',
];
const DOZING = CAT.map((row, i) => ({ 4: 'KoKKooKKooK.....', 5: 'KoooooooooK.....' })[i] ?? row);

/** The cat, `u` dots to a dot of its own. */
export function cat(P, x, y, { asleep = false, flipped = false, u = 1 } = {}) {
  const [left, top] = [Math.round(x), Math.round(y)];
  (asleep ? DOZING : CAT).forEach((row, j) => [...row].forEach((letter, i) => {
    if (INK[letter]) P.rect(left + (flipped ? row.length - 1 - i : i) * u, top + j * u, u, u, INK[letter]);
  }));
}
