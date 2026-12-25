// Where the other rocket is loaded: a hatch in its side, a ramp up to that, and
// what is still waiting at the foot of it. See docs/distribution/website.md
// *How it is drawn*.
import { INK, ramp } from '../paints.js';
import { clamp, lerp, pickInk } from '../pixels.js';
import { kick } from './ground.js';

/** A crate, `n` dots wide, whose brace goes the other way with `over`. */
export function crate(P, x, y, n = 11, over = false) {
  const [left, top] = [Math.round(x), Math.round(y)];
  const h = Math.round(n * 0.82);
  P.rect(left, top, n, h, INK.K);
  P.rect(left + 1, top + 1, n - 2, h - 2, INK.B);
  P.rect(left + 1, top + 1, n - 2, 1, INK.L);
  if (n < 7) return;
  P.rect(left + 1, top + h - 2, n - 2, 1, INK.b);
  for (let i = 0; i < n - 4; i += 1) P.dot(over ? left + n - 3 - i : left + 2 + i, top + 2 + Math.round((i * (h - 5)) / (n - 5)), INK.n);
  P.rect(left + 1, top + 2, 1, h - 4, INK.b);
  P.rect(left + n - 2, top + 2, 1, h - 4, INK.b);
}

/** The height of the ramp at `x`: level up to the hatch, then down to its foot. */
export function rampAt({ flat, top, foot }, x) {
  if (x <= flat) return top[1];
  if (x >= foot[0]) return foot[1];
  return Math.round(lerp(top[1], foot[1], (x - flat) / (foot[0] - flat)));
}

/** The ramp, with everything `ox`, `oy` further on than the bay says. */
export function gangway(P, bay, ox, oy) {
  const [from, to, low] = [bay.top[0] - bay.wide, bay.foot[0] + 3, bay.foot[1] + 1];
  for (const leg of bay.legs) {
    for (let j = rampAt(bay, leg) + 4; j <= low; j += 1) {
      P.rect(ox + leg - 1, oy + j, 4, 1, INK.K);
      P.rect(ox + leg, oy + j, 1, 1, INK.S);
      P.rect(ox + leg + 1, oy + j, 1, 1, INK.d);
    }
    P.rect(ox + leg - 3, oy + low, 8, 2, INK.K);
  }
  for (let x = from; x <= to; x += 1) {
    const y = rampAt(bay, x);
    const h = Math.min(bay.low ? 5 : 7, Math.max(2, low - y + 2));
    P.rect(ox + x, oy + y - 1, 1, h + 1, INK.K);
    if (x === from || x === to) continue;
    P.dot(ox + x, oy + y, (x - from) % 4 === 3 ? INK.s : INK.w);
    if (h > 3) {
      P.rect(ox + x, oy + y + 1, 1, h - 2, INK.o);
      P.dot(ox + x, oy + y + 1, INK.O);
    }
    if (h > 4) P.dot(ox + x, oy + y + h - 2, INK.P);
    if (h > 5) P.dot(ox + x, oy + y + h - 3, INK.p);
  }
}

const HOLD = ramp('qnN');

/** The way in. Its door slides up as `open` goes from 0 to 1, and behind it is what he has just brought, if anything. */
export function hatch(P, bay, open, load, ox, oy) {
  const [w, h] = bay.low ? [15, 13] : [17, 15];
  const [x, y] = [ox + bay.top[0] - (w >> 1), oy + bay.top[1] - (bay.low ? 35 : 37)];
  P.rect(x - 2, y - 2, w + 4, h + 4, INK.K);
  P.rect(x - 1, y - 1, w + 2, h + 2, INK.d);
  P.rect(x - 1, y - 1, w + 2, 1, INK.S);
  P.rect(x, y, w, h, INK.K);
  for (let j = 1; j < h - 1; j += 1) for (let i = 1; i < w - 1; i += 1) P.dot(x + i, y + j, pickInk(HOLD, 2 - (j / h) * 1.7, x + i, y + j));
  if (load) crate(P, x + ((w - 13) >> 1), y + h - 12, 13);
  const door = Math.round((1 - open) * h);
  if (door <= 0) return;
  P.rect(x, y, w, door, INK.K);
  for (let j = 0; j < door - 1; j += 1) P.rect(x + 1, y + j, w - 2, 1, [INK.s, INK.d, INK.S, INK.s][(door - 1 - j) % 4]);
  if (door <= 5) return;
  for (let i = 0; i < w - 2; i += 1) {
    P.dot(x + 1 + i, y + door - 2, (i >> 1) % 2 ? INK.K : INK.y);
    P.dot(x + 1 + i, y + door - 3, ((i + 1) >> 1) % 2 ? INK.K : INK.y);
  }
}

/** Every crate in the pile: how far to the right, and how high up. */
const PILE = [[13, 0], [2, 0], [14, 1], [3, 1], [25, 0], [26, 1], [9, 2], [21, 2], [33, 2], [37, 0], [38, 1]];

export function pile(P, { foot, gap }, ox, oy) {
  for (const [across, up] of PILE) crate(P, ox + foot[0] + gap + across, oy + foot[1] - 7 - up * 10, 12);
}

const [FALLS, LIES] = [1050, 5200];

/** The smaller ones that were inside: how far each goes, and how high. */
const SMALL = [[-11, 2, 17], [-3, 5, 12], [5, 4, 15], [12, 1, 10]];

/** How long it is until the last of a dropped crate is gone, in ms. */
export const SPILT = LIES + (SMALL.length - 1) * 260 + 700;

/** One he dropped at `x`, `y` `age` ms ago. It comes down at `gx`, `gy` without any hurry, and there were smaller ones in it. */
export function spill(P, x, y, gx, gy, age) {
  if (age < FALLS) {
    const k = age / FALLS;
    const drift = Math.sin(k * Math.PI) * 9 - (k * k - k) * 8;
    crate(P, lerp(x, gx, k) - 6, lerp(y, gy - 11, k) - drift, 13, Math.floor(age / 210) % 2 === 1);
    return;
  }
  kick(P, gx, gy, age - FALLS, 16, 12, 7);
  const out = clamp((age - FALLS) / 900, 0, 1);
  SMALL.forEach(([dx, dy, high], i) => {
    const gone = age - LIES - i * 260;
    if (gone > 0) kick(P, gx + dx, gy + dy, gone, 7, 5, i);
    else crate(P, gx + dx * out - 3, gy + dy * out - 5 - 4 * out * (1 - out) * high, 6);
  });
}
