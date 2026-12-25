// The three who run the other kitchens, big enough to work behind a counter: the
// robot, the alien and the yeti. See docs/distribution/website.md *How it is drawn*.
import { INK, shades } from '../paints.js';
import { ink, lerp, pickInk, rnd } from '../pixels.js';
import { halo } from './night.js';
import { GLOW, pose } from './strangers.js';

const TIN = shades('#fff6c0', '#ffd84a', '#f0a02c', '#a85e1c');
const ENAMEL = shades('#ff9c86', '#f4473c', '#c82c3a', '#7c1834');
const STEEL = shades('#f6f9fc', '#c6cfdc', '#8b95aa', '#535c76');
const SLIME = shades('#e4ff9c', '#b4f06a', '#6fc84e', '#2f8f56', '#17544a');
const FUR = shades('#ffffff', '#f4f7ff', '#d3dcf0', '#a3b0d2', '#6b79a8');
const HIDE = shades('#d3b6f2', '#a884da', '#7555ae', '#4a3576');
const HORN = shades('#fff2c4', '#e6b868', '#9a6232');
const CHINA = shades('#fffaf0', '#fff1dc', '#ecd3b4');
const GLASS = shades('#2a2450', '#171334', '#0f0c22');
const TUMMY = shades('#fff4c0', '#ffe2a0', '#e0c46a');
const EYE = shades('#ffffff', '#fff6e6', '#d9d3e6');
const [GO, OFF] = shades('#a6ff6a', '#28406a');

const HAND_DOWN = [
  '..KKKKK..', '.KtTTTrK.', 'KtTTKTTrK', 'KtTK.KTrK', 'KtTK.KTrK', '.KKK.KKK.',
];
const HAND_UP = [
  '.KKK.KKK.', 'KtTK.KTrK', 'KtTK.KTrK', 'KtTTKTTrK', '.KtTTTrK.', '..KKKKK..',
];

/** What they hold, each by its handle at `x`, `y`. */
export const TOOLS = {
  ladle(P, x, y) {
    P.rect(x - 1, y - 14, 3, 14, INK.K);
    P.rect(x, y - 13, 1, 13, INK.S);
    P.oval(x + 2, y - 16, 5, 4, INK.K);
    P.oval(x + 2, y - 16, 4, 3, INK.s);
    P.rect(x - 1, y - 17, 7, 2, INK.o);
    P.rect(x, y - 17, 3, 1, INK.y);
  },
  cleaver(P, x, y) {
    P.rect(x - 1, y - 6, 4, 7, INK.K);
    P.rect(x, y - 6, 2, 6, INK.b);
    P.rect(x - 4, y - 18, 11, 13, INK.K);
    P.rect(x - 3, y - 17, 9, 11, INK.s);
    P.rect(x - 3, y - 17, 2, 11, INK.S);
    P.rect(x + 5, y - 17, 1, 11, INK.W);
    P.dot(x + 3, y - 16, INK.K);
  },
  shaker(P, x, y) {
    P.rect(x - 4, y - 13, 9, 13, INK.K);
    P.rect(x - 3, y - 12, 7, 3, INK.s);
    P.dot(x - 2, y - 12, INK.K);
    P.dot(x + 1, y - 12, INK.K);
    P.rect(x - 3, y - 9, 7, 8, INK.W);
    P.rect(x - 3, y - 7, 7, 3, INK.t);
    P.rect(x + 2, y - 9, 2, 8, INK.v);
  },
  sticks(P, x, y) {
    for (const [to, c] of [[-3, INK.B], [2, INK.b]]) {
      P.line(x - 1, y, x + to - 1, y - 15, INK.K);
      P.line(x + 1, y, x + to + 1, y - 15, INK.K);
      P.line(x, y, x + to, y - 15, c);
    }
  },
};

/** An arm or a stalk from one point to another, `bend` dots out of line in the middle. `paint` picks an ink for each of its joints. */
function limb(P, from, to, bend, r, paint) {
  const joints = Array.from({ length: 15 }, (_, i) => {
    const k = i / 14;
    return [lerp(from[0], to[0], k) + Math.sin(k * 3.14) * bend[0], lerp(from[1], to[1], k) + Math.sin(k * 3.14) * bend[1]];
  });
  for (const [x, y] of joints) P.disc(x, y, r + 1, INK.K);
  joints.forEach(([x, y], i) => P.disc(x, y, r, paint(i)));
}

