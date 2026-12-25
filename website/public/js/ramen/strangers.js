// The three who are new in town: a tin robot with a key in its side, a green alien
// with four arms, and a yeti. Here they stand about; chefs.js has them behind a
// counter. See docs/distribution/website.md *How it is drawn*.
import { INK, shades } from '../paints.js';
import { Pix, clamp, ink, pickInk } from '../pixels.js';
import { canopy } from './folk.js';

const TIN = [
  '........t........', '........K........', '...KKKKKKKKKKK...', '..KYyyyyyyyyyzK..', '.KKyKKKKKKKKKzKK.', 'KtKyKkkkkkkkKzKTK', 'KtKyKkkkkkkkKzKTK', 'KTKyKkkkkkkkKzKrK',
  '.KKyKKKKKKKKKzKK.', '..KyzKzKzKzKzzK..', '...KKKKKKKKKKK...', '......KsDdK......', '..KKKKKKKKKKKKK..', '.KKtttttttttTTKK.', 'KsKtWWWWWWWvTrKsK', 'KDKtWgWWWtWvTrKDK',
  'KsKtWWWWWWWvTrKsK', 'KDKTTTTTTTTTrrKDK', 'KsKrrrrrrrrrrrKsK', '.K.KKKKKKKKKKK.K.', '....KsDK.KsDK....', '...KtTTK.KtTTK...', '...KKKKK.KKKKK...',
];
const SLIME = [
  '...KKKKK.......KKKKK...', '..KWWWWWK.....KWWWWWK..', '..KWWWWWK.....KWWWWWK..', '..KWWWWWK.....KWWWWWK..', '..KwWWWwK.....KwWWWwK..', '...KKKKK.......KKKKK...',
  '.....KGK.......KgK.....', '.....KGgK.....KGgK.....', '......KGgK...KGgK......', '......KGGGKKKGGgK......', '.KK..KGIGGGGGGGggK..KK.', 'KGGK.KGGGGGGGGIggK.KGgK',
  'KGK..KGKGGGGGGKghK..KgK', 'KGGKKGGGKKKKKKgghhKKGgK', '.KGGGGGGGGGGGGgghhGGgK.', '..KKKKGIGGGGGGgghKKKK..', '.KK..KGGGLLLGGgghK..KK.', 'KGGKKKGGLLLLLGIghKKKGgK',
  'KGGGGGGGLLLLLGgghhGGGgK', '.KKKKKGGLLLLLGgghKKKKK.', '.....KGGGLLLGggghhK....', '.....KKKKKKKKKKKKKK....',
];
const FUR = [
  '..KK...............KK..', '.KLLK.............KLlK.', '.KLlK...KKKKKKK...KLlK.', '..KlKKKKWWWWWWWKKKKlK..', '...KKWWWWWWWWWWWWWKK...', '...KWWWWWWWWWWWWWSSK...',
  '..KWWWaaaaaaaaaaWSSK...', '..KWWaaaaaaaaaaaaWSSK..', '.KWWWaaaaaaaaaaaaWSSK..', '.KWWWaaaaaaaaaaaAWSSsK.', '.KWWWaaKKKKKKKKaAWSSsK.', 'KWWWWaaaKWKKWKaaAWWSSsK',
  'KWWSWWaaaKKKKaaAWWSSSsK', 'KWWSKWWWaaaaAAWWWSKSSsK', 'KWWSKWWWWWWWWWWWWSKSSsK', 'KWSSKWWWWWWWWWWWSSKSssK', 'KSSsKSWWWWWWWWWWSSKSssK', 'KaaAKSWWWWWWWWWSSsKaaAK',
  'KaAAKSSWWWWWWWSSSsKaAAK', '.KKKKSSSWWWWWSSSssKKKK.', '....KSSSSKKKSSSssK.....', '...KaaaaAK.KaaaaAK.....', '...KKKKKKK.KKKKKKK.....',
];

/** What a screen for a face glows in. */
export const GLOW = ink('#7df0ff');

