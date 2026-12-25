// The first screen: a small stall in the rain that is ready, and across the wet
// street a big place that isn't. See docs/distribution/website.md *The page*.
import { Layers } from '../layers.js';
import { CREST } from '../mascots.js';
import { kept, say } from '../page.js';
import { INK, shades } from '../paints.js';
import { Pix, clamp, ease, ink, lerp } from '../pixels.js';
import { within } from '../stage.js';
import { BLUE, dish } from './bowls.js';
import { brolly, cook, guest, lantern, raccoon } from './folk.js';
import { KANA, glyph, type, typeWide } from './letters.js';
import { LIT, halo, moon, sign, sky, stars, towers, wires } from './night.js';
import { lane, strand } from './noodle.js';
import { puddles, rain, reflect, steam } from './rain.js';
import { bigPlace, curtains, pot, stallBack, stallFront, stool } from './stall.js';
import { stranger } from './strangers.js';

/** What the bell brings, one ring after another. */
export const BELL = [
  'The bell works. Go on.',
  'That took 19 ms. A blink takes at least five times as long.',
  'Another one. The place across the street is still thinking about it.',
  'The robot has stopped waiting.',
  'For the raccoon. It will pay next week, like last week.',
  'Five bowls. Across the street, somebody has found the light switch.',
  'He is not tired. He is not even warm.',
  'Seven bowls. The other two are still waiting to be seated.',
  'He could do this all night. In between he uses 0.000% of the kitchen.',
];
/** At which of them the robot comes over. */
export const CROSSES = 3;

/** The widest window with the stall under the words, and the widest with the big place behind it instead of beside it. */
const [STACKED, NARROW] = [1240, 899];

/**
 * Where everything is, in dots of `s` pixels, for a scene of `w` by `h` pixels.
 * `words` is the box of everything that is written on it, and `panel` the box
 * of the install panel, which comes last in there.
 */
export function plan(w, h, s, words, panel) {
  const [W, H] = [Math.ceil(w / s), Math.ceil(h / s)];
  const beside = w > STACKED;
  const across = w > NARROW;
  // On a phone the street is deeper: what the bell says stands above its button there
  const foot = H - (s < 4 ? 46 : 30);
  let wide = clamp(W - 34, 92, 128);
  let right = Math.min(Math.round((W + wide) / 2) + 2, W - 8);
  if (beside) {
    wide = clamp(Math.round(W * 0.36), 100, 128);
    right = Math.round(Math.min(W - 27, W / 2 + 152));
  } else if (across) {
    wide = clamp(Math.round(W * 0.42), 96, 124);
    right = W - 20;
  }
  const left = right - wide;
  const roomy = wide > 110;
  const mid = (left + right) / 2;
  // On a tablet the big place is narrow, and its sign takes two lines
  const two = across && !beside && left - 64 < 112;
  const [edge, under] = [(panel.x + panel.w) / s, (panel.y + panel.h) / s];

  let board = { x: 6, y: foot - 146, w: Math.min(118, W - 12), h: 17 };
  if (two) board = { x: Math.max(4, (left - 104) >> 1), y: foot - 67, w: 62, h: 34 };
  else if (across) board = { x: 14, y: foot - 46, w: Math.min(118, left - 64), h: 17 };

  // Behind the panel there is no room for the sign that stands on end, so it hangs lower
  const low = beside && edge > left - 31 ? Math.ceil(under) + 3 : 0;
  const upright = Math.max(foot - 64, low);

  const room = across ? left - 46 : W - 6;
  const place = (i) => (two ? 3 + i * Math.min(34, (left - 68) / 2) : (across ? 20 : 8) + i * Math.min(38, (room - 30) / 3));
  const chairs = (roomy ? [14, 38, 62] : [10, 32, 54]).map((x) => left + x);
  return {
    W, H, foot, beside, across, two, left, right, mid, roomy, board,
    moon: moonFor({ w, W, s, foot, beside, across, left, edge, under, words, panel }),
    upright: across && upright + 44 < foot ? { x: left - 29, y: upright, hung: low > 0 } : undefined,
    cook: { x: mid - 28, y: foot - 48 },
    pot: { x: right - (roomy ? 44 : 38), y: foot - 43, w: roomy ? 26 : 22 },
    seats: chairs,
    queue: { at: [0, 1, 2].map((i) => Math.round(place(i))), foot: across ? foot : foot - 98 },
    /** No star is over the words: they are left of the first, and above the second. */
    clear: [(words.x + words.w) / s + 4, (words.y + words.h) / s + 3],
  };
}

