// The bowls: a small one that stands on every counter, and one that is big enough
// to look into. See docs/distribution/website.md *How it is drawn*.
import { INK, shades } from '../paints.js';
import { pickInk } from '../pixels.js';

/** A bowl from the side, fourteen dots across and seven high. Its paint is a light and a dark ink. */
export function dish(P, x, y, { empty = false, paint: [light, dark] = [INK.T, INK.r] } = {}) {
  if (!empty) {
    P.rect(x + 1, y + 1, 12, 1, INK.L);
    P.dot(x + 4, y + 1, INK.o);
    P.dot(x + 8, y + 1, INK.H);
    P.rect(x + 3, y, 3, 1, INK.W);
    P.dot(x + 9, y, INK.g);
  }
  P.rect(x, y + 2, 14, 1, INK.W);
  P.rect(x + 1, y + 3, 12, 2, light);
  P.rect(x + 2, y + 5, 10, 1, dark);
  P.rect(x + 4, y + 6, 6, 1, INK.W);
}

/** The blue one, so that a stack of them has stripes. */
export const BLUE = [INK.c, INK.V];

/** The square swirl that goes round a bowl. */
const SWIRL = ['#######.', '#.....#.', '#.###.#.', '#.#...#.', '#.#####.', '#.......'];
const RED = shades('#ff6a58', '#d8323c', '#a02038', '#6c1430');
const CHINA = shades('#fffaf0', '#fff1dc', '#ecd3b4');

/** How far out a round shape `rx` wide is at `x`, as a share of its height. */
const curve = (x, rx) => Math.sqrt(Math.max(0, 1 - (x / rx) ** 2));

/** A big bowl seen a little from above: the middle of its mouth is at `cx`, `y`, and it is `rx` to either side. `fill` is what it is full of. */
export function bowl(P, cx, y, rx, { tilt = 0.26, deep = 0.62, paint = RED, fill = undefined, swirl = false } = {}) {
  const ry = rx * tilt;
  const down = rx * deep;
  const lip = 3 + Math.round(rx / 26);
  for (let j = 0; j <= down; j += 1) {
    const k = j / down;
    const half = rx * Math.sqrt(Math.max(0, 1 - (k * 0.86) ** 2.3));
    for (let i = -Math.ceil(half); i <= half; i += 1) {
      const edge = Math.abs(i) > half - 1 || j >= down - 1;
      const at = y + ry * curve(i, rx) * (1 - k * 0.75) + j;
      P.dot(cx + i, at, edge ? INK.K : pickInk(paint, 0.8 + (i / rx + 0.4) * 1.1 + k * 1.1, cx + i, Math.trunc(at)));
    }
  }
  const foot = y + ry * 0.25 + down;
  P.rect(cx - rx * 0.36, foot, rx * 0.72, 4 + rx / 24, INK.K);
  P.rect(cx - rx * 0.36 + 1, foot, rx * 0.72 - 2, 3 + rx / 24, paint[2]);
  P.rect(cx - rx * 0.36 + 1, foot, rx * 0.3, 3 + rx / 24, paint[1]);

  P.oval(cx, y, rx + 1, ry + 1, INK.K);
  P.oval(cx, y, rx, ry, (a, b) => pickInk(CHINA, ((a - cx + rx) / (2 * rx)) * 1.6 + ((b - y) / ry) * 0.4, a, b));
  P.oval(cx, y + 1, rx - lip, ry - lip * 0.55, INK.K);
  if (fill) P.oval(cx, y + 1.5, rx - lip - 1, ry - lip * 0.55 - 1, fill);
  if (!swirl) return;
  for (let i = Math.ceil(5 - rx); i < rx - 4; i += 1) {
    const u = ((Math.round(i) % 8) + 8) % 8;
    SWIRL.forEach((row, j) => {
      if (row[u] === '#') P.dot(cx + i, y + ry * curve(i, rx) + 5 + j, INK.W);
    });
  }
}
