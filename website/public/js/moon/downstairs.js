// The seven rooms at the bottom of the ship, painted as those upstairs are. The
// last two have nothing to do with the work. See docs/distribution/website.md
// *How it is drawn*.
import { CAST, STARTLED, blocks } from '../mascots.js';
import { INK, SEAM, TINT } from '../paints.js';
import { Pix, clamp, ease, lerp, rnd } from '../pixels.js';
import { HIGH, WIDE, awake, standing } from './indoors.js';
import { local, lurking } from './local.js';

const BELL = ['..K..', '.KyK.', '.KyK.', 'KYyzK', 'KKKKK', '..K..'];
const RACCOON = [
  '..KK..........KK..',
  '.KddK........KddK.',
  '.KdDdKKKKKKKKdDdK.',
  '.KddddddddddddddK.',
  'KdddsssddddsssdddK',
  'KdssKKKKddKKKKssdK',
  'KdKKKYXKssKYXKKKdK',
  'KdKKKKKKssKKKKKKdK',
  'KdsKKKKSSSSKKKKsdK',
  '.KdsSSSSKKSSSSsdK.',
  '..KdSSSSKKSSSSdK..',
  '...KKdSSSSSSdKK...',
  '.....KKKKKKKK.....',
];
const SANDWICH = [
  '...KKKKKKKK...',
  '.KKLLLLLLLLKK.',
  'KLLLlLLLlLLLlK',
  'KGgGGgGGgGGgGK',
  'KttttttttttttK',
  'KlLLLLLLLLLLbK',
  '.KKKKKKKKKKKK.',
];
/** Who the mirror shows, one after another. */
const FACES = ['crest', 'twin', 'sprout', 'bloom', 'gem', 'skiter'];

let glass;

/** How long he stands there caught, and how long it takes him to be a rock, in ms. */
const [CAUGHT, TURNS] = [1500, 700];

