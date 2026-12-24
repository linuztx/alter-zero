// How well Crest can be seen in a picture. See docs/distribution/website.md *How it is drawn*.
import { TINT } from '../public/js/paints.js';

/** His own blues, from one side of him to the other. */
const BLUES = new Set(Array.from({ length: 18 }, (_, i) => TINT.crest(i / 18)));

/** How bright an ink is, from 0 to 1, as WCAG counts it. */
const luminance = (dot) => [0.2126, 0.7152, 0.0722].reduce((sum, share, i) => {
  const v = ((dot >> (i * 8)) & 255) / 255;
  return sum + share * (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
}, 0);

/** The brightest that his blue can still be read against, at WCAG's 4.5 to 1. */
const DARK = (luminance(TINT.crest(0.5)) + 0.05) / 4.5 - 0.05;

/**
 * How much of what is within `reach` dots of him on a sheet is dark, from 0 to 1;
 * nothing if he isn't on it. A dot that is clear isn't: who knows what is behind it.
 */
export function surrounds(sheet, reach = 1) {
  const dots = new Uint32Array(sheet.data.buffer);
  const near = new Set();
  dots.forEach((dot, i) => {
    if (!BLUES.has(dot)) return;
    for (let y = -reach; y <= reach; y += 1) {
      for (let x = Math.abs(y) - reach; x <= reach - Math.abs(y); x += 1) near.add(i + y * sheet.width + x);
    }
  });
  const around = [...near].map((i) => dots[i]).filter((dot) => dot !== undefined && !BLUES.has(dot));
  return around.length ? around.filter((dot) => dot && luminance(dot) <= DARK).length / around.length : undefined;
}
