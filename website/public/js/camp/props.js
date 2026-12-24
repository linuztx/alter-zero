// What stands about the camp, and who comes by.
// See docs/distribution/website.md *How it is drawn*.
import { INK, ramp } from '../paints.js';
import { clamp, grain, pickInk, rnd } from '../pixels.js';
import { stone } from './nature.js';

/** Tent canvas: light, own colour, three shades and the lining. */
export const CLOTH = {
  orange: ramp('OopPrR'), gold: ramp('YyzZnN'), blue: ramp('UucVfX'), plum: ramp('FHAfKK'), olive: ramp('GghijJ'),
};
const STRIPE = ramp('Yyz');
const LAMPLIT = ramp('YyzZrR');
const DARK = ramp('RMq');

/**
 * A tent seen from its door, its roof running back to the right. `x`, `base` is
 * the middle of the doorstep, and `half` how wide the door's side is from there.
 * `up` is how far it has been raised, from 0 to 1, and `sway` rocks its top.
 * Returns where the pole comes out.
 */
export function tent(P, { x, base, half, high, deep, cloth, up = 1, sway = 0, lit = false }) {
  const H = Math.max(3, Math.round(high * up));
  const top = base - H;
  const fall = Math.round(deep * 0.16);
  const edge = (y) => Math.round(half * (y / H) ** 0.94 + (y === H ? 1 : 0));
  const lean = (y) => Math.round(sway * (1 - y / H) ** 1.4);

  // The roof falls away to the back, so how high on it a dot is has to be closed in on
  for (let Y = top - 1; Y <= base; Y += 1) {
    for (let X = x; X <= x + half + deep + 8; X += 1) {
      let along = 0;
      let y = Y - top;
      for (let i = 0; i < 4; i += 1) {
        const at = clamp(y, 0, H);
        along = X - x - lean(at) - edge(at);
        y = (Y - top) / (1 - (fall * clamp(along, 0, deep)) / (H * deep));
      }
      if (along < 0 || along > deep || y < 0 || y > H + 0.5) continue;
      const back = along / deep;
      const down = y / H;
      let c;
      if (along > deep - 1 || y < 1) c = INK.K;
      else if (Math.abs(along - deep * 0.34) < 0.6 || Math.abs(along - deep * 0.68) < 0.6) c = cloth[4];
      else if (down > 0.56 && down < 0.66) c = pickInk(STRIPE, back * 1.3, X, Y);
      else if (down > 0.69 && down < 0.73) c = pickInk(STRIPE, 0.6 + back * 1.3, X, Y);
      else c = pickInk(cloth, 1.55 + down * 1.35 + back * 0.7 - (y < 4 ? 1.2 : 0), X, Y);
      P.dot(X, Y, c);
    }
  }

  // The front
  for (let y = 0; y <= H; y += 1) {
    const wide = edge(y);
    const middle = x + lean(y);
    for (let i = -wide; i <= wide; i += 1) {
      let c;
      if (Math.abs(i) >= wide - (y > H * 0.5 ? 1 : 0)) c = INK.K;
      else if (y === H) c = cloth[4];
      else c = pickInk(cloth, (i < 0 ? 0.9 : 1.95) + (y / H) * 0.9, middle + i, top + y);
      P.dot(middle + i, top + y, c);
    }
  }
  if (up > 0.5) door(P, { x, base, half, H, lean, cloth, lit });
  P.rect(x + lean(0) - 1, top - 3, 3, 4, INK.K);
  P.rect(x + lean(0), top - 2, 1, 3, INK.L);
  return { x: x + lean(0), y: top - 3 };
}

