// What is left of his lander by the time he is home: the top of the can, burnt
// underneath. See docs/distribution/website.md *How it is drawn*.
import { FOIL, FONT, HULL, INK, SEAM, TINT, ramp } from '../paints.js';
import { clamp, grain, ink, pickInk, rnd } from '../pixels.js';

export const TALL = 40;
/** The rows where its hatch ends and where its shield begins, and the first of an orange band round it. */
const [NECK, SHIELD, BAND] = [5, 33, 29];
const RED_HOT = ramp('YyopP');
const BURNT = ramp('DxXK');
const STRIPE = ramp('OopP');

/** Half of how wide it is, `j` rows from its top. */
function half(j) {
  if (j < NECK) return 9;
  return Math.round(j < SHIELD ? 13.4 + (j - NECK) * 0.42 : 25.4 - (j - SHIELD) ** 2 * 0.24);
}

function shade(i, j, q, X, Y, hot) {
  if (j < NECK) return pickInk(HULL, q * 3.4, i, j);
  if (j >= SHIELD) return hot ? pickInk(RED_HOT, (TALL - j) * 0.5 + rnd(i, j), i, j) : pickInk(BURNT, q * 2 + rnd(i, j) * 0.8, i, j);
  if (j >= BAND) return pickInk(STRIPE, 0.4 + q * 2, i, j);
  // Crumpled foil, like the rest of it was
  const crease = Math.sin(i * 0.8 + j * 1.3) + Math.sin(i * 0.33 - j * 0.7);
  return pickInk(FOIL, q * 2.7 + crease * 0.42 + 0.3, X, Y);
}

/** With its middle over `x` and its lowest point on the row `y`. He looks out of the window, unless it is `empty`. */
export function capsule(P, x, y, art, { hot = false, empty = false } = {}) {
  const [mid, foot] = [Math.round(x), Math.round(y)];
  for (let j = 0; j < TALL; j += 1) {
    const n = half(j);
    const Y = foot - TALL + 1 + j;
    for (let i = -n; i <= n; i += 1) {
      const line = Math.abs(i) === n || j === 0 || j === TALL - 1 || j === NECK || j === SHIELD - 1;
      P.dot(mid + i, Y, line ? INK.K : shade(i, j, (i + n) / (2 * n), mid + i, Y, hot));
    }
  }
  const [wide, high, pane] = [12, 8, foot - 22];
  for (let j = -high; j <= high; j += 1) {
    for (let i = -wide; i <= wide; i += 1) {
      const corner = Math.max(Math.abs(i) - wide + 3, 0) + Math.max(Math.abs(j) - high + 3, 0);
      if (corner > 3) continue;
      const frame = Math.abs(i) === wide || Math.abs(j) === high || corner === 3;
      P.dot(mid + i, pane + j, frame ? INK.K : empty ? INK.X : ink('#17263e'));
    }
  }
  if (!empty) P.mascot(art, mid - 9, pane - 5, 1, TINT.crest, SEAM);
}

/** The air in front of it, pushed until it glows, `r` dots from `x`, `y`. */
export function glow(P, x, y, r, t) {
  for (let j = 0; j <= r; j += 1) {
    for (let i = -r - 4; i <= r + 4; i += 1) {
      const d = Math.hypot(i / (r + 4), j / r);
      const a = Math.atan2(j, i);
      if (d > 1 || d < 0.7 || a < 0.16 || a > 2.98) continue;
      const v = (1 - (d - 0.7) / 0.3) * Math.sqrt(Math.sin(a)) + Math.sin(t / 50 + i * 1.7) * 0.06;
      if (v <= 0.62 && grain(x + i, y + j) >= v * 1.5) continue;
      let c = INK.o;
      if (v > 0.84) c = INK.w;
      else if (v > 0.62) c = INK.Y;
      else if (v > 0.36) c = INK.y;
      P.dot(x + i, y + j, c);
    }
  }
}

/** What burns, from the front to the end of the tail, and in which colours up to which share of the way. */
const BURNS = '#%&@$*+=:;~.';
const COLOURS = [[0.16, '#fffbe6'], [0.36, '#ffe07a'], [0.6, '#ffa03c'], [0.82, '#e8542a'], [1, '#8a3a4a']];

/** Where there can be letters round it, in dots: to its left, over it, across and down. */
export const tail = (small) => (small ? [36, 50, 96, 60] : [36, 80, 130, 90]);

/** How far across and up its tail goes when its foot is at `y`: no higher than the `roof`, and as much shorter as that takes. In dots. */
export function trail(y, small, roof = -Infinity) {
  const [across, up] = small ? [24, 46] : [58, 74];
  const high = Math.min(up, y - roof - 5);
  return { across: (across * high) / up, up: high };
}

/** Everything turns into letters at eleven kilometres a second. It comes from the upper right, and `s` pixels make a dot. */
export function flames(g, x, y, { s, t, small, roof }) {
  g.font = `700 ${small ? 13 : 17}px ${FONT.code}`;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  const { across, up } = trail(y, small, roof);
  for (let i = 0; i < (small ? 46 : 92); i += 1) {
    const q = (t / (420 + rnd(i, 2) * 420) + rnd(i, 3)) % 1;
    const side = (rnd(i, 4) - 0.5) * 2;
    const X = x + side * 25 + q * across + side * q * 9;
    const Y = y + 1 - Math.abs(side) * 3 - q * up;
    // None in front of it
    if (Y > y - TALL - 1 && Y < y - 5 && Math.abs(X - x) < 25 - (y - Y) * 0.32) continue;
    g.globalAlpha = clamp((1 - q) * 1.6, 0, 1);
    g.fillStyle = COLOURS.find(([until]) => q < until)[1];
    g.fillText(BURNS[Math.min(BURNS.length - 1, Math.floor(q * 9 + rnd(i, 5) * 3))], X * s, Y * s);
  }
  g.globalAlpha = 1;
}
