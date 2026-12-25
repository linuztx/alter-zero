// Four kitchens, one order each. Every bowl is as late, every stack as high and
// every flame as big as the benchmark says. See docs/distribution/website.md
// *The page*.
import { BENCH } from '../facts.js';
import { Layers } from '../layers.js';
import { CREST } from '../mascots.js';
import { dial, kept, say } from '../page.js';
import { INK } from '../paints.js';
import { Pix, clamp, ease, ink, lerp, rnd } from '../pixels.js';
import { BLUE, dish } from './bowls.js';
import { chef } from './chefs.js';
import { cook } from './folk.js';
import { halo } from './night.js';
import { served, shopFront, shopWall, slip } from './shops.js';
import { pot } from './stall.js';
import { FLAME, fire } from './walls.js';

/** How much slower than life four bowls are served, or his would come before anybody saw him start. */
export const SLOW = 10;

export const NOTES = {
  startup: 'From launch to your first typed letter on the screen, ten times slower than life.',
  slow: 'He had his on the counter before the others found a pan.',
  real: 'That was all four, at real speed. He could have served twenty-six bowls before the last one was ready.',
  memory: 'One bowl is 12.30 MiB, which is all he holds while he waits for you. The others need somewhere to put the rest.',
  idle: 'Everybody has gone to sleep. This is the gas each of them left on.',
  editing: 'The fire each one needs while you type, paste and delete a message. His would not warm a teacup.',
};

/** How long agent `i` takes over an order, in ms. */
const wait = (i, real) => BENCH.startup.values[i] * (real ? 1 : SLOW);

/** Where agent `i` is with an order that came `age` ms ago: how much of it is done, whether it is on the counter, and for how long. */
export function order(i, age, real) {
  const ms = wait(i, real);
  return { part: clamp(age / ms, 0, 1), ready: age >= ms, late: age - ms };
}

/** A bowl for every 12.30 MiB, which is all that Alter Zero holds. */
export const bowls = (i) => Math.round(BENCH.memory.values[i] / BENCH.memory.values[0]);

/** How high the biggest flame of each comparison burns, in dots. */
const TALLEST = { idle: 58, editing: 74 };

export const flame = (metric, i) => (BENCH[metric].values[i] / Math.max(...BENCH[metric].values)) * TALLEST[metric];

/** Where the counter is, in dots from the foot of the picture, and below how many dots across a shop is small. */
const [COUNTER, SMALL] = [36, 66];
const STACK = [[INK.T, INK.r], BLUE, [INK.g, INK.h], [INK.z, INK.Z]];
const BIG_Z = ['WWWW', '..W.', '.W..', 'WWWW'];
const SMALL_Z = ['WWW', '.W.', 'WWW'];

function snore(P, x, y, t, i) {
  for (const late of [0, 0.5]) {
    const k = (t / 2600 + late + i * 0.2) % 1;
    P.art(k > 0.5 ? BIG_Z : SMALL_Z, INK, x + Math.sin(k * 6) * 2, y - k * 14);
  }
}

/** Crest, in the first of them. */
function crest(P, top, small, { metric, ready, late, real, t, still, blink }) {
  let art = CREST.rest;
  let x = small ? 2 : Math.round(P.w / 2 - 34);
  let y = top - 21;
  let asleep = false;
  if (metric === 'startup' && !ready) {
    const step = Math.floor(t / 130);
    y -= step % 2;
    x += step % 4 === 2 ? 1 : 0;
    art = CREST.arms;
  } else if (metric === 'startup' && late < 500) {
    y -= Math.round(Math.sin((late / 500) * Math.PI) * 3);
    art = CREST.arms;
  } else if (metric === 'startup' && !real && late > 900 && late < 5200) {
    // He has time to look at the others, and then for a nap
    asleep = late >= 2300;
    if (late < 1500) art = CREST.right;
  } else if (metric === 'idle') {
    asleep = true;
    y += Math.floor(t / 900) % 2;
  }
  if (asleep || (blink && art === CREST.rest)) art = CREST.asleep;
  cook(P, x, y, 2, art);
  if (asleep && !still) snore(P, x + 34, y - 2, t, 0);
}

/** What the other three hold while they are busy: the robot, the alien with its four hands, and the yeti. */
const BUSY = [
  undefined,
  (swing, stir) => [[-21, -8 - swing, 'sticks'], [21, -10 + stir, 'ladle']],
  (swing, stir) => [[-21, -27 - swing, 'shaker'], [22, -26 + stir, 'ladle'], [-21, -7 + stir * 2, 'cleaver'], [22, -7 - swing, 'sticks']],
  (swing, stir) => [[-20, -4 - swing, 'sticks'], [21, -14 + stir, 'ladle']],
];
const CHEERS = [undefined, [[-21, -34], [21, -34]], [[-22, -38], [22, -38], [-22, -20], [22, -20]], [[-21, -34], [21, -34]]];
const [ROBOT, ALIEN, YETI] = [1, 2, 3];

