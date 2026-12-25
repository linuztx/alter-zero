// Who loads the other rocket: a screen for a face, a lamp on top, one wheel and
// something to carry. See docs/distribution/website.md *How it is drawn*.
import { INK } from '../paints.js';
import { crate } from './bay.js';

const CASE = [
  '..KKKKKKKKKKK..',
  '.KYyyyyyyyyyyK.',
  'KyyKKKKKKKKKyyK',
  'KyKMMMMMMMMMKyK',
  'KyKMMMMMMMMMKyK',
  'KyKMMMMMMMMMKyK',
  'KyKMMMMMMMMMKyK',
  'KyKMMMMMMMMMKyK',
  'KyyKKKKKKKKKyyK',
  'KzyyyyyyyyyyyzK',
  '.KKyKKyKKyKKyK.',
  '..KKKKKKKKKKK..',
];

/** The same from behind: a panel, a key for whoever has it, and two lamps. */
const BACK = [
  '..KKKKKKKKKKK..',
  '.KYyyyyyyyyyyK.',
  'KyyyyyyyyyyyyyK',
  'KyKKKKKKKyyKyyK',
  'KyKZZZZZKyKtKyK',
  'KyKKKKKKKyyKyyK',
  'KyKZZZZZKyKGKyK',
  'KyKKKKKKKyyKyyK',
  'KyyyyyyyyyyyyyK',
  'KzyyyyyyyyyyyzK',
  '.KKyKKyKKyKKyK.',
  '..KKKKKKKKKKK..',
];

/** One eye of every face, on a screen nine dots wide and five tall, with how far down it begins and where each of the two is. */
const FACES = {
  up: { eye: ['QQ', 'QQ', 'QQ'], down: 1, at: [1, 6] },
  nap: { eye: ['QQ'], down: 3, at: [1, 6] },
  oh: { eye: ['QQ', 'QQ', 'QQ', 'QQ'], down: 0, at: [1, 6] },
  glad: { eye: ['.Q.', 'Q.Q'], down: 1, at: [1, 5] },
  sad: { eye: ['QQ', 'QQ'], down: 1, at: [1, 6] },
};

/** The lamp on top of him, on the row above `y`. */
export function lamp(P, x, y, lit) {
  P.rect(x, y - 1, 1, 2, INK.K);
  P.rect(x - 1, y - 5, 3, 1, INK.K);
  P.rect(x - 2, y - 4, 5, 3, INK.K);
  P.rect(x - 1, y - 4, 3, 2, lit ? INK.t : INK.T);
  if (lit) P.dot(x - 1, y - 4, INK.O);
}

function eyes(P, x, y, face, [lx, ly]) {
  if (!FACES[face]) throw new Error(`the robot has no face for "${face}"`);
  const { eye, down, at } = FACES[face];
  for (const left of at) P.art(eye, INK, x + left + Math.round(lx), y + down + Math.round(ly));
  if (face !== 'sad') return;
  // The outer corners droop
  P.dot(x + 1, y + 1, INK.M);
  P.dot(x + 7, y + 1, INK.M);
}

/** One of his arms, on the left with a `side` of -1: over his head, thrown out in surprise, or by his side. */
function arm(P, side, x, y, arms) {
  const left = side < 0;
  const at = left ? x : x + 14;
  if (arms === 'up') {
    P.rect(at + (left ? -3 : 1), y - 12, 3, 13, INK.K);
    P.rect(at + (left ? -2 : 2), y - 12, 1, 12, INK.s);
    P.rect(at + (left ? -3 : -1), y - 14, 5, 3, INK.K);
    P.rect(at + (left ? -2 : 0), y - 13, 3, 1, INK.o);
  } else if (arms === 'out') {
    for (const [off, c] of [[-1, INK.K], [0, INK.s], [1, INK.K]]) P.line(at, y + off, at + side * 5, y - 5 + off, c);
    P.rect(at + side * 5 - 1, y - 9, 4, 4, INK.K);
    P.rect(at + side * 5, y - 8, 2, 2, INK.o);
  } else {
    P.rect(at + (left ? -2 : 0), y - 2, 3, 6, INK.K);
    P.rect(at + (left ? -1 : 1), y - 1, 1, 4, INK.s);
    P.rect(at + (left ? -3 : 0), y + 3, 4, 3, INK.K);
    P.rect(at + (left ? -2 : 1), y + 4, 2, 1, INK.o);
  }
}

/** He is a side of himself half way round. */
function edge(P, x, top) {
  P.rect(x - 4, top, 9, 12, INK.K);
  P.rect(x - 3, top + 1, 7, 10, INK.y);
  P.rect(x - 3, top + 1, 7, 1, INK.Y);
  P.rect(x + 1, top + 2, 3, 9, INK.z);
  P.rect(x - 1, top + 3, 3, 6, INK.K);
}

/**
 * With his middle over `x` and his wheel on the ground at `y`. `up` stretches
 * the fork he sits on, `tip` leans him over it, `turn` is him half way round and
 * `back` all the way, and `spin` is how far his wheel has turned.
 */
export function robot(P, x, y, { face = 'up', look = [0, 0], arms, crate: carries, lit, spin = 0, up = 0, tip = 0, turn, back } = {}) {
  const [mid, hub] = [Math.round(x), Math.round(y) - 4];
  const top = Math.round(y) - 20 - up;
  P.disc(mid, hub, 4.6, INK.K);
  P.disc(mid, hub, 3.5, INK.x);
  for (let i = 0; i < 6; i += 1) P.dot(mid + Math.cos(spin + i * 1.047) * 4, hub + Math.sin(spin + i * 1.047) * 4, INK.d);
  P.disc(mid, hub, 1.6, INK.s);
  P.dot(mid, hub, INK.K);
  P.rect(mid - 2 + (tip >> 1), top + 11, 5, 2, INK.K);
  P.rect(mid - 1, top + 12, 3, hub - top - 13, INK.K);
  P.rect(mid, top + 12, 1, hub - top - 13, INK.S);

  const left = mid - 7 + tip;
  lamp(P, turn ? mid + 1 : left + 11, top, lit);
  if (turn) {
    edge(P, mid, top);
    return;
  }
  for (const side of [-1, 1]) arm(P, side, left, top + 9, arms);
  P.art(back ? BACK : CASE, INK, left, top);
  if (!back) {
    eyes(P, left + 3, top + 3, face, look);
    if (face !== 'nap') P.dot(left + 3, top + 3, INK.m);
  }
  if (carries) crate(P, mid - 6 + tip, top - 14, 13);
}
