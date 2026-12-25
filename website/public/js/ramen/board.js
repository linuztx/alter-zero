// A long chopping board with a place for each of five folders, under a rail of
// tools. Where there is no room for that, five short ones one above the other.
// See docs/distribution/website.md *The page*.
import { INK, shades } from '../paints.js';
import { Pix, clamp, ink, mixInk, pickInk, rnd } from '../pixels.js';
import { GREENS } from './greens.js';

/** The smallest dot that all five fit side by side with, for a board this wide in pixels. Below that they go one above the other. */
const dotFor = (w, dot) => (w > 1287 ? 4 : w > 965 ? 3 : dot);

/** Where everything is on a board of `w` by `h` pixels, in dots: for each folder who cuts it, where it lies and the top of its name. */
export function plan(w, h, dot) {
  const s = dotFor(w, dot);
  const [W, H] = [Math.ceil(w / s), Math.ceil(h / s)];
  if (w <= 965) {
    return {
      s, W, H, tall: true, long: Math.min(67, Math.floor(w / s) - 54), high: 19,
      boards: GREENS.map((_, i) => ({ helper: { x: 3, y: 40 + i * 28 }, green: { x: 46, y: 37 + i * 28 }, label: 57 + i * 28 })),
    };
  }
  const apart = clamp((W - 64) / 5, 51, 66);
  return {
    s, W, H, tall: false, long: 45, high: 20,
    boards: GREENS.map((_, i) => {
      const x = 62 + Math.round(i * apart);
      return { helper: { x: x + 1, y: 26 }, green: { x: x + 3, y: 48 }, label: 73 };
    }),
  };
}

const WOOD = shades('#fdeccb', '#f6dfb6', '#ecd0a0', '#dcb981', '#c39a62', '#9d7443');
const END = shades('#7a3f28', '#5a2c20', '#3f1d1a');
const IRON = shades('#6b7690', '#454e6c', '#2b3150');
const [ONION, SKIN] = shades('#d8788c', '#a8405c');

/** What hangs from the rail, from the row `y` down. */
const TOOLS = [
  // A pan
  (P, x, y) => {
    P.rect(x - 1, y, 3, 4, INK.K);
    P.rect(x, y, 1, 4, INK.b);
    P.disc(x, y + 7, 5, INK.K);
    P.disc(x, y + 7, 4, (a, b) => pickInk(IRON, (a - x + b - y - 3) / 6, a, b));
  },
  // Onions on a string
  (P, x, y) => {
    for (let j = 0; j < 4; j += 1) {
      const side = j & 1 ? 2 : -2;
      P.disc(x + side, y + 2 + j * 3, 2.6, INK.K);
      P.disc(x + side, y + 2 + j * 3, 1.7, j & 1 ? ONION : SKIN);
    }
  },
  // A ladle
  (P, x, y) => {
    P.rect(x, y, 1, 9, INK.K);
    P.rect(x - 4, y + 8, 9, 5, INK.K);
    P.rect(x - 3, y + 8, 7, 4, INK.s);
    P.rect(x - 3, y + 8, 7, 1, INK.S);
  },
  // Chillies
  (P, x, y) => {
    for (let j = 0; j < 5; j += 1) {
      const [left, down] = [x - 4 + j * 2, y + (j & 1)];
      P.rect(left - 1, down, 3, 8, INK.K);
      P.rect(left, down, 1, 7, j & 1 ? INK.T : INK.t);
    }
  },
  // A grater
  (P, x, y) => {
    P.rect(x - 1, y, 3, 5, INK.K);
    P.rect(x - 4, y + 4, 9, 9, INK.K);
    P.rect(x - 3, y + 5, 7, 7, INK.B);
    for (let j = 0; j < 3; j += 1) P.rect(x - 2 + j * 2, y + 6, 1, 5, INK.n);
  },
  // Herbs
  (P, x, y) => {
    for (let j = -3; j <= 3; j += 1) {
      const end = y + 8 + (j & 1) * 2;
      P.line(x, y, x + j, end, j & 1 ? INK.h : INK.i);
      P.dot(x + j, end + 1, INK.G);
    }
  },
];
/** How far it is from one to the next. */
const APART = [17, 21, 16, 18, 19];

function rail(P) {
  P.rect(60, 4, P.w - 66, 1, INK.K);
  P.rect(60, 5, P.w - 66, 1, ink('#9aa5bd'));
  let x = 68;
  for (let k = 0; x < P.w - 20; k += 1) {
    P.rect(x, 3, 1, 5, INK.K);
    TOOLS[k % TOOLS.length](P, x, 8);
    x += APART[k % APART.length];
  }
}