/** A plate with round corners and an edge, lit from the top left. */
function plate(P, x, y, w, h, r, paint, tilt = 1.6) {
  for (let j = 0; j < h; j += 1) {
    for (let i = 0; i < w; i += 1) {
      const dx = Math.max(r - i, i - (w - 1 - r), 0);
      const dy = Math.max(r - j, j - (h - 1 - r), 0);
      const far = Math.hypot(dx, dy);
      if (far > r + 0.35) continue;
      const side = i === 0 || j === 0 || i === w - 1 || j === h - 1;
      const corner = dx && dy && far > r - 0.65;
      P.dot(x + i, y + j, side || corner ? INK.K : pickInk(paint, ((i / w) * 0.9 + (j / h) * 1.1) * tilt + 0.1, x + i, y + j));
    }
  }
}

/** The robot. A dial on its chest says how hard it is working, and its face is a screen. */
function tin(P, cx, by, { face = 'on', key = 0, load = 0, lit = false, look = 0, boot = 0, tone = GLOW, hands = [[-20, -5], [20, -5]] }) {
  // The key in its side
  const [kx, ky] = [cx + 23, by - 27];
  const k = Math.round(Math.abs(Math.cos(key)) * 6);
  P.rect(cx + 12, ky - 1, 9, 3, INK.K);
  P.rect(cx + 12, ky, 9, 1, INK.s);
  if (k > 1) {
    for (const side of [-1, 1]) {
      const y = ky + side * (k * 0.5 + 2);
      P.oval(kx, y, 4, k * 0.55 + 1.4, INK.K);
      P.oval(kx, y, 3, k * 0.55 + 0.4, (a, b) => pickInk(STEEL, 0.3 + (a - kx + 3) / 3, a, b));
      if (k > 3) P.oval(kx, y, 1, k * 0.16 + 0.4, INK.K);
    }
  } else {
    P.rect(kx - 4, ky - 1, 9, 3, INK.K);
    P.rect(kx - 3, ky, 7, 1, INK.S);
  }

  P.rect(cx - 5, by - 25, 11, 6, INK.K);
  for (let i = 0; i < 4; i += 1) P.rect(cx - 4, by - 25 + i, 9, 1, i % 2 ? STEEL[3] : STEEL[1]);
  plate(P, cx - 15, by - 22, 31, 27, 4, ENAMEL);
  plate(P, cx - 10, by - 18, 21, 14, 2, CHINA, 1.2);
  for (const x of [cx - 13, cx + 13]) for (const y of [by - 19, by - 3]) P.dot(x, y, ENAMEL[3]);
  const turn = Math.PI * (1 - load);
  P.oval(cx - 3, by - 9, 6, 6, (x, y) => (y > by - 9 ? P.at(x, y) : INK.K));
  P.oval(cx - 3, by - 9, 5, 5, (x, y) => {
    if (y > by - 9) return P.at(x, y);
    return x > cx - 1 ? INK.H : INK.W;
  });
  P.line(cx - 3, by - 9, cx - 3 + Math.cos(turn) * 4, by - 9 - Math.sin(turn) * 4, INK.r);
  P.rect(cx + 5, by - 14, 4, 4, INK.K);
  P.rect(cx + 6, by - 13, 2, 2, face === 'glad' || face === 'on' ? GO : INK.h);
  P.rect(cx + 5, by - 8, 4, 4, INK.K);
  P.rect(cx + 6, by - 7, 2, 2, face === 'load' ? INK.t : INK.r);

  // The lamp on its head, its ears, and the head itself
  P.rect(cx - 1, by - 49, 3, 6, INK.K);
  P.rect(cx, by - 48, 1, 5, INK.s);
  P.disc(cx + 0.5, by - 50, 2.6, INK.K);
  P.disc(cx + 0.5, by - 50, 1.6, lit ? INK.Y : INK.t);
  if (lit) halo(P, cx, by - 50, 12, INK.Y, 0.7);
  for (const side of [-1, 1]) {
    P.disc(cx + side * 16, by - 33, 5, INK.K);
    P.disc(cx + side * 16, by - 33, 4, (x, y) => pickInk(ENAMEL, 1 + (x - cx - side * 16 + y - by + 33) / 5, x, y));
  }
  plate(P, cx - 15, by - 45, 31, 22, 5, TIN);
  plate(P, cx - 12, by - 41, 25, 12, 3, GLASS, 1.2);

  const to = Math.round(look * 2);
  const y = by - 38;
  if (face === 'load') {
    // It is still starting
    for (let i = 0; i < 6; i += 1) P.rect(cx - 9 + i * 3 + (i > 2 ? 1 : 0), y + 1, 2, 4, i < boot * 6 ? tone : OFF);
  } else {
    for (const eye of [cx - 8, cx + 4]) {
      if (face === 'shut') {
        P.rect(eye, y + 3, 5, 1, tone);
      } else if (face === 'glad') {
        P.rect(eye + 1, y + 1, 3, 1, tone);
        P.rect(eye, y + 2, 1, 2, tone);
        P.rect(eye + 4, y + 2, 1, 2, tone);
      } else {
        P.rect(eye + to, y, 5, 5, tone);
        P.rect(eye + to, y, 2, 2, INK.W);
      }
    }
  }
  for (let i = 0; i < 6; i += 1) P.rect(cx - 8 + i * 3, by - 27, 2, 2, face === 'glad' ? GO : INK.K);

  hands.forEach(([x, down, tool], i) => {
    const side = i ? 1 : -1;
    const up = down < -20;
    if (tool) TOOLS[tool](P, cx + x, by + down);
    limb(P, [cx + side * 16, by - 17], [cx + x, by + down], [side * 4, 2], 1.5, (joint) => (joint % 2 ? STEEL[2] : STEEL[0]));
    P.art(up ? HAND_UP : HAND_DOWN, INK, cx + x - 4, by + down - (up ? 4 : 1));
  });
}

