// What people left up here, or lost: a golf ball, a cow and a pizza, between
// one place and the next. See docs/distribution/website.md *The page*.
import { HULL, INK, shades } from '../paints.js';
import { clamp, lerp, pickInk } from '../pixels.js';
import { lurking, reach } from './local.js';

/** What floats in each strip, and how many dots under its middle its caption hangs. Crest leaps past it to the west where that is the way everybody goes. */
export const ODDITIES = {
  ball: { seed: 1, note: 'golf ball, lost in 1971', foot: 8 },
  cow: { seed: 2, note: 'right on time', foot: 12, west: true },
  pizza: { seed: 3, note: 'our pizza. It is cold.', foot: 8 },
};

const GRAZES = [
  '..KK.................K..',
  '.KwwK..............KKwK.',
  '.KwKKKKKKKKKKKKKKKKwwwwK',
  '..K.KwwwwKKKwwwwwwwwKwKK',
  '....KwwwKkkkKwwwKKwwwwwK',
  '....KwwwKkkkKwwKkkKwHHHK',
  '....KwwwwKKKwwwKkkKHKHK.',
  '....KwwwwwwwwwwwKKwKKK..',
  '....KwHHwwwwwwwwwwwK....',
  '...KwKHHKwKKKKKwKKwK....',
  '..KwK.KK.KwK..KwK.KwK...',
  '.KkK......KkK.KkK..KkK..',
  '.KK........KK..KK...KK..',
];
/** She has seen something. */
const STARES = GRAZES.map((row, y) => ({ 3: '..K.KwwwwKKKwwwwwwwKKKKK', 4: '....KwwwKkkkKwwwKKwKwKwK', 6: '....KwwwwKKKwwwKkkKHHKH.' })[y] ?? row);

const PIZZA = [
  'KKKKKKKKKKKKKKKKKK',
  'KBBBBBBBBBBBBBBBBK',
  'KBKKKKKKKKKKKKKKBK',
  'KBKyyyyytyyyyyyKBK',
  'KBKyttyyyyyyttyKBK',
  'KBKyttyyytyyttyKBK',
  'KBKKKKKKKKKKKKKKBK',
  'KbbbbbbbbbbbbbbbbK',
  'KKKKKKKKKKKKKKKKKK',
];

/** She looks at whoever is `near`, and to the right if they are there. */
export function cow(P, x, y, { near, right }) {
  P.art(near ? STARES : GRAZES, INK, x - 12, y - 8, right);
}

/** It is cold, and that is visible for a moment now and then. Without a `t` it isn't. */
export function pizza(P, x, y, t) {
  P.art(PIZZA, INK, x - 9, y - 4);
  if (t % 2400 < 1300) for (let i = 0; i < 3; i += 1) P.dot(x - 6 + i * 5, y - 7 - ((t / 160 + i) % 4), INK.u);
}

const [RIM, EDGE] = shades('#a79eb4', '#48415f');

/** How long his arm is when he has the ball in reach, as a share of the way to it, and how near he is when he has it. */
const [STRETCH, GOT] = [1.16, 1.13];

/** Who has had an eye on that ball since 1971. His arm goes in when Crest comes by, and out again when he has gone. */
export class Thief {
  constructor() {
    this.out = 0;
    this.has = false;
    this.t = undefined;
  }

  /**
   * Draws him in his hole with the ball at `x`, `y`: `along` is how far Crest is on his way, and `by` where. The hole is a
   * little nearer to the ball unless it is `roomy`.
   */
  move(P, x, y, { t, still = false, along, by: [cx, cy], roomy = false }) {
    const [left, top] = [x + (roomy ? 27 : 24), 7];
    const passes = along > 0.02 && along < 0.98;
    const shy = Math.abs(cx - x - 8) < 42 && passes;
    this.think(t, still, along, shy);

    P.oval(left, top + 1, 10.5, 6, RIM);
    P.oval(left, top, 10.5, 6, EDGE);
    P.oval(left, top + 0.4, 9.2, 4.9, INK.K);
    const { out, has } = this;
    const hidden = has && out < 0.15;
    if (hidden) P.disc(left + 5.5, top + 1.5, 3.2, (i, j) => pickInk(HULL, 1 + ((i - left - 2.5) / 6) * 2.2, i, j));
    let look = [-1, 1];
    if (shy) look = [cx < left ? -1 : 1, 1];
    else if (hidden) look = [1, 1];
    lurking(P, left - (hidden ? 2 : 0), top, look, !still && Math.floor(t / 140) % 23 === 0);

    const shoulder = [left - 4, top + 4];
    const hand = [lerp(shoulder[0], x + 9.5, out), lerp(shoulder[1], y - 3, out) + (still ? 0 : Math.sin(t / 330) * 0.8 * out)];
    const carries = has && !hidden;
    if (!hidden) golfball(P, ...(carries ? [hand[0] - 6, hand[1] + 2] : [x, y]), still || carries ? 0 : (t / 260) * 0.3);
    const elbow = [lerp(shoulder[0], left - 5, out), lerp(shoulder[1], y + 3, out)];
    if (out > 0.12) reach(P, shoulder, elbow, hand, carries || (!still && Math.sin(t / 210) > 0.2));
  }

  think(t, still, along, shy) {
    const passed = clamp(t - (this.t ?? t), 0, 100);
    this.t = t;
    if (still) {
      [this.out, this.has] = [1, false];
      return;
    }
    // Whoever scrolls back up finds the ball where it was
    if (along < 0.3) this.has = false;
    const takes = along > 0.8 && !shy;
    let goal = takes ? STRETCH : 1;
    if (shy || this.has) goal = 0;
    this.out += clamp(goal - this.out, -passed / (shy ? 150 : 420), passed / 620);
    if (takes && this.out > GOT) this.has = true;
  }
}

function golfball(P, x, y, turned) {
  P.disc(x, y, 5.4, INK.K);
  P.disc(x, y, 4.4, (i, j) => pickInk(HULL, ((i - x + 4) / 9) * 2.4 + (j - y + 4) / 9, i, j));
  for (let i = 0; i < 6; i += 1) P.dot(x + Math.cos(i * 1.05 + turned) * 2.6, y + Math.sin(i * 1.05 + turned) * 2.6, INK.d);
}
