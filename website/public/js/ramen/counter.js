// The big bowl: whatever a guest takes off the wall falls in, and Crest looks
// over the edge at it. See docs/distribution/website.md *The page*.
import { Layers, show } from '../layers.js';
import { CREST } from '../mascots.js';
import { kept, say } from '../page.js';
import { INK, shades } from '../paints.js';
import { Pix, clamp, lerp, pickInk, rnd } from '../pixels.js';
import { bowl as china } from './bowls.js';
import { cat, cook } from './folk.js';
import { type, typeWide } from './letters.js';
import { steam } from './rain.js';
import { JOKES, REAL, TOPPINGS, strip } from './toppings.js';

/** How high the wood is that the bowl stands on, in dots, how flat its mouth is seen, how much room is left above it, and how wide it is when nothing is in its way. */
const [BOARD, FLAT, ABOVE, WIDEST] = [17, 0.26, 27, 78];
/** The size of the bowl that the toppings are placed in. */
const DRAWN = 82;

/** Where everything stands in a picture of `W` by `H` dots: the middle of the bowl's mouth, how far it goes to either side and up and down, and the cook behind it. */
export function plan(W, H) {
  const cx = W >> 1;
  const rx = Math.min(WIDEST, cx - 5, H - BOARD - ABOVE);
  const ry = rx * FLAT;
  const foot = H - BOARD;
  const cy = foot - Math.round(rx * 0.727);
  return { cx, cy, rx, ry, k: rx / DRAWN, lip: 3 + Math.round(rx / 26), foot, crest: { x: cx - 27, y: cy - Math.round(ry) - 22 } };
}

/** How long a topping falls, and how long it bobs, in ms. */
export const LANDS = 380;
const BOBS = 240;

/** How high one is that comes to rest at `y`, `age` ms after it was let go. It isn't anywhere before that. */
export function drop(age, y) {
  if (age < 0) return undefined;
  if (age < LANDS) return Math.round(lerp(-14, y, (age / LANDS) ** 2));
  return y - (age < LANDS + BOBS ? Math.round(Math.sin(((age - LANDS) / BOBS) * Math.PI) * 3) : 0);
}

const WOOD = shades('#f0b06a', '#d8935a', '#b8693c', '#8a4a2c');
const BROTH = shades('#ffd98a', '#f6b34a', '#e8923a', '#c9702a');
const CLEAN = shades('#fffaf0', '#f0dfc2', '#c9ad88');

/** How long the bowl is stirred up by what falls in, and when the pineapple comes out again and has gone, in ms. */
const [STIRS, OUT, GONE] = [700, 700, 1700];

/** The counter in front of the wall. */
function board(W, H) {
  const P = new Pix(W, H);
  const foot = H - BOARD;
  P.rect(0, foot, W, BOARD, INK.K);
  for (let y = foot + 1; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) P.dot(x, y, pickInk(WOOD, (y - foot) / 6 + (y > foot + 5 ? 1 : 0) + rnd(x >> 3, y) * 0.5, x, y));
  }
  return P;
}

/** The noodles themselves, coiled under everything. */
function noodles(P, { cx, cy, rx, ry, lip }) {
  const inside = (x, y) => ((x - cx) / (rx - lip - 2)) ** 2 + ((y - cy - 1) / (ry - lip * 0.55 - 1)) ** 2 < 1;
  for (let i = 0; i < 9; i += 1) {
    for (let j = 0; j < 90; j += 1) {
      const a = (j / 90) * Math.PI * 2;
      const r = (i + 1.4) / 10;
      const x = cx + Math.cos(a) * rx * r * 0.8 + Math.sin(a * 5 + i) * 2;
      const y = cy + 2 + Math.sin(a) * ry * r * 0.78 + Math.sin(a * 4 + i * 2) * 0.8;
      if (!inside(x, y) || rnd(i, j >> 3) <= 0.16) continue;
      P.dot(x, y + 1, INK.Z);
      P.dot(x, y, rnd(i, j >> 4) > 0.5 ? INK.L : INK.Y);
    }
  }
}

/** The pineapple on its way out, `age` ms after it fell in. */
function thrown(P, { cx, cy, k }, age) {
  const far = (age - OUT) / (GONE - OUT);
  TOPPINGS.pine.paint(P, Math.round(cx + 58 * k + far * 60), Math.round(cy + 4 - Math.sin(far * 2.4) * 46 + far * far * 40));
}

/**
 * Paints the bowl with everything in `bowl`. `drops` says how many ms ago each
 * topping was let go, `since` how long it is since the last one and `at` where
 * that fell, and `eaten` how much of it all is gone.
 */
