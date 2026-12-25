// What goes on top of a bowl: twelve things that stand for something the app
// does, and two that nobody should put in ramen. See
// docs/distribution/website.md *The page*.
import { INK, shades } from '../paints.js';
import { Pix, grain, pickInk, rnd } from '../pixels.js';

const [RIND, FAT, MEAT] = shades('#7a3326', '#ffe0cc', '#e28a76');
const PORK = shades('#f0a08a', '#d97a68', '#b95a50');
const EGG = shades('#ffffff', '#fff1dc', '#e6cdb0');
const SEAWEED = shades('#2f6a55', '#1f4a40', '#15332f', '#0e2326');
const SAUCE = shades('#9c4a1c', '#7a3214', '#54200f');
const [SWIRL, FRILL, MELTED, EAR, LOBE, SPROUT] = shades('#ff4f9a', '#f0d9c4', '#e9b83a', '#5a4050', '#8c6a78', '#e9d7b4');
const [SKY, GRASS, HILL] = shades('#8fe0ff', '#6fbf52', '#7a58b8');

/** Where the angle from the middle of something `rx` by `ry` falls on one of `n` stripes round it. */
const spoke = (dx, dy, n) => Math.round(Math.atan2(dy, dx) * n) & 1;
const away = (dx, dy, rx, ry) => Math.hypot(dx / rx, dy / ry);

/** A slice of pork, rolled up. */
function slice(P, cx, cy, rx, ry, own) {
  P.oval(cx, cy, rx + 1, ry + 1, INK.K);
  P.oval(cx, cy, rx, ry, (x, y) => {
    const out = away(x - cx, y - cy, rx, ry);
    if (out > 0.85) return RIND;
    return Math.sin(out * 10.5 + Math.atan2(y - cy, x - cx)) > 0.42 ? FAT : own(out, x, y);
  });
}

/**
 * Each paints itself round `x`, `y`, and with `alone` only as much of it as a
 * strip of paper has room for. `at` is where it lies in the bowl, in dots from
 * the middle of one that is 82 to either side.
 */