/** Each looks from -1, left, to 1, right, and can have its eyes shut. A robot's `key` is how far it has turned, if it has one. */
function tin(P, x, y, { look = 0, shut = false, key = undefined }) {
  if (key !== undefined) {
    const k = Math.round(Math.abs(Math.cos(key)) * 2);
    P.rect(x + 14, y + 11, 5, 1, INK.K);
    P.rect(x + 18, y + 10 - k, 4, 3 + k * 2, INK.K);
    P.rect(x + 19, y + 11 - k, 2, 1 + k * 2, INK.s);
    if (k) P.rect(x + 18, y + 11, 3, 1, INK.K);
  }
  P.art(TIN, INK, x, y);
  for (const eye of [6, 9]) P.rect(x + eye + look, y + (shut ? 6 : 5), 2, shut ? 1 : 2, GLOW);
}

function slime(P, x, y, { look = 0, shut = false }) {
  P.art(SLIME, INK, x, y);
  const to = clamp(Math.round(1.5 + look * 1.4), 0, 3);
  for (const eye of [3, 15]) {
    if (shut) {
      P.rect(x + eye, y + 1, 5, 4, INK.G);
      P.rect(x + eye, y + 3, 5, 1, INK.K);
    } else {
      P.rect(x + eye + to, y + 2, 2, 2, INK.K);
    }
  }
}

function fur(P, x, y, { look = 0, shut = false }) {
  P.art(FUR, INK, x, y);
  for (const eye of [7, 13]) {
    if (shut) P.rect(x + eye - (eye < 9 ? 1 : 0), y + 8, 3, 1, INK.K);
    else P.rect(x + eye + Math.sign(look), y + 7, 2, 2, INK.K);
  }
}

/** A canopy without its stick, for an antenna, an eye or the top of a head. */
function parasol(P, x, y, light, dark, half, tall) {
  canopy(P, x, y, light, dark, half, tall, 0.3, (i) => Math.abs(i) === half || (half > 6 && Math.abs(i % 5) < 1));
  P.dot(x, y - 1, INK.K);
}

const [BLUE, NAVY, PINK, PLUM, YELLOW, OCHRE, RED, WINE] = shades('#53b8ff', '#2c6cc0', '#ff8fb4', '#c8487f', '#ffd23f', '#c08a24', '#ff5a52', '#a02038');

/** How each is drawn, how big, and what keeps the rain off. */
const SMALL = {
  tin: { draw: tin, w: 17, h: 23, cover: (P, x, y) => parasol(P, x + 8, y - 4, BLUE, NAVY, 9, 4) },
  slime: {
    draw: slime, w: 23, h: 22,
    cover: (P, x, y) => {
      parasol(P, x + 5, y - 3, PINK, PLUM, 5, 3);
      parasol(P, x + 17, y - 3, YELLOW, OCHRE, 5, 3);
    },
  },
  fur: {
    draw: fur, w: 23, h: 23,
    cover: (P, x, y) => {
      P.rect(x + 10, y - 1, 1, 4, INK.K);
      parasol(P, x + 10, y - 4, RED, WINE, 7, 3);
    },
  },
};

/** Drawing one of them costs more than drawing a mascot, so each pose is kept once it has been drawn. */
const POSES = new Map();
const MOST = 240;
export function pose(things, w, h, paint) {
  const key = JSON.stringify(things);
  if (!POSES.has(key)) {
    if (POSES.size > MOST) POSES.clear();
    const sheet = new Pix(w, h);
    paint(sheet);
    POSES.set(key, sheet);
  }
  return POSES.get(key);
}

/** One of the three on the ground at `foot`: `x` is the left of a place 24 dots wide. `wet` is for when it rains. */
export function stranger(P, who, x, foot, does = {}) {
  const { draw, w, h, cover } = SMALL[who];
  P.paste(pose([who, does], 34, 34, (sheet) => {
    const [left, top] = [5 + ((24 - w) >> 1), 33 - h];
    draw(sheet, left, top, does);
    if (does.wet) cover(sheet, left, top);
  }), x - 5, foot - 33);
}

const HULL = shades('#e6dcff', '#b7a4e6', '#8068bc', '#523f8a');
const [LID, PORT] = shades('#efe8ff', '#6a55a4');

