// The two screens on Mission Control's wall. The left one shows what a problem
// is about, and the right one a camera on the Moon, over who is ready. See
// docs/distribution/website.md *How it is drawn*.
import { CREST, WALK } from '../mascots.js';
import { DUST, INK, TINT } from '../paints.js';
import { Pix, clamp, ink, lerp, pickInk, rnd } from '../pixels.js';
import { clocks, telephone } from './clocks.js';
import { globe } from './earth.js';
import { dust, space } from './ground.js';
import { caps, centred } from './letters.js';
import { local } from './local.js';
import { over, wear } from './suits.js';

/** How wide a wall has to be, in dots, for everything that hangs on it beside the big screen. The style sheet sees to it. */
export const BESIDE = 60;
/** How high the picture is where there is something under it. */
const HIGH = 66;
/** A screen's frame, on every side. */
const FRAME = 3;

const LINE = ink('#11303d');
const COAST = ink('#2f7280');

const DAVE = [-95, 40];
/** Everywhere it runs once the path is right, as longitude and latitude. */
const EVERYWHERE = [
  DAVE, [-122, 47], [-58, -34], [-46, -20], [0, 52], [24, 58], [18, -30], [36, 0], [76, 20], [105, 33], [139, 36], [147, -34], [-75, 5], [50, 27],
];

const blinks = ({ t, still }) => still || Math.floor(t / 420) % 2 === 1;

function tube(P, high) {
  P.rect(0, 0, P.w, high, INK.K);
  P.rect(1, 1, P.w - 2, high - 2, INK.d);
  P.rect(1, 1, P.w - 2, 1, INK.S);
  P.rect(1, 1, 1, high - 2, INK.s);
  P.rect(2, 2, P.w - 4, high - 4, INK.K);
  P.rect(FRAME, FRAME, P.w - FRAME * 2, high - FRAME * 2, INK.M);
  for (let y = 4; y < high - FRAME; y += 3) for (let x = FRAME; x < P.w - FRAME; x += 1) if ((x + y) % 2) P.dot(x, y, LINE);
}

