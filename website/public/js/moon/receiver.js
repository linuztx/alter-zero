// The radio itself: orange plastic with a window, a scale, holes for the sound, a
// wheel at its side and an aerial. See docs/distribution/website.md *How it is drawn*.
import { INK, ramp, shades } from '../paints.js';
import { clamp, lerp, pickInk, rnd } from '../pixels.js';
import { shadow } from './ground.js';
import { caps, capsWide } from './letters.js';
import { STATIONS } from './stations.js';

const PLASTIC = [...ramp('O'), ...shades('#ffa261'), ...ramp('o'), ...shades('#f07a30'), ...ramp('pP')];
const WINDOW = shades('#2c170b', '#1f1008', '#150a06');

const whole = ({ x, y, w, h }) => [x, y, w, h].map(Math.round);

/** Round at its corners, `r` dots, and lit from the left like everything up here. */
function casing(P, x, y, w, h, r) {
  for (let j = 0; j < h; j += 1) {
    for (let i = 0; i < w; i += 1) {
      const a = Math.max(0, r - i - 0.5, i + 0.5 - (w - r));
      const b = Math.max(0, r - j - 0.5, j + 0.5 - (h - r));
      const corner = Math.hypot(a, b);
      if (corner > r) continue;
      const edge = Math.min(i, j, w - 1 - i, h - 1 - j, r - corner);
      let c = pickInk(PLASTIC, 1.1 + (j / h) * 1.7 + (i / w) * 0.8 + (rnd(i, j) < 0.05 ? 0.5 : 0), i, j);
      if (edge < 1) c = INK.K;
      else if (edge < 2.4 && ((j < h / 2 && i < w - r) || i < 4)) c = INK.Y;
      else if (edge < 3) c = INK.P;
      P.dot(x + i, y + j, c);
    }
  }
}

/** The scale the needle runs over, with a number for every station. It is `ends` dots from an end of the slider to the first one. */
function scale(P, dial, ends) {
  const [x, y, w, h] = whole(dial);
  P.rect(x - 4, y, w + 8, h, INK.K);
  P.rect(x - 3, y + 1, w + 6, h - 2, INK.L);
  P.rect(x - 3, y + 1, w + 6, 1, INK.W);
  const last = (STATIONS.length - 1) * 5;
  for (let i = 0; i <= last; i += 1) {
    const at = dial.x + ends + ((dial.w - ends * 2) * i) / last;
    const big = i % 5 === 0;
    P.rect(at, y + 2, 1, big ? 4 : 2, big ? INK.R : INK.b);
    // Where it is narrow only every third has room for its number
    if (!big || (dial.w <= 150 && i % 15)) continue;
    const number = String(i / 5 + 1);
    caps(P, number, Math.round(at - capsWide(number) / 2 + 0.5), y + 7, INK.R);
  }
}

/**
 * All of it that stands still, with its shadow on the ground, in dots: the box of
 * the `set`, and in it those of the `window`, the `dial` and the last keys of the
 * `bank`. `r` is how round its corners are and `shade` how long its shadow.
 */
export function receiver(P, { set, window, dial, bank, r, ends, shade }) {
  const [x, y, w, h] = whole(set);
  shadow(P, x + w - 6, y + h + 1, shade, 5);
  for (const foot of [8, w - 16]) {
    P.rect(x + foot, y + h - 2, 9, 5, INK.K);
    P.rect(x + foot + 1, y + h - 1, 7, 3, INK.x);
  }
  casing(P, x, y, w, h, r);

  const [X, Y, wide, high] = whole(window);
  P.rect(X - 2, Y - 2, wide + 4, high + 4, INK.P);
  P.rect(X - 1, Y - 1, wide + 3, high + 3, INK.O);
  P.rect(X - 1, Y - 1, wide + 2, high + 2, INK.K);
  P.rect(X, Y, wide, high, (a, b) => pickInk(WINDOW, Math.hypot(((a - X - wide / 2) / wide) * 2, ((b - Y - high / 2) / high) * 1.4) * 1.9, a, b));
  scale(P, dial, ends);

  // Holes for the sound to come out of, where there is room for them
  const left = Math.round(bank.x + bank.w + 10);
  const room = x + w - 9 - left;
  if (room <= 24) return;
  for (let j = 0; j < 4; j += 1) {
    for (let i = 0; i < room / 5 - 1; i += 1) {
      const [a, b] = [left + i * 5 + (j % 2) * 2, Math.round(bank.y) + 5 + j * 3];
      P.rect(a, b, 2, 2, INK.R);
      P.dot(a + 1, b + 2, INK.O);
      P.dot(a + 2, b + 1, INK.O);
    }
  }
}

/** The edge of the wheel that sticks out at its side, `n` dots high. It turns with the needle, which is `at` a station. */
export function wheel(P, x, y, n, at, wide) {
  P.rect(x, y - 1, wide + 1, n + 2, INK.K);
  for (let j = 0; j < n; j += 1) {
    const v = Math.asin(clamp((j - n / 2) / (n / 2), -1, 1)) * 6 + at * 5;
    const e = Math.abs(j - n / 2) / (n / 2);
    let c = j < n / 2 ? INK.w : INK.s;
    if (v - Math.floor(v / 1.4) * 1.4 < 0.5) c = INK.K;
    else if (e > 0.8) c = INK.D;
    P.rect(x, y + j, wide, 1, c);
  }
}

const block = (P, x, y, r, c) => P.rect(Math.round(x) - r, Math.round(y) - r, r * 2 + 1, r * 2 + 1, c);

/** Thicker up to here, where the next part of it slides out. */
const [JOINT, SECOND] = [0.46, 0.74];

/** The aerial, `long` dots from a foot in the middle of `x` on the row `y`, leaning `lean` to the right. Returns where its tip is. */
export function aerial(P, x, y, lean, long) {
  const foot = y - 2;
  const [tx, ty] = [x + Math.sin(lean) * long, foot - Math.cos(lean) * long];
  const at = (e) => [lerp(x, tx, e), lerp(foot, ty, e)];
  for (let e = 0; e <= 1; e += 0.012) block(P, ...at(e), e < JOINT ? 2 : 1, INK.K);
  for (let e = 0; e <= 1; e += 0.012) {
    const [a, b] = at(e);
    const fat = e < JOINT;
    block(P, a, b, fat ? 1 : 0, fat ? INK.S : INK.w);
    if (fat) P.dot(a - 1, b, INK.w);
  }
  for (const e of [JOINT, SECOND]) block(P, ...at(e), 1, INK.d);
  P.disc(tx, ty, 2.6, INK.K);
  P.disc(tx, ty, 1.6, INK.t);
  P.rect(x - 5, y - 3, 11, 4, INK.K);
  P.rect(x - 4, y - 2, 9, 2, INK.d);
  P.rect(x - 4, y - 2, 9, 1, INK.S);
  return [tx, ty];
}