/** A small open saucer with two of them in it, and with a `bag` their supper on a string. */
export function saucer(P, x, y, t, { bag = false, still = false } = {}) {
  const foot = y + 21;
  const mid = x + 26;
  const beat = Math.floor(t / 260);
  const wave = Math.floor(t / 240) % 2 ? -2 : 0;
  if (bag) {
    const [a, b] = [mid + Math.round(Math.sin(t / 520) * 2), foot + 15];
    P.line(mid, foot + 10, a, b, INK.K);
    P.rect(a - 6, b, 13, 13, INK.K);
    P.rect(a - 5, b + 1, 11, 11, INK.W);
    P.rect(a + 3, b + 1, 3, 11, INK.w);
    P.rect(a - 5, b + 1, 11, 2, INK.v);
    P.disc(a, b + 7, 3, INK.t);
    P.dot(a - 1, b + 6, INK.H);
  }
  stranger(P, 'slime', x + 24, foot + 3, { look: still ? 0 : [0, 0, -1, 1][(beat % 16) >> 2], shut: beat % 19 === 7 });

  // The robot waves
  const [arm, hand] = [x + 8, x + 6 + wave];
  [[0, -1, INK.K], [1, 0, INK.s], [2, 1, INK.K]].forEach(([from, to, c]) => P.line(arm + from, foot - 4, hand + to, foot - 11, c));
  P.rect(hand - 2, foot - 15, 5, 5, INK.K);
  P.rect(hand - 1, foot - 14, 3, 3, INK.t);
  P.dot(hand - 1, foot - 14, INK.H);
  stranger(P, 'tin', x + 4, foot + 5, { key: (beat % 16) * (Math.PI / 8), shut: beat % 23 === 3 });

  P.oval(mid, foot + 3, 26, 7, INK.K);
  P.oval(mid, foot + 3, 25, 6, (a, b) => pickInk(HULL, (b - foot + 3) / 4.4 + (a - mid) / 50 + 0.2, a, b));
  P.rect(x + 6, foot - 2, 41, 1, INK.K);
  P.rect(x + 8, foot - 1, 37, 1, LID);
  P.oval(mid, foot + 9, 9, 3, INK.K);
  P.oval(mid, foot + 8, 8, 3, PORT);
  // The lamps along its edge take turns
  [8, 15, 23, 31, 38, 45].forEach((left, i) => {
    const at = foot + 2 + (i === 0 || i === 5 ? -1 : 0);
    P.rect(x + left - 2, at, 5, 3, INK.K);
    P.rect(x + left - 1, at - 1, 3, 5, INK.K);
    P.rect(x + left - 1, at, 3, 3, (i + beat) % 3 === 0 ? INK.Y : INK.H);
    P.dot(x + left - 1, at, INK.W);
  });
}

/** The yeti's breakfast, since the sun is up. */
export function icePop(P, x, y, bitten = false) {
  P.rect(x - 1, y, 6, 9, INK.K);
  P.rect(x, y - 1, 4, 1, INK.K);
  P.rect(x, y, 4, 8, INK.H);
  P.rect(x, y, 1, 8, INK.W);
  P.rect(x + 3, y + 1, 1, 7, INK.I);
  if (bitten) {
    P.rect(x + 2, y - 1, 3, 3, ink('#d3dcf0'));
    for (let i = 0; i < 3; i += 1) P.dot(x + 1 + i, y + i, INK.K);
  }
  P.rect(x + 1, y + 9, 2, 4, INK.K);
  P.rect(x + 1, y + 9, 1, 3, INK.B);
}

/** One of a pair on the washing line. There can be only one owner. */
export const MITTEN = [
  'KKKKKKKK..', 'KWvWvWvK..', 'KWvWvWvK..', 'KKKKKKKK..', 'KaaaaaAK..', 'KaaaaaAKK.', 'KaaaaaAaAK', 'KaaaaaAaAK', 'KaaaaaAKK.', 'KaaaaaAK..', 'KaaaaaAK..', '.KaaaAK...',
  '..KKKK....',
];
