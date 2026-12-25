// Floor 2: fourteen chests, and Crest on a heap of what has come out of them.
// A chest stands where its button is, so the page decides how many go on a ledge.
// See docs/distribution/website.md *The page*.
import { Layers } from '../layers.js';
import { CAST, CREST } from '../mascots.js';
import { dial, say } from '../page.js';
import { FONT, INK, SEAM, TINT, ramp } from '../paints.js';
import { clamp, ease, grain, pickInk, rnd } from '../pixels.js';
import { chest } from './chests.js';
import { flames } from './fire.js';
import { HATS } from './folk.js';
import { HUE, Room, kindle, lamp } from './light.js';
import { CAT, CHESTS, LOOT } from './loot.js';
import { STONE, bricks, moss } from './stone.js';
import { Wisp } from './wisp.js';

/** The ledges under these chests: one for every row of them, and all as long as the longest. */
export function ledges(places) {
  const xs = places.map(({ x }) => x);
  const rows = [...new Set(places.map(({ y }) => y))];
  return rows.map((y) => ({ y, left: Math.min(...xs) - 24, right: Math.max(...xs) + 24 }));
}

/** How long a lid takes to go up, and what was under it to come out. */
const LID = 240;
const OUT = 520;
/** How long sparks fly from a chest, and how long he holds up what came out of it. */
const BURST = 1100;
const PROUD = 2600;
/** Between one chest and the next, when they are all opened at once. */
const NEXT = 90;

/** What the line at the foot of the window says about one that has just been opened. */
function told(what, open) {
  if (what === 'mimic') return 'The chest bites! It wanted your credit card.';
  if (what === 'cat') return 'You find a cat. She does not get up.';
  if (open === CHESTS.length) return 'That was the last one. You are carrying nothing you did not ask for.';
  const { name } = LOOT[what];
  // MCP stays MCP
  return `You find: ${/^[A-Z]{2}/.test(name) ? name : name[0].toLowerCase() + name.slice(1)}.`;
}

export class Vault {
  constructor(page, section, run) {
    this.page = page;
    this.run = run;
    this.box = section.querySelector('.scene');
    this.heap = section.querySelector('.heap');
    this.buttons = [...section.querySelectorAll('[data-chest]')];
    this.cards = [...section.querySelectorAll('[data-card]')];
    this.all = section.querySelector('[data-unlock]');
    this.note = section.querySelector('[data-note]');
    this.layers = new Layers(page, this.box);
    this.room = new Room([0.19, 0.22, 0.28]);
    this.wisp = new Wisp(page, this.box);
    /** What came out last, which is what he holds up. */
    this.out = 'map';
    this.openedAt = new Map();
    this.press = dial(section, 'chest', (what) => this.open(what));
    this.all.addEventListener('click', () => this.openAll());
    page.stage.play(this.box, 16, (t, still) => this.draw(t, still), section);
  }

  open(what) {
    const { run } = this;
    const had = run.opened.has(what);
    // One that was open already lets its thing out again
    if (!had || this.out !== what) this.openedAt.set(what, performance.now() - (had ? LID : 0));
    this.out = what;
    run.unlock(what);
    if (!had) run.say(told(what, run.chests));
    this.update();
  }

  openAll() {
    const { run } = this;
    if (run.chests === CHESTS.length) {
      for (const what of CHESTS) if (what !== 'map') run.lock(what);
      this.out = 'map';
      run.say('You close them all again. The mimic says thank you.');
    } else {
      const now = performance.now();
      CHESTS.filter((what) => !run.opened.has(what)).forEach((what, i) => {
        this.openedAt.set(what, now + i * NEXT);
        run.unlock(what);
      });
      run.say('You open every chest in the room. One of them opens you back.');
    }
    this.update();
  }

  update() {
    const { opened, chests } = this.run;
    this.press(this.out);
    this.buttons.forEach((button, i) => {
      const what = button.dataset.chest;
      say(button.querySelector('span'), opened.has(what) ? LOOT[what].name : `Chest ${i + 1}`);
    });
    for (const card of this.cards) card.dataset.on = String(card.dataset.card === this.out);
    say(this.note, `${chests} of ${CHESTS.length} open.`);
    say(this.all, chests === CHESTS.length ? 'Close them all' : 'Open them all');
    this.page.stage.changed();
  }

  /** How long ago a chest was opened. Those that were open from the start have been for ever. */
  age(what, still) {
    if (!this.run.opened.has(what)) return -Infinity;
    return still ? Infinity : performance.now() - (this.openedAt.get(what) ?? -Infinity);
  }

