// The 19 millisecond derby: launch to the first letter on screen, one lane to
// an agent, to scale. See docs/distribution/website.md *The page*.
import { awning, walking } from '../dressing.js';
import { AGENTS, BENCH } from '../facts.js';
import { figures, figureWidth } from '../figures.js';
import { CREST } from '../mascots.js';
import { kept, lay, say } from '../page.js';
import { FONT, INK, RAMP, TINT } from '../paints.js';
import { Pix, clamp, ink, pickInk, rnd } from '../pixels.js';

const TIMES = BENCH.startup.values;
const LAST = Math.max(...TIMES);
/** Milliseconds between the bell and the start, to get ready to look. */
const READY = 700;
/** How many times slower than life the race is run, unless somebody asks for the real thing. */
const SLOW = 10;

/** What the race clock reads `age` milliseconds after the bell, in a race run `slow` times slower than life. */
export const clockAt = (age, slow) => clamp((age - READY) / slow, 0, LAST);

/** What the announcer has to say by then. */
export function announcer(age, slow) {
  if (slow === 1) {
    return age > READY + LAST + 900
      ? 'That was all four of them. Half a second, and one of them waited for most of it.' : '';
  }
  if (age > READY + LAST * slow + 300) return 'Measured from launch to your first typed letter showing up.';
  if (age > READY + 420) return 'Alter Zero is in. It would like to know what is keeping everyone.';
  return '';
}

const HORSE = [
  '.............KK........',
  '............KWWK.......',
  '...........KWWWWKK.....',
  '..........mKWWKWWWK....',
  '.........mmKWWWWWWWK...',
  'KKKKKKKKKmmKWWWKKKK....',
  'mKWWWWWWWHHWWWWK.......',
  'mKWWWWWWWHHWWWK........',
  'mKWWWWWWWHHWWWK........',
  '.KWWWWWWWHHWWWK........',
  '..KWWWWWWWWWWWK........',
];
const LEGS = [
  [
    '..KWWWKKKKKWWWKK.......',
    '.KWWKK....KKWWWWK......',
    '.KWK........KKKWK......',
    'KKK............KK......',
  ],
  [
    '..KWWKKKKKKKWWK........',
    '..KWWK.....KWWK........',
    '...KWWK...KWWK.........',
    '....KKK...KKK..........',
  ],
];
/** Each horse's coat and saddle; Alter Zero runs on its own feet. */
const HORSES = [
  null,
  { ...INK, W: ink('#e9d8c3'), H: INK.T, m: INK.n },
  { ...INK, W: ink('#cfa27a'), H: INK.P, m: INK.n },
  { ...INK, W: ink('#8d8fa8'), H: INK.V, m: INK.n },
];

/** Dots above the first lane, for the awning and the clock. */
const TOP = 22;

export class Derby {
  constructor(fair, section) {
    this.fair = fair;
    this.canvas = section.querySelector('canvas');
    this.note = section.querySelector('.note');
    this.track = kept();
    /** When the bell last rang; not yet, until the race has been scrolled to. */
    this.bell = undefined;
    this.slow = SLOW;
    for (const button of section.querySelectorAll('[data-race]')) {
      button.addEventListener('click', () => this.start(button.dataset.race === 'real' ? 1 : SLOW));
    }
    fair.stage.play(this.canvas, 30, (t, still) => this.draw(t, still));
  }

  start(slow) {
    this.slow = slow;
    this.bell = performance.now();
    this.fair.stage.changed();
  }

  /** The track as this canvas lays it out: how high a lane is, and where it starts and ends. */
  lanes(w, W, H) {
    const small = w < 700;
    return { small, high: Math.floor((H - TOP - 2) / 4), from: small ? 6 : 50, to: W - (small ? 35 : 48) };
  }

  draw(t, still) {
    const { canvas } = this;
    if (this.bell === undefined && !still) {
      const { top, bottom, height } = canvas.getBoundingClientRect();
      if (top < innerHeight - height * 0.75 && bottom > 0) this.start(SLOW);
    }
    const age = still ? Infinity : this.bell === undefined ? 0 : performance.now() - this.bell;
    const clock = clockAt(age, this.slow);
    say(this.note, announcer(age, this.slow));

    const { g, w, s, W, H, P } = this.fair.paper(canvas);
    const lanes = this.lanes(w, W, H);
    P.copy(this.track([W, H], () => track(W, H, lanes)));
    awning(P, 1, 0, W - 2, 'red', t, still);
    /** Milliseconds since Alter Zero came in; less than nothing until it has. */
    const since = age - READY - TIMES[0] * this.slow;
    TIMES.forEach((time, i) => {
      const share = clock / time;
      const floor = TOP + i * lanes.high + lanes.high - 2;
      const x = Math.round(lanes.from + (lanes.to - lanes.from - (i ? 23 : 18)) * clamp(share, 0, 1));
      if (i) horse(P, i, x, floor, share > 0 && share < 1, t, lanes);
      else runner(P, x, floor, share, clock, since, t, still, lanes);
    });
    const board = lanes.small ? 34 : 40;
    const left = Math.round(W / 2 - board / 2);
    P.rect(left, 5, board, 14, INK.K);
    P.rect(left + 1, 6, board - 2, 12, ink('#2d1030'));
    lay(g, P, s);

    const u = lanes.small ? 2.6 : 4;
    const face = (clock / 1000).toFixed(3);
    g.fillStyle = '#ffe27a';
    figures(g, face, (left + board / 2) * s - figureWidth(face, u) / 2, 12 * s - 3.5 * u, u);
    names(g, s, lanes, clock);
    if (!still && since > 1700 && clock < LAST) snore(g, t, (lanes.to - 6) * s, (TOP + lanes.high - 14) * s);
  }
}

