// What each layer of rock has kept, from older and older code.
// See docs/distribution/website.md *The page*.
import { INK, shades } from '../paints.js';
import { pickInk, rnd } from '../pixels.js';

/** Bone, light to dark. */
const BONE = shades('#fff6de', '#e6d6b4', '#b8a584', '#7d6c5c');

/** Somebody who knew how it all worked. */
const DAVE = [
  '...KKKKKKK....', '..KWWWWWwwK...', '.KWWWWWWwwvK..', '.KWKKWWKKwvK..', '.KWKKWWKKwvK..', '.KWWWKKWwwvK..',
  '..KWWWWwwvK...', '...KWKWKvK....', '....KKKKK.....', '....KWwK......', '.KKKKWwKKKK...', 'KWWWWWwwwwvK..',
  'KWKKKWwKKKvK..', 'KWKWWWwwvKvK..', 'KWKKKWwKKKvK..', 'KvKWWWwwvKvK..', '.K.KKWwKKK.K..', '...KWWwwvK....',
  '..KWWKKKvvKKK.', '.KWwK...KvwwwK', '..KK.....KKKK.',
];
/** A server nobody dares to switch off. */
const RACK = [
  'KKKKKKKKKKKKKKKKKK', 'KdddddddddddddddDK', 'KdKKKKKKKKKKKKKKDK', 'KdKxxxxxxxxxx1xKDK', 'KdKKKKKKKKKKKKKKDK',
  'KdKDDDDDDDDDD2xKDK', 'KdKxxxxxxxxxxxxKDK', 'KdKKKKKKKKKKKKKKDK', 'KdKDDDDDDDDDDxxKDK', 'KdKxxxxxxxxxx3xKDK',
  'KdKKKKKKKKKKKKKKDK', 'KdKDDDDxDDDDDxxKDK', 'KdKxxxxxxxxxxxxKDK', 'KdKKKKKKKKKKKKKKDK', 'KdddddddddddddddDK',
  'KDDDDDDDDDDDDDDDDK',
];
const CRT = [
  '.KKKKKKKKKKKKKKKKKKKK.', 'KwwwwwwwwwwwwwwwwwwwvK', 'KwKKKKKKKKKKKKKKKKKKvK', 'KwKVVVVVVVVVVVVVVVVKvK', 'KwKVVVVVVVVVVVVVVVVKvK',
  'KwKVVVVVVVVVVVVVVVVKvK', 'KwKVWWWWWWWWWWWWWWVKvK', 'KwKVWccccccccccccWVKvK', 'KwKVWWWWWWWWWWWWWWVKvK', 'KwKVVVVVVVVVVVVVVVVKvK',
  'KwKVVVVVVVVVVVVVVVVKvK', 'KwKKKKKKKKKKKKKKKKKKvK', 'KwwwwwwwwwwwwwwGwvvvvK', '.KKKKKKKKKKKKKKKKKKKK.', '.....KvvvvvvvvvvK.....',
  '...KKKKKKKKKKKKKKKK...', '...KwwwwwwwwwwwwwvK...', '...KKKKKKKKKKKKKKKK...',
];
const REX = [
  '.........KKKKKKKKK......', '......KKKWWWWWWWWWKK....', '....KKWWWWWWWWWWWWWWK...', '..KKWWWWKKKWWWWWWWWWWK..',
  '.KWWWWWWKXKKWWWKKWWWWwK.', 'KWWWWWWWKKKKWWKXXKWWwwK.', 'KWWWWWWWWWWWWWWKKWWwwvK.', 'KWKWKWKWKWWWWWWWWWwwvK..',
  '.K.K.K.K.KWKWWWWwwvvK...', '...........K.KKwwvvK....', '..K.K.K.K.K..KwwvvK.....', '.KWKWKWKWKWKKwwvvK......',
  '.KwwwwwwwwwwwwvvK.......', '..KKvvvvvvvvvvKK........', '....KKKKKKKKKK..........',
];
const FLOPPY = [
  'KKKKKKKKKKKK.', 'KVKddddddVcKK', 'KVKddddKdVccK', 'KVKddddKdVccK', 'KVKddddddVccK', 'KVVVVVVVVVccK',
  'KVWWWWWWWWVcK', 'KVWttttttWVcK', 'KVWWWWWWWWVcK', 'KVWvvvvvWWVcK', 'KVWWWWWWWWVcK', 'KKKKKKKKKKKKK',
];