/** How rival `i` stands, and how far it moves with that. */
function posture(i, small, { metric, part, ready, late, t, still, blink }) {
  const beat = Math.floor(t / 150);
  const swing = [0, 1, 2, 1][beat % 4];
  const stir = [0, 1, 0, -1][beat % 4];
  const awake = blink ? 'shut' : 'on';
  if (metric === 'idle') {
    const breath = still ? 0 : Math.floor(t / 1100 + (i === YETI ? 0 : i)) % 2;
    const does = { face: 'shut' };
    if (i === ROBOT) does.key = 1.57;
    if (i === ALIEN) does.droop = 5;
    if (i === YETI) does.breath = breath;
    return { does, down: i === YETI ? 0 : breath };
  }
  if (metric === 'memory') {
    // One hand on the stack
    const pat = still ? 0 : Math.floor(t / 900 + i) % 2;
    const hands = i === ALIEN ? [[-22, -26], [23, -33 - pat], [-21, -6], [23, -14 + pat]] : [[-20, -4], [22, -26 - pat]];
    return { does: { face: i === YETI && !blink ? 'load' : awake, look: 1, hands }, down: 0 };
  }
  const cooking = metric === 'startup' && !ready;
  if (cooking || metric === 'editing') {
    const does = { face: 'load', hands: BUSY[i](swing, stir), look: [0, 1, 0, -1][Math.floor(t / 700 + i) % 4] };
    if (i === ROBOT) {
      // It has to be wound up first, and shows how far it has got
      does.key = ((beat % 8) * Math.PI) / 8;
      does.load = cooking ? Math.floor(part * 6) / 6 : 0.5;
      if (cooking) does.boot = does.load;
      else does.face = awake;
    }
    if (i === ALIEN && !cooking) does.face = awake;
    if (i === YETI && !cooking) return { does: { face: 'load', look: 1, hands: [[-21, -33 - swing], [20, -35 + stir]] }, down: -(beat % 2), left: small ? 1 : 3 };
    return { does, down: -(beat % 2) };
  }
  if (late < 1100) {
    const does = { face: 'glad', hands: CHEERS[i] };
    if (i === ROBOT) Object.assign(does, { lit: true, key: 0, load: 1 });
    return { does, down: -Math.round(Math.abs(Math.sin((late / 1100) * 9.4)) * 3) };
  }
  return { does: { face: awake, look: 1, ...(i === ROBOT && { lit: true }) }, down: 0 };
}

/**
 * Paints kitchen `i`: `metric` is what is being compared, `age` how long ago the
 * order came and whether it is `real` time, and `grown` how much of a stack is up.
 * `keep` may hold on to the sheets with the shop on them, which stay as they are.
 */
export function kitchen(P, i, { metric, age, real, grown, t, still, keep = (part, dark, paint) => paint() }) {
  const { w: W, h: H } = P;
  const [foot, top, small, dark] = [H - 5, H - COUNTER, W < SMALL, metric === 'idle'];
  const stove = W - (small ? 11 : 18);
  const state = { metric, real, t, still, ...order(i, age, real), blink: !still && Math.floor(t / 280 + i * 4) % 15 === 0 };
  const { ready, late } = state;

  const shop = (part, paint) => {
    P.paste(keep(part, dark, () => {
      const sheet = new Pix(W, H);
      paint(sheet, i, { foot, top, dark });
      return sheet;
    }), 0, 0);
  };

  shop('wall', shopWall);
  if (i) {
    const { does, down, left = 0 } = posture(i, small, state);
    const x = small ? Math.round(W * 0.42) : 27;
    chef(P, i, x - left, top + 1 + down, does);
    if (dark && !still) snore(P, x + 14, top - 47 + down, t, i);
  } else {
    crest(P, top, small, state);
  }

  if (metric === 'startup') {
    pot(P, stove - (small ? 7 : 10), top - 17, small ? 15 : 21);
    if (!ready) {
      for (let k = 0; k < 4; k += 1) {
        const up = (t / 500 + k / 4) % 1;
        P.disc(stove + Math.sin(k * 3 + t / 300) * 5, top - 18 - up * 16, 1.6 * (1 - up) + 0.4, INK.W);
      }
    }
  }
  shop('front', shopFront);
  if (metric === 'startup') {
    if (ready) served(P, i, stove - (small ? 1 : 4), top - (small ? 7 : 9) - (late < 160 ? Math.round((1 - late / 160) * 6) : 0), small ? 10 : 13);
    else slip(P, stove - 5, lerp(4, 18, clamp(age / 200, 0, 1)));
  }
  if (metric === 'memory') stack(P, i, stove - 8, foot - 6, grown, t);
  if (metric === 'idle' || metric === 'editing') burner(P, i, stove, top - 3, metric, t);
}

