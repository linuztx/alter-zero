// The four things a visitor can ask for at the stove: who may let one past, what
// the app's screen says when it is tried, and what it looks like on the counter.
// See docs/distribution/website.md *The page*.
import { INK, shades } from '../paints.js';
import { pickInk } from '../pixels.js';
import { bowl } from './bowls.js';

/** Whoever may let a dish past: he may, the cat has a look first, or the visitor is asked. */
export const HE = 0;
export const CAT = 1;
export const YOU = 2;

/** Who that is for `dish` in a permission mode. `rule` is whether "don't ask again" was said about running the tests. */
export function holder(dish, { mode, rule = false }) {
  if (dish === 'read' || mode === 'master') return HE;
  if (dish === 'change') return mode === 'manual' ? YOU : HE;
  if (dish === 'run' && rule) return HE;
  return mode === 'auto' ? CAT : YOU;
}

const ASKS = { change: 'askChange', run: 'askRun', rm: 'askRm' };

/** The parts of the screen that show, for the dish that was asked for and how it went: ask, check, yes, no or gone. */
export function showing({ dish, answer, verdict }) {
  const asks = answer === 'ask';
  const parts = [dish || 'idle', asks ? ASKS[dish] : 'base'];
  if (asks || answer === 'check') parts.push('wait');
  if (answer === 'yes' || answer === 'gone') parts.push('done');
  if (answer === 'no') parts.push('no', verdict === 'no' ? 'denied' : 'refused');
  return new Set(parts);
}

/** A dumpling, nine dots across. */
export function dumpling(P, x, y) {
  P.art(['..KKKKK..', '.KvWvWvK.', 'KWWWWWWvK', 'KWWWWWvvK', '.KKKKKKK.'], INK, Math.round(x), Math.round(y));
}

/** A plate from the side, 28 dots across. */
function plate(P, x, y, light, dark) {
  P.rect(x - 14, y - 1, 28, 3, INK.K);
  P.rect(x - 13, y - 2, 26, 2, light);
  P.rect(x - 10, y, 20, 1, dark);
}

const POT = shades('#5a3a4a', '#33202e', '#1d1420', '#0f0b16');
const BACK = shades('#e8b45c', '#c98a34', '#96602a');
const BELLY = shades('#fff6e6', '#ecd3b4', '#c9ad88');
const FIN = ['..KK', '.KzK', 'KzzK', '.KzK', '..KK'];

/** Each of them, standing on the row `y` with its middle at `x`. */
export const DISHES = {
  /** Soup, which nobody ever got into trouble for looking at. */
  read(P, x, y) {
    bowl(P, x, y - 9, 11, { deep: 0.6, paint: POT, fill: INK.z });
    for (const [dx, dy, c] of [[-4, -9, INK.W], [2, -10, INK.W], [5, -8, INK.g], [-1, -8, INK.G]]) P.rect(x + dx, y + dy, 2, 1, c);
  },

  change(P, x, y) {
    plate(P, x, y, INK.W, INK.v);
    for (const [dx, dy] of [[-13, -6], [4, -6], [-5, -8]]) dumpling(P, x + dx, y + dy);
  },

  /** Two skewers: green, brown, green, brown. */
  run(P, x, y) {
    plate(P, x, y, INK.W, INK.v);
    for (const [dx, dy] of [[-1, -8], [0, -5]]) {
      P.rect(x - 13 + dx, y + dy + 1, 27, 1, INK.v);
      for (let k = 0; k < 4; k += 1) {
        const left = x - 11 + dx + k * 5;
        P.rect(left, y + dy - 1, 5, 5, INK.K);
        P.rect(left + 1, y + dy, 3, 3, k % 2 ? INK.g : INK.n);
        P.dot(left + 1, y + dy, k % 2 ? INK.G : INK.B);
      }
    }
  },

  /** The fish that should only be served by somebody who knows exactly what they are doing. */
  rm(P, x, y) {
    plate(P, x, y, INK.u, INK.c);
    const [cx, cy] = [x - 1, y - 9];
    for (let k = 0; k < 14; k += 1) {
      const a = (k / 14) * Math.PI * 2 + 0.2;
      P.line(cx + Math.cos(a) * 7, cy + Math.sin(a) * 6, cx + Math.cos(a) * 10.4, cy + Math.sin(a) * 8.6, INK.K);
    }
    P.art(FIN, INK, x + 8, cy - 2);
    P.disc(cx, cy, 8, INK.K);
    P.disc(cx, cy, 7, (a, b) => (b < cy ? pickInk(BACK, (a - x + 7) / 8, a, b) : pickInk(BELLY, (a - x + 7) / 9 + (b - cy) / 8, a, b)));
    for (const [dx, dy] of [[1, -5], [4, -3], [-2, -6], [3, -6]]) P.dot(x + dx, cy + dy, INK.N);
    // One eye, and a very small mouth
    P.rect(x - 7, cy - 4, 4, 4, INK.K);
    P.rect(x - 6, cy - 3, 2, 2, INK.W);
    P.dot(x - 5, cy - 2, INK.K);
    P.rect(x - 9, cy + 1, 2, 2, INK.K);
    P.dot(x - 8, cy + 1, INK.t);
  },
};