export function soup(P, { bowl, drops, since, at, eaten, t, still, keep = (paint) => paint() }) {
  const { w: W, h: H } = P;
  const here = plan(W, H);
  const { cx, cy, rx, ry, k, foot, crest } = here;
  const busy = since < STIRS;
  const eating = eaten > 0 && eaten < 1;
  P.copy(keep(() => board(W, H)));

  let art = CREST.rest;
  const beat = Math.floor(t / 2400) % 4;
  if (busy) art = CREST.flare;
  else if (eating) art = CREST.squashed;
  else if (Math.floor(t / 280) % 17 === 3) art = CREST.asleep;
  else if (beat === 1) art = CREST.left;
  else if (beat === 3) art = CREST.right;
  cook(P, crest.x, crest.y - (busy ? Math.round(Math.sin((since / STIRS) * Math.PI) * 5) : 0), 3, art);
  if (eating) {
    for (let i = 0; i < 5; i += 1) {
      for (let j = 0; j < 26; j += 1) P.rect(cx - 8 + i * 4 + Math.round(Math.sin(j * 0.5 - t / 40 + i)), cy - j, 2, 1, j % 5 ? INK.L : INK.W);
    }
  }

  // The house sauce makes the broth darker, and what falls in makes waves
  const dark = bowl.has('tare') && !eaten ? 0.7 : 0;
  const wave = (out) => (busy ? Math.sin(out * 16 - since / 60) * 0.5 * (1 - since / STIRS) : 0);
  const fill = eaten >= 1
    ? (x, y) => pickInk(CLEAN, 0.4 + ((y - cy + ry) / ry) * 0.8, x, y)
    : (x, y) => {
      const out = Math.hypot((x - cx) / rx, (y - cy) / ry);
      return pickInk(BROTH, 0.5 + out * 1.3 + dark + Math.sin(x * 0.11 + y * 0.3 + t / 900) * 0.3 + wave(out), x, y);
    };
  china(P, cx, cy, rx, { swirl: true, fill });

  if (eaten >= 1) {
    type(P, 'THANK YOU', cx - typeWide('THANK YOU', 16) / 2, cy - 7, 16, INK.T);
  } else {
    noodles(P, here);
    // From the back to the front, and eaten in that order too
    const order = Object.keys(TOPPINGS).filter((name) => bowl.has(name)).sort((a, b) => TOPPINGS[a].at[1] - TOPPINGS[b].at[1]);
    for (const name of order.slice(Math.floor(eaten * (order.length + 0.5)))) {
      const [dx, dy] = TOPPINGS[name].at;
      const age = drops[name] ?? Infinity;
      const bob = !still && age > LANDS + BOBS ? Math.round(Math.sin(t / 700 + dx) * 0.5) : 0;
      const y = drop(age, Math.round(cy + dy * k * 0.9 + 1));
      if (name === 'pine' && age > OUT && age !== Infinity) {
        if (age < GONE) thrown(P, here, age);
      } else if (y !== undefined) {
        TOPPINGS[name].paint(P, Math.round(cx + dx * k), y + bob);
      }
    }
    if (busy && since > LANDS - 20) {
      const far = (since - LANDS + 20) / (STIRS - LANDS + 20);
      for (let i = 0; i < 9; i += 1) P.rect(cx + at * k + Math.cos(i * 0.7) * 16 * far, cy + 2 - Math.abs(Math.sin(i * 0.7)) * 15 * far + far * far * 9, 2, 2, INK.y);
    }
  }
  // The cat, who has nothing to do with it
  if (W > 150) cat(P, Math.min(cx + rx - 4, W - 18), foot - 10, { asleep: bowl.has('hair') && Math.floor(t / 300) % 9 > 6 });
}

const full = (bowl) => REAL.every((name) => bowl.has(name));

/** What the button and the words beside it say. */
export function wordsFor(bowl, eaten) {
  if (eaten) return { button: 'Another bowl', note: 'Gone. Not one feature left over.' };
  if (full(bowl)) return { button: 'Eat it', note: 'All twelve. That is a big bowl.' };
  const count = REAL.filter((name) => bowl.has(name)).length;
  return { button: 'Everything, please', note: count ? `${count} of ${REAL.length} in the bowl.` : 'Just noodles so far. They are good noodles.' };
}

/** How long a bowl takes to eat, how soon the next topping follows when all of them are ordered at once, and how long the pineapple stays, in ms. */
const [EATS, NEXT, STAYS] = [2400, 90, { usual: 1700, calm: 1200 }];