export const TOPPINGS = {
  chashu: {
    at: [-34, 5],
    paint(P, x, y, alone) {
      slice(P, x, y, 10, 5, (out, a, b) => pickInk(PORK, out * 1.8, a, b));
      if (!alone) slice(P, x + 5, y + 4, 8, 3.6, () => MEAT);
    },
  },
  egg: {
    at: [31, 7],
    paint(P, x, y, alone) {
      for (const [a, b] of alone ? [[0, 0]] : [[-6, 1], [6, -1]]) {
        P.oval(x + a, y + b, 7, 5, INK.K);
        P.oval(x + a, y + b, 6, 4, (i, j) => pickInk(EGG, ((j - y - b + 4) / 8) * 1.8, i, j));
        P.oval(x + a, y + b, 3.4, 2.4, INK.z);
        P.oval(x + a, y + b, 2.6, 1.7, INK.y);
        P.rect(x + a - 1, y + b - 1, 2, 1, INK.Y);
      }
    },
  },
  nori: {
    at: [47, -9],
    paint(P, x, y, alone) {
      const left = alone ? x - 3 : x;
      for (const [a, b] of [[6, 0], [0, 2]]) {
        P.rect(left - 7 + a, y - 17 + b, 15, 22, INK.K);
        for (let j = 0; j < 20; j += 1) {
          for (let i = 0; i < 13; i += 1) P.dot(left - 6 + a + i, y - 16 + b + j, pickInk(SEAWEED, 1 + rnd(i >> 1, j) * 1.4 - (i === 0 ? 1 : 0), i, j));
        }
      }
    },
  },
  naruto: {
    at: [-8, 10],
    paint(P, x, y) {
      P.oval(x, y, 8.4, 5.4, INK.K);
      P.oval(x, y, 7.4, 4.4, (a, b) => (spoke(a - x, b - y, 5) && away(a - x, b - y, 7.4, 4.4) > 0.86 ? FRILL : INK.W));
      for (let k = 0; k < 40; k += 1) P.dot(Math.round(x + Math.cos(k * 0.34) * (k / 8)), Math.round(y + Math.sin(k * 0.34) * (k / 8) * 0.6), SWIRL);
    },
  },
  onion: {
    at: [6, -1],
    paint(P, x, y, alone) {
      const left = alone ? x - 1 : x;
      const rings = [[-8, 1, 0], [-3, -2, 1], [2, 2, 0], [6, -2, 1], [10, 1, 0], [-1, 4, 1], [5, 5, 0], [-6, 5, 1]];
      for (const [a, b, thin] of rings) P.art(thin ? ['.GGG.', 'G...G', '.GGG.'] : ['.hhh.', 'hGGGh', 'h...h', '.hhh.'], INK, left + a - 2, y + b - 1);
    },
  },
  tare: {
    at: [-20, -6],
    paint(P, x, y, alone) {
      const rx = alone ? 10 : 14;
      P.oval(x, y + 2, rx, 5, (a, b) => (grain(a, b) < 1.25 - away(a - x, b - y - 2, rx, 5) ? pickInk(SAUCE, away(a - x + 4, b - y - 1, 14, 5) * 1.6, a, b) : P.at(a, b)));
      P.rect(x - 7, y, 5, 1, INK.o);
      P.rect(x + 2, y + 3, 3, 1, INK.o);
    },
  },
  corn: {
    at: [14, 10],
    paint(P, x, y) {
      for (let i = 0; i < 22; i += 1) {
        const a = x + Math.round((rnd(i, 21) - 0.5) * 20);
        const b = y + Math.round((rnd(i, 22) - 0.5) * 9);
        P.rect(a - 1, b - 1, 4, 3, INK.Z);
        P.rect(a, b - 1, 2, 2, INK.y);
        P.dot(a, b - 1, INK.Y);
      }
    },
  },
  butter: {
    at: [-2, -8],
    paint(P, x, y) {
      P.oval(x, y + 4, 9, 3, INK.Y);
      P.rect(x - 7, y - 4, 14, 8, INK.K);
      P.rect(x - 6, y - 3, 12, 3, INK.Y);
      P.rect(x - 6, y, 12, 3, INK.y);
      P.rect(x + 3, y - 3, 3, 6, MELTED);
    },
  },
  garlic: {
    at: [24, -6],
    paint(P, x, y) {
      for (const [a, b] of [[-5, 2], [1, -1], [6, 3], [0, 5]]) P.art(['..KKK.', '.KWWwK', 'KWWWwK', 'KWWwvK', '.KKKK.'], INK, x + a - 3, y + b - 2);
    },
  },
  fungus: {
    at: [-49, -4],
    paint(P, x, y) {
      for (let i = 0; i < 9; i += 1) {
        const a = x + Math.round((rnd(i, 31) - 0.5) * 16);
        const b = y + Math.round((rnd(i, 32) - 0.5) * 7);
        const long = 5 + Math.floor(rnd(i, 33) * 4);
        const wave = (k) => Math.round(Math.sin(k * 0.8 + i) * 1.4);
        for (let k = 0; k < long; k += 1) P.rect(a + k - 1, b + wave(k) - 1, 3, 3, INK.K);
        for (let k = 0; k < long; k += 1) P.dot(a + k, b + wave(k), k % 3 ? EAR : LOBE);
      }
    },
  },
  sprouts: {
    at: [-30, -11],
    paint(P, x, y, alone) {
      for (let i = 0; i < 12; i += 1) {
        const a = x + (rnd(i, 41) - 0.5) * (alone ? 9 : 18);
        const b = y + (rnd(i, 42) - 0.5) * 8;
        const turn = rnd(i, 43) * 3.1;
        const long = 7 + rnd(i, 44) * (alone ? 1 : 4);
        const [to, up] = [a + Math.cos(turn) * long, b - Math.sin(turn) * long * 0.6];
        P.line(a, b, to, up, SPROUT);
        P.line(a, b - 1, to, up - 1, INK.W);
        P.rect(to - 1, up - 1, 2, 2, INK.y);
      }
    },
  },
  cake: {
    at: [-56, 5],
    paint(P, x, y) {
      P.rect(x - 9, y - 8, 19, 14, INK.K);
      P.rect(x - 8, y - 7, 17, 12, INK.H);
      P.rect(x - 7, y - 6, 15, 11, INK.W);
      // Somebody has cut a picture into it
      P.rect(x - 6, y - 5, 13, 5, SKY);
      P.rect(x - 6, y, 13, 4, GRASS);
      P.disc(x + 3, y - 3, 1.6, INK.y);
      for (let j = 0; j < 4; j += 1) P.rect(x - 4 - j, y - 2 + j, 1 + j * 2, 1, HILL);
    },
  },
  pine: {
    at: [58, 4],
    paint(P, x, y) {
      P.oval(x, y, 8.6, 5.6, INK.K);
      P.oval(x, y, 7.6, 4.6, (a, b) => {
        if (away(a - x, b - y, 7.6, 4.6) < 0.34) return INK.K;
        return spoke(a - x, b - y, 3) ? INK.y : INK.Y;
      });
      P.art(['g.G.g', '.gGg.', '..h..'], INK, x - 2, y - 8);
    },
  },
  hair: {
    at: [8, 3],
    paint(P, x, y) {
      for (const [up, c] of [[0, INK.K], [1, INK.o]]) for (let k = 0; k < 18; k += 1) P.dot(x - 9 + k, y - up + Math.round(Math.sin(k / 3) * 3), c);
    },
  },
};

export const JOKES = ['pine', 'hair'];
export const REAL = Object.keys(TOPPINGS).filter((name) => !JOKES.includes(name));

const PAPER = shades('#fffaf0', '#fff3dc', '#f6e3c0', '#e8cfa0');
/** How much lower than the others these are pinned, in dots: one is tall, and one wears leaves. */
const LOWER = { nori: 6, pine: 2 };

/** The strip of paper for a topping, `W` by `H` dots, with a red edge while it is in the bowl. */
export function strip(W, H, name, taken) {
  const P = new Pix(W, H);
  for (let y = 0; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) P.dot(x, y, pickInk(PAPER, 0.7 + rnd(x >> 1, y) * 0.8 + (y > H - 4 ? 0.8 : 0), x, y));
  }
  // The pin
  P.rect((W >> 1) - 1, 2, 3, 3, INK.K);
  P.rect(W >> 1, 2, 1, 1, INK.t);
  if (name) TOPPINGS[name].paint(P, W >> 1, (H < 50 ? 15 : 23) + (LOWER[name] ?? 0), true);
  if (taken) frame(P, 1, INK.T);
  frame(P, 0, INK.K);
  return P;
}

/** A line round a sheet, `by` dots in from its edge. */
function frame(P, by, c) {
  const [w, h] = [P.w - by * 2, P.h - by * 2];
  P.rect(by, by, w, 1, c);
  P.rect(by, by + h - 1, w, 1, c);
  P.rect(by, by, 1, h, c);
  P.rect(by + w - 1, by, 1, h, c);
}
