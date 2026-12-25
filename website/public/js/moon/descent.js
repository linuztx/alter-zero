// The way down: where he is on it, how far the page has been read, and what
// comes down after him. See docs/distribution/website.md *The page*.
import { clamp, lerp } from '../pixels.js';
import { TALL } from './capsule.js';
import { reach } from './chute.js';

/** What share of the way is fire. After that he hangs from his parachutes. */
const BURNS = 0.4;
/** How many dots over the water he opens them. */
const OPENS = 62;
/** How far he reaches to either side until then. */
const HALF = 28;

/** Where he opens them, when he is to come down at `x` in water that is on the row `level`. */
const opens = ({ x, level }) => [x + 4, Math.round(level - OPENS)];

/**
 * Where he comes from: over the top of the section, to the right of the `words`.
 * Where they leave him no room it is from behind the `panel` under them, and not
 * into the other one's `moon` beside it. The third is how high his tail may go
 * then. All in dots.
 */
export function comesFrom({ x, level, small }, { words, panel, moon: [mid, , r] }) {
  const [left, top] = [x + (small ? 40 : 92), -12];
  const [to, down] = opens({ x, level });
  // Where he is when the last of him has come past the words
  const e = clamp((words.y + words.h + TALL - top) / (down - top), 0, 1);
  if (lerp(left, to, e) - HALF > words.x + words.w) return [left, top];
  return [Math.max(to, Math.min(left, mid - r - HALF - 3)), Math.max(panel.y + panel.h, panel.y + TALL + 2), words.y + words.h];
}

/** Where he is with `k` of the way behind him, when he comes `from` there and is to come down at `x` in water that is on the row `level`. */
export function fall(k, { x, level, from }) {
  const over = opens({ x, level });
  if (k < BURNS) {
    const e = k / BURNS;
    return { burns: true, e, x: lerp(from[0], over[0], e), y: lerp(from[1], over[1], e) };
  }
  const e = (k - BURNS) / (1 - BURNS);
  return { burns: false, e, x: lerp(over[0], x, e), y: lerp(over[1], level, e) };
}

/**
 * How far down he should be, from 0 to 1, when `reading` is that far under the
 * section's top, all in pixels: the `window` and the `section` are so high, and
 * the water is `sea` from its top. The page ends with the section, so by then he
 * has to be there. When he comes from behind something, `top` is where that ends,
 * and there is nothing to see of him before.
 */
export function read(reading, { window, section, sea, top }) {
  if (top !== undefined) {
    const till = Math.min(sea - window * 0.2, section - window * 0.5);
    const from = Math.min(top - window * 0.3, till - 260);
    return clamp((reading - from) / (till - from), 0, 1);
  }
  const from = window * 0.1;
  const till = Math.max(from + 260, Math.min(section, sea) - window * 0.42);
  return clamp((reading - from + window * 0.3) / (till - from), 0, 1);
}

/** Room for the raft beside him: half of it, and from his middle to its own. */
const [RAFT, BESIDE] = [21, 48];
/** The nearest he comes to what the page has beside him. */
const NEAREST = 44;

/**
 * Where he comes down: in the middle of what the page has left for him, or to
 * the left of that where the raft needs the rest, or where his parachutes would
 * cross the `note`, which begins there. All in dots.
 */
export function seaAt({ x, w }, W, small, note = W) {
  if (small || W < 208) return Math.round(Math.min(x + w * 0.42, W - RAFT - BESIDE));
  return Math.floor(Math.max(x + NEAREST, Math.min(x + w / 2, note - reach(small).across)));
}

/**
 * Whether he is out of the way of the `note`, which he can't be while he burns.
 * Where there is room his parachutes take him down beside it, at `x`. On a phone
 * he falls right past it, and at `y` he is under it with all of them. In dots.
 */
export function clears({ burns, x, y, small }, note) {
  const { across, over } = reach(small);
  return !burns && ((!small && x + across <= note.x) || y - TALL - over > note.y + note.h);
}

/** The last crate comes this long after him, and is in the air for so long. */
const [AFTER, TAKES] = [2300, 3100];

/** Where that crate is `age` ms after he hit the water, and how long it has `landed`, which is less than nothing in the air. Nowhere, until it comes. */
export function arrival(age, { x, level, W, small }, still = false) {
  const late = age - AFTER;
  if (late < 0) return undefined;
  const q = clamp(late / TAKES, 0, 1);
  const swings = still ? 0 : Math.sin(late / 520) * 5 * (1 - q);
  const beside = x + Math.min(small ? 49 : 62, W - x - RAFT);
  const lies = level + 1;
  return {
    x: Math.round(lerp(W + 26, beside, 1 - (1 - q) ** 1.5) + swings),
    y: lerp(lies - (small ? 46 : 14), lies, q ** 1.15),
    landed: late - TAKES,
  };
}