/** Paints what is in the rock with its middle at `x`, in a slab `W` dots wide. */
export const RELICS = {
  /** Whatever this was, it was long. */
  bones(P, x) {
    const y = 13;
    const bent = (k) => Math.round(Math.sin(k * 0.06) * 2);
    for (let k = -30; k <= 26; k += 1) {
      P.rect(x + k, y + bent(k), 1, 3, INK.K);
      P.dot(x + k, y + 1 + bent(k), BONE[k % 4 ? 1 : 0]);
    }
    for (let k = 0; k < 9; k += 1) {
      const long = 4 + Math.round(Math.sin(((k + 1) / 10) * Math.PI) * 6);
      for (let q = 0; q < long; q += 1) {
        const rib = x - 22 + k * 5 + Math.round(Math.sin((q / long) * 2) * 2);
        P.rect(rib - 1, y + 3 + q, 3, 1, INK.K);
        P.dot(rib, y + 3 + q, BONE[q < long * 0.6 ? 0 : 1]);
      }
    }
    P.disc(x + 31, y, 5, INK.K);
    P.disc(x + 31, y, 4, BONE[0]);
    P.rect(x + 34, y + 1, 7, 4, INK.K);
    P.rect(x + 34, y + 1, 6, 3, BONE[1]);
    P.rect(x + 31, y - 1, 2, 2, INK.K);
    for (let q = 0; q < 3; q += 1) P.dot(x + 35 + q * 2, y + 4, INK.K);
  },
  rack(P, x) {
    P.art(RACK, { ...INK, 1: INK.x, 2: INK.x, 3: INK.x }, x - 9, 6);
  },
  /** An old shell. It still has its prompt. */
  shell(P, x) {
    const r = 11;
    const y = 15;
    for (let a = -r - 1; a <= r + 1; a += 1) {
      for (let b = -r - 1; b <= r + 1; b += 1) {
        const out = Math.hypot(a, b);
        if (out > r + 0.6) continue;
        const round = Math.atan2(b, a);
        const coil = (Math.log(out + 1.2) * 2.1 - round / (Math.PI * 2) + 9) % 1;
        const rib = Math.sin(round * 14 + out) * 0.7;
        P.dot(x + a, y + b, out > r - 0.5 || coil < 0.16 ? INK.K : pickInk(BONE, 1 + rib + (a + b) * 0.05, x + a, y + b));
      }
    }
    P.rect(x + 11, y - 3, 7, 9, INK.K);
    P.rect(x + 11, y - 2, 6, 7, BONE[1]);
    P.rect(x + 13, y - 2, 1, 7, BONE[2]);
    P.rect(x - 1, y - 4, 3, 9, INK.K);
    P.art(['.yy', 'y..', '.y.', '..y', 'yy.'], INK, x - 1, y - 2);
  },
  dave(P, x) {
    P.art(DAVE, INK, x - 7, 6);
  },
  crt(P, x) {
    P.art(CRT, INK, x - 11, 6);
  },
  rex(P, x) {
    P.art(REX, INK, x - 24, 7);
    P.art(FLOPPY, INK, x + 8, 9);
  },
  /** The roots of what grows on top. */
  roots(P, _, W) {
    for (let k = 0; k < W / 12; k += 1) {
      let x = rnd(k, 5) * W;
      for (let q = 0; q < 5 + rnd(k, 6) * 16; q += 1) {
        x += rnd(k, q) - 0.5;
        P.dot(x, q, q % 3 ? INK.b : INK.n);
        P.dot(x + 1, q, INK.N);
      }
    }
  },
};

/** The parts of them that still work. */
export const ALIVE = {
  rack(P, x, t, still) {
    [[9, INK.G], [11, INK.y], [15, INK.G]].forEach(([y, lit], i) => {
      P.dot(x + 4, y, still || Math.floor(t / (i * 170 + 370)) % 3 ? lit : INK.x);
    });
  },
  crt(P, x, t, still) {
    P.rect(x - 6, 13, 11, 1, INK.U);
    P.dot(x + 5, 13, !still && Math.floor(t / 500) % 2 ? INK.U : INK.c);
  },
  /** He waves. */
  dave(P, x, t, still) {
    if (!still && Math.floor(t / 3000) % 2 === 0) return;
    const up = still ? 0 : Math.floor(t / 180) % 2;
    P.rect(x + 5, 10 - up, 4, 7, INK.K);
    P.rect(x + 6, 11 - up, 2, 5, INK.W);
    P.rect(x + 5 + up * 2, 7 - up, 5, 5, INK.K);
    P.rect(x + 6 + up * 2, 8 - up, 3, 3, INK.W);
  },
};
