// The owl of floor 4, who reads every command before he may run it, and the hand
// of whoever is at the keyboard. See docs/distribution/website.md *The page*.
import { INK, ramp } from '../paints.js';
import { pickInk } from '../pixels.js';

const PLUME = ramp('BbnNm');
const BREAST = ramp('Lwl');
const FACE = ramp('BbnN');

/** `inside` is one ink, or says which at a dot. */
function oval(P, middleX, middleY, wide, high, inside) {
  for (let y = -high; y <= high; y += 1) {
    for (let x = -wide; x <= wide; x += 1) {
      if ((x / (wide + 0.35)) ** 2 + (y / (high + 0.35)) ** 2 > 1) continue;
      const at = [middleX + x, middleY + y];
      P.dot(...at, typeof inside === 'function' ? inside(...at) : inside);
    }
  }
}

/** The owl with her feet at `x`, `y`. Her `mood` is '', 'read', 'yes', 'no' or 'sleep'. */
export function owl(P, atX, y, t, mood, { still = false } = {}) {
  const x = Math.round(atX);
  const top = Math.round(y) - 17;
  let [headX, headY] = [x, top - 11];
  if (!still) headX += Math.round(Math.sin(t / 900) * 0.7);
  if (mood === 'no' && !still) headX += Math.round(Math.sin(t / 90) * 2);
  if (mood === 'yes' && !still) headY += Math.round(Math.max(0, Math.sin(t / 120)) * 2);
  if (mood === 'read') headY += 2;
  body(P, x, top);
  head(P, headX, headY);
  const shut = mood === 'sleep' || (!still && Math.floor(t / 230) % 17 === 0);
  for (const side of [-1, 1]) eye(P, headX + side * 6, headY, side, mood, shut);
  P.rect(headX - 1, headY, 2, 1, INK.K);
  P.art(['.KKK.', 'KzyzK', '.KzK.', '..K..'], INK, headX - 2, headY + 4);
  for (const toe of [-5, 4]) {
    P.rect(x + toe - 1, Math.round(y) - 2, 5, 3, INK.K);
    P.rect(x + toe, Math.round(y) - 2, 1, 2, INK.z);
    P.rect(x + toe + 2, Math.round(y) - 2, 1, 2, INK.z);
  }
}

function body(P, x, y) {
  oval(P, x, y, 15, 18, INK.K);
  oval(P, x, y, 14, 17, (a, b) => pickInk(PLUME, 0.8 + (a - x + 14) / 16 + (b - y) / 40, a, b));
  // Her breast is all small feathers
  oval(P, x - 1, y + 4, 9, 11, (a, b) => {
    const across = Math.abs(((a - x + 40) % 5) - 2);
    const edge = (b - y + 40) % 4 === 2 - across;
    return edge ? INK.n : pickInk(BREAST, (a - x + 9) / 11, a, b);
  });
  for (const side of [-1, 1]) {
    for (let j = 0; j < 20; j += 1) {
      const wide = Math.round(5 * Math.sin(((j + 3) / 23) * Math.PI));
      let feather = side < 0 ? INK.b : INK.n;
      if (j % 4 === 3) feather = INK.N;
      P.rect(side < 0 ? x - 15 : x + 15 - wide, y - 6 + j, wide + 1, 1, feather);
      P.dot(x + side * 16, y - 6 + j, INK.K);
    }
  }
}

function head(P, x, y) {
  oval(P, x, y, 15, 11, INK.K);
  oval(P, x, y, 14, 10, (a, b) => pickInk(FACE, 0.5 + (a - x + 14) / 15, a, b));
  for (const side of [-1, 1]) {
    for (let j = 0; j < 8; j += 1) {
      const out = j >> 1;
      P.rect(x + side * (12 - out) - (side > 0 ? 3 : 0), y - 14 + j, 4, 1, j < 2 ? INK.K : INK.b);
      P.dot(x + side * (13 - out), y - 14 + j, INK.K);
    }
  }
}

/** Where two lids meet. A phone's shelf hides whatever is lower than this. */
const LASHES = ['K.....K', '.K...K.', '..KKK..'];

function eye(P, x, y, side, mood, shut) {
  P.disc(x, y, 6, INK.K);
  if (shut) {
    P.disc(x, y, 5, INK.n);
    P.art(LASHES, INK, x - 3, y - 1);
  } else {
    const reads = mood === 'read';
    P.disc(x, y, 5, INK.S);
    P.disc(x, y, 4, mood === 'no' ? INK.o : INK.y);
    P.rect(x - 1 - (reads ? side : 0), y + (reads ? 1 : -1), 3, 3, INK.K);
    P.dot(x - 1, y - 2, INK.W);
  }
  if (mood === 'no') P.line(x - 5 * side, y - 2, x + 5 * side, y - 6, INK.K);
}

/** You: the one pointer everybody knows. */
export const HAND = [
  '......KKK...........',
  '.....KWWWK..........',
  '.....KWWWK..........',
  '.....KWWWK..........',
  '.....KWWWKKKK.......',
  '.....KWWWKWWWKKK....',
  '.....KWWWKWWWKWWKK..',
  '.KKK.KWWWKWWWKWWKWK.',
  'KWWWKKWWWWWWWWWWKWwK',
  'KWWWWKWWWWWWWWWWWWwK',
  '.KWWWKWWWWWWWWWWWWwK',
  '..KWWWWWWWWWWWWWWWwK',
  '..KWWWWWWWWWWWWWWwvK',
  '...KWWWWWWWWWWWWWwK.',
  '...KwWWWWWWWWWWWwvK.',
  '....KwWWWWWWWWWwwK..',
  '....KvwwwwwwwwwwvK..',
  '.....KKKKKKKKKKKK...',
  '.....KAAaaaaaaaAfK..',
  '.....KAAAAAAAAAAfK..',
  '.....KKKKKKKKKKKKK..',
];