/** A slit whose flaps are tied back, with a lamp behind it or the dark. */
function door(P, { x, base, half, H, lean, cloth, lit }) {
  const high = Math.round(H * 0.74);
  const wide = half * 0.56;
  const at = (y) => [Math.round(wide * (y / high) ** 0.9), x + lean(H - high + y), base - high + y];
  for (let y = 0; y < high; y += 1) {
    const [w, middle, Y] = at(y);
    for (let i = -w; i <= w; i += 1) {
      let c = cloth[5];
      if (Math.abs(i) !== w) {
        c = lit
          ? pickInk(LAMPLIT, 0.6 + (1 - y / high) * 2.6 + (Math.abs(i) / wide) * 1.5, middle + i, Y)
          : pickInk(DARK, 0.3 + y / high, middle + i, Y);
      }
      P.dot(middle + i, Y, c);
    }
  }
  for (let y = 0; y < high * 0.62; y += 1) {
    const [w, middle, Y] = at(y);
    const flap = Math.round(Math.sin((y / high) * 4.6) * wide * 0.42);
    for (let i = 0; i < flap; i += 1) {
      P.dot(middle - w + i, Y, i === flap - 1 ? cloth[4] : cloth[1]);
      P.dot(middle + w - i, Y, i === flap - 1 ? cloth[4] : cloth[2]);
    }
  }
}

const FLAME = ramp('WYyzoptT');

/** Flames `h` dots high, and `w` to either side of `x` at the foot. */
export function flames(P, x, base, w, h, t, seed = 0) {
  for (let i = -w; i <= w; i += 1) {
    const out = Math.abs(i) / w;
    const tongue = 0.55 + 0.45 * Math.sin(i * 0.9 + t / 170 + seed) * Math.cos(i * 0.37 - t / 230);
    const high = h * (1 - out ** 1.7) * (0.62 + 0.38 * tongue) + 1;
    for (let y = 0; y < high; y += 1) {
      const lean = Math.round(Math.sin(t / 300 + y * 0.14 + seed) * y * 0.1);
      const v = out * 2.4 + (y / high) * 5.2 + (rnd(i, ((t / 90) | 0) + y) - 0.5) * 0.9;
      P.dot(x + i + lean, base - y, pickInk(FLAME, v, x + i, base - y));
    }
  }
}

/** Two logs laid across each other. */
export function logs(P, x, base, w) {
  const log = (x0, y0, x1, y1) => ramp('BbnM').forEach((c, j) => P.line(x0, y0 + j, x1, y1 + j, c));
  log(x - w, base - 2, x + w - 3, base - 7);
  log(x - w + 3, base - 7, x + w, base - 2);
  for (const end of [x + w, x - w]) {
    P.disc(end, base, 2, INK.L);
    P.dot(end, base, INK.b);
  }
}

/** The stones round a fire. */
export function ring(P, x, base, w) {
  for (let i = -w; i <= w; i += 7) stone(P, x + i, base + 4 + Math.round((1 - (i / w) ** 2) * 2), 8, 5 + (Math.abs(i) % 3));
}

const BUNDLES = ['tTr', 'ucV', 'yzZ', 'gij', 'aAf', 'Lbn', 'FHR', 'IEj'].map(ramp);

/** One bundle: 12.3 MiB of memory, wherever it is drawn. */
export function bundle(P, x, y, n) {
  const [light, own, shade] = BUNDLES[n % BUNDLES.length];
  P.rect(x, y, 7, 6, INK.K);
  P.rect(x + 1, y + 1, 5, 4, own);
  P.rect(x + 1, y + 1, 5, 1, light);
  P.rect(x + 1, y + 1, 1, 3, light);
  P.rect(x + 1, y + 4, 5, 1, shade);
  if (n % 3 === 0) ramp('Wwwv').forEach((c, j) => P.dot(x + 3, y + 1 + j, c));
  if (n % 3 === 1) P.rect(x + 1, y + 3, 5, 1, INK.W);
  if (n % 3 === 2) for (const [i, j] of [[2, 2], [4, 3]]) P.dot(x + i, y + j, INK.W);
}

const HANKIE = ['...KK...', '..KttK..', '.KtWttK.', 'KtttttWK', 'KTtWtttK', 'KTTtttTK', '.KTTTTK.', '..KKKK..'];

/** Crest's own: everything he has, in a spotted hankie. */
export const hankie = (P, x, y) => P.art(HANKIE, INK, x, y);

