// What somebody at the counter says or thinks. See docs/distribution/website.md
// *How it is drawn*.
import { INK } from '../paints.js';
import { type, typeWide } from './letters.js';

/** A balloon with a word in it, whose tail points at whoever is to its left. */
export function balloon(P, x, y, text) {
  const wide = Math.round(typeWide(text, 16)) + 9;
  P.rect(x + 1, y, wide - 2, 19, INK.K);
  P.rect(x, y + 1, wide, 17, INK.K);
  P.rect(x + 1, y + 1, wide - 2, 17, INK.W);
  P.rect(x - 3, y + 13, 4, 1, INK.K);
  P.rect(x - 2, y + 11, 3, 2, INK.W);
  P.rect(x - 3, y + 11, 1, 2, INK.K);
  type(P, text, x + 5, y + 1, 16, INK.T);
}