/** Alter Zero: in before anybody has looked, pleased about it, then asleep. */
function runner(P, x, floor, share, clock, since, t, still, { from, to }) {
  P.mascot(pose(share, clock, since, t, still), x, floor - 11, 1, TINT.crest, INK.K);
  if (still || since <= -200 || since >= 500) return;
  // All there was to see of the run
  const fade = since / 500;
  for (let n = 0; n < 40; n += 1) {
    if (rnd(n, 2) > fade) P.rect(from + rnd(n, 1) * (to - from - 18), floor - 1 - rnd(n, 3) * 9 * (1 + fade), 3, 1, INK.W);
  }
}

function pose(share, clock, since, t, still) {
  if (still) return CREST.arms;
  if (share <= 0) return CREST.right;
  if (share < 1) return walking(t, 80);
  if (since < 1000) return t % 300 < 150 ? CREST.arms : CREST.flare;
  if (clock >= LAST) return t % 3700 < 170 ? CREST.shut : CREST.rest;
  return since < 1700 ? CREST.left : CREST.asleep;
}

function horse(P, i, x, floor, running, t, { small, high }) {
  const hop = running ? (Math.abs(Math.sin(t / 95 + i)) * 3) | 0 : 0;
  const pole = TOP + i * high + (small ? 9 : 0);
  const long = high - 3 - (small ? 9 : 0);
  P.rect(x + 10, pole, 2, long, INK.o);
  for (let j = 0; j < long; j += 3) P.rect(x + 10, pole + j, 2, 1, INK.Y);
  P.art([...HORSE, ...LEGS[running && t % 220 < 110 ? 1 : 0]], HORSES[i], x, floor - 14 - hop);
}

const WALL = ['#0f6d74', '#0c5a63', '#0a4852'].map(ink);
const HILL = ['#2f9a6a', '#1f7c5c', '#17634f'].map(ink);

function track(W, H, { small, high, from, to }) {
  const P = new Pix(W, H);
  for (let y = 0; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) P.d[y * W + x] = pickInk(WALL, (y / H) * 2, x, y);
  }
  for (let i = 0; i < 4; i += 1) {
    const floor = TOP + i * high + high - 2;
    for (let x = 0; x < W; x += 1) {
      const hill = floor - 5 - Math.round(3 * Math.sin(x * 0.05 + i * 2) + 2 * Math.sin(x * 0.13 + i));
      for (let j = hill; j < floor; j += 1) P.dot(x, j, pickInk(HILL, (j - hill) / 5, x, j));
      P.dot(x, floor, ink('#ffd98f'));
      P.dot(x, floor + 1, pickInk(RAMP.wood, 0.4 + (x % 17) / 17, x, floor));
      P.dot(x, floor + 2, INK.K);
    }
  }
  for (let y = TOP - 4; y < H; y += 1) {
    for (let j = 0; j < 6; j += 1) P.dot(to + j, y, ((j >> 1) + (y >> 1)) & 1 ? INK.W : INK.K);
  }
  // A line for every hundred milliseconds
  for (let k = 1; k < 5 && !small; k += 1) {
    const x = Math.round(from + ((to - from) * k * 100) / LAST);
    for (let y = TOP; y < H; y += 4) P.rect(x, y, 1, 2, ink('#1d8a8c'));
  }
  P.rect(0, 0, 1, H, INK.K);
  P.rect(W - 1, 0, 1, H, INK.K);
  P.rect(0, H - 1, W, 1, INK.K);
  return P;
}

/** Who is in which lane, and what the clock said when they came in. */
function names(g, s, { small, high, to }, clock) {
  const size = small ? 14 : 19;
  const u = small ? 2.4 : 4;
  g.textBaseline = 'middle';
  TIMES.forEach((time, i) => {
    const middle = (TOP + i * high + high / 2) * s;
    g.fillStyle = i ? '#fff1d0' : '#ffe27a';
    g.font = `${i ? 600 : 700} ${size}px ${FONT.text}`;
    g.fillText(AGENTS[i], small ? 8 : 20, small ? middle - high * s * 0.34 : middle - 2);
    if (clock < time) return;
    const left = (to + 9) * s;
    const top = middle - 2 - 3.5 * u;
    figures(g, String(time), left, top, u);
    g.font = `600 ${size}px ${FONT.text}`;
    g.fillText('ms', left + figureWidth(String(time), u) + 7, top + 7 * u - (small ? 5 : 7));
  });
}

function snore(g, t, x, y) {
  g.font = `700 20px ${FONT.code}`;
  g.fillStyle = '#fff1d0';
  [...'zZz'].forEach((z, i) => {
    const k = (t / 1900 + i / 3) % 1;
    g.globalAlpha = 1 - k;
    g.fillText(z, x + k * 18, y - k * 26);
  });
  g.globalAlpha = 1;
}