  draw(t, still) {
    const { page, layers, wisp, run } = this;
    const { w, h, s, W, H, sheets: [P] } = layers.begin();
    const down = w < 760 ? 34 : 38;
    const chests = this.buttons.map((button) => {
      const at = page.boxOf(button, this.box);
      const what = button.dataset.chest;
      const age = this.age(what, still);
      return { what, age, up: ease(clamp((age - 180) / OUT, 0, 1)), x: Math.round((at.x + at.w / 2) / s), y: Math.round(at.y / s + down) };
    });
    const shelves = ledges(chests);
    const heap = this.heap.offsetWidth ? page.boxOf(this.heap, this.box) : undefined;
    const top = heap && { x: Math.round(heap.x / s) + 40, y: Math.round((heap.y + heap.h) / s) };
    wisp.fly(w, h, t, still);

    const candles = shelves.flatMap(({ y, left, right }, row) => [left + 3, right - 3].map((x, i) => ({ x, y, flame: i + row * 2 })));
    const lamps = [lamp(W * 0.5, -6, 90, 0.35, HUE.wisp), ...candles.map(({ x, y, flame }) => lamp(x, y - 9, 62, 0.62, HUE.fire, flame))];
    if (top) lamps.push(lamp(top.x, top.y - 31, 60, 1.1, HUE.fire, 2));
    const opening = [];
    for (const { what, x, y, up } of chests) {
      if (!up) continue;
      const one = lamp(x, y - 16, 34 * up, what === 'mimic' ? 0.5 : 0.95, what === 'mimic' ? HUE.lava : HUE.fire);
      (up === 1 ? lamps : opening).push(one);
    }
    this.room.show(P, t, [...shelves.map(({ y }) => y), shelves[0]?.left, shelves[0]?.right, top?.x, top?.y], (R) => vault(R, W, H, shelves, top), lamps);
    for (const one of opening) kindle(P, this.room.day, one);
    kindle(P, this.room.day, wisp.light(s, 50));

    chests.forEach(({ what, age, up, x, y }, i) => {
      const peek = !still && (what === 'cat' || Math.floor(t / 180) % 31 < 3);
      chest(P, x, y, what, clamp(age / LID, 0, 1), t, { still, peek });
      if (up > 0.05) rise(P, what, x, y + (still ? 0 : Math.round(Math.sin(t / 420 + i))), up, { small: w < 760 });
      if (what === this.out && run.opened.has(what) && !still && Math.floor(t / 240) % 2) glints(P, x, y);
    });
    for (const { x, y, flame } of candles) candle(P, x, y, t, flame);
    if (top) this.hold(P, top.x, top.y - 13, t, still);
    wisp.draw(P, s, t);
    layers.show();
    this.burst(chests, s);
  }

  /** Crest on the heap, with whatever came out last. */
  hold(P, x, y, t, still) {
    const { out } = this;
    const age = this.age(out, still);
    const bitten = out === 'mimic';
    const feet = y - (age < 900 ? Math.floor(Math.abs(Math.sin(age / 130)) * 5) : 0);
    let art = CREST.arms;
    if (bitten) art = CREST.wide;
    else if (age >= PROUD && !still && Math.floor(t / 320) % 11 === 0) art = CREST.shut;
    P.mascot(art, x - 18, feet - 24, 2, TINT.crest, SEAM);
    if (bitten) plaster(P, x, feet - 38);
    else if (out === 'cat') P.art(CAT, INK, x - 8, feet - 34);
    else thing(P, out, x, feet - 34);
  }

  /** Sparks from the chests that have just been opened, in type. */
  burst(chests, s) {
    const fresh = chests.filter(({ age }) => age >= 0 && age < BURST);
    if (!fresh.length) {
      if (this.bursting) this.layers.type(0, { x: 0, y: 0, w: 0, h: 0 });
      this.bursting = false;
      return;
    }
    this.bursting = true;
    const xs = fresh.map(({ x }) => x * s);
    const ys = fresh.map(({ y }) => (y - 18) * s);
    const left = Math.min(...xs) - FAR;
    const top = Math.min(...ys) - FAR;
    const g = this.layers.type(0, { x: left, y: top, w: Math.max(...xs) + FAR - left, h: Math.max(...ys) + 30 - top });
    g.font = `700 20px ${FONT.code}`;
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    fresh.forEach(({ what, x, y, age }) => sparks(g, x * s, (y - 18) * s, age / BURST, what === 'mimic' ? BITE : GOLD));
    g.globalAlpha = 1;
  }
}

/** How far a spark flies, in CSS pixels. */
const FAR = 185;
const GOLD = { letters: "*+.'$", colours: ['#ffd24a', '#fff2a8', '#ff9340'] };
const BITE = { letters: '!$', colours: ['#ec4b3c', '#fff6d8'] };