/** The moon goes where the words leave room for it, if they do. */
function moonFor({ w, W, s, foot, beside, across, left, edge, under, words, panel }) {
  if (beside) return { x: w < 1400 ? Math.max(left - 16, (words.x + words.w) / s + 30) : left - 16, y: 54, r: 24 };
  if (across) return { x: W * 0.24, y: foot - 106, r: 20 };
  if (W - edge > 32) return { x: (edge + W) / 2, y: (panel.y + panel.h / 2) / s, r: 15 };
  return foot - 150 - under > 9 ? { x: W * 0.78, y: foot - 150, r: 15 } : undefined;
}

/** The way of the noodle: out of the pot, over the end of the counter, down to the street, and off the page at `out`. */
export function trail({ pot: { x, w }, right, foot }, out, H, sway) {
  const rim = x + w;
  const end = right + 6;
  const points = [[rim - 7, foot - 43], [rim - 1, foot - 46], [rim + 4, foot - 43], [rim + 6, foot - 36], [rim + 9, foot - 32], [end - 4, foot - 32], [end, foot - 29]];
  for (let i = 1; i <= 8; i += 1) points.push([end + ((sway * i) / 8) * Math.sin(i / 3), foot - 29 + i * 3.8]);
  for (let i = 1; i <= 10; i += 1) {
    const k = i / 10;
    points.push([lerp(end, out, ease(k)) + Math.sin(k * 6.3) * 4 * (1 - k), foot + 1 + k * (H - foot + 1)]);
  }
  return points;
}

const [PINK, CYAN, ROSE, GLOW] = shades('#ff4f9a', '#53e0ff', '#ffd3e4', '#c8f6ff');
const [PINK_DARK, CYAN_DARK, KERB, ROAD] = shades('#2a0f2c', '#0d1c3c', '#3a3064', '#1a1638');
const FAR_TOWN = { wall: ink('#2a2058'), edge: ink('#3a2c70'), lights: LIT, wide: 21 };
const TOWN = { wall: ink('#171334'), edge: ink('#282150'), lights: LIT, wide: 28 };

/** Everything behind the cook: the town, the big place with its sign, and his own back wall. */
function backdrop(P, at) {
  const { W, foot, beside, across, two, left, right, board, upright, clear } = at;
  // Behind the words hardly anybody is up
  const lit = (few, many, usual) => (beside ? (x) => (x < left - 44 ? few : many) : usual);
  sky(P, foot);
  stars(P, foot, Math.round(W / 4), 0, (x, y) => y > 18 && (x > clear[0] || y > clear[1]));
  if (at.moon) moon(P, at.moon.x, at.moon.y, at.moon.r);
  towers(P, foot, 11, { ...FAR_TOWN, low: beside ? 62 : 40, high: beside ? 132 : 96, lit: lit(0.012, 0.12, 0.16) });
  halo(P, W * 0.55, foot, W * 0.6, ink('#ff6aa0'), 0.35, 0.42);
  towers(P, foot, 41, { ...TOWN, low: beside ? 40 : 30, high: beside ? 96 : 74, lit: lit(0.01, 0.1, 0.12) });
  if (across) {
    bigPlace(P, -2, left - 38, foot - (two ? 74 : 54), foot);
    sign(P, board.x, board.y, board.w, board.h, CYAN, CYAN_DARK);
    if (upright) {
      if (upright.hung) P.rect(upright.x + 6, upright.y + 44, 2, foot - upright.y - 44, INK.K);
      sign(P, upright.x, upright.y, 13, 44, PINK, PINK_DARK);
      [KANA.ra, KANA.tall, KANA.me, KANA.n].forEach((kana, i) => glyph(P, kana, upright.x + 2, upright.y + 3 + i * 10, ROSE));
    }
  } else {
    bigPlace(P, -2, W + 2, foot - 150, foot - 98);
    sign(P, board.x, board.y, board.w, board.h, CYAN, CYAN_DARK, 0.4);
    P.rect(0, foot - 98, W, 3, KERB);
    P.rect(0, foot - 95, W, 12, ROAD);
  }
  stallBack(P, left, right, foot);
  wires(P, beside ? [[26, 16, 14], [40, 30, 10]] : [[foot - 168, foot - 176, 14], [foot - 160, foot - 170, 10]]);
}