/** Half as wide as the alien is, `up` dots from the counter. */
const jelly = (up) => (up > 25 ? 10 * Math.sqrt(Math.max(0, 1 - ((up - 25) / 9.6) ** 2)) : 10 + 9 * (1 - up / 25) ** 1.7 + (up < 3 ? 1 : 0));

/** The alien: two eyes on stalks, and two hands more than anybody else. */
function slime(P, cx, by, { face = 'on', sway = 0, droop = 0, look = 0, cross = false, down = false, hands = [[-22, -26], [22, -26], [-21, -6], [21, -6]] }) {
  const eyes = [[cx - 11 + sway, by - 46 + droop], [cx + 11 + sway, by - 45 + droop]];
  eyes.forEach(([x, y], i) => limb(P, [cx + (i ? 5 : -5), by - 31], [x, y + 4], [i ? 1.5 : -1.5, 0], 1.5, (joint) => SLIME[(joint < 9 ? 1 : 0) + i]));
  const rows = Array.from({ length: 38 }, (_, i) => 34 - i).map((up) => [up, Math.round(Math.max(2, jelly(Math.max(0, up))))]);
  for (const [up, w] of rows) P.rect(cx - w - 1, by - up - 1, w * 2 + 3, 2, INK.K);
  for (const [up, w] of rows.slice(1)) {
    for (let x = -w; x <= w; x += 1) P.dot(cx + x, by - up, pickInk(SLIME, 1.15 + (x / w) * 1.35 + ((34 - up) / 34) * 0.5, cx + x, by - up));
  }
  P.oval(cx - 2, by - 6, 9, 9, (x, y) => pickInk(TUMMY, 0.3 + (x - cx + 9) / 14 + (y - by + 12) / 18, x, y));
  for (const [x, y, r] of [[-6, -29, 1.2], [6, -30, 1.2], [10, -12, 2.2], [-13, -11, 1.2], [8, -4, 1]]) P.disc(cx + x, by + y, r, INK.I);

  const mouth = by - 22;
  if (face === 'glad') {
    P.rect(cx - 7, mouth - 2, 15, 4, INK.K);
    P.rect(cx - 5, mouth + 2, 11, 1, INK.K);
    P.rect(cx - 3, mouth + 3, 7, 1, INK.K);
    P.rect(cx - 5, mouth - 1, 11, 1, INK.W);
    P.rect(cx - 3, mouth + 1, 7, 1, INK.H);
    P.rect(cx - 2, mouth + 2, 5, 1, INK.H);
  } else if (face === 'load') {
    // It thinks with its tongue out
    P.rect(cx - 4, mouth, 9, 2, INK.K);
    P.rect(cx - 1, mouth, 3, 1, INK.H);
    P.rect(cx, mouth + 1, 3, 3, INK.K);
    P.rect(cx + 1, mouth + 1, 1, 2, INK.H);
  } else {
    P.dot(cx - 8, mouth - 2, INK.K);
    P.dot(cx - 7, mouth - 1, INK.K);
    P.rect(cx - 6, mouth, 13, 1, INK.K);
    P.dot(cx + 7, mouth - 1, INK.K);
    P.dot(cx + 8, mouth - 2, INK.K);
    P.rect(cx + 2, mouth + 1, 2, 2, INK.K);
    P.rect(cx + 2, mouth + 1, 2, 1, INK.W);
  }

  eyes.forEach(([x, y], i) => {
    const lid = (a, b) => pickInk(SLIME, 1 + (a - x + b - y) / 9, a, b);
    P.disc(x, y, 6.4, INK.K);
    P.disc(x, y, 5.4, face === 'shut' || face === 'glad' ? lid : (a, b) => pickInk(EYE, (a - x + b - y) / 7 + 0.8, a, b));
    if (face === 'shut') {
      P.rect(x - 4, y + 1, 9, 1, INK.K);
    } else if (face === 'glad') {
      P.line(x - 3, y + 1, x, y - 2, INK.K);
      P.line(x, y - 2, x + 3, y + 1, INK.K);
    } else {
      const inward = i ? -1 : 1;
      const to = x + (cross ? inward : look) * 2.4;
      const lower = down ? 1.6 : 0;
      P.disc(to, y + lower, 2.5, INK.K);
      P.dot(to - 1, y - 1 + lower, INK.W);
    }
  });

  hands.forEach(([x, up, tool], i) => {
    const side = i % 2 ? 1 : -1;
    const high = i < 2;
    const hand = [cx + x, by + up];
    if (tool) TOOLS[tool](P, Math.round(hand[0]), Math.round(hand[1]));
    limb(P, [cx + side * (high ? 9 : 13), by - (high ? 22 : 11)], hand, [side * 2, high ? 4 : 3], 1.6, () => SLIME[side > 0 ? 2 : 1]);
    P.disc(...hand, 3.5, INK.K);
    P.disc(...hand, 2.5, SLIME[1]);
    P.dot(hand[0] - 1, hand[1] - 1, SLIME[0]);
  });
}

