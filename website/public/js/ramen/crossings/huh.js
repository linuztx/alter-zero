// Somebody had a use for the noodle, and now it is gone. See
// docs/distribution/website.md *The page*.
import { INK } from '../../paints.js';
import { type } from '../letters.js';

export const huh = (P, x, y, t) => type(P, '?', x, y + (Math.floor(t / 400) % 2), 16, INK.W, INK.K);
