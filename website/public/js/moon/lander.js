// What Crest came in, the flag he brought, and the prints of his boots. See
// docs/distribution/website.md *How it is drawn*.
import { CREST } from '../mascots.js';
import { DUST, FOIL, HULL, INK, ramp } from '../paints.js';
import { Pix, pickInk } from '../pixels.js';
import { shadow } from './ground.js';

const PANE = ramp('Uuc');

/** Two legs behind and two in front, each from under the foil to the ground. */
const LEGS = [[-9, -15, -23, -1], [9, -15, 21, -1], [-6, -13, -14, 0], [6, -13, 12, 0]];

/**
 * His ship: a tin can on four legs, with its middle over `x` and its feet at `y`, `k` times as big as it is drawn here.
 * Returns where its lamp is, the foot of its door, and its window as [middle, middle, radius].
 */
export function lander(P, x, y, k, { shadow: shaded = true, lamp = true } = {}) {
  const size = (v) => Math.round(v * k);
  const X = (v) => Math.round(x + v * k);
  const Y = (v) => Math.round(y + v * k);
  if (shaded) shadow(P, X(-2), Y(-0.2), size(62), Math.max(2, size(3)));
  for (const [fromX, fromY, toX, toY] of LEGS) {
    const thick = size(1) + 1;
    for (let i = -1; i <= thick; i += 1) {
      let c = INK.z;
      if (i === -1 || i === thick) c = INK.K;
      else if (i === 0) c = INK.y;
      P.line(X(fromX) + i, Y(fromY), X(toX) + i, Y(toY), c);
    }
    const [left, foot] = [X(toX) - size(3), Y(toY)];
    P.rect(left - 1, foot, size(6) + 3, size(1.4) + 2, INK.K);
    P.rect(left, foot, size(6) + 1, Math.max(1, size(0.8)), INK.Y);
    P.rect(left, foot + Math.max(1, size(0.8)), size(6) + 1, Math.max(1, size(0.7)), INK.Z);
  }
  // A ladder down the near leg, and the engine
  for (let i = 0; i < 5; i += 1) P.rect(X(-13) - i * size(1.7), Y(-13) + i * size(2.4), size(4) + 1, 1, INK.s);
  P.rect(X(-5), Y(-11), size(9), size(5), INK.K);
  P.rect(X(-5) + 1, Y(-11), size(9) - 2, size(5) - 1, INK.D);
  P.rect(X(-5) + 1, Y(-11), size(3), size(5) - 1, INK.d);
  foil(P, X(-17.5), Y(-23), size(35), size(13), k);
  cabin(P, X(-13.5), Y(-40), size(27), size(18), size);

  const [wx, wy, wr] = [X(-3.5), Y(-31.5), 4.4 * k];
  P.disc(wx, wy, wr + 1.1, INK.K);
  P.disc(wx, wy, wr, (a, b) => pickInk(PANE, ((b - wy + wr) / wr) * 0.9, a, b));
  P.rect(wx - size(2.4), wy - size(2.2), Math.max(2, size(1.6)), Math.max(1, size(0.8)), INK.w);
  const [dx, dy, dw, dh] = [X(4), Y(-34.5), size(6.6), size(11.4)];
  P.rect(dx - 1, dy - 1, dw + 2, dh + 1, INK.K);
  P.rect(dx, dy, dw, dh, INK.o);
  P.rect(dx, dy, 1, dh, INK.O);
  P.rect(dx + dw - 1, dy, 1, dh, INK.p);
  P.rect(dx + dw - size(2) - 1, dy + size(5), Math.max(1, size(1)), Math.max(1, size(1)), INK.K);

  // A pole with a lamp on it, and a dish that points home
  const [ax, ay] = [X(-9), Y(-40)];
  P.rect(ax, ay - size(9), 1, size(9), INK.s);
  if (lamp) P.dot(ax, ay - size(9) - 1, INK.t);
  const [px, py, R] = [X(6), Y(-45), size(4.6)];
  for (let i = -R; i <= R; i += 1) {
    const sag = Math.round((1 - (i / R) ** 2) * R * 0.85);
    for (let j = 0; j <= Math.max(1, size(1)); j += 1) P.dot(px + i, py + sag + j - size(2), j ? INK.d : INK.S);
  }
  P.line(px, py + size(2), px + size(2), py - size(4), INK.s);
  P.dot(px + size(2), py - size(4), INK.o);
  P.rect(px - 1, py + size(2.4), 2, size(2.8), INK.d);
  return { lamp: [ax, ay - size(9) - 1], door: [dx + dw / 2, dy + dh], window: [wx, wy, wr] };
}