export class Counter {
  constructor(page, section, bill) {
    this.page = page;
    this.bill = bill;
    this.bowl = new Set();
    this.eaten = false;
    /** When each topping was let go, when the last one was, and where that fell. */
    this.drops = {};
    this.last = -Infinity;
    this.at = 0;
    this.eatenAt = -Infinity;
    this.button = section.querySelector('[data-everything]');
    this.note = section.querySelector('[data-note]');
    this.cards = [...section.querySelectorAll('[data-card]')];
    this.card = this.cards[0].dataset.card;
    this.tops = [...section.querySelectorAll('[data-top]')].map((button) => this.pin(button));
    this.button.addEventListener('click', () => this.everything());

    const box = section.querySelector('.soup .scene');
    this.layers = new Layers(page, box);
    this.wood = kept();
    page.stage.play(box, 16, (t, still) => this.draw(t, still));
  }

  /** A strip of paper on the wall, painted again when it is taken. */
  pin(button) {
    const name = button.dataset.top;
    const canvas = button.querySelector('canvas');
    const paint = this.page.stage.play(button, 0, () => {
      const { clientWidth: w, clientHeight: h } = button;
      // The strips get a little closer together before there is a phone's room for them
      const s = w < 80 && h > 150 ? 2.5 : 3;
      if (w / s >= 8) show(canvas, strip(Math.ceil(w / s), Math.ceil(h / s), name, this.bowl.has(name)), s);
    });
    button.addEventListener('click', () => this.take(name));
    return { name, button, paint, taken: false };
  }

  /** A topping goes in. Taken again while its card is up, it comes out. */
  take(name) {
    const now = performance.now();
    const { bowl } = this;
    if (this.eaten) {
      bowl.clear();
      this.eaten = false;
    }
    const had = bowl.has(name) && name !== 'pine';
    if (had && this.card === name) {
      bowl.delete(name);
    } else {
      bowl.add(name);
      this.drops[name] = this.page.stage.calm ? -Infinity : now;
      if (!had) [this.last, this.at] = [now, TOPPINGS[name].at[0]];
    }
    this.card = name;
    if (name === 'pine') this.page.later('pine', this.page.stage.calm ? STAYS.calm : STAYS.usual, () => this.refuse());
    this.tell();
  }

  /** He takes it out again. */
  refuse() {
    this.bowl.delete('pine');
    this.tell();
  }

  everything() {
    const now = performance.now();
    const { bowl } = this;
    if (this.eaten) {
      bowl.clear();
      this.eaten = false;
    } else if (full(bowl)) {
      this.eatenAt = now;
      this.eaten = true;
    } else {
      const missing = REAL.filter((name) => !bowl.has(name));
      missing.forEach((name, i) => {
        bowl.add(name);
        this.drops[name] = this.page.stage.calm ? -Infinity : now + NEXT * i;
      });
      [this.last, this.at] = [now + 60 * missing.length, 0];
    }
    this.tell();
  }

  tell() {
    const { bowl } = this;
    const { button, note } = wordsFor(bowl, this.eaten);
    say(this.button, button);
    say(this.note, note);
    for (const top of this.tops) {
      const taken = bowl.has(top.name);
      if (taken === top.taken) continue;
      top.taken = taken;
      top.button.setAttribute('aria-pressed', String(taken));
      top.paint();
    }
    for (const card of this.cards) card.dataset.on = String(card.dataset.card === this.card);
    this.bill.taste([...bowl].filter((name) => !JOKES.includes(name)));
    this.page.stage.changed();
  }

  draw(t, still) {
    const { w, s, W, H, sheets: [P] } = this.layers.begin();
    const now = performance.now();
    const ago = (at) => (still ? Infinity : now - at);
    const eaten = this.eaten ? clamp(ago(this.eatenAt) / EATS, 0, 1) : 0;
    soup(P, {
      bowl: this.bowl,
      drops: Object.fromEntries(Object.entries(this.drops).map(([name, at]) => [name, ago(at)])),
      since: ago(this.last) < 0 ? Infinity : ago(this.last),
      at: this.at,
      eaten,
      t: still ? 0 : t,
      still,
      keep: (paint) => this.wood([W, H], paint),
    });
    this.layers.show();
    this.vapour(plan(W, H), { w, s, eaten }, still ? 5000 : t);
  }

  /** To the left and the right of him, or he would be cooked himself. */
  vapour({ cy, rx, ry }, { w, s, eaten }, t) {
    const g = this.layers.type(0, { x: w / 2 - 240, y: 0, w: 480, h: 230 });
    if (eaten >= 1) return;
    const y = (cy - ry * 0.4) * s;
    const aside = rx * s * (rx < 60 ? 0.66 : 0.43);
    for (const [side, late] of [[-1, 0], [1, 900]]) steam(g, w / 2 + side * aside, y, { puffs: 15, wide: 14, tall: y * 0.96, size: s * 5 }, t + late);
  }
}