const STORIES = {
  /** Where it runs: a map with one mark on it, and then with fourteen. */
  planet(P, { tall, wide, mended, still, fixed, lit }) {
    const { land } = globe();
    const [high, top] = [Math.min(30, Math.round(wide * 0.5)), tall ? 18 : 12];
    centred(P, 'IT RUNS', FRAME, wide, 5, INK.U);
    for (let y = 0; y < high; y += 1) {
      const row = Math.round(60 - ((y + 1.5) / (high + 2)) * 60);
      for (let x = 1; x < wide - 1; x += 1) if (land[row * 120 + Math.floor((x / wide) * 120)]) P.dot(FRAME + x, top + y, (x + y) % 2 ? INK.m : COAST);
    }
    // The way round, once every hour and a half
    for (let x = 1; x < wide - 1; x += 1) if (x % 3) P.dot(FRAME + x, top + high / 2 + Math.sin((x / wide) * 6.3) * high * 0.3, INK.p);
    (mended ? EVERYWHERE : [DAVE]).forEach(([lon, lat], i) => {
      if (mended && !still && fixed < i * 90) return;
      const [x, y] = [FRAME + ((lon + 180) / 360) * wide, top + ((90 - lat) / 180) * high];
      P.rect(x - 1, y - 1, 3, 3, INK.K);
      P.rect(x - 1, y - 1, 2, 2, mended ? INK.G : lit ? INK.t : INK.T);
    });
    // The longer word has ten letters, and the smallest phone has room for nine
    const all = wide < 40 ? 'ANYWHERE' : 'EVERYWHERE';
    centred(P, mended ? all : "AT DAVE'S", FRAME, wide, top + high + (tall ? 5 : 2), mended ? INK.G : INK.t);
  },

  /** Two calendars, as big as there is room for, and what the report says. */
  day(P, { tall, wide, mended, lit }) {
    const [y, page] = [tall ? 14 : 11, Math.min(22, Math.floor((wide - 6) / 2))];
    const gap = Math.max(2, Math.round((wide - page * 2) / 3));
    [['UTC', 'MON', '1', INK.t], ['TOKYO', 'TUE', '2', INK.c]].forEach(([place, name, date, c], i) => {
      const x = FRAME + gap + i * (page + gap);
      centred(P, place, x, page, y - (tall ? 7 : 6), INK.U);
      P.rect(x - 1, y - 1, page + 2, 27, INK.K);
      P.rect(x, y, page, 25, INK.w);
      P.rect(x, y, page, 7, c);
      centred(P, name, x, page, y + 1, INK.w);
      caps(P, date, x + Math.round((page - 9) / 2), y + 9, INK.K, 3);
    });
    const says = mended ? 'TUE' : 'MON';
    if (!tall) {
      centred(P, `SAYS ${says}`, FRAME, wide, y + 27, mended ? INK.G : INK.t);
      return;
    }
    centred(P, 'REPORT SAYS', FRAME, wide + 1, y + 32, INK.s);
    centred(P, says, FRAME, wide, y + 39, mended ? INK.G : lit ? INK.t : INK.T, 2);
  },

  /** Where he is on his way round. */
  signal(P, { tall, wide, high, mended, step, lost, sent, still, lit }) {
    const [mx, my, r] = [P.w / 2, tall ? 34 : high / 2 + 3, tall ? 14 : 11];
    const [far, flat] = [wide * 0.42, tall ? 9 : 6];
    const point = (a) => [mx + Math.cos(a) * far, my + Math.sin(a) * flat];
    const way = (behind, c) => {
      for (let i = 0; i < 90; i += 3) {
        const a = (i / 90) * Math.PI * 2;
        if (Math.sin(a) < 0 === behind) P.dot(...point(a), c);
      }
    };
    let gone = sent === undefined ? 0 : clamp(sent / 6200, 0, 1) * 1.15;
    if (still) gone = mended ? 1.15 : step > 3 ? 0.7 : 0;
    // Once he is round he goes on, only slower
    const on = still || sent === undefined ? 0 : Math.max(0, sent / 6200 - 1) * 1.3;
    const at = Math.PI * (0.62 + gone * 0.98) + on;
    const him = () => {
      const [x, y] = point(at);
      P.rect(x - 3, y - 3, 7, 6, INK.K);
      P.rect(x - 2, y - 2, 5, 4, TINT.crest(0));
      P.dot(x - 1, y - 1, INK.K);
      P.dot(x + 1, y - 1, INK.K);
    };
    const behind = Math.sin(at) < 0;
    way(true, INK.m);
    if (behind) him();
    P.disc(mx, my, r + 1, INK.K);
    P.disc(mx, my, r, (x, y) => pickInk(DUST, 1 + ((x - mx + r) / r) * 2.2 + (rnd(x >> 1, y >> 1) > 0.82 ? 1.2 : 0), x, y));
    way(false, INK.Q);
    if (!behind) him();
    centred(P, lost ? 'FAR SIDE' : 'ORBIT 4', FRAME, wide, 5, lost ? INK.y : INK.U);
    if (tall) centred(P, lost ? 'NO RADIO' : 'RADIO OK', FRAME, wide, 56, !lost ? INK.G : lit ? INK.y : INK.z);
  },
};

/**
 * What a problem is about. `step` is how many lines of the story are on the big screen, `sent` how long ago it was sent up
 * and `fixed` how long it has been mended, both in ms.
 */
export function leftWall(P, view) {
  const { t, still, step, lost, date } = view;
  const tall = P.h > 90;
  const high = tall ? HIGH : P.h;
  tube(P, high);
  STORIES[view.tale](P, { ...view, tall, high, wide: P.w - FRAME * 2, mended: step > 5, lit: blinks(view) });
  if (!tall) return;
  clocks(P, high + 13, date);
  telephone(P, high + 57, lost && !still ? (Math.floor(t / 60) % 3) - 1 : 0);
}

const feeds = new Map();

/** What the camera sees when there is nobody there. */
function feed(w, h) {
  const key = `${w} ${h}`;
  if (!feeds.has(key)) {
    const Q = new Pix(w, h);
    space(Q, FRAME, h, { seed: 40, flat: true, dense: 0.012, clear: [[0, 0, 36, 13]] });
    dust(Q, { top: new Float32Array(w).fill(h - 22), high: 120, back: 4, craters: 40, seed: 41 });
    Q.disc(w - 13, 13, 5.4, INK.c);
    Q.disc(w - 14, 12, 4, (x, y) => (rnd(x >> 1, y >> 1) > 0.5 ? INK.g : INK.u));
    feeds.set(key, Q);
  }
  return feeds.get(key);
}

function snow(P, high, { t, still }) {
  const frame = still ? 3 : Math.floor(t / 70);
  for (let y = FRAME; y < high - FRAME; y += 1) {
    for (let x = FRAME; x < P.w - FRAME; x += 1) {
      const v = rnd(x >> 1, y + frame * 17);
      P.dot(x, y, v > 0.72 ? INK.s : v > 0.45 ? INK.D : INK.X);
    }
  }
  const y = Math.round(high / 2) - 5;
  P.rect(FRAME, y - 2, P.w - FRAME * 2, 13, INK.K);
  centred(P, 'NO SIGNAL', FRAME, P.w - FRAME * 2, y + 2, INK.w);
}