/** Facing right. The last dozen columns are its face. */
export const MULE = [
  '..................KK.KK.',
  '..................KbKKbK',
  '..................KbKKbK',
  '.................KKnbKbK',
  '................KknbbbbK',
  '...............KknbbbbbK',
  '..............KknbbKbbbWK',
  '..............KknbbbbbWWWK',
  '.KKKKKKKKKKKKKKnbbbbbWWkWK',
  'KnbBBBBBBBBBBBBbbbbbbWWWK.',
  'KnbbbbbbbbbbbbbbbbbbKKKK..',
  'KnbbbbbbbbbbbbbbbbnK......',
  'KnbbbbbbbbbbbbbbbbnK......',
  'KnnbbbbbbbbbbbbbbnK.......',
  '.KnnbbbbbbbbbbbbnK........',
  '.KnnnKKKKKKKKnnnnK........',
];

/** The same mule with an ear down, which is drawn on its own. */
const FLOPPED = MULE.map((row, j) => (j < 3 ? `${row.slice(0, 18)}.....${row.slice(23)}` : row));

/**
 * A pack mule facing right, its feet at `base`. `stride` is how far it is into a
 * step, from 0 to 1, or nothing when it stands. Its tail swings with `t`.
 */
export function mule(P, x, base, stride, { t = 0, seed = 0, blink = false, ear = false } = {}) {
  x = Math.round(x);
  const walking = stride !== undefined;
  const bob = walking ? Math.round(Math.abs(Math.sin(stride * 3.14))) : 0;
  const y = base - 21 - bob;

  const leg = (hip, phase, far) => {
    const swing = walking ? Math.round(hip + Math.sin((stride + phase) * 6.283) * 2) : hip;
    const lift = walking ? Math.round(Math.max(0, Math.cos((stride + phase) * 6.283)) * 2) : 0;
    const long = 6 - lift;
    for (let i = 0; i < long; i += 1) {
      const X = Math.round(hip + ((swing - hip) * i) / 6);
      let hide = i < 2 ? INK.n : INK.b;
      if (far) hide = INK.N;
      if (i > long - 2) hide = INK.k;
      P.rect(x + X - 1, y + 15 + bob + i, 5, 1, INK.K);
      P.rect(x + X, y + 15 + bob + i, 3, 1, hide);
    }
  };
  leg(4, 0.5, true);
  leg(15, 0, true);
  leg(1, 0);
  leg(12, 0.5);

  const tail = Math.round(Math.sin(t / 400 + seed));
  P.line(x - 1, y + 10, x - 3 + tail, y + 14, INK.K);
  P.rect(x - 4 + tail, y + 14, 3, 3, INK.K);

  P.art(ear ? FLOPPED : MULE, INK, x, y);
  if (blink) P.dot(x + 19, y + 6, INK.n);
  if (ear) {
    P.rect(x + 16, y + 2, 4, 2, INK.K);
    P.rect(x + 17, y + 2, 2, 1, INK.b);
  }
  // The blanket under the load, with its tassels
  P.rect(x + 5, y + 8, 9, 2, INK.t);
  P.rect(x + 5, y + 9, 9, 1, INK.T);
  for (const i of [6, 9, 12]) P.dot(x + i, y + 10, INK.y);
}

/** His face, for whoever wants to paint it larger. */
export const RACCOON = [
  '..KK..........KK..',
  '.KddK........KddK.',
  '.KdDdKKKKKKKKdDdK.',
  '.KddddddddddddddK.',
  'KdddsssddddsssdddK',
  'KdssKKKKddKKKKssdK',
  'KdKKKYXKssKYXKKKdK',
  'KdKKKKKKssKKKKKKdK',
  'KdsKKKKSSSSKKKKsdK',
  '.KdsSSSSKKSSSSsdK.',
  '..KdSSSSKKSSSSdK..',
  '...KKdSSSSSSdKK...',
  '.....KKKKKKKK.....',
];
const FUR = ramp('dDx');
const BELLY = ramp('Ss');