/** Its lower half is wrapped in gold foil, and that is crumpled. */
function foil(P, x, y, w, h, k) {
  P.rect(x, y, w, h, INK.K);
  for (let j = 1; j < h - 1; j += 1) {
    for (let i = 1; i < w - 1; i += 1) {
      const [u, v] = [i / k, j / k];
      const fold = Math.sin(u * 0.9 + v * 1.7) + Math.sin(u * 0.37 - v * 0.8) + Math.sin(u * 2.1 + v * 0.6) * 0.4;
      P.dot(x + i, y + j, pickInk(FOIL, (i / w) * 2.5 + fold * 0.55 + 0.5, x + i, y + j));
    }
  }
}

function cabin(P, x, y, w, h, size) {
  const corner = size(3.4);
  for (let j = 0; j < h; j += 1) {
    const cut = Math.max(0, corner - j);
    for (let i = cut; i < w - cut; i += 1) {
      const edge = i === cut || i === w - 1 - cut || j === 0;
      P.dot(x + i, y + j, edge ? INK.K : pickInk(HULL, (i / w) * 3.7 + (j > h - size(3) ? 0.7 : 0), x + i, y + j));
    }
  }
  P.rect(x + corner, y, w - corner * 2, 1, INK.K);
  for (let i = size(4); i < w - size(4); i += size(5)) P.dot(x + i, y + h - size(2) - 1, INK.D);
}

const CLOTH = ramp('Oop');
const [POLE, WIDE, TALL] = [41, 27, 16];
let badge;

/** There is no wind up here, so a rod holds it open. Somebody who lands nearby makes it `shake`. */
export function flag(P, x, y, shake = 0) {
  const top = y - POLE;
  P.rect(x - 1, top - 1, 3, POLE + 2, INK.K);
  P.rect(x, top, 1, POLE, INK.W);
  P.rect(x + 1, top - 2, WIDE + 2, 3, INK.K);
  P.rect(x + 1, top - 1, WIDE + 1, 1, INK.W);
  for (let i = 0; i < WIDE; i += 1) {
    const hem = Math.round(Math.sin(i * 0.42 - 0.6) * 1.1 + shake * Math.sin(i * 0.3) * 1.4);
    P.rect(x + 2 + i, top + 1, 1, TALL + 2 + hem, INK.K);
    if (i < WIDE - 1) P.rect(x + 2 + i, top + 1, 1, TALL + 1 + hem, pickInk(CLOTH, 1 + Math.sin(i * 0.42 + 0.8) * 0.9, x + i, y));
  }
  if (!badge) {
    badge = new Pix(20, 12);
    badge.mascot(CREST.rest, 1, 0, 1, INK.W);
  }
  P.paste(badge, x + 5, top + 4);
}

/** The ribs of a sole: 1 is pressed in, 0 less so, and 2 is where the light catches the edge. */
const SOLE = ['.11..1111.', '111.110101', '111.110101', '.11..1111.', '.22..2222.'];

/** The print of a boot that was on its way to the right, or with a `way` of -1 to the left. */
export function bootprint(P, x, y, way) {
  SOLE.forEach((row, j) => [...row].forEach((mark, i) => {
    if (mark === '.') return;
    const c = { 0: DUST[4], 1: DUST[j ? 6 : 7], 2: DUST[0] }[mark];
    P.dot(x + (way < 0 ? 9 - i : i), y + j, c);
  }));
}
