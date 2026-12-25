// The brick stove he cooks at, as hot as he is allowed to have it, and what is
// left of it when everything goes. See docs/distribution/website.md *The page*.
import { INK, shades } from '../paints.js';
import { Pix, ink, mixInk, pickInk, rnd } from '../pixels.js';
import { halo } from './night.js';
import { FLAME, bricks, fire } from './walls.js';

/** For each permission mode: its fire, the light that throws, how cold the oven's walls are, how much he sweats, and what is on its dial. */
export const HEATS = {
  manual: { tall: 7, half: 8, glow: 26, strength: 0.4, cold: 1.2, sweat: 0 },
  edit: { tall: 20, half: 18, glow: 48, strength: 0.6, cold: 0.8, sweat: 0 },
  auto: { tall: 38, half: 27, glow: 70, strength: 0.75, cold: 0.4, sweat: 2, wide: true },
  master: { tall: 66, half: 34, glow: 104, strength: 0.95, cold: 0, sweat: 4, wide: true, spits: 16 },
};

const CLAY = shades('#a8483c', '#8a3834', '#6b2a2e', '#4a1c26', '#2a0f1a');
const ARCH = shades('#d8935a', '#b8693c');
const OVEN = shades('#4a1420', '#2c0c18', '#180810', '#0c050c');
const WOOD = shades('#f0b06a', '#8a4a2c');
const SOOT = shades('#2b2530', '#211c26', '#17131b', '#0f0c12', '#08070b');
const COAL = shades('#3a3440', '#211c26');

/** Where the arch over the fire begins, and how high its round part is. */
const [TOP, ROUND] = [22, 26];

/** Bricks down to the counter, with an oven in them and a shelf for the cat. Without a `heat` it has all burnt down. */
export function hearth(W, H, { counter, mid, shelf }, heat) {
  const P = new Pix(W, H);
  bricks(P, heat ? CLAY : SOOT, { foot: counter, wide: 16, high: 7, k: 1 });
  const half = Math.round(W * 0.33);
  const [shoulder, stones] = [TOP + ROUND, heat ? ARCH : [SOOT[1], SOOT[2]]];
  /** Whether a dot is inside the arch, or no more than `out` dots from it. */
  const inside = (x, y, out) => {
    const [a, b] = [Math.abs(x - mid) / (half + out), (shoulder - y) / (ROUND + out)];
    return a < 1 && (y > shoulder || a * a + b * b < 1);
  };
  for (let y = TOP - 5; y < counter; y += 1) {
    for (let x = 0; x < W; x += 1) {
      if (inside(x, y, 0)) {
        const deep = Math.hypot((x - mid) / half, (counter - y) / (counter - TOP)) * 2.8;
        P.dot(x, y, heat ? pickInk(OVEN, deep + heat.cold, x, y) : ink('#050408'));
      } else if (inside(x, y, 5)) {
        const n = Math.floor(Math.atan2(Math.max(0, shoulder - y), x - mid) * 9 + (y > shoulder ? y / 5 : 0));
        P.dot(x, y, !inside(x, y, 4) || inside(x, y, 1) ? INK.K : stones[n & 1 ? 0 : 1]);
      }
    }
  }
  const [light, dark] = heat ? WOOD : COAL;
  const y = counter - 30;
  P.rect(shelf, y, 36, 4, INK.K);
  P.rect(shelf + 1, y + 1, 34, 1, light);
  P.rect(shelf + 1, y + 2, 34, 1, dark);
  for (const x of [shelf + 4, shelf + 28]) {
    P.rect(x, y + 4, 4, 6, INK.K);
    P.rect(x + 1, y + 4, 2, 5, dark);
  }
  if (heat) halo(P, mid, counter - 6, heat.glow, ink('#ff9a4a'), heat.strength);
  return P;
}

/** The fire in it, now `tall` dots high. */
export function blaze(P, { counter, mid }, { half, wide, spits }, tall, t, still) {
  const [foot, reach] = [counter - 1, Math.min(half, Math.round(P.w * 0.27))];
  const now = still ? 0 : t;
  fire(P, mid, foot, Math.min(tall, counter - 24), reach, now, FLAME.wok, 3);
  if (wide) {
    fire(P, mid - reach + 4, foot, tall * 0.55, reach >> 1, now + 400, FLAME.wok, 5);
    fire(P, mid + reach - 4, foot, tall * 0.6, reach >> 1, now + 900, FLAME.wok, 7);
  }
  if (!spits || still) return;
  for (let k = 0; k < spits; k += 1) {
    const q = (t / 1500 + rnd(k, 5)) % 1;
    const size = 1 + (k % 2);
    P.rect(mid + (rnd(k, 6) - 0.5) * P.w * 0.7 + Math.sin(q * 7 + k) * 5, counter - q * (counter - 4), size, size, [INK.Y, INK.y, INK.o][k % 3]);
  }
}