/** Half as wide as the yeti is, `up` dots from the counter. */
const shag = (up) => (up > 31 ? 17 * Math.sqrt(Math.max(0, 1 - ((up - 31) / 14.4) ** 2)) : 17 + (31 - up) * 0.1);
const TUFTS = [0, 1, 1, 0, -1];

/** The yeti: horns, a great deal of fur, and small eyes in a purple face. */
function fur(P, cx, by, { face = 'on', breath = 0, look = 0, hands = [[-20, -3], [20, -3]] }) {
  for (const side of [-1, 1]) {
    const x = cx + side * 14;
    const horn = [[1, 42, 3, HORN[1]], [3, 46, 2.4, HORN[side > 0 ? 1 : 0]], [3, 49, 1.4, HORN[0]]];
    for (const [out, up, r] of horn) P.disc(x + side * out, by - up, r + 1, INK.K);
    for (const [out, up, r, c] of horn) P.disc(x + side * out, by - up, r, c);
  }
  const wide = (up) => {
    const tuft = TUFTS[((up % 5) + 5) % 5];
    return Math.round(shag(up) + (up < 30 ? tuft + breath : tuft * 0.5));
  };
  const rows = Array.from({ length: 49 }, (_, i) => 45 - i).map((up) => [up, wide(up)]);
  for (const [up, w] of rows) P.rect(cx - w - 1, by - up - 1, w * 2 + 3, 2, INK.K);
  for (const [up, w] of rows) {
    const y = by - up;
    for (let x = -w; x <= w; x += 1) {
      const strand = rnd((cx + x) >> 1, y) > 0.93 ? 1.1 : 0;
      P.dot(cx + x, y, pickInk(FUR, 0.7 + (x / 18) * 1.1 + ((45 - up) / 45) * 1.1 + strand, cx + x, y));
    }
  }

  const fy = by - 29;
  P.oval(cx, fy, 13, 9, INK.k);
  P.oval(cx, fy, 12, 8, (x, y) => pickInk(HIDE, 0.5 + (x - cx) / 13 + (y - fy + 8) / 14, x, y));
  const to = Math.round(look * 1.6);
  for (const x of [cx - 6, cx + 6]) {
    if (face === 'shut') {
      P.rect(x - 2, fy - 2, 5, 1, INK.K);
    } else if (face === 'glad') {
      P.line(x - 2, fy - 1, x, fy - 3, INK.K);
      P.line(x, fy - 3, x + 2, fy - 1, INK.K);
    } else {
      P.disc(x + to * 0.6, fy - 2, 2.6, INK.K);
      P.dot(x + to * 0.6 - 1, fy - 4, INK.W);
    }
  }
  if (face === 'load') {
    P.disc(cx, fy + 4, 2.6, INK.K);
    P.rect(cx - 1, fy + 4, 3, 2, INK.H);
  } else {
    const w = face === 'glad' ? 6 : 5;
    P.rect(cx - w, fy + 2, w * 2 + 1, 1, INK.K);
    P.rect(cx - w + 1, fy + 3, w * 2 - 1, face === 'glad' ? 3 : 2, INK.K);
    if (face === 'glad') P.rect(cx - 2, fy + 5, 5, 1, INK.H);
    P.rect(cx - w + 2, fy + 3, 2, 2, INK.W);
    P.rect(cx + w - 3, fy + 3, 2, 2, INK.W);
  }
  if (face !== 'shut') P.rect(cx - 1, fy, 3, 1, HIDE[3]);

  hands.forEach(([x, up, tool], i) => {
    const side = i ? 1 : -1;
    const paw = [cx + x, by + up];
    if (tool) TOOLS[tool](P, Math.round(paw[0]), Math.round(paw[1]));
    limb(P, [cx + side * 16, by - 19], paw, [side * 3, 2], 4, (joint) => FUR[(side > 0 ? 2 : 1) + (joint % 4 === 3 ? 1 : 0)]);
    P.disc(paw[0], paw[1] + 1, 4.8, INK.K);
    P.disc(paw[0], paw[1] + 1, 3.8, (a, b) => pickInk(HIDE, 0.8 + (a - paw[0] + b - paw[1]) / 8, a, b));
  });
}

