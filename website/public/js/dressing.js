// What more than one stall needs: a striped awning, what the mascots say, and
// how Crest walks.
// See docs/distribution/website.md *The page*.
import { clamp, grain, pickInk } from './pixels.js';
import { FONT, INK, RAMP } from './paints.js';

/** An awning `w` dots wide, its bulbs blinking along the lip. */
export function awning(P, x, y, w, hue, t, still) {
  const stripes = Math.max(3, Math.round(w / 13));
  const wide = w / stripes;
  const step = Math.floor(t / 300);
  for (let i = 0; i < w; i += 1) {
    const ramp = Math.floor(i / wide) % 2 ? RAMP.cream : RAMP[hue];
    const drop = 14 + Math.round(Math.sin(((i / wide) % 1) * Math.PI) * 4);
    for (let j = 0; j < drop; j += 1) {
      const shade = j < 3 ? 0.1 : j < 12 ? 0.3 + j / 9 : 1.4 + (j - 12) * 0.2;
      const c = j === 0 || j === drop - 1 ? INK.K : j === 13 ? ramp[2] : pickInk(ramp, shade, x + i, y + j);
      P.dot(x + i, y + j, c);
    }
    for (let j = drop; j < drop + 5; j += 1) {
      if ((drop + 5 - j) / 6 > grain(x + i, y + j)) P.dot(x + i, y + j, INK.K);
    }
  }
  P.rect(x - 1, y, 1, 14, INK.K);
  P.rect(x + w, y, 1, 14, INK.K);
  for (let k = 0; k <= stripes; k += 1) {
    const at = Math.round(x + k * wide);
    P.rect(at - 1, y + 13, 3, 3, INK.K);
    P.rect(at - 1, y + 13, 2, 2, still || (k + step) % 3 ? INK.Y : INK.o);
  }
}

/** Crest leaning onto one foot and then the other, as the app has him do, with the one behind off the ground. */
const STEPS = [
  ['▐▄▟▄▄▙▄▌', '▀▙▟██▙▟▀', ' ▝▝  ▘'],
  [' ▐▄▟▄▄▙▄▌', ' ▀▙▟██▙▟▀', '   ▝  ▘▘'],
];
/** Him on his way somewhere, at `pace` milliseconds a step. */
export const walking = (t, pace) => STEPS[Math.floor(t / pace) % 2];

/** The bubble keeps to the same four-pixel dots as the picture under it. */
const U = 4;
const snap = (v) => Math.round(v / U) * U;

/** Somebody at `x` speaks: the bubble's top is at `y`, and it opens to the left (-1), to the right (1) or both ways (0). */
export function bubble(g, text, x, y, side) {
  g.font = `600 19px ${FONT.text}`;
  g.textBaseline = 'middle';
  g.textAlign = 'left';
  const w = Math.ceil((g.measureText(text).width + 24) / U) * U;
  const free = snap(side < 0 ? x - w : side > 0 ? x : x - w / 2);
  const left = clamp(free, 8, Math.max(8, g.canvas.clientWidth - w - 8));
  const top = snap(y);
  // The tail still points at the speaker when the edge of the canvas has pushed the bubble along
  const tail = clamp(side < 0 ? free + w - 20 : side > 0 ? free + 12 : free + w / 2 - 4, left + 12, left + w - 20);
  const paint = (colour, ...boxes) => {
    g.fillStyle = colour;
    for (const box of boxes) g.fillRect(...box);
  };
  paint('#3a1230', [left - 4, top + 4, w + 8, 32], [left, top, w, 40], [left + 4, top - 4, w - 8, 48]);
  paint('#fff1d0', [left, top + 4, w, 32], [left + 4, top, w - 8, 40]);
  paint('#3a1230', [tail - 4, top + 44, 16, 4], [tail, top + 48, 12, 4], [tail + 4, top + 52, 8, 4]);
  paint('#fff1d0', [tail, top + 40, 8, 8], [tail + 4, top + 48, 4, 4]);
  g.fillStyle = '#3a1230';
  g.fillText(text, left + 12, top + 21);
}
