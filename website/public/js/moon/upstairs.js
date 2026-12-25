// The seven rooms at the top of the ship. Each is painted on a sheet of its own
// size, over its walls; `on` says that a visitor looks in, and then they make an
// effort. See docs/distribution/website.md *How it is drawn*.
import { CAST, SKITTER, STARTLED } from '../mascots.js';
import { INK, ramp } from '../paints.js';
import { Pix, lerp, pickInk, rnd } from '../pixels.js';
import { HIGH, awake, standing } from './indoors.js';

const EVENING = ramp('Oop');
const SPINES = ramp('tyugoaW');
/** From one socket to another, in the order that Twin plugs them in. */
const CABLES = [[0, 5, INK.o], [2, 7, INK.u], [1, 10, INK.G], [3, 8, INK.H]];

/** One of two, by turns: `ms` each, and only while somebody looks. */
const beat = (t, on, ms) => (on ? Math.floor(t / ms) % 2 : 0);

let bones;

export const UPSTAIRS = {
  /** A checklist on the wall, and Gem who crosses things off it. */
  plan(P, { t, on }) {
    P.rect(3, 3, 17, 18, INK.K);
    P.rect(4, 4, 15, 16, INK.W);
    P.rect(4, 4, 15, 2, INK.o);
    const done = on ? Math.floor(t / 480) % 6 : 2;
    [8, 6, 8, 5].forEach((long, i) => {
      const y = 8 + i * 3;
      P.rect(5, y, 2, 2, i < done ? INK.h : INK.s);
      P.rect(9, y, long, 1, i < done ? INK.s : INK.D);
      if (i < done) P.dot(7, y - 1, INK.h);
    });
    const tip = 9 + Math.min(done, 3) * 3;
    P.line(8, tip + 1, 24, 20, INK.K);
    P.line(8, tip, 24, 19, INK.l);
    P.rect(7, tip - 1, 2, 2, INK.h);
    standing(P, 'gem', awake('gem', t, 1), 20, HIGH - (done > 3 ? beat(t, on, 120) : 0));
  },

  /** Twin behind a screen, which shows that he is lines of text inside. */
  inside(P, { t, on }) {
    standing(P, 'twin', CAST.twin, 4);
    P.rect(2, 3, 23, 19, INK.K);
    P.rect(3, 4, 21, 17, INK.S);
    P.rect(4, 5, 19, 15, INK.K);
    P.rect(5, 6, 17, 13, INK.M);
    if (!bones) {
      bones = new Pix(18, 12);
      bones.mascot(CAST.twin, 0, 0, 1, INK.m);
    }
    for (let j = 0; j < 11; j += 1) {
      for (let i = 0; i < 17; i += 1) {
        if (!bones.at(i, j)) continue;
        const word = Math.floor(i / 3) + Math.floor(j / 2) * 7;
        const written = j % 2 === 0 && i % 3 < 2 && rnd(word, on ? Math.floor(t / 420) : 1) > 0.38;
        P.dot(5 + i, 7 + j, written ? INK.Q : INK.m);
      }
    }
    const beam = on ? Math.floor(t / 90) % 16 : 20;
    if (beam < 13) P.rect(5, 6 + beam, 17, 1, INK.U);
    // The machine it is plugged into
    P.rect(27, 10, 9, 16, INK.K);
    P.rect(28, 11, 7, 14, INK.d);
    P.rect(29, 12, 5, 3, INK.M);
    P.rect(29, 13, on ? 1 + (Math.floor(t / 100) % 5) : 2, 1, INK.Q);
    P.disc(30, 19, 1, INK.t);
    P.disc(33, 19, 1, beat(t, on, 200) ? INK.G : INK.h);
  },

  /** A planet in the window, and Skiter who runs for it on a belt. */
  goal(P, { t, on }) {
    P.rect(25, 3, 11, 11, INK.K);
    P.rect(26, 4, 9, 9, INK.X);
    P.disc(30, 8, 3.4, (x, y) => pickInk(EVENING, ((x - 27) / 7) * 2.6, x, y));
    P.dot(27, 5, INK.w);
    P.dot(34, 11, INK.w);
    const run = on ? Math.floor(t / 70) : 0;
    P.rect(2, HIGH - 5, 26, 4, INK.K);
    for (let i = 0; i < 24; i += 1) P.rect(3 + i, HIGH - 4, 1, 2, (i + run) % 6 < 3 ? INK.D : INK.d);
    for (const x of [3, 24]) P.rect(x, HIGH - 1, 3, 1, INK.K);
    P.rect(25, 15, 2, 7, INK.K);
    P.rect(21, 15, 6, 2, INK.t);
    const step = beat(t, on, 110);
    standing(P, 'skiter', on ? SKITTER[step] : awake('skiter', t, 2), 3, HIGH - 5 - step);
    if (on) for (let i = 0; i < 3; i += 1) P.rect(1 + ((t / 60 + i * 7) % 5), 11 + i * 3, 2, 1, INK.w);
  },

  /** Shelves, and Sprout on a ladder with one of the books. */
  skills(P, { t, on }) {
    P.rect(1, 2, 22, 24, INK.K);
    P.rect(2, 3, 20, 22, INK.N);
    const pulled = on ? Math.floor(t / 420) % 21 : -1;
    for (let shelf = 0; shelf < 3; shelf += 1) {
      const y = 9 + shelf * 8;
      P.rect(1, y, 22, 1, INK.b);
      for (let [i, n] = [0, 0]; i < 19; n += 1) {
        const thick = 1 + Math.floor(rnd(n, shelf) * 2.3);
        const tall = 4 + Math.floor(rnd(n, shelf + 4) * 2.6);
        const it = pulled === shelf * 7 + n;
        P.rect(2 + i, y - tall - (it ? 1 : 0), thick, tall, it ? INK.w : SPINES[Math.floor(rnd(n, shelf + 9) * 7)]);
        i += thick + (n % 3 === 2 ? 1 : 0);
      }
    }
    for (let j = 0; j < 23; j += 1) {
      const x = 23 + (j >> 3);
      P.dot(x, 3 + j, INK.B);
      P.dot(x + 4, 3 + j, INK.b);
      if (j % 4 === 1) P.rect(x, 3 + j, 5, 1, INK.l);
    }
    standing(P, 'sprout', awake('sprout', t, 3), 20, HIGH - 3 - beat(t, on, 600));
    P.rect(21, HIGH - 4, 12, 3, INK.K);
    P.rect(22, HIGH - 4, 5, 2, INK.w);
    P.rect(27, HIGH - 4, 5, 2, INK.W);
  },

  /** Twin at a switchboard. */
  servers(P, { t, on }) {
    P.rect(14, 2, 23, 19, INK.K);
    P.rect(15, 3, 21, 17, INK.D);
    P.rect(15, 3, 21, 1, INK.s);
    const plugged = on ? Math.floor(t / 500) % 5 : 1;
    const socket = (i) => [18 + (i % 4) * 5, 7 + (i >> 2) * 5];
    for (let i = 0; i < 12; i += 1) {
      const [x, y] = socket(i);
      P.rect(x - 1, y - 1, 3, 3, INK.K);
      P.dot(x, y - 2, (i * 5) % 12 < plugged * 3 ? INK.G : INK.x);
    }
    for (const [from, to, c] of CABLES.slice(0, plugged)) {
      const [[x0, y0], [x1, y1]] = [socket(from), socket(to)];
      for (let i = 0; i <= 12; i += 1) P.dot(lerp(x0, x1, i / 12), lerp(y0, y1, i / 12) + Math.sin((i / 12) * Math.PI) * 4, c);
      P.rect(x0 - 1, y0 - 1, 2, 2, c);
      P.rect(x1 - 1, y1 - 1, 2, 2, c);
    }
    standing(P, 'twin', awake('twin', t, 4), 1);
    // The next plug, in his hand
    const y = HIGH - 8 - beat(t, on, 250);
    P.rect(16, y, 4, 2, INK.o);
    P.dot(20, y, INK.w);
  },

  /** A clock that runs backwards, and pages on their way back to it. */
  rewind(P, { t, on }) {
    const [x, y] = [11, 11];
    const hand = (way, long) => [x + Math.cos(way) * long, y + Math.sin(way) * long];
    P.disc(x, y, 9.4, INK.K);
    P.disc(x, y, 8.3, INK.o);
    P.disc(x, y, 7, INK.K);
    P.disc(x, y, 6.4, INK.w);
    for (let i = 0; i < 12; i += 1) {
      const [a, b] = hand(i * 0.5236, 5.4);
      P.dot(Math.round(a), Math.round(b), i % 3 ? INK.s : INK.K);
    }
    const time = -(on ? t / 170 : 0.9);
    P.line(x, y, ...hand(time, 5), INK.K);
    P.line(x, y, ...hand(time / 12 - 1, 3), INK.t);
    P.dot(x, y, INK.K);
    for (let i = 0; on && i < 3; i += 1) {
      const k = (t / 700 + i / 3) % 1;
      const [a, b] = [34 - k * 30, 21 - Math.sin(k * 3.14) * 6];
      P.rect(a, b, 3, 3, INK.K);
      P.rect(a, b, 2, 2, INK.W);
    }
    const face = awake('bloom', t, 5);
    standing(P, 'bloom', on && face === CAST.bloom ? STARTLED.bloom : face, 20);
  },

  /** A freezer, where every conversation keeps. */
  sessions(P, { t, on }) {
    P.rect(1, 2, 21, 24, INK.K);
    P.rect(2, 3, 19, 22, INK.S);
    P.rect(4, 5, 15, 17, INK.K);
    P.rect(5, 6, 13, 15, INK.c);
    for (let i = 0; i < 3; i += 1) {
      const [y, mine] = [7 + i * 5, i === 1];
      for (const [x, c] of [[6, mine ? INK.O : INK.w], [13, mine ? INK.w : INK.U]]) {
        P.rect(x, y, 5, 3, c);
        P.dot(x + 1, y + 3, c);
      }
    }
    for (let i = 0; i < 9; i += 1) P.dot(5 + rnd(i, 3) * 13, 6 + rnd(i, 5) * 15, INK.U);
    P.rect(18, 11, 2, 6, INK.K);
    if (on) {
      // One of them, thawed, and the cold that came out with it
      const y = 13 - ((t / 1500) % 1) * 10;
      P.rect(23, y - 1, 10, 7, INK.K);
      P.rect(24, y, 8, 5, INK.w);
      P.rect(25, y + 1, 6, 1, INK.D);
      P.rect(25, y + 3, 4, 1, INK.D);
      P.dot(25, y + 6, INK.w);
      for (let i = 0; i < 6; i += 1) P.dot(20 + ((rnd(i, 8) * 16 + t / 300) % 17), 4 + ((rnd(i, 2) * 20 + t / 90) % 20), INK.w);
    }
    standing(P, 'gem', awake('gem', t, 6), 20);
    P.rect(24, HIGH - 5, 10, 2, INK.t);
    P.rect(31, HIGH - 4, 2, 4, INK.T);
  },
};
