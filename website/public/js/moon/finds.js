// What there is to find on the far side: eight places that parse a date, and a
// sock. See docs/distribution/website.md *The page*.
import { FONT, INK, codeWide } from '../paints.js';
import { clamp } from '../pixels.js';

/** Where the places on the page's list are on the ball, in its order, as shares of the radius from the middle. */
export const SPOTS = [[-0.42, -0.62], [0.74, 0.1], [0.5, -0.44], [-0.42, 0.26], [-0.7, -0.14], [0.38, 0.46], [0.12, -0.12], [-0.16, 0.66]];
/** And where the sock is that somebody lost. */
export const LOST = [0.52, 0.74];

const SOCK = [
  '.KKKKKK....',
  '.KwwwwK....',
  '.KooooK....',
  '.KwwwwK....',
  '.KooooK....',
  '.KwwwwK....',
  '.KwwwwKKK..',
  '.KwwwwwwwK.',
  '.KSwwwwwooK',
  '.KSSSwwwooK',
  '..KKKKKKKK.',
];

/** A flag where something has been found, `up` dots over where it will stand. Its corner flaps now and then. */
export function flag(P, x, y, up = 0, flaps = false) {
  P.rect(x - 1, y - 11 - up, 3, 13, INK.K);
  P.rect(x, y - 10 - up, 1, 11, INK.w);
  P.rect(x + 1, y - 11 - up, 9, 7, INK.K);
  P.rect(x + 1, y - 10 - up, 8, 5, INK.o);
  P.rect(x + 1, y - 10 - up, 8, 1, INK.O);
  if (flaps) P.dot(x + 8, y - 6 - up, INK.K);
}

/** His sock, on the ground or on its way home. */
export function lost(P, x, y, up = 0) {
  P.art(SOCK, INK, x - 5, y - 9 - up);
}

/** The gap a name keeps from the edges of the scene and from the next one, and how far apart two of them have to be. */
const [ASIDE, APART, ROW] = [4, 10, 38];

/**
 * Writes the names of what has just been found over it, on the `n`th canvas of
 * type of a scene. `found` are `{ name, x, y, age }` in pixels, and where two
 * names would lie on each other the older one gives way.
 */
export function names(layers, n, found) {
  const { w, s } = layers.frame;
  const size = s === 3 ? 12.5 : 15;
  const put = [];
  for (const { name, x, y } of [...found].sort((a, b) => a.age - b.age)) {
    const half = codeWide(name, size) / 2 + 9;
    const at = { name, half, x: clamp(x, half + ASIDE, w - half - ASIDE), y: Math.max(16, y - 6) };
    if (!put.some((other) => Math.abs(other.x - at.x) < half + other.half + APART && Math.abs(other.y - at.y) < ROW)) put.push(at);
  }
  const [left, top] = [Math.min(...put.map(({ x, half }) => x - half)) - 4, Math.min(...put.map(({ y }) => y)) - 16];
  const [right, foot] = [Math.max(...put.map(({ x, half }) => x + half)) + 4, Math.max(...put.map(({ y }) => y)) + 16];
  const part = put.length ? { x: left, y: top, w: right - left, h: foot - top } : { x: 0, y: 0, w: 0, h: 0 };
  layers.keep(n, put.flatMap(({ name, x, y }) => [name, x, y]), (g) => {
    g.font = `700 ${size}px ${FONT.code}`;
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    for (const { name, half, x, y } of put) {
      g.fillStyle = '#0a0812';
      g.fillRect(x - half - 4, y - 12, half * 2 + 8, 24);
      g.fillRect(x - half, y - 16, half * 2, 32);
      g.fillStyle = '#ffd45a';
      g.fillRect(x - half, y - 12, half * 2, 24);
      g.fillStyle = '#1a1630';
      g.fillText(name, x, y + 1);
    }
  }, part);
}