/** What the place across the street has to say for itself, one line for each bowl of his. */
const SORRY = ['PLEASE WAIT', 'NEARLY', 'PLEASE WAIT', 'WARMING UP', 'PLEASE WAIT'];

function waiting(P, { board, two }, bowls, t, still) {
  const words = SORRY[bowls % SORRY.length];
  // There is no room for the dots on a narrow sign
  const slim = !two && board.w < 112;
  const dots = slim ? '' : '.'.repeat(still ? 3 : Math.floor(t / 600) % 4);
  const lines = two ? words.split(' ') : [words];
  lines.forEach((line, i) => {
    const last = i === lines.length - 1;
    // Three dots' room is kept, or the words would jump
    const wide = typeWide(last && !slim ? `${line}...` : line, 16);
    type(P, last ? line + dots : line, board.x + Math.round((board.w - wide) / 2), board.y + 1 + i * 16, 16, GLOW);
  });
}

/** How long the bell rings, a bowl slides, whoever gets it eats, and the robot takes to come over. */
const [RINGS, SLIDES, EATS, SITS] = [900, 420, 1900, { across: 2600, behind: 2200 }];

export class Street {
  constructor(page, section, bill, noodle) {
    this.page = page;
    this.bill = bill;
    this.noodle = noodle;
    this.box = section.querySelector('.scene');
    this.words = section.querySelector('.intro');
    this.panel = section.querySelector('.panel');
    this.note = section.querySelector('[data-note]');
    this.layers = new Layers(page, this.box);
    [this.back, this.front, this.wet] = [kept(), kept(), kept()];
    this.rungAt = -Infinity;
    this.leftAt = -Infinity;
    /** Where the visitor's umbrella is. It lags behind the pointer. */
    this.umbrella = { x: -99, y: -99 };
    section.querySelector('[data-bell]').addEventListener('click', () => this.ring());
    page.stage.play(this.box, 15, (t, still) => this.draw(t, still), section);
  }

  ring() {
    this.rungAt = performance.now();
    this.bill.serve();
    const { bowls } = this.bill;
    if (bowls === CROSSES) this.leftAt = this.rungAt;
    say(this.note, BELL[Math.min(bowls, BELL.length - 1)]);
    this.page.stage.changed();
  }

  draw(t, still) {
    const { page, layers } = this;
    const { w, h, s, W, H, sheets: [P] } = layers.begin();
    const [words, panel] = [this.words, this.panel].map((element) => page.boxOf(element, this.box));
    const at = plan(w, h, s, words, panel);
    const T = still ? 0 : t;
    const now = performance.now();
    const age = still ? Infinity : now - this.rungAt;
    const gone = this.bill.bowls < CROSSES ? -1 : now - this.leftAt;
    const dry = this.shelter(at, s, still);

    const sheet = (paint) => () => {
      const picture = new Pix(W, H);
      paint(picture);
      return picture;
    };
    const size = [W, H, s];
    P.copy(this.back([...size, at.moon?.x, at.moon?.y, ...at.clear, at.upright?.y], sheet((Q) => backdrop(Q, at))));
    waiting(P, at, this.bill.bowls, t, still);
    this.cook(P, at, age, t, still);
    P.paste(this.front(size, sheet((Q) => stallFront(Q, at.left, at.right, at.foot))), 0, 0);
    curtains(P, Math.round(at.mid - 34), at.foot - 69, T);
    [[at.left + 10, 0], [at.right - 12, 2]].forEach(([x, late]) => lantern(P, x, at.foot - 60, still ? 0 : Math.round(Math.sin(t / 620 + late))));
    this.serve(P, at, age);
    this.guests(P, at, age, t, still);
    this.queue(P, at, { age, gone: still && gone >= 0 ? Infinity : gone }, t, still);

    reflect(P, at.foot, T, { wet: this.wet(size, () => puddles(W, H - at.foot)), drops: !still, dry });
    if (!this.noodle.eaten) strand(P, trail(at, lane(page, true), H, still ? 0 : Math.sin(t / 800) * 1.2));
    if (!still) rain(P, at.foot + 26, t, Math.round((W * H) / 420), dry);
    if (dry) brolly(P, Math.round(this.umbrella.x), Math.round(this.umbrella.y) - 17, INK.t, INK.r, 15, 9);
    layers.show();
    this.vapour(at, s, still ? 5000 : t);
  }