/** A cook's hat, too small for whoever has it on: `x` is its middle and `y` its brim. */
function hat(P, x, y) {
  const puffs = [[3, -6, 2.2, INK.w], [-3, -6, 2.2, INK.W], [0, -7, 2.6, INK.W]];
  for (const [across, up, r] of puffs) P.disc(x + across, y + up, r + 1, INK.K);
  P.rect(x - 4, y - 5, 9, 6, INK.K);
  for (const [across, up, r, c] of puffs) P.disc(x + across, y + up, r, c);
  P.rect(x - 3, y - 5, 7, 5, INK.W);
  P.rect(x + 2, y - 5, 2, 5, INK.w);
  P.rect(x - 3, y - 1, 7, 1, INK.v);
}

/** By agent. The first one is Crest's kitchen, and he has a band. */
const CHEFS = [
  undefined,
  (P, does) => {
    tin(P, 34, 68, does);
    hat(P, 26, 24);
  },
  (P, does) => {
    slime(P, 34, 68, does);
    hat(P, 23, 17 + (does.droop || 0));
    hat(P, 45, 18 + (does.droop || 0));
  },
  (P, does) => {
    fur(P, 34, 68, does);
    hat(P, 34, 23);
  },
];

/**
 * Whoever cooks for the `agent`: `x` is the middle, and `y` the foot of what shows
 * above the counter. A `face` is on, shut, glad, or at work, which is 'load'; `hands`
 * are where each hand is from there, with what is in it.
 */
export const chef = (P, agent, x, y, does = {}) => P.paste(pose([agent, does], 70, 72, (sheet) => CHEFS[agent](sheet, does)), x - 34, y - 68);