/** The wood, with what doesn't move on it. */
export function block({ W, H, tall, boards }) {
  const P = new Pix(W, H);
  const shade = mixInk(WOOD[3], WOOD[4], tall ? 0.4 : 0.55);
  if (tall) {
    P.box(0, 34, W, H - 34, [WOOD[0], WOOD[1], WOOD[4]], INK.K);
    for (let y = 36; y < H - 2; y += 1) {
      for (let x = 2; x < W - 2; x += 1) P.dot(x, y, pickInk(WOOD, 0.9 + Math.sin(y * 0.7 + Math.sin(x * 0.05) * 1.5) * 0.35 + rnd(y >> 1, x >> 4) * 0.7, x, y));
    }
    boards.forEach(({ helper, green }, i) => {
      if (i) P.rect(3, helper.y - 5, W - 6, 1, WOOD[4]);
      P.rect(green.x - 1, green.y + 12, W - green.x - 3, 4, shade);
    });
    return P;
  }
  rail(P);
  const [top, front] = [44, H - 11];
  for (let y = top; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) {
      let c;
      if (y === top || y === front || y === H - 1 || x === 0 || x === W - 1) c = INK.K;
      else if (y > front) c = pickInk(END, (y - front) / 6, x, y);
      else if (y === top + 1) [c] = WOOD;
      else c = pickInk(WOOD, 0.7 + (y - top) / 40 + Math.sin(y * 0.8 + Math.sin(x * 0.04) * 1.8) * 0.3 + rnd(y >> 1, x >> 5) * 0.6, x, y);
      P.dot(x, y, c);
    }
  }
  for (const { green } of boards) {
    P.oval(green.x + 20, green.y + 19, 24, 2.4, shade);
    P.rect(green.x - 3, top + 2, 1, front - top - 3, WOOD[3]);
    P.rect(green.x - 2, top + 2, 1, front - top - 3, WOOD[0]);
  }
  return P;
}

/** One of the notes that come back from the boards: a stripe of its folder's colour, and two lines of writing. */
export function note(P, x, y, stripe) {
  const [left, top] = [Math.round(x), Math.round(y)];
  P.rect(left - 1, top - 1, 19, 6, INK.K);
  P.rect(left, top, 17, 4, INK.W);
  P.rect(left, top, 3, 4, stripe);
  P.rect(left + 5, top + 1, 9, 1, INK.v);
  P.rect(left + 5, top + 3, 6, 1, INK.v);
}

/** The spike they are put on, with its point at `y`. */
export function spike(P, x, y) {
  P.rect(x - 9, y + 21, 19, 3, INK.K);
  P.rect(x - 8, y + 21, 17, 1, INK.b);
  P.rect(x, y, 1, 22, INK.K);
  P.dot(x, y - 1, INK.S);
}

/** Everything one pair of eyes has read stays on top of it: a layer for each folder, `count` of them, leaning over with `sway`. */
export function heap(P, x, foot, u, count, sway) {
  const thick = u === 3 ? 3 : 2;
  for (let i = 0; i < Math.ceil(count - 0.02); i += 1) {
    const { skin } = GREENS[i];
    const high = Math.max(1, Math.round(thick * Math.min(1, count - i)));
    const wide = Math.round((u === 3 ? 36 : 24) + Math.sin(i * 2.3) * 5);
    const [left, top] = [Math.round(x - wide / 2 + sway * (i + 1) * 0.55), Math.round(foot - 1 - i * thick - high)];
    P.rect(left - 1, top - 1, wide + 2, high + 2, INK.K);
    P.rect(left, top, wide, high, skin[1]);
    P.rect(left, top, wide, 1, skin[0]);
    for (let q = 2; q < wide - 2; q += 3) if (rnd(q, i) > 0.3) P.rect(left + q, top + (high > 2 ? 2 : 1), 2, 1, skin[3]);
  }
}

const CLEAVER = ['...KKK...', '...KBK...', '...KBK...', '...KnK...', '.KKKKKKK.', 'KSSSSSssK', 'KSWsssssK', 'KSsssssdK', 'KSsssssdK', 'KSsssssdK', 'KSsssssdK', 'KWWWWWWSK', '.KKKKKKK.'];

export function cleaver() {
  const P = new Pix(9, 13);
  P.art(CLEAVER, INK, 0, 0);
  return P;
}
