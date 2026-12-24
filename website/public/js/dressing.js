// What more than one scene needs: the swell, rope, bubbles, and a plate to write
// on. See docs/distribution/website.md *The page*.
import { FONT } from './paints.js';
import { ink } from './pixels.js';

/** How far the swell takes the water down `x` dots along, in dots. */
export const swell = (x, t) => Math.sin(x * 0.055 + t / 620) * 1.5 + Math.sin(x * 0.13 - t / 830) * 0.9;

const TWIST = [ink('#7fb7ae'), ink('#d8f3e6')];
const BESIDE_IT = ink('#0a3c47');

/** One dot of rope, with its shadow. */
export function strand(P, x, y) {
  P.dot(x, y, TWIST[(y >> 1) & 1]);
  P.dot(x + 1, y, BESIDE_IT);
}

const GROWING = '.oO°';

/**
 * `n` bubbles, each `ms` on its way up. `place` says where number `i` is when it
 * has gone `k` of the way, and they fade over the last part of it, the shorter
 * the higher `last`.
 */
export function bubbles(g, n, t, still, ms, place, last = 1) {
  g.font = `700 15px ${FONT.code}`;
  g.textBaseline = 'middle';
  g.textAlign = 'left';
  g.fillStyle = '#d8fff2';
  for (let i = 0; i < n; i += 1) {
    const k = still ? i / n : (t / ms + i / n) % 1;
    g.globalAlpha = Math.min(1, (1 - k) * last);
    g.fillText(GROWING[(k * 4) | 0], ...place(k, i));
  }
  g.globalAlpha = 1;
}

/** Pixels, rounded up to whole dots. */
export const dots = (px) => Math.ceil(px / 4) * 4;

/** A plate with its corners cut by one dot. It sticks out by that dot above `y` and below `y + h`. */
export function plate(g, colour, x, y, w, h) {
  g.fillStyle = colour;
  g.fillRect(x, y, w, h);
  g.fillRect(x + 4, y - 4, w - 8, h + 8);
}

/** The letters of something said out loud, and how wide a plate it needs. */
export function voice(g, text, size) {
  g.font = `600 ${size}px ${FONT.sign}`;
  g.textBaseline = 'middle';
  g.textAlign = 'left';
  return dots(g.measureText(text).width + 24);
}

/** Says `text` on a plate; call `voice` for the letters first. */
export function speech(g, text, x, y, w, h) {
  plate(g, '#f3fff9', x, y, w, h);
  g.fillStyle = '#06323d';
  g.fillText(text, x + 12, y + h / 2 + 1);
}