function sparks(g, x, y, k, { letters, colours }) {
  const out = 1 - Math.exp(-k * 3);
  g.globalAlpha = 1 - k * k;
  for (let i = 0; i < 16; i += 1) {
    const angle = -Math.PI / 2 + (rnd(i, Math.round(x)) - 0.5) * 2.6;
    const far = (60 + rnd(i, 2) * 110) * out;
    g.fillStyle = colours[i % colours.length];
    g.fillText(letters[i % letters.length], x + Math.cos(angle) * far, y + Math.sin(angle) * far + k * k * 60);
  }
}

/**
 * What was in a chest standing at `x`, `y`, `up` of the way out of it. The name
 * of the chest above is close on a phone, and whoever wears the hat is taller
 * than the rest, so he stays in up to his knees.
 */
export function rise(P, what, x, y, up, { small = false } = {}) {
  thing(P, what, x, y - 17 - up * ((small ? 12 : 15) - (what === 'hat' ? 7 : 0)));
}

/** What was in a chest, with its middle at `x`, `y`. */
function thing(P, what, x, y) {
  const { art } = LOOT[what];
  if (art) {
    P.art(art, INK, x - (art[0].length >> 1), y - (art.length >> 1));
  } else if (what === 'hat') {
    const hat = HATS.bloom;
    P.mascot(CAST.sprout, x - 9, y - 5, 1, TINT.sprout, SEAM);
    P.art(hat.art, INK, x - 9 + hat.x, Math.round(y) - 5 + hat.y);
  }
}

function glints(P, x, y) {
  for (const [a, b] of [[-13, -30], [13, -27], [-9, -42], [10, -41]]) {
    P.dot(x + a, y + b, INK.Y);
    P.dot(x + a + 1, y + b, INK.W);
  }
}

function candle(P, x, y, t, flame) {
  P.rect(x - 2, y - 6, 5, 6, INK.K);
  P.rect(x - 1, y - 5, 3, 5, INK.w);
  P.rect(x - 1, y - 5, 1, 5, INK.W);
  flames(P, x, y - 6, 1, 4, t, flame);
}

function plaster(P, x, y) {
  P.rect(x - 8, y, 16, 6, INK.K);
  P.rect(x - 7, y + 1, 14, 4, INK.W);
  P.rect(x - 2, y + 1, 4, 4, INK.H);
}

const PLANK = ramp('LBbn');

/** The vault by day: a wall, a ledge for each row of chests, and gold in the corners. */
function vault(P, W, H, shelves, heap) {
  const stone = STONE.vault;
  bricks(P, 0, 0, W, H, 'vault', { wide: 16, high: 8, seed: 9 });
  moss(P, 0, 6, W, H - 40, (W * H) / 900, 4);
  for (const { y, left, right } of shelves) {
    P.rect(left - 2, y, right - left + 4, 8, INK.K);
    for (let x = left - 1; x < right + 1; x += 1) {
      P.dot(x, y + 1, INK.L);
      for (let k = 1; k < 6; k += 1) P.dot(x, y + 1 + k, (x - left) % 53 === 0 ? INK.K : pickInk(PLANK, 0.4 + k * 0.42 + rnd(x >> 3, y + k) * 0.9, x, y + k));
      for (let k = 0; k < 6; k += 1) if (grain(x, k) > k / 6) P.dot(x, y + 8 + k, stone[5]);
    }
    for (const x of [left + 4, right - 11]) {
      P.rect(x - 1, y + 7, 9, 9, INK.K);
      for (let k = 0; k < 7; k += 1) P.rect(x, y + 8 + k, 7 - k, 1, k ? INK.b : INK.B);
    }
  }
  if (heap) gold(P, heap.x, heap.y, 44, 15);
  gold(P, W - 6, H, 50, 17);
  gold(P, Math.round(W * 0.55), H + 2, 36, 9);
  // Cobwebs
  for (const [x, side] of [[0, 1], [W - 1, -1]]) {
    for (let i = 0; i < 6; i += 1) {
      P.line(x, 2 + i * 5, x + side * (30 - i * 5), 0, stone[2]);
      if (i) P.line(x + side * i * 5, 0, x, 32 - i * 5, stone[3]);
    }
  }
}

const COINS = ramp('YyzZq');

/** A heap of coins, `half` dots to each side of `middle` and `tall` high. */
function gold(P, middle, base, half, tall) {
  for (let i = -half; i <= half; i += 1) {
    const top = tall * (1 - (Math.abs(i) / half) ** 1.7) * (0.8 + rnd((i + 99) >> 2, half) * 0.25);
    for (let up = 0; up < top; up += 1) {
      const x = middle + i;
      const y = base - 1 - up;
      const coin = rnd((x + ((y >> 1) & 1) * 2) >> 2, y >> 1);
      const shade = coin * 2.4 + (y & 1) * 0.9 - (top - up < 3 ? 1 : 0);
      P.dot(x, y, top - up < 1 ? INK.K : pickInk(COINS, shade, x, y));
    }
  }
}