/** Him at work out there, and whoever walks into the picture. */
function camera(P, high, { t, still, step, visiting: { near, waves } }) {
  const [tall, done, busy] = [P.h > 90, step > 7, step > 0 && step < 8];
  // Everything in front of the camera goes on a sheet as big as the glass
  const B = new Pix(P.w - FRAME * 2, high - FRAME * 2);
  const [foot, mid] = [high - (tall ? 9 : 7) - FRAME, Math.round(P.w / 2) - FRAME];
  const scene = feed(P.w, high);
  for (let y = FRAME; y < high - FRAME; y += 1) for (let x = FRAME; x < P.w - FRAME; x += 1) P.dot(x, y, scene.at(x, y));

  if (near > 0) {
    const wave = still ? 0 : Math.round(Math.sin(t / 130) * 3);
    local(B, Math.round(lerp(-11, tall ? 13 : 12, near)) - FRAME, high - (tall ? 17 : 14) - FRAME, {
      neck: tall ? 13 : 6, step: near < 1 && !still ? t / 700 : undefined, look: waves ? [0, 0] : [0.8, 0],
      eyes: waves && !still && Math.floor(t / 800) % 4 === 1 ? 'glad' : 'open',
      left: [-6, 7], right: waves ? [10 + wave, tall ? -13 : -10, 3, 2] : [6, 7],
    });
  }
  let pose = !still && Math.floor(t / 300) % 12 === 0 ? CREST.asleep : CREST.rest;
  if (busy) pose = WALK.right[!still && Math.floor(t / 160) % 2 ? 1 : 3];
  if (done) pose = CREST.arms;
  const x = mid + (busy && !still ? Math.round(Math.sin(t / 500) * 5) : 0);
  // With company he doesn't jump as high
  const hop = done && !still ? Math.abs(Math.sin(t / 260)) * lerp(9, 3, tall ? near : 0) : 0;
  wear(B, 'crest', pose, x, foot - hop, P.w > 48 && tall ? 2 : 1);
  over(P, B, FRAME, FRAME);
  if (busy && !still) {
    for (let i = 0; i < 4; i += 1) {
      const k = (t / 420 + i / 4) % 1;
      P.dot(FRAME + x + (i % 2 ? 1 : -1) * (12 + k * 9), FRAME + foot - 3 - Math.sin(k * Math.PI) * 7, DUST[1]);
    }
  }
  P.rect(5, 5, 3, 3, blinks({ t, still }) ? INK.t : INK.T);
  caps(P, 'LIVE', 11, 4, INK.w);
}

const [NO, GO, WAIT] = [0, 1, 2];
const LAMP = [['NO GO', INK.T], ['GO', INK.h], ['WAIT', INK.y]];

function board(P, top, { tale, step, lost, dave, lit }) {
  const ready = (yes) => (yes ? GO : NO);
  const rows = [['CODE', ready(tale === 'signal' || step > 4)], ['TESTS', ready(step > 5)], ['RADIO', lost ? WAIT : GO], ['LUNCH', ready(step > 7)], ['DAVE', ready(dave)]];
  P.rect(0, top, P.w, 78, INK.K);
  P.rect(1, top + 1, P.w - 2, 76, INK.D);
  P.rect(1, top + 1, P.w - 2, 1, INK.s);
  const wide = 23;
  rows.forEach(([name, state], i) => {
    const y = top + 4 + i * 15;
    P.rect(3, y, P.w - 6, 11, INK.K);
    caps(P, name, 6, y + 3, INK.W);
    const x = P.w - wide - 5;
    const [says, c] = LAMP[state];
    P.rect(x, y + 1, wide, 9, state === WAIT && !lit ? INK.Z : c);
    centred(P, says, x + 1, wide - 1, y + 3, state === WAIT ? INK.K : INK.w);
  });
}

/** The camera on the Moon, and who is ready. `visiting` is what `visit` in crew.js says, and `dave` whether it runs on more than his laptop. */
export function rightWall(P, view) {
  const tall = P.h > 90;
  const high = tall ? HIGH : P.h;
  tube(P, high);
  if (view.lost) snow(P, high, view);
  else camera(P, high, view);
  if (tall) board(P, high + 13, { ...view, lit: blinks(view) });
}