export const DOWNSTAIRS = {
  /** A pot on the boil, and a bell to say when it is done. */
  background(P, { t, on }) {
    P.rect(2, 15, 17, 11, INK.K);
    P.rect(3, 16, 15, 9, INK.d);
    P.rect(3, 16, 15, 1, INK.S);
    P.rect(5, 19, 11, 5, INK.K);
    P.rect(6, 20, 9, 3, INK.o);
    P.rect(7 + (Math.floor(t / 150) % 3), 20, 4, 3, INK.y);
    P.rect(4, 7, 13, 8, INK.K);
    P.rect(5, 8, 11, 6, INK.t);
    P.rect(5, 8, 2, 6, INK.O);
    P.rect(3, 9, 15, 1, INK.K);
    const lid = 5 - (on ? Math.floor(t / 130) % 2 : 0);
    P.rect(4, lid, 13, 2, INK.K);
    P.rect(5, lid, 11, 1, INK.S);
    P.rect(9, lid - 2, 3, 2, INK.K);
    for (let i = 0; i < 4; i += 1) {
      const k = (t / (on ? 900 : 2600) + i / 4) % 1;
      P.disc(13 + k * 11, 5 - k * 2.4 + Math.sin(k * 7 + i) * 0.5, 0.8 + k * 0.7, INK.w);
    }
    standing(P, 'bloom', awake('bloom', t, 7), 20);
    // A chef's hat
    P.rect(23, HIGH - 17, 10, 5, INK.K);
    P.rect(24, HIGH - 16, 8, 3, INK.w);
    P.rect(25, HIGH - 13, 6, 2, INK.K);
    P.rect(25, HIGH - 13, 6, 1, INK.S);
    P.art(BELL, INK, 31 + (on ? (Math.floor(t / 90) % 3) - 1 : 0), 1);
  },

  /** A safe with a slot, and Skiter who has never seen inside. */
  secrets(P, { t, on }) {
    P.rect(1, 4, 21, 22, INK.K);
    P.rect(2, 5, 19, 19, INK.d);
    P.rect(2, 5, 19, 1, INK.S);
    P.rect(2, 5, 1, 19, INK.S);
    P.rect(5, 8, 13, 13, INK.K);
    P.rect(6, 9, 11, 11, INK.D);
    P.disc(11, 15, 3.6, INK.K);
    P.disc(11, 15, 2.6, INK.y);
    const turn = on ? t / 260 : 0.4;
    for (let i = 0; i < 3; i += 1) P.dot(11 + Math.round(Math.cos(turn + i * 2.1) * 4), 15 + Math.round(Math.sin(turn + i * 2.1) * 4), INK.y);
    P.rect(8, 10, 7, 1, INK.K);
    for (let i = 0; i < 4; i += 1) P.rect(3 + i * 5, 24, 2, 2, INK.K);
    const k = on ? (t / 1300) % 1 : 0.1;
    if (k < 0.8) {
      const x = lerp(21, 9, ease(k * 1.3));
      P.rect(x, 9, 7, 3, INK.K);
      P.rect(x, 9, 6, 2, INK.w);
      P.rect(x + 1, 10, 4, 1, INK.t);
    }
    standing(P, 'skiter', awake('skiter', t, 8), 20);
  },

  /** Parcels on a belt, and a stamp that comes down on every one of them. */
  hooks(P, { t, on }) {
    const k = (t / (on ? 900 : 2600)) % 1;
    const along = Math.min(1, k * 1.7) * 14;
    P.rect(0, 20, WIDE, 6, INK.K);
    for (let i = 0; i < WIDE; i += 1) P.dot(i, 21, (i + 400 - Math.floor(along)) % 7 < 3 ? INK.d : INK.D);
    for (let i = 3; i < WIDE; i += 8) P.disc(i, 24, 1.3, INK.s);
    for (let i = -1; i < 3; i += 1) {
      const x = Math.round(i * 14 + along - 2);
      P.rect(x, 12, 9, 8, INK.K);
      P.rect(x + 1, 13, 7, 6, INK.B);
      P.rect(x + 4, 13, 1, 6, INK.b);
      if ((x > 17 || (x > 10 && k > 0.78)) && x + 9 <= WIDE) {
        P.rect(x + 2, 14, 5, 4, INK.w);
        for (const [a, b] of [[3, 16], [4, 17], [5, 15], [6, 14]]) P.dot(x + a, b, INK.h);
      }
    }
    const down = k > 0.6 ? Math.sin(((k - 0.6) / 0.4) * Math.PI) * 5 : 0;
    P.rect(14, 1, 5, 2 + down, INK.K);
    P.rect(15, 0, 3, 3 + down, INK.S);
    P.rect(11, 3 + down, 11, 4, INK.K);
    P.rect(12, 4 + down, 9, 2, INK.o);
    P.rect(28, 3, 7, 6, INK.K);
    P.rect(29, 4, 5, 4, INK.M);
    P.rect(30, 5, 3, 1, INK.Q);
  },

  /** Sprout paints what is in the window. */
  pictures(P, { t, on }) {
    P.line(4, 25, 8, 17, INK.n);
    P.line(17, 25, 13, 17, INK.n);
    P.rect(2, 2, 18, 17, INK.K);
    P.rect(3, 3, 16, 15, INK.X);
    const done = on ? (t / 2600) % 1.25 : 0.55;
    for (let j = -5; j <= 5; j += 1) {
      for (let i = -5; i <= 5; i += 1) {
        if (i * i + j * j >= 29 || (j + 5.5) / 11 >= done) continue;
        const sea = i < -2 ? INK.u : INK.c;
        P.dot(11 + i, 10 + j, rnd(Math.floor(i / 2) + 9, Math.floor(j / 2) + 4) > 0.55 ? INK.g : sea);
      }
    }
    if (done < 1) {
      P.line(21, 15, 13, 4 + done * 11, INK.l);
      P.dot(13, 4 + done * 11, INK.g);
    }
    for (const [x, y] of [[5, 5], [17, 7], [16, 15]]) P.dot(x, y, INK.w);
    standing(P, 'sprout', awake('sprout', t, 9), 20);
    // A beret
    P.rect(25, HIGH - 10, 8, 2, INK.t);
    P.rect(23, HIGH - 9, 6, 1, INK.T);
  },

  /** Skiter in front of a mirror that has somebody else in it. */
  mascots(P, { t, on }) {
    P.rect(1, 2, 21, 23, INK.K);
    P.rect(2, 3, 19, 21, INK.y);
    P.rect(2, 3, 19, 1, INK.Y);
    P.rect(20, 4, 1, 20, INK.z);
    P.rect(4, 5, 15, 17, INK.K);
    P.rect(5, 6, 13, 15, INK.U);
    const who = FACES[on ? Math.floor(t / 620) % 6 : 5];
    const tall = Math.max(...blocks(CAST[who]).map(([, y, , h]) => y + h));
    glass ||= new Pix(20, 16);
    glass.clear();
    glass.mascot(CAST[who], 1, 14 - tall, 1, TINT[who], SEAM);
    for (let j = 0; j < 15; j += 1) {
      for (let i = 0; i < 13; i += 1) {
        const c = glass.at(16 - i, j) || ((i + j) % 9 < 2 && INK.w);
        if (c) P.dot(5 + i, 6 + j, c);
      }
    }
    const face = awake('skiter', t, 10);
    standing(P, 'skiter', on && face === CAST.skiter ? STARTLED.skiter : face, 20);
  },

  /** Somebody who got in with the crates, and his lunch. */
  storage(P, { t, on }) {
    for (const [x, y, w] of [[24, 6, 13], [22, 16, 15]]) {
      P.rect(x, y, w, 10, INK.K);
      P.rect(x + 1, y + 1, w - 2, 8, INK.B);
      P.rect(x + 1, y + 5, w - 2, 1, INK.b);
      P.rect(x + (w >> 1), y + 1, 1, 8, INK.b);
    }
    const bite = on ? Math.floor(t / 260) % 2 : 0;
    P.art(RACCOON, INK, 3, 4 + bite);
    if (awake('crest', t, 11) !== CAST.crest) for (const x of [8, 14]) P.rect(x, 10 + bite, 2, 1, INK.K);
    P.rect(1, 19, 22, 7, INK.K);
    P.rect(2, 20, 20, 5, INK.B);
    P.rect(2, 22, 20, 1, INK.b);
    P.art(SANDWICH, INK, 5, 14 - bite);
    for (const x of [3, 18]) P.rect(x, 16 - bite, 3, 3, INK.K);
    for (let i = 0; on && i < 3; i += 1) {
      const k = (t / 500 + i / 3) % 1;
      P.dot(8 + i * 4 + k * 3, 17 + k * 6, INK.l);
    }
  },

  /** Nothing in it but a lamp and a cobweb. `age` is how long ago somebody looked in. */
  empty(P, { t, now, on, still, lit, age }) {
    const swing = Math.sin(t / 700) * (on ? 0.5 : 0.12);
    const [x, y] = [14 + Math.sin(swing) * 7, 1 + Math.cos(swing) * 7];
    P.line(14, 1, x, y, INK.K);
    P.disc(x, y + 2, 2.2, INK.K);
    P.disc(x, y + 2, 1.3, on ? INK.Y : INK.s);
    for (let i = 0; i < 6; i += 1) P.dot(i, 6 - i, INK.S);
    P.line(0, 0, 5, 4, INK.S);
    P.dot(2, 5, INK.S);
    P.dot(5, 2, INK.S);
    // Somebody was in here. With the light on he is a rock, and has been one all along
    if (!lit && !now) {
      lurking(P, 28, 9, [t % 5200 < 2600 ? -1 : 1, 1], !still && awake('crest', t, 7) !== CAST.crest);
      return;
    }
    let since = Infinity;
    if (now) since = still ? 0 : age;
    const k = clamp((since - CAUGHT) / TURNS, 0, 1);
    let eyes = 'open';
    if (k) eyes = 'shut';
    if (k >= 1) eyes = since > 3600 && since % 5200 < 1500 ? 'one' : 'none';
    local(P, 27, HIGH, {
      neck: 2, stance: 5, up: 1 - k, hue: k ? 1 - k * 1.2 : 1, rim: true, eyes, look: k >= 1 ? [-1, 0] : [-0.4, 0.3],
      left: k ? undefined : [-10, -6, -1, 4], right: k ? undefined : [10, -6, 1, 4],
    });
  },
};
