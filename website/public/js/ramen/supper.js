// What became of the page that isn't there: the raccoon found it first.
// See docs/distribution/website.md *The page*.
import { INK, shades } from '../paints.js';

/** Bites to a page. */
export const BITES = 6;

/** How long a bite takes, how long it is until there is another page, when it burps, and how long it minds being pointed at. */
const [BITE, MEAL, BURP, MINDS] = [950, 9200, [6300, 7500], 1500];

/** What it is up to `t` ms into the night, `since` ms after somebody last pointed at it. */
export function manners(t, since, still) {
  const quiet = { chews: false, burps: false, shy: false };
  if (still) return { ...quiet, bites: BITES / 2 };
  if (since < MINDS) return { ...quiet, bites: BITES, shy: true };
  const at = t % MEAL;
  const bites = Math.min(BITES, Math.floor(at / BITE));
  // It swallows before it takes the next one
  return { ...quiet, bites, chews: bites > 0 && bites < BITES && at % BITE < 620, burps: at > BURP[0] && at < BURP[1] };
}

const [WIDE, HIGH] = [17, 21];
const [LINE, EDGE] = shades('#b9a9c4', '#ecd3b4');
/** Where it bites, from the top down: the middle of each hole, and how wide. */
const HOLES = [[8, -1, 5], [2, 1, 5], [15, 3, 5.4], [8, 6, 5.4], [1, 11, 5.4]];
const FOUR = ['#.#', '#.#', '###', '..#', '..#'];
const NUMBER = [FOUR, ['###', '#.#', '#.#', '#.#', '###'], FOUR];

/** The page, with so many bites out of it. */
export function leaf(P, x, y, bites = 0) {
  if (bites >= BITES) return;
  const holes = HOLES.slice(0, bites);
  const there = (i, j) => i >= 0 && j >= 0 && i < WIDE && j < HIGH && holes.every(([a, b, r]) => Math.hypot(i - a, j - b) > r);
  const inside = (i, j) => there(i, j) && there(i - 1, j) && there(i + 1, j) && there(i, j - 1) && there(i, j + 1);
  for (let j = 0; j < HIGH; j += 1) {
    for (let i = 0; i < WIDE; i += 1) {
      if (!there(i, j)) continue;
      let c = i > WIDE - 4 || j > HIGH - 4 ? EDGE : INK.W;
      if ((j === 4 || j === 7 || j === 18) && i > 2 && i < 14 && (i + j) % 6) c = LINE;
      if (!inside(i, j)) c = INK.K;
      P.dot(x + i, y + j, c);
    }
  }
  NUMBER.forEach((digit, n) => digit.forEach((row, j) => [...row].forEach((dot, i) => {
    if (dot === '#' && inside(3 + n * 4 + i, 10 + j)) P.dot(x + 3 + n * 4 + i, y + 10 + j, INK.r);
  })));
}