const GREY = shades('#4a4450', '#17131b', '#0a090d');
const FLOOR = shades('#2b2530', '#1d1922', '#121017', '#0a090d');

/** Everything he had, after `rm -rf ~`: it still smoulders. */
export function ruins(P, { counter }, t, still) {
  const [smoke, cinder, black] = GREY;
  for (let k = 0; k < 26; k += 1) {
    const [x, y] = [rnd(k, 41) * P.w, counter - 1 - rnd(k, 42) * 7];
    P.rect(x, y, 3 + rnd(k, 43) * 6, 2 + rnd(k, 44) * 4, k % 3 ? cinder : black);
    if (!still && Math.floor(t / 260 + k * 3) % 5 < 2) P.rect(x + 1, y, 1, 1, k % 2 ? INK.o : INK.t);
  }
  for (let k = 0; !still && k < 9; k += 1) {
    const q = (t / 3600 + k / 9) % 1;
    P.disc(P.w * (0.12 + 0.76 * rnd(k, 45)) + Math.sin(q * 5 + k) * 4, counter - 4 - q * (counter - 18), 1.5 + q * 4, mixInk(smoke, cinder, q));
  }
  P.rect(0, counter, P.w, 1, INK.K);
  for (let y = counter + 1; y < P.h; y += 1) {
    for (let x = 0; x < P.w; x += 1) P.dot(x, y, pickInk(FLOOR, 0.6 + (y - counter) / 22 + rnd(x >> 2, y) * 0.8, x, y));
  }
}

const STEEL = shades('#e9eef5', '#aab6c6', '#6b7690');

/** A saucepan, for a cat that has seen how high the fire is. */
export function helmet(P, x, y, flipped = false) {
  const left = Math.round(x) + (flipped ? 9 : -1);
  const top = Math.round(y);
  P.box(left, top - 3, 25, 9, STEEL, INK.K);
  P.rect(left - 1, top + 5, 27, 3, INK.K);
  P.rect(left, top + 6, 25, 1, INK.S);
  P.rect(left + 24, top - 1, 8, 3, INK.K);
  P.rect(left + 24, top, 7, 1, INK.x);
}

const PEPPER = [
  '.....KKK..', '....KgGK..', '...KKgKKK.', '..KtttttTK', '..KtWtttTK', '..KtWttTTK', '..KttttTrK', '.KttttTrK.', '.KtttTrK..', 'KtttTrK...', 'KttTrK....', 'KTrKK.....', '.KK.......',
];
const ROCK = shades('#8a4a2c', '#6a3524', '#4a2219', '#2c1416');

/** What stands for each heat: a glass of milk, one chilli, two chillies, and a mountain. */
const DIALS = {
  manual(P) {
    P.rect(3, 2, 13, 17, INK.K);
    P.rect(4, 3, 11, 15, ink('#cfe9ef'));
    P.rect(4, 7, 11, 11, INK.W);
    P.rect(12, 7, 3, 11, INK.w);
    P.rect(5, 4, 1, 12, INK.S);
  },
  edit(P) { P.art(PEPPER, INK, 5, 4); },
  auto(P) {
    P.art(PEPPER, INK, 0, 3, true);
    P.art(PEPPER, INK, 8, 5);
  },
  master(P) {
    for (let j = 0; j < 12; j += 1) {
      const half = Math.round(4 + j * 0.62);
      for (let i = -half; i <= half; i += 1) {
        let c = pickInk(ROCK, 0.6 + ((i + half) / (2 * half)) * 1.6, i + 20, j);
        if (Math.abs(i) === half || j === 11) c = INK.K;
        else if (j === 0 || (j < 7 && Math.abs(i * 1.7 - Math.sin(j) * 3) < 2)) c = j < 3 ? INK.y : INK.p;
        P.dot(9 + i, 8 + j, c);
      }
    }
    fire(P, 9, 8, 9, 4, 700, FLAME.wok, 1);
    for (const [x, y] of [[1, 2], [16, 1], [4, 0], [14, 4]]) P.rect(x, y, 1, 2, INK.o);
  },
};

/** The picture on a heat's dial. */
export function glass(mode) {
  const P = new Pix(18, 21);
  DIALS[mode](P);
  return P;
}