/** The thief: only his head, or all of him on his haunches, with the sandwich in both paws. */
export function raccoon(P, x, y, { flipped = false, shut = false, head = false, food = false } = {}) {
  if (!head) {
    const side = flipped ? -1 : 1;
    const tail = (k, fat, c) => P.disc(x + (flipped ? 0 : 17) + side * (3 + k * 9), y + 24 - Math.sin(k * 2.1) * 11, fat - k * 1.1, c);
    for (let i = 0; i < 14; i += 1) tail(i / 13, 4.4, INK.K);
    for (let i = 0; i < 14; i += 1) tail(i / 13, 3.4, Math.floor(i / 3) % 2 ? INK.K : INK.d);
    P.disc(x + 8.5, y + 19, 9.2, INK.K);
    P.disc(x + 8.5, y + 19, 8.2, (a, b) => pickInk(FUR, 0.4 + (a - x) / 14 + (b - y - 16) / 14, a, b));
    P.disc(x + 8.5, y + 22, 4.6, (a, b) => pickInk(BELLY, 0.2 + (b - y - 18) / 9, a, b));
    P.rect(x + 2, y + 27, 5, 2, INK.K);
    P.rect(x + 11, y + 27, 5, 2, INK.K);
  }
  P.art(RACCOON, INK, x, y, flipped);
  if (shut) for (const i of [5, 11]) P.rect(x + i, y + 6, 2, 1, INK.K);
  if (food) {
    sandwich(P, x + 2, y + 14);
    for (const i of [1, 14]) P.rect(x + i, y + 17, 3, 3, INK.K);
  }
}

const SANDWICH = [
  '...KKKKKKKK...',
  '.KKLLLLLLLLKK.',
  'KLLLlLLLlLLLlK',
  'KlllllllllllbK',
  'KGgGGgGGgGGgGK',
  'KttttttttttttK',
  'KyyyyyyyyyyyyK',
  'KlLLLLLLLLLLbK',
  '.KKKKKKKKKKKK.',
];

export const sandwich = (P, x, y) => P.art(SANDWICH, INK, x, y);

/** What is left of it by the time somebody has a camera. */
export const LUNCH = [
  '...KKKKKKKK...',
  '.KKLLLLLLLLKK.',
  'KLLLlLLLlLLLlK',
  'KGgGGgGGgGGgGK',
  'KttttttttttttK',
  'KlLLLLLLLLLLbK',
  '.KKKKKKKKKKKK.',
];

/** The ranger's. It goes on any mascot, five dots up. */
export const HAT = [
  '......KKKKKK......',
  '.....KbBBbbnK.....',
  '.....KbBbbbnK.....',
  '.KKKKKNyNNNNKKKKK.',
  'KbBBBbbbbbbbbnnnnK',
  '.KKKKKKKKKKKKKKKK.',
];

/** A sprite close up, `u` dots to one of its own. `paints` are for a camera that sees them differently. */
export function large(P, rows, x, y, u, paints = {}) {
  const inks = { ...INK, ...paints };
  rows.forEach((row, j) => [...row].forEach((letter, i) => {
    if (letter in inks) P.rect(x + i * u, y + j * u, u, u, inks[letter]);
  }));
}

const LANTERN = [
  ['..KKKK..', '.K....K.', '.KKKKKK.', '.KzzzzK.', 'KKKKKKKK', 'KXXXxxxK', 'KXXxxxxK', 'KXxxxxxK', 'KxxxxxXK', 'KKKKKKKK', 'KzzzzZZK', '.KKKKKK.'],
  ['..KKKK..', '.K....K.', '.KKKKKK.', '.KzzzzK.', 'KKKKKKKK', 'KyYYyyyK', 'KYWWYyyK', 'KYWWYyzK', 'KyYYyzzK', 'KKKKKKKK', 'KzzzzZZK', '.KKKKKK.'],
];

export function lantern(P, x, y, lit, t = 0) {
  const glow = 7 * (1 + Math.sin(t / 160) * 0.12);
  if (lit) P.disc(x + 4, y + 8, glow, (a, b) => (grain(a, b) > 0.72 ? INK.y : P.at(a, b)));
  P.art(LANTERN[lit ? 1 : 0], INK, x, y);
}
