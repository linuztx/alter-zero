// What is in the bag, each thing painted from above on a sheet of its own, and
// the bag. See docs/distribution/website.md *How it is drawn*.
import { INK, ramp } from '../paints.js';
import { grain, pickInk } from '../pixels.js';

/** How big a thing's sheet is, in dots. */
export const THING = [34, 30];

const PAPER = [ramp('Ww'), ramp('wv')];
const BRASS = ramp('YyzZ');
const FACE = ramp('Ww');
const GLASS = ramp('WYyz');
const ENAMEL = ramp('UucVf');
const LID = ramp('uc');
const LENS = ramp('UcVX');

/** By the name on its button (`data-gear`), in the order they go into the bag. */
export const THINGS = {
  map(P) {
    for (let fold = 0; fold < 4; fold += 1) {
      for (let y = 0; y < 21; y += 1) {
        for (let x = 0; x < 7; x += 1) {
          const X = 3 + fold * 7 + x;
          const Y = 4 + y + (fold % 2 ? 1 - (x >> 2) : x >> 2);
          P.dot(X, Y, pickInk(PAPER[fold % 2], x / 9, X, Y));
        }
      }
    }
    for (const y of [3, 26]) P.rect(3, y, 28, 1, INK.K);
    for (const x of [2, 31]) P.rect(x, 4, 1, 23, INK.K);
    // A wood, a river, and the way to the cross
    P.disc(9, 11, 3, INK.g);
    P.disc(12, 12, 2, INK.g);
    P.line(17, 22, 22, 18, INK.u);
    P.line(22, 18, 30, 19, INK.u);
    P.line(17, 23, 22, 19, INK.u);
    for (const [x, y] of [[5, 22], [8, 20], [10, 17], [13, 16], [15, 13], [18, 11], [21, 10]]) P.rect(x, y, 2, 1, INK.t);
    P.line(24, 6, 28, 10, INK.t);
    P.line(28, 6, 24, 10, INK.t);
    P.line(25, 6, 29, 10, INK.T);
  },

  compass(P) {
    P.rect(14, 1, 6, 4, INK.K);
    P.rect(15, 2, 4, 2, INK.z);
    P.disc(17, 16, 12.4, INK.K);
    P.disc(17, 16, 11.4, (x, y) => pickInk(BRASS, (x + y - 18) / 12, x, y));
    P.disc(17, 16, 8.6, INK.K);
    P.disc(17, 16, 7.8, (x, y) => pickInk(FACE, (y - 10) / 14, x, y));
    for (const [x, y] of [[17, 9], [17, 23], [10, 16], [24, 16]]) P.dot(x, y, INK.N);
    for (let i = 0; i < 6; i += 1) {
      P.rect(17 + i, 15 - i, i > 3 ? 1 : 2, 2, INK.t);
      P.rect(16 - i, 16 + i, 2, 2, INK.x);
    }
    P.rect(16, 15, 3, 3, INK.K);
    P.dot(17, 16, INK.y);
  },

  radio(P) {
    for (const [x, y, shell] of [[4, 0, 'gij'], [18, 2, 'oPr']]) {
      P.rect(x + 2, y, 3, 8, INK.K);
      P.rect(x + 3, y + 1, 1, 7, INK.d);
      P.box(x, y + 7, 12, 20, ramp(shell), INK.K);
      P.rect(x + 2, y + 9, 8, 4, INK.K);
      P.rect(x + 3, y + 10, 6, 2, INK.I);
      for (let j = 0; j < 3; j += 1) P.rect(x + 3, y + 16 + j * 2, 6, 1, INK.K);
      P.rect(x + 3, y + 23, 2, 2, INK.y);
      P.rect(x + 7, y + 23, 2, 2, INK.K);
    }
  },

  tool(P) {
    P.rect(3, 13, 28, 10, INK.K);
    P.rect(4, 14, 26, 8, INK.t);
    P.rect(4, 14, 26, 2, INK.o);
    P.rect(4, 20, 26, 2, INK.T);
    P.rect(15, 16, 4, 4, INK.W);
    P.rect(16, 15, 2, 6, INK.W);
    for (const x of [5, 27]) P.rect(x, 17, 2, 2, INK.s);
    // The big blade, narrower towards its point
    const point = (i) => (i > 8 ? (i - 8) * 1.6 : 0);
    for (let i = 0; i < 12; i += 1) P.rect(4 + i, 12 - i, 7 - point(i), 3, INK.K);
    for (let i = 0; i < 11; i += 1) {
      P.rect(5 + i, 12 - i, 5 - point(i), 1, INK.S);
      if (i < 9) P.rect(8 + i, 12 - i, 2, 1, INK.d);
    }
    // The bottle opener, and the saw
    P.rect(24, 3, 5, 11, INK.K);
    P.rect(25, 4, 3, 10, INK.s);
    P.rect(25, 4, 1, 10, INK.S);
    for (const x of [24, 27]) P.rect(x, 2, 2, 3, INK.K);
    for (const x of [18, 21]) P.rect(x, 4, 1, 10, INK.K);
    P.rect(19, 4, 2, 10, INK.d);
    for (let i = 0; i < 5; i += 1) P.rect(19, 5 + i * 2, 2, 1, INK.D);
  },

  guide(P) {
    P.box(5, 3, 24, 25, ramp('hij'), INK.K);
    P.rect(5, 3, 4, 25, INK.K);
    P.rect(6, 4, 2, 23, INK.J);
    P.rect(26, 5, 2, 21, INK.W);
    P.rect(11, 7, 13, 4, INK.y);
    P.rect(11, 7, 13, 1, INK.Y);
    for (let i = 0; i < 5; i += 1) P.rect(17 - i, 14 + i * 2, i * 2 + 1, 2, i < 2 ? INK.G : INK.g);
    P.rect(16, 24, 3, 2, INK.b);
    P.rect(21, 1, 3, 6, INK.K);
    P.rect(22, 1, 1, 5, INK.t);
  },

  aid(P) {
    P.box(3, 7, 29, 20, ramp('Wsd'), INK.K);
    P.rect(12, 4, 11, 4, INK.K);
    P.rect(14, 5, 7, 3, 0);
    P.rect(14, 11, 7, 13, INK.T);
    P.rect(11, 14, 13, 7, INK.T);
    P.rect(14, 11, 6, 12, INK.t);
    P.rect(11, 14, 12, 6, INK.t);
    P.rect(5, 24, 25, 1, INK.d);
    for (const x of [6, 26]) P.rect(x, 9, 3, 2, INK.K);
  },

  log(P) {
    P.box(5, 3, 25, 25, ramp('BnN'), INK.K);
    P.rect(8, 6, 19, 19, INK.W);
    P.rect(8, 23, 19, 2, INK.v);
    P.rect(26, 6, 1, 19, INK.v);
    for (let i = 0; i < 7; i += 1) {
      P.rect(3, 5 + i * 3, 5, 2, INK.K);
      P.rect(4, 5 + i * 3, 3, 1, INK.s);
    }
    [12, 9, 13, 7, 10].forEach((long, i) => P.rect(11, 9 + i * 3, long, 1, i === 3 ? INK.t : INK.c));
    // Its pencil
    for (let i = 0; i < 13; i += 1) {
      P.rect(19 + i, 26 - i, 3, 2, i > 10 ? INK.K : INK.y);
      P.dot(20 + i, 27 - i, INK.z);
    }
  },

  lamp(P) {
    for (let i = 0; i < 26; i += 1) {
      const y = 8 + Math.round(Math.sin((i / 25) * 3.14) * -6);
      P.rect(4 + i, y - 1, 1, 7, INK.K);
      P.rect(4 + i, y, 1, 5, i % 5 < 2 ? INK.t : INK.T);
    }
    P.box(9, 10, 16, 15, ramp('sDx'), INK.K);
    P.disc(17, 17, 6.4, INK.K);
    P.disc(17, 17, 5.4, (x, y) => pickInk(GLASS, Math.hypot(x - 15, y - 15) / 3, x, y));
    P.rect(14, 26, 7, 2, INK.K);
    for (const x of [8, 24]) P.rect(x, 6, 3, 8, INK.K);
  },

  box(P) {
    P.box(3, 6, 29, 21, ramp('dDx'), INK.K);
    P.rect(4, 12, 27, 1, INK.K);
    P.rect(5, 8, 25, 1, INK.s);
    for (let i = 0; i < 4; i += 1) P.rect(6 + i * 7, 14, 1, 11, INK.X);
    // The padlock
    P.rect(12, 11, 11, 11, INK.K);
    P.rect(13, 14, 9, 7, INK.y);
    P.rect(13, 14, 9, 1, INK.Y);
    P.rect(13, 19, 9, 2, INK.Z);
    for (const x of [14, 20]) P.rect(x, 10, 1, 4, INK.s);
    P.rect(15, 9, 5, 1, INK.s);
    P.rect(17, 16, 1, 3, INK.K);
    P.rect(16, 15, 3, 2, INK.K);
  },

  kettle(P) {
    P.disc(16, 17, 10.6, INK.K);
    P.disc(16, 17, 9.6, (x, y) => pickInk(ENAMEL, (x + y - 17) / 7.4, x, y));
    P.disc(16, 17, 4.6, INK.K);
    P.disc(16, 17, 3.7, (x, y) => pickInk(LID, (x + y - 29) / 8, x, y));
    P.rect(15, 16, 3, 3, INK.K);
    P.dot(16, 17, INK.y);
    for (let i = 0; i < 7; i += 1) {
      const up = i >> 1;
      P.rect(24 + i, 11 - up, 2, 5 - up, INK.K);
      P.rect(24 + i, 12 - up, 1, 3 - up, INK.u);
    }
    for (let i = 0; i < 13; i += 1) {
      const y = 5 + Math.round(((i - 6) / 6) ** 2 * 5);
      P.rect(10 + i, y - 1, 1, 4, INK.K);
      P.rect(10 + i, y, 1, 2, INK.n);
    }
  },

  whistle(P) {
    P.disc(12, 18, 8.4, INK.K);
    P.disc(12, 18, 7.4, (x, y) => pickInk(BRASS, (x + y - 21) / 7, x, y));
    P.rect(12, 9, 18, 9, INK.K);
    P.rect(12, 10, 17, 7, INK.y);
    P.rect(12, 10, 17, 2, INK.Y);
    P.rect(12, 15, 17, 2, INK.z);
    P.rect(17, 9, 5, 4, INK.K);
    P.disc(12, 18, 3.4, INK.K);
    P.disc(12, 18, 2.4, INK.Z);
    P.rect(1, 13, 4, 4, INK.K);
    P.rect(2, 14, 2, 2, INK.s);
    for (let i = 0; i < 14; i += 1) P.rect(3 + i * 1.4, 8 - Math.sin(i / 4) * 5, 2, 2, i % 2 ? INK.t : INK.T);
  },

  camera(P) {
    P.box(3, 9, 29, 18, ramp('Dxk'), INK.K);
    P.rect(4, 13, 27, 8, INK.n);
    P.rect(4, 13, 27, 1, INK.b);
    P.rect(7, 5, 9, 5, INK.K);
    P.rect(8, 6, 7, 4, INK.d);
    P.rect(23, 6, 5, 4, INK.K);
    P.rect(24, 7, 3, 2, INK.t);
    P.disc(18, 18, 7.2, INK.K);
    P.disc(18, 18, 6.2, INK.s);
    P.disc(18, 18, 4.8, INK.K);
    P.disc(18, 18, 3.8, (x, y) => pickInk(LENS, (x + y - 32) / 2.6, x, y));
    P.dot(16, 16, INK.W);
    P.rect(25, 11, 4, 2, INK.Y);
  },

  socks(P) {
    for (const [x, y] of [[5, 3], [18, 5]]) {
      P.rect(x, y, 9, 15, INK.K);
      P.rect(x + 1, y + 1, 7, 14, INK.W);
      P.rect(x + 1, y + 12, 12, 10, INK.K);
      P.rect(x + 1, y + 12, 11, 9, INK.W);
      P.rect(x + 1, y + 1, 7, 3, INK.t);
      for (const stripe of [6, 8]) P.rect(x + 1, y + stripe, 7, 1, INK.t);
      P.rect(x + 9, y + 14, 3, 7, INK.t);
      P.rect(x + 1, y + 18, 3, 3, INK.t);
      P.rect(x, y + 13, 1, 8, INK.K);
      for (let i = 0; i < 9; i += 1) if (grain(x + i, y + 3) > 0.5) P.dot(x + 4 + i, y + 20, INK.w);
    }
    P.rect(7, 13, 2, 2, INK.K);
  },

  // Only a ring of crumbs, and whose they are
  sandwich(P) {
    const plate = [
      [6, 9], [9, 7], [13, 6], [18, 6], [23, 7], [27, 9], [29, 13], [29, 18], [27, 22], [23, 24], [18, 25], [13, 25], [8, 24], [5, 21], [4, 17], [4, 13],
    ];
    for (const [x, y] of plate) P.rect(x, y, 2, 1, INK.b);
    [[13, 14], [18, 17], [15, 19], [22, 13], [20, 21], [10, 18]].forEach(([x, y], i) => {
      if (i % 2) P.rect(x, y, 1, 2, INK.B);
      else P.rect(x, y, 2, 1, INK.l);
    });
    P.art(PAW, { K: INK.b }, 24, 14);
  },
};