/** Everything agent `i` holds on to, in bowls. A high stack sways. */
function stack(P, i, x, foot, grown, t) {
  const all = bowls(i);
  const up = Math.max(1, Math.round(all * ease(grown)));
  const lean = i ? (Math.sin(t / 900 + i) * all) / 26 : 0;
  for (let k = 0; k < up; k += 1) {
    dish(P, x + Math.round(lean * (k / all) ** 2 * 3 + (rnd(k, i) - 0.5) * 1.4), foot - k * 3, { empty: k < up - 1, paint: STACK[Math.floor(rnd(k, i + 7) * STACK.length)] });
  }
}

/** The stove, with the flame it takes. Where nothing burns, there is none. */
function burner(P, i, x, y, metric, t) {
  const gas = metric === 'idle';
  const wide = gas ? 8 : 9;
  const own = flame(metric, i);
  const tall = Math.max(gas ? 3 : 2, own);
  const half = gas ? clamp(Math.round(2 + tall * 0.16), 2, 9) : clamp(Math.round(1 + tall * 0.16), 1, 12);
  if (own > (gas ? 0 : 6)) halo(P, x, y - tall / 2, (gas ? 12 : 14) + tall * 0.7, ink(gas ? '#3f8cff' : '#ff9a4a'), 0.8);
  const top = () => {
    P.rect(x - wide, y, wide * 2 + 1, 3, INK.K);
    P.rect(x - wide + 1, y + 1, wide * 2 - 1, 1, INK.D);
  };
  if (!gas) top();
  if (own) fire(P, x, y, tall, half, t, gas ? FLAME.gas : FLAME.wok, i);
  if (gas) top();
}

/** How long a stack takes to go up, in ms. */
const GROWS = 900;

export class Kitchens {
  constructor(page, section) {
    this.page = page;
    this.metric = 'startup';
    /** When the last order came, and the last stack began to grow. Nothing is cooking at first. */
    this.orderedAt = -Infinity;
    this.shownAt = -Infinity;
    this.real = false;
    this.values = [...section.querySelectorAll('.val')];
    this.note = section.querySelector('[data-note]');
    this.press = dial(section, 'metric', (metric) => this.compare(metric));
    for (const button of section.querySelectorAll('[data-order]')) button.addEventListener('click', () => this.order(button.dataset.order === 'real'));
    section.querySelectorAll('.shop .scene').forEach((box, i) => this.open(box, i));
  }

  open(box, i) {
    const { page } = this;
    const layers = new Layers(page, box);
    const sheets = { wall: kept(), front: kept() };
    page.stage.play(box, 16, (t, still) => {
      const { W, H, sheets: [P] } = layers.begin();
      const now = performance.now();
      kitchen(P, i, {
        metric: this.metric,
        age: still ? Infinity : now - this.orderedAt,
        real: this.real,
        grown: still ? 1 : clamp((now - this.shownAt) / GROWS, 0, 1),
        t: still ? 0 : t,
        still,
        keep: (part, dark, paint) => sheets[part]([W, H, dark], paint),
      });
      layers.show();
    });
  }

  compare(metric) {
    this.metric = metric;
    this.shownAt = performance.now();
    this.orderedAt = -Infinity;
    this.values.forEach((_, i) => {
      this.page.forget(`bowl ${i}`);
      this.tell(i);
    });
    this.press(metric);
    say(this.note, NOTES[metric]);
    this.page.stage.changed();
  }

  /** Four orders at once. Each value is written when its bowl is on the counter. */
  order(real) {
    const { page } = this;
    this.compare('startup');
    this.real = real;
    this.orderedAt = performance.now();
    if (page.stage.calm) {
      say(this.note, NOTES[real ? 'real' : 'slow']);
      return;
    }
    this.values.forEach((value, i) => {
      value.dataset.wait = 'true';
      say(value, 'cooking…');
      page.later(`bowl ${i}`, wait(i, real), () => {
        this.tell(i);
        if (i === this.values.length - 1) say(this.note, NOTES[real ? 'real' : 'slow']);
      });
    });
  }

  tell(i) {
    const { unit, digits, values } = BENCH[this.metric];
    this.values[i].dataset.wait = 'false';
    say(this.values[i], `${values[i].toFixed(digits)}${unit === '%' ? '%' : ` ${unit}`}`);
  }
}
