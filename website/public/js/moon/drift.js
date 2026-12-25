// The page that isn't there: it has come loose and floats away, and he goes
// after it on his rope. See docs/distribution/website.md *The page*.
import { INK, ramp } from '../paints.js';
import { Pix, clamp, ease, lerp, pickInk } from '../pixels.js';
import { caps, centred } from './letters.js';

/** How wide and how high the page is, in dots, and how far it can reach from its middle while it turns. */
const [WIDE, HIGH] = [28, 36];
export const HALF = [WIDE / 2 + 1, HIGH / 2 + 4];

const SHEET = ramp('wWSs');
/** How long the lines on it are. It says nothing that would help anybody. */
const PRINT = [18, 21, 16, 20, 9];

const [front, back] = [new Pix(WIDE, HIGH), new Pix(WIDE, HIGH)];
for (const side of [front, back]) {
  side.rect(0, 0, WIDE, HIGH, INK.K);
  side.rect(1, 1, WIDE - 2, HIGH - 2, INK.W);
}
centred(front, '404', 0, WIDE, 5, INK.t, 2);
PRINT.forEach((long, i) => front.rect(4, 19 + i * 3, long, 1, INK.D));
// A corner of it has been folded for a long time
for (const side of [front, back]) for (let i = 0; i < 5; i += 1) side.rect(WIDE - 6 + i, HIGH - 2 - i, 5 - i, 1, INK.s);

/** With its middle at `x`, `y`. At no `turn` it faces us, and half a turn on, which is π, we see its back. */
export function stray(P, x, y, turn) {
  const [face, side] = [Math.cos(turn), Math.sin(turn)];
  const from = face < 0 ? back : front;
  const reach = Math.max(1, Math.round((Math.abs(face) * WIDE) / 2));
  for (let i = -reach; i < reach; i += 1) {
    const u = (i + 0.5) / reach;
    const column = clamp(Math.floor(((u + 1) / 2) * WIDE), 0, WIDE - 1);
    // The edge that is nearer to us is longer
    const tall = (HIGH / 2) * (1 + u * side * Math.sign(face || 1) * 0.16);
    const [top, foot] = [Math.round(y - tall), Math.round(y + tall)];
    for (let j = top; j < foot; j += 1) {
      const row = clamp(Math.floor(((j + 0.5 - top) / (foot - top)) * HIGH), 0, HIGH - 1);
      const edge = i === -reach || i === reach - 1 || j === top || j === foot - 1;
      const c = from.at(column, row);
      P.dot(x + i, j, edge ? INK.K : c === INK.W ? pickInk(SHEET, (1 - Math.abs(face)) * 2.4 + (from === back ? 0.8 : 0.3), x + i, j) : c);
    }
  }
}

const LETTERBOX = [
  '.................KKKKKK.', '.................KooooK.', '.................KoopPK.', '.................KKKKKK.', '.................KK.....',
  '.......KKKKKKKKKKKKKK...', '.....KKwwwwwwwwwwKKwwKK.', '....KKKKKwwwSSSSSKKSSSSK', '...KXXXXXKSSSSSSSKKSSSsK', '..KXXXXXXXKSSSSSSKKSsssK', '..KXXXXXXXKSSSSSSSSssssK',
  '..KXXXXXXXKSSSSSSSsssssK', '..KXXXXXXXKSSSSSSssssssK', '..KXXXXXXXKSSSSSsssssddK', '..KKKKKKKKKKKKKKKKKKKKKK', '.KSSSSSSSK....KnnK......', '.KSwSSSSsK....KBnK......',
  '.KSSSSSSsK....KBnK......', '.KSSSSSssK....KBnK......', '..KKKKKKK.....KBnK......', '..............KBnK......', '..............KBnK......', '..............KBnK......', '..............KbnK......',
];

/** What it came out of, with its post in the ground at `x`, `y`. The flag is up, the door is open, and that is all there is in it. */
export const letterbox = (P, x, y) => P.art(LETTERBOX, INK, x - 16, y - LETTERBOX.length);

/** What he says each time there is no more rope. */
export const LINES = ['Nearly.', 'So close.', 'A bit more rope?'];
/** Ms from one try to the next, and at which share of them his rope is out, he turns round and he is back. */
const [TRY, TAUT, BACK, HOME] = [7000, 0.46, 0.72, 0.98];

/** How far he is `out` on his rope at `t`, from 0 to 1, how hard that `tugs` at whoever holds the other end, and what he `says`. */
export function chase(t, still = false) {
  if (still) return { out: 1, tug: 0, says: LINES[0] };
  const n = Math.floor(t / TRY);
  const q = t / TRY - n;
  if (q < TAUT) return { out: ease(q / TAUT), tug: 0, says: '' };
  if (q < BACK) return { out: 1, tug: Math.max(0, 1 - ((q - TAUT) * TRY) / 600), says: LINES[n % LINES.length] };
  return { out: 1 - ease((q - BACK) / (HOME - BACK)), tug: 0, says: '' };
}

/** How many pixels all of this needs under the words, with three of them to a dot and with four. The style sheet keeps them free. */
export const ROOM = { 3: 414, 4: 468 };

/**
 * Where everything is in a picture of `W` by `H` dots: the `floor`, over which
 * column somebody `holds` his rope, his middle when he is `near` and as `far` as
 * he gets, and the middle of the page.
 */
export function places(W, H, small) {
  const floor = H - 12;
  if (small) {
    const page = [W - Math.max(17, Math.round((W - 150) / 2 + 17)), floor - 93];
    return { floor, holds: page[0] - 76, near: [page[0] - 42, floor - 48], far: [page[0] - 42, floor - 66], page };
  }
  const mid = Math.round(W / 2);
  return { floor, holds: mid - 74, near: [mid - 14, floor - 48], far: [mid + 18, floor - 60], page: [mid + 64, floor - 66] };
}

/** Between the two, `out` of the way. */
export const between = ([x0, y0], [x1, y1], out) => [lerp(x0, x1, out), lerp(y0, y1, out)];
