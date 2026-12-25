// His rope, and the hand that holds the other end of it. See
// docs/distribution/website.md *How it is drawn*.
import { INK } from '../paints.js';
import { Pix, ease } from '../pixels.js';
import { twice } from './near.js';

const TURN = Math.PI * 2;

/** The glove from the side, closed round a rope and with nothing in it. */
const FIST = [
  '........KKKKK.........', '.......KwwwwwKK.......', 'KKKKKKKKwwwwwwwKKK....', 'KOooooKSwwwwwwwwwwKK..', 'KOooooKSwwwwwwwwwwwwK.', 'KOooooKSwwwKKKKKKKKKKK',
  'KOooooKSwwKSwwwwwwwwwK', 'KOooopKSwwwKKKKKKKKKKK', 'KOooopKSwwKSwwwwwwwwwK', 'KOooopKSSwwKKKKKKKKKKK', 'KooppPKsSSwKSSSSSSSSsK', 'KKKKKKKKKKKKKKKKKKKKK.',
];
const PALM = [
  '..........KKK.KKK.....', '.......KKKwwwKwwwKK...', '......KwwKwwwKwwwwwK..', '......KwwKwwwKwwwKwwK.', 'KKKKKKKwwKwwwKwwwKwwK.', 'KOooooKwwwwwwwwwwwwwK.',
  'KOooooKSwwwwwwwwwwwwK.', 'KOooooKSwwwwwwwwwwwKKK', 'KOooopKSwwwwwwwwwwKwwK', 'KOooopKSSwwwwwwwwwwwK.', 'KooppPKsSSwwwwwwwwKK..', 'KKKKKKKKKKKKKKKKKK....',
];
const glove = new Pix(FIST[0].length + 4, FIST.length + 4);

/**
 * A rope from `[ax, ay]` to `[bx, by]`, `long` dots of it: whatever that is more
 * than the way there goes into loops, which turn slowly with `t`. `twang` shakes
 * it by so many dots, and a `fat` one has a shadow under it.
 */
export function cord(P, [ax, ay], [bx, by], long, { t, twang = 0, fat = true }) {
  const far = Math.hypot(bx - ax, by - ay) || 1;
  const [tx, ty] = [(bx - ax) / far, (by - ay) / far];
  let loops = 2;
  if (long > 190) loops = 4;
  else if (long > 100) loops = 3;
  const round = Math.sqrt(Math.max(0, long * long - far * far)) / (TURN * loops);
  const steps = Math.round(long * 1.3);
  const from = t / 2600;
  const points = Array.from({ length: steps + 1 }, (_, i) => {
    const u = i / steps;
    // No loops where it is held
    const free = ease(Math.min(1, u * 3.4)) * ease(Math.min(1, (1 - u) * 4));
    const a = u * TURN * loops + from;
    const along = far * u + (Math.cos(a) - Math.cos(from)) * round * free;
    const aside = Math.sin(a) * round * free * 0.8 + Math.sin(u * TURN) * twang;
    return [ax + tx * along - ty * aside, ay + ty * along + tx * aside];
  });
  const lay = (dy, inkOf) => points.slice(1).forEach(([x, y], i) => P.line(points[i][0], points[i][1] + dy, x, y + dy, inkOf(i + 1)));
  if (fat) lay(1, () => INK.P);
  lay(0, (i) => (i % 5 < 3 ? INK.o : INK.O));
}

/** What is left of it, hung in `loops` from `[x, y]`, `u` dots to a dot. */
export function coil(P, x, y, loops, u) {
  for (let k = 0; k < loops; k += 1) {
    const [across, down] = [(5 + (k % 2)) * u, (6 + k * 0.8) * u];
    for (let a = 0; a < TURN; a += 0.05) {
      const [X, Y] = [x + (k - loops / 2) * 2 * u + Math.cos(a) * across, y + down + Math.sin(a) * down];
      if (u > 1) P.dot(X, Y + 1, INK.P);
      P.dot(X, Y, Math.floor(a * 7) % 2 ? INK.o : INK.O);
    }
  }
}

/** The glove at `[x, y]`, `u` dots to a dot, `open` or round a rope. */
export function hand(P, x, y, open, u) {
  const art = open ? PALM : FIST;
  if (u === 1) {
    P.art(art, INK, x, y);
    return;
  }
  glove.clear();
  glove.art(art, INK, 2, 2);
  twice(P, glove, Math.round(x - 4), Math.round(y - 4));
}

/** Your arm, from the edge of the page to a glove at `[x, y]`. */
export function arm(P, x, y, u) {
  const long = Math.max(0, x + 1);
  const top = Math.round(y) + u;
  P.rect(0, top, long, 11 * u, INK.K);
  P.rect(0, top + 1, long, 11 * u - 2, INK.S);
  P.rect(0, top + 1, long, 2 * u, INK.w);
  P.rect(0, top + 8 * u, long, 2 * u, INK.s);
  for (let fold = long - 7; fold > 0; fold -= 9) P.rect(fold, top + 1, 2, 11 * u - 2, INK.d);
}
