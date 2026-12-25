// The page that isn't there: a chest with teeth has eaten most of it, and is only
// a chest whenever somebody looks. See docs/distribution/website.md *The page*.
import { INK } from '../paints.js';
import { Pix } from '../pixels.js';
import { chest } from './chests.js';

/** It takes a few bites, burps, and thinks about the next, in ms. */
const MEAL = 4200;
const BITE = 230;
const BITES = 8;
const BURP = { from: 2300, to: 3300 };
/** How long it goes on being a chest when they have looked away. */
const SHY = 1100;

/** What it is up to at `t`, `away` ms after somebody looked at it last. */
export function manners(t, away = Infinity, still = false) {
  const quiet = { open: still, chews: false, burps: false, peeks: false };
  if (still) return quiet;
  if (away < SHY) return { ...quiet, peeks: away > SHY / 2 };
  const at = t % MEAL;
  const bite = Math.floor(at / BITE);
  return { open: bite >= BITES || bite % 2 === 1, chews: bite < BITES, burps: at >= BURP.from && at < BURP.to, peeks: false };
}

/** Where he stands and where the chest does, by their middles, on a floor `W` dots wide. */
export function stand(W) {
  const him = Math.max(19, Math.round(W / 2) - 42);
  return { him, chest: Math.min(W - 32, him + 68) };
}

const FOUR = ['K..K', 'K..K', 'K..K', 'KKKK', '...K', '...K', '...K'];
const ZERO = ['.KK.', 'K..K', 'K..K', 'K..K', 'K..K', 'K..K', '.KK.'];
/** What it has had so far: the middle of each bite, and how big it was. */
const EATEN = [[2, 0, 6], [12, -1, 7], [24, -2, 7], [35, 0, 7], [45, 3, 7]];

/** What is left of the page, with its number still on it. Everything above was the best part. */
function leftovers() {
  const P = new Pix(46, 30);
  const paper = (x, y) => x >= 0 && y >= 0 && x < P.w && y < P.h && !EATEN.some(([a, b, r]) => Math.hypot(x - a, y - b) < r);
  for (let y = 0; y < P.h; y += 1) {
    for (let x = 0; x < P.w; x += 1) {
      if (!paper(x, y)) continue;
      const inside = paper(x - 1, y) && paper(x + 1, y) && paper(x, y - 1) && paper(x, y + 1);
      P.dot(x, y, inside ? INK.W : INK.K);
    }
  }
  [FOUR, ZERO, FOUR].forEach((figure, i) => figure.forEach((row, j) => [...row].forEach((dot, k) => {
    if (dot === 'K') P.rect(9 + i * 10 + k * 2, 11 + j * 2, 2, 2, INK.K);
  })));
  return P;
}

let page;

/** The first `rows` of a sheet, at twice its size. */
function twice(P, sheet, x, y, rows = sheet.h) {
  for (let j = 0; j < rows; j += 1) {
    for (let i = 0; i < sheet.w; i += 1) {
      const c = sheet.at(i, j);
      if (c) P.rect(x + i * 2, y + j * 2, 2, 2, c);
    }
  }
}

/** The chest with its middle at `x` on the floor at `y`, twice as big as the ones in the vault. */
export function mimic(P, x, y, { open, chews, peeks }) {
  page ??= leftovers();
  const small = new Pix(40, 34);
  chest(small, 20, 30, 'mimic', open ? 1 : 0, 0, { still: true, peek: peeks });
  const left = x - 40;
  const top = y - 60;
  twice(P, small, left, top);
  P.paste(page, x - 23, y - (open ? 31 : 29) + Number(chews && open));
  // What is under the lid is behind it
  if (!open) twice(P, small, left, top, 19);
}
