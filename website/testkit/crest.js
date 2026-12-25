// How well Crest can be seen in a picture. See docs/distribution/website.md *How it is drawn*.
import { INK, TINT } from '../public/js/paints.js';

/** He is 18 dots across, and drawn up to four times as big. */
const STEPS = 18 * 12;
/** His own blues, from one side of him to the other. */
export const BLUES = new Set(Array.from({ length: STEPS + 1 }, (_, i) => TINT.crest(i / STEPS)));

/** How bright an ink is, from 0 to 1, as WCAG counts it. */
export const luminance = (dot) => [0.2126, 0.7152, 0.0722].reduce((sum, share, i) => {
  const v = ((dot >> (i * 8)) & 255) / 255;
  return sum + share * (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
}, 0);

/** The brightest that his blue can still be read against, at WCAG's 4.5 to 1. */
const DARK = (luminance(TINT.crest(0.5)) + 0.05) / 4.5 - 0.05;

/** The cloth he has round his head at work. It is white, and so is what it takes away from the line round him. */
const BAND = new Set([INK.W, INK.w, INK.t]);

/**
 * How much of what is right beside him on a sheet is dark, from 0 to 1; nothing
 * if he isn't on it. A dot that is clear isn't: who knows what is behind it.
 * With his `band` on, that doesn't count, since it is a part of him.
 */
export function surrounds(sheet, { band = false } = {}) {
  const dots = new Uint32Array(sheet.data.buffer);
  const near = new Set();
  dots.forEach((dot, i) => {
    if (!BLUES.has(dot)) return;
    for (const beside of [-1, 1, -sheet.width, sheet.width]) near.add(i + beside);
  });
  const around = [...near].map((i) => dots[i]).filter((dot) => dot !== undefined && !BLUES.has(dot) && !(band && BAND.has(dot)));
  return around.length ? around.filter((dot) => dot && luminance(dot) <= DARK).length / around.length : undefined;
}
