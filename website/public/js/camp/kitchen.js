// The stove, piece by piece: what burns, what stands on it, and the pot.
// See docs/distribution/website.md *How it is drawn*.
import { INK, ramp } from '../paints.js';
import { pickInk, rnd } from '../pixels.js';
import { flames, logs } from './props.js';

const LABEL = ramp('Wwv');

/** A squat canister of gas with its foot at `ground`, in the shades of `look`. Its label is left blank. */
export function canister(P, x, ground, look) {
  const top = ground - 25;
  const shell = [INK.W, ...ramp(look)];
  for (let y = 0; y < 25; y += 1) {
    let half = y > 22 ? 21 : 22;
    if (y < 6) half = 13 + Math.round(Math.sqrt(1 - ((6 - y) / 6) ** 2) * 9);
    for (let i = -half; i <= half; i += 1) {
      const k = (i + 22) / 44;
      let c = pickInk(shell, 0.75 + k * 2.2, x + i, top + y);
      if (y > 8 && y < 21) c = pickInk(LABEL, k * 1.7 - 0.2, x + i, top + y);
      if (Math.abs(i) === half || y === 0 || y === 24) c = INK.K;
      P.dot(x + i, top + y, c);
    }
  }
  for (const y of [8, 21]) P.rect(x - 22, top + y, 45, 1, INK.K);
}

export function burner(P, x, y) {
  P.rect(x - 3, y + 5, 7, 7, INK.K);
  P.rect(x - 2, y + 5, 5, 6, INK.d);
  P.rect(x - 2, y + 5, 2, 6, INK.s);
  P.rect(x + 4, y + 7, 7, 3, INK.K);
  P.rect(x + 5, y + 8, 5, 1, INK.t);
  P.rect(x - 12, y + 2, 25, 4, INK.K);
  P.rect(x - 11, y + 3, 23, 2, INK.D);
  for (const arm of [x - 14, x + 12]) {
    P.rect(arm, y - 6, 3, 9, INK.K);
    P.rect(arm + 1, y - 5, 1, 7, INK.s);
  }
}

/** The ring of blue flames on it. */
export function gasRing(P, x, y, beat) {
  for (let i = -10; i <= 10; i += 1) {
    const high = 3 + rnd(i, beat) * 4;
    for (let j = 0; j < high; j += 1) {
      let c = INK.u;
      if (j < 1) c = INK.c;
      else if (j >= high - 1) c = INK.W;
      P.dot(x + i, y - j, c);
    }
  }
}

const IRON = ramp('dDx');

/** For a model of your own: two irons over a wood fire. */
export function woodFire(P, x, ground, drop, lit, t) {
  logs(P, x, ground - 2 + drop, 15);
  logs(P, x, ground - 6 + drop, 10);
  if (lit) flames(P, x, ground - 8, 13, 27 + Math.sin(t / 120) * 3, t, 2);
  for (const side of [-19, 13]) P.box(x + side, ground - 38, 7, 39, IRON, INK.K);
}

const ENAMEL = ramp('UucVf');

/** A speckled enamel percolator with its foot at `base`, its lid `hop` dots in the air. */
export function percolator(P, x, base, hop) {
  const top = base - 31;
  for (let y = 0; y < 30; y += 1) {
    const half = 12 + Math.round(y * 0.13);
    for (let i = -half; i <= half; i += 1) {
      let c = pickInk(ENAMEL, 0.2 + ((i + half) / (2 * half)) * 3 + y * 0.02, x + i, top + y);
      if (rnd(i * 7, y * 3) > 0.93) c = INK.W;
      if (y > 26) c = INK.V;
      if (Math.abs(i) === half || y === 0 || y === 29) c = INK.K;
      P.dot(x + i, top + y, c);
    }
  }
  // Its spout, its handle and its lid
  for (let i = 0; i < 9; i += 1) {
    P.rect(x + 13 + i, base - 21 - i * 1.2, 4, 7 - i * 0.35, INK.K);
    P.rect(x + 13 + i, base - 20 - i * 1.2, 3, 5 - i * 0.35, i > 6 ? INK.V : INK.u);
  }
  const bow = (i) => Math.sin((i / 16) * 3.14) * 9;
  for (let i = 0; i < 17; i += 1) P.rect(x - 14 - bow(i), base - 27 + i * 1.3, 5, 3, INK.K);
  for (let i = 1; i < 16; i += 1) P.rect(x - 13 - bow(i), base - 26 + i * 1.3, 2, 1, INK.b);
  const lid = top - hop;
  P.rect(x - 13, lid - 1, 27, 3, INK.K);
  P.rect(x - 12, lid, 25, 1, INK.U);
  P.rect(x - 9, lid - 4, 19, 3, INK.K);
  P.rect(x - 8, lid - 3, 17, 2, INK.u);
  P.rect(x - 4, lid - 9, 9, 6, INK.K);
  P.rect(x - 3, lid - 8, 7, 4, INK.n);
  P.rect(x - 3, lid - 8, 3, 2, INK.L);
}

const BARK = ramp('BbnNmM');

/** The log that everything stands on, `long` dots of it, with its sawn end to the right. */
export function bench(P, y0, long) {
  for (let y = 0; y < 17; y += 1) {
    const inset = 5 - Math.round(Math.sqrt(1 - ((y - 8) / 9) ** 2) * 5);
    for (let x = inset; x < long - inset; x += 1) {
      const ringed = Math.hypot((x - long + 7) / 5.4, (y - 8) / 8.4);
      let c = pickInk(BARK, y * 0.25 + (rnd(x >> 3, y) - 0.5) * 1.4 + 0.3, x, y);
      if (ringed < 1) c = Math.floor(ringed * 5) % 2 ? INK.b : INK.L;
      if (y === 0 || y === 16 || x === inset || x === long - 1 - inset) c = INK.K;
      P.dot(x, y0 + y, c);
    }
  }
}

const TIN = ramp('OtT');

/** His mug, with coffee in it once there is some. */
export function mug(P, x, y, full) {
  P.box(x, y, 10, 10, TIN, INK.K);
  P.rect(x + 1, y, 8, 1, full ? INK.m : INK.W);
  P.rect(x - 3, y + 2, 4, 6, INK.K);
  P.rect(x - 1, y + 4, 1, 2, 0);
  P.dot(x + 3, y + 4, INK.W);
  P.dot(x + 6, y + 6, INK.W);
}
