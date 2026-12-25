// A quarter past three. The stall is shut, the pot is on a low flame, and he sleeps
// beside it on the counter. See docs/distribution/website.md *The page*.
import { Layers } from '../layers.js';
import { CREST } from '../mascots.js';
import { kept } from '../page.js';
import { INK } from '../paints.js';
import { Pix, ink, rnd } from '../pixels.js';
import { BLUE, dish } from './bowls.js';
import { cook } from './folk.js';
import { caps } from './letters.js';
import { halo } from './night.js';
import { steam } from './rain.js';
import { pot } from './stall.js';
import { FLAME, ROOMS, bricks, fire } from './walls.js';

/** Where the pot is, and he, in dots from the left. */
const [POT, HIM] = [20, 42];
const NIGHT = ink('#0c0b22');
const WOOD = ink('#8a4a2c');
const PAINTS = [[INK.T, INK.r], BLUE, [INK.g, INK.h]];

/** The stall after closing: a window if there is room for one, and a shelf with the bowls if there is more. */
function dark(W, H, counter) {
  const P = new Pix(W, H);
  bricks(P, ROOMS.night, { foot: counter, wide: 14, high: 7, k: 0.7, seed: 4 });
  if (W >= 98) {
    const x = W - 24;
    P.rect(x - 1, 2, 23, 17, INK.K);
    P.rect(x, 3, 21, 15, INK.n);
    P.rect(x + 1, 4, 19, 13, NIGHT);
    for (const [dx, y] of [[4, 6], [8, 14], [17, 6], [3, 12]]) P.dot(x + dx, y, INK.Y);
    P.disc(x + 14, 11, 4, ink('#ffe9b4'));
    P.disc(x + 12, 10, 3.4, NIGHT);
    P.rect(x + 10, 4, 1, 13, INK.n);
  }
  if (W > 141) {
    const end = W - 34;
    P.rect(88, 17, end - 88, 4, INK.K);
    P.rect(88, 18, end - 88, 2, WOOD);
    for (let k = 0; 92 + k * 18 < end - 15; k += 1) {
      for (let j = 0; j <= Math.floor(rnd(k, 9) * 3); j += 1) dish(P, 92 + k * 18, 11 - j * 3, { empty: true, paint: PAINTS[Math.floor(rnd(k, j) * 3)] });
    }
    // The stools are up on the counter
    for (let x = 96; x < W - 20; x += 27) upended(P, x, counter);
  }
  P.rect(0, counter, W, 8, INK.K);
  P.rect(0, counter + 1, W, 2, WOOD);
  P.rect(0, counter + 3, W, 5, ink('#4a2219'));
  halo(P, POT, counter - 6, 40, ink('#5a8cff'), 0.5);
  return P;
}

function upended(P, x, counter) {
  P.rect(x, counter - 2, 13, 3, INK.K);
  P.rect(x + 1, counter - 1, 11, 1, INK.T);
  for (const leg of [2, 9]) P.rect(x + leg, counter - 13, 2, 11, INK.K);
  P.rect(x + 3, counter - 8, 7, 2, INK.K);
}

/** Pot on its ring, with a lid that lifts when it feels like it. */
function simmer(P, counter, t, still) {
  fire(P, POT, counter - 1, 6, 9, still ? 0 : t, FLAME.gas, 1);
  P.rect(POT - 15, counter - 5, 31, 2, INK.K);
  for (const x of [POT - 14, POT + 13]) P.rect(x, counter - 4, 2, 4, INK.K);
  pot(P, POT - 14, counter - 24, 29);
  const up = !still && Math.sin(t / 420) > 0.82 ? 1 : 0;
  const lid = counter - 27 - up;
  P.rect(POT - 16, lid, 33, 3, INK.K);
  P.rect(POT - 15, lid + 1, 31, 1, INK.S);
  P.rect(POT - 2, lid - 3, 5, 3, INK.K);
  P.rect(POT - 1, lid - 2, 3, 1, INK.s);
}

/** 3:15, in red. */
function clock(P, t, still) {
  P.rect(41, 2, 31, 14, INK.K);
  P.rect(42, 3, 29, 12, ink('#1d1026'));
  caps(P, '3', 45, 4, INK.t, 2);
  caps(P, '15', 56, 4, INK.t, 2);
  if (still || Math.floor(t / 1000) % 2) for (const y of [6, 10]) P.rect(52, y, 2, 2, INK.t);
}

/** Asleep on the counter, under his apron. */
function sleeper(P, counter, t, still) {
  const breath = !still && Math.sin(t / 900) > 0 ? 1 : 0;
  cook(P, HIM, counter - 20 + breath, 2, CREST.asleep);
  P.rect(HIM + 1, counter - 7, 37, 8, INK.K);
  P.rect(HIM + 2, counter - 6 + breath, 35, 7 - breath, INK.c);
  for (let x = HIM + 4; x < HIM + 36; x += 6) P.rect(x, counter - 6 + breath, 2, 7 - breath, INK.u);
  for (let k = 0; !still && k < 2; k += 1) {
    const q = (t / 2600 + k * 0.5) % 1;
    caps(P, 'Z', HIM + 38 + q * 8 + Math.sin(q * 7) * 2, counter - 18 - q * 14, q < 0.8 ? INK.W : INK.d);
  }
}

export class Overnight {
  constructor(page, section) {
    this.layers = new Layers(page, section.querySelector('.pot .scene'));
    this.back = kept();
    page.stage.play(this.layers.box, 10, (t, still) => this.draw(t, still));
  }

  draw(t, still) {
    const { s, W, H, sheets: [P] } = this.layers.begin();
    const counter = H - 8;
    P.copy(this.back([W, H], () => dark(W, H, counter)));
    simmer(P, counter, t, still);
    clock(P, t, still);
    sleeper(P, counter, t, still);
    this.layers.show();
    const tall = (counter - 31) * s;
    steam(this.layers.type(0, { x: 0, y: 0, w: (POT + 24) * s, h: tall + 12 }), POT * s, tall, { puffs: 9, wide: 16, tall, size: s * 4 }, still ? 5000 : t);
  }
}