  /** Whoever comes in with a mouse is given an umbrella. Returns where it is dry under it. */
  shelter({ W, foot }, s, still) {
    const { umbrella, page: { pointer } } = this;
    if (still || !pointer.mouse) return undefined;
    const [x, y] = within(this.box, pointer).map((v) => v / s);
    if (x <= 0 || y <= 0 || x >= W || y >= foot) return undefined;
    umbrella.x += (x - umbrella.x) * 0.5;
    umbrella.y += (y - umbrella.y) * 0.5;
    const top = umbrella.y - 17;
    return (a, b) => b > top && b < top + 120 && Math.abs(a - umbrella.x - (b - top) * 0.1) < 15;
  }

  /** Crest is at the counter, and now and then at his pot. */
  cook(P, { roomy, cook: { x, y }, pot: { x: potX, y: potY, w } }, age, t, still) {
    const ringing = age < RINGS;
    const beat = still ? 0 : (t / 1000) % 11;
    const over = beat > 5 && beat < 9 && !ringing ? ease(Math.min(beat - 5, 9 - beat, 0.6) / 0.6) : 0;
    let art = CREST.rest;
    if (ringing && age < SLIDES) art = CREST.arms;
    else if (over > 0.5) art = CREST.right;
    else if (!still && Math.floor(t / 300) % 13 === 0) art = CREST.shut;
    else if (beat > 2.4 && beat < 4) art = CREST.left;
    pot(P, potX, potY, w);
    if (over > 0.5) {
      const stir = Math.sin(t / 180) * 5;
      P.line(potX + w / 2 + stir, potY - 2, potX + w / 2 - 4 + stir * 0.4, potY - 13, INK.b);
    }
    const up = Number(!still && Math.sin(t / 260) > 0) + (ringing ? Math.round(Math.sin(Math.min(1, age / 260) * Math.PI) * 3) : 0);
    this.stands = Math.round(x + over * (roomy ? 12 : 5));
    cook(P, this.stands, y - up, 2, art);
  }

  /** The bell, the bowl it has just brought, and the empties at the other end. */
  serve(P, { left, foot, pot: { x }, seats }, age) {
    const { bowls } = this.bill;
    const counter = foot - 36;
    const bell = x - 8 + (age < RINGS && Math.floor(age / 60) % 2 ? 1 : 0);
    P.rect(bell, foot - 34, 1, 1, INK.K);
    P.rect(bell - 2, foot - 33, 5, 3, INK.K);
    P.rect(bell - 1, foot - 33, 3, 3, INK.y);
    P.dot(bell - 1, foot - 33, INK.W);
    P.rect(x - 11, foot - 30, 7, 1, INK.K);
    if (age < RINGS) for (const [a, b] of [[-6, -1], [6, -1], [-5, -4], [5, -4]]) P.dot(x - 8 + a, foot - 34 + b, INK.Y);

    // There is room for fourteen in a stack
    const stack = bowls % 15;
    for (let i = 0; i < stack; i += 1) dish(P, left - 5 + (i % 3 === 1 ? 1 : 0), counter - i * 3, { empty: true, paint: i % 2 ? BLUE : undefined });
    if (bowls && !stack && age < 1400) {
      const k = age / 1400;
      for (let i = 0; i < 9; i += 1) dish(P, left - 5 + Math.cos(i * 1.7) * 30 * k, foot - 40 - i * 3 * (1 - k) - Math.sin(k * 3.1) * 16 + k * k * 34, { empty: true });
    }

    for (const seat of seats.slice(0, 2)) dish(P, seat - 2, foot - 35);
    if (!bowls || age >= 1100) return;
    const k = ease(clamp(age / SLIDES, 0, 1));
    const from = this.stands + 12;
    const to = this.whose === 2 ? seats[2] - 2 : seats[Math.max(0, this.whose)] - 2;
    dish(P, lerp(from, to, k), counter - Math.round(Math.sin(k * Math.PI) * 2));
    if (age < SLIDES) for (let i = 0; i < 5; i += 1) P.dot(lerp(from, to, k) + 15 + i * 2, foot - 31, INK.Y);
  }