const PAW = ['..K.K.', '.K.K.K', '......', '.KKKK.', 'KKKKKK', '.KKKK.'];

const CANVAS = ramp('otTr');
const FLAP = ramp('OotT');

/** Crest's bag from the front, 34 dots by 40. `squash` is how hard something is being pushed into it. */
export function rucksack(P, x, y, squash = 0) {
  const q = Math.round(squash);
  const wide = 32 + q * 2;
  const high = 38 - q * 2;
  const X = x - q;
  const Y = y + q * 2;
  P.rect(X + 10, Y - 5, 12 + q * 2, 6, INK.K);
  P.rect(X + 12, Y - 3, 8 + q * 2, 4, 0);
  for (const side of [X - 3, X + wide - 2]) {
    P.rect(side, Y + 14, 5, 18, INK.K);
    P.rect(side + 1, Y + 15, 3, 16, INK.T);
  }
  P.rect(X + 1, Y, wide - 2, high, INK.K);
  P.rect(X, Y + 2, wide, high - 4, INK.K);
  for (let j = 1; j < high - 1; j += 1) {
    for (let i = 1; i < wide - 1; i += 1) {
      P.dot(X + i, Y + j, pickInk(CANVAS, (i / wide) * 1.7 + (j / high) * 1.1 + (j < 3 ? -0.6 : 0), X + i, Y + j));
    }
  }
  P.rect(X, Y + 12, wide, 2, INK.K);
  for (let j = 1; j < 12; j += 1) {
    for (let i = 1; i < wide - 1; i += 1) P.dot(X + i, Y + j, pickInk(FLAP, (i / wide) * 1.4 + j / 12, X + i, Y + j));
  }
  for (const i of [8, wide - 11]) {
    P.rect(X + i, Y + 3, 3, 17, INK.K);
    P.rect(X + i + 1, Y + 3, 1, 16, INK.y);
    P.rect(X + i - 1, Y + 13, 5, 4, INK.K);
    P.rect(X + i, Y + 14, 3, 2, INK.s);
  }
  P.rect(X + 5, Y + 21, wide - 10, 13, INK.K);
  P.rect(X + 6, Y + 22, wide - 12, 11, INK.t);
  P.rect(X + 6, Y + 22, wide - 12, 2, INK.o);
  P.rect(X + 6, Y + 31, wide - 12, 2, INK.T);
  P.rect(X + (wide >> 1) - 2, Y + 25, 4, 3, INK.y);
}