  /** Whose the last bowl was: the first two guests take turns, and every third is the robot's once it is there. */
  get whose() {
    const { bowls } = this.bill;
    return bowls >= CROSSES && bowls % 3 === 0 ? 2 : (bowls - 1) % 2;
  }

  guests(P, { foot, right, roomy, seats }, age, t, still) {
    const eating = this.bill.bowls && age > SLIDES && age < EATS;
    seats.forEach((seat, i) => {
      const x = seat - 1;
      stool(P, x - 2, foot - 12);
      const who = ['bloom', 'sprout'][i];
      if (!who) return;
      const eats = eating && i === this.whose;
      if (eats) {
        for (let k = 0; k < 3; k += 1) for (let j = 0; j < 8; j += 1) P.dot(x + 5 + k * 3 + (Math.sin(j + t / 60 + k) > 0 ? 1 : 0), foot - 30 + j, INK.L);
      }
      const down = !still && Math.sin(t / 240 + i * 2) > 0.6 ? 1 : 0;
      guest(P, who, x - 5, foot - 24 + down - (eats && Math.floor(t / 120) % 2 ? 1 : 0));
    });
    if (roomy) raccoon(P, right - 38, foot - 22, { asleep: !still && Math.floor(t / 260) % 15 === 0 });
  }

  /** Whoever went to the other place, and the one who has had enough of it: it left `gone` ms ago, or hasn't yet. */
  queue(P, { W, foot, across, seats, queue }, { age, gone }, t, still) {
    const looks = age < RINGS || (gone >= 0 && gone < 3200);
    const key = (ms) => (still ? 0 : (Math.floor(t / ms) % 16) * (Math.PI / 8));
    ['tin', 'slime', 'fur'].forEach((who, i) => {
      if (who === 'tin' && gone >= 0) return;
      const beat = still ? 1 : Math.floor(t / 420 + i * 5) % 16;
      let look = 0;
      if (looks || beat > 11) look = 1;
      else if (beat < 3) look = -1;
      stranger(P, who, queue.at[i], queue.foot, { wet: true, look, shut: beat === 7, ...(who === 'tin' && { key: key(260) }) });
    });
    if (gone < 0) return;

    const chair = seats[2] - 8;
    const [from, to, k] = legs({ W, across, first: queue.at[0], chair }, gone);
    const sits = gone > (across ? SITS.across : SITS.behind);
    const near = clamp(k, 0, 1);
    const hop = !sits && near > 0.9 ? Math.round(9 * ease((near - 0.9) / 0.1)) : 0;
    const step = !sits && !still ? Math.floor(t / 90) % 2 : 0;
    const eats = sits && age > SLIDES && age < EATS && this.bill.bowls % 3 === 0;
    const ground = across || gone >= 900 ? foot : queue.foot;
    stranger(P, 'tin', Math.round(lerp(from, to, near)), sits ? foot - 9 : ground - hop - step, {
      wet: !sits, look: sits ? 0 : 1, shut: eats && Math.floor(t / 120) % 2 === 1, key: key(sits ? 260 : 60),
    });
    if (sits) dish(P, chair + 6, foot - 16 - (eats ? 1 : 0));
  }

  /** Steam, over the pot and over the guests' bowls. */
  vapour({ foot, across, pot: { x, w }, seats }, s, t) {
    const [px, py] = [(x + w / 2) * s, (foot - 46) * s];
    const size = s * 5;
    const g = this.layers.type(0, { x: px - 260, y: py - 320, w: 420, h: 380 });
    steam(g, px, py, { puffs: across ? 34 : 20, wide: 13 * s, tall: 58 * s, size }, t);
    for (const seat of seats.slice(0, across ? 2 : 1)) steam(g, (seat + 5) * s, (foot - 35) * s, { puffs: 5, wide: 4 * s, tall: 14 * s, size }, t);
  }
}

/** Where the robot has got to on its way to a stool: across the street, or on a phone out of the picture and in again, `ms` after it left. */
function legs({ W, across, first, chair }, ms) {
  if (across) return [first, chair, ms / SITS.across];
  return ms < 900 ? [first, W + 4, ms / 900] : [W + 4, chair, (ms - 900) / (SITS.behind - 900)];
}
