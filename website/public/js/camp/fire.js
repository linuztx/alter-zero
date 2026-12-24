// The campfire: as big as he is trusted, from an unlit match to a bonfire, with
// a marshmallow to get right over each. See docs/distribution/website.md *The page*.
import { BLINK, CAST, CREST, STARTLED } from '../mascots.js';
import { dial, kept, lay, say } from '../page.js';
import { INK, SEAM, TINT, ramp } from '../paints.js';
import { clamp, grain, ink, pickInk, rnd } from '../pixels.js';
import { within } from '../stage.js';
import { Blaze } from './blaze.js';
import { swell } from './nature.js';
import { HAT, flames, logs, ring } from './props.js';

/** By permission mode: how high the fire is and how far to either side it goes, in dots, and how much it browns a marshmallow in a second. */
export const FIRES = {
  manual: { high: 0, wide: 0, burn: 0.012 },
  edit: { high: 26, wide: 9, burn: 0.1 },
  auto: { high: 74, wide: 21, burn: 0.2 },
  master: { high: 128, wide: 37, burn: 0.85 },
};

/** Where a marshmallow stops being cold, warm, golden and dark. After that it burns. */
const STAGES = [0.3, 0.58, 0.9, 1.12];
const [COLD, WARM, GOLDEN, DARK] = STAGES;
/** Whoever sits round the fire keeps within this many dots of the bottom. */
const SITTING = 68;

export function verdict(heat, mode) {
  if (heat < COLD) return mode === 'manual' ? 'Raw. Nothing burns in Manual until you say so.' : 'Still cold in the middle.';
  if (heat < WARM) return 'Warm. Almost.';
  if (heat < GOLDEN) return 'Golden. That one is yours.';
  if (heat < DARK) return 'A bit dark. He will eat it anyway.';
  return mode === 'master' ? 'Charcoal. You did ask for no questions.' : 'Charcoal.';
}

export class Fire {
  constructor(camp, section) {
    this.camp = camp;
    this.canvas = section.querySelector('.blaze canvas');
    this.button = section.querySelector('[data-toast]');
    this.note = section.querySelector('.note');
    this.glade = kept();
    this.blaze = new Blaze();
    /** The marshmallow: how hot it was at `since`, and whether it is `over` the fire. */
    this.sweet = null;
    this.cheered = -Infinity;
    this.press = dial(section, 'mode', (mode) => this.trust(mode));
    this.trust('auto');
    this.button.addEventListener('click', () => (this.sweet?.over ? this.takeOff() : this.putOn()));
    camp.stage.play(this.canvas, 18, (t, still) => this.draw(t, still));
  }

  trust(mode) {
    const now = performance.now();
    if (this.sweet) Object.assign(this.sweet, { heat: this.heat(now), since: now });
    this.mode = mode;
    this.press(mode);
    this.camp.stage.changed();
    this.watch();
  }

  heat(now) {
    const { heat, since, over } = this.sweet;
    return over ? heat + (Math.max(0, now - since) / 1000) * FIRES[this.mode].burn : heat;
  }

  putOn() {
    this.sweet = { heat: 0, since: performance.now(), over: true };
    say(this.button, 'Take it off');
    say(this.note, this.mode === 'manual' ? 'He is holding it over nothing. He would like a yes first.' : 'Wait for it.');
    this.camp.stage.changed();
    this.watch();
  }

  takeOff() {
    const now = performance.now();
    const heat = this.heat(now);
    this.sweet = { heat, since: now, over: false };
    if (heat >= WARM && heat < GOLDEN) this.cheered = now;
    say(this.button, 'Another one');
    say(this.note, verdict(heat, this.mode));
    this.camp.stage.changed();
    this.watch();
  }

  /** With less motion nobody sees it brown, so there is a new picture at every stage. */
  watch() {
    this.camp.forget('marshmallow');
    if (!this.camp.stage.calm || !this.sweet?.over) return;
    const heat = this.heat(performance.now());
    const next = STAGES.find((stage) => stage > heat);
    if (!next) return;
    this.camp.later('marshmallow', ((next - heat) / FIRES[this.mode].burn) * 1000 + 20, () => {
      this.camp.stage.changed();
      this.watch();
    });
  }

  draw(t, still) {
    const { canvas, mode } = this;
    const { g, s, W, H, P } = this.camp.paper(canvas);
    const small = W < 130;
    const place = { W, H, small, base: H - 27, x: Math.round(W * (small ? 0.36 : 0.42)) };
    const { high, wide } = FIRES[mode];
    // It takes a moment to grow
    this.high = still ? high : (this.high ?? high) + (high - (this.high ?? high)) * 0.07;
    this.wide = still ? wide : (this.wide ?? wide) + (wide - (this.wide ?? wide)) * 0.07;
    const scale = Math.min(1, place.base / 112);
    const flicker = still ? 0 : Math.sin(t / 90) * 1.2 + Math.sin(t / 217) * 1.8;
    /** How far its light goes. */
    const reach = 16 + this.high * 0.82 * scale + flicker;

    const glade = this.glade([W, H], () => clearing(place));
    firelight(P, place, glade, reach);
    trunks(P, place, glade, reach);
    this.eyes(P, place, glade, reach, s, t);
    ring(P, place.x, place.base + 6, small ? 16 : 22);
    logs(P, place.x, place.base + 6, small ? 11 : 15);
    logs(P, place.x, place.base + 3, small ? 7 : 10);
    lay(g, P, s);
    this.blaze.draw(g, place.x * s, (place.base + 1) * s, this.wide * scale * s, this.high * scale * s, t, still);

    const round = this.camp.sheet('round the fire', W, SITTING);
    const seats = { ...place, base: place.base - H + SITTING };
    this.cook(round, seats, t, still);
    if (!small) company(round, seats, mode, t);
    lay(g, round, s, 0, (H - SITTING) * s);
  }

  /** Whoever is out there keeps out of the light, and away from the pointer. */
  eyes(P, { W, base }, { far }, reach, s, t) {
    const [mouseX, mouseY] = within(this.canvas, this.camp.pointer);
    [[0.9, 0.3], [0.07, 0.52], [0.95, 0.55]].forEach(([a, b], i) => {
      const x = Math.round(W * a);
      const y = Math.round(base * b);
      const shy = Math.hypot(mouseX / s - x, mouseY / s - y) < 20 || far[y * W + clamp(x, 0, W - 1)] < reach * 0.95;
      if (shy || Math.floor(t / 310 + i * 5) % 13 === 0) return;
      P.rect(x - 3, y, 2, 2, INK.Y);
      P.rect(x + 2, y, 2, 2, INK.Y);
    });
  }

  /** Crest with his stick, or in Manual with a question. */
  cook(P, { W, base, x: fire, small }, t, still) {
    const { mode, sweet } = this;
    const now = performance.now();
    const master = mode === 'master';
    const heat = sweet ? this.heat(now) : 0;
    const burning = sweet?.over && heat > DARK;
    const joy = !still && now - this.cheered < 1500;
    const hop = joy ? Math.round(Math.abs(Math.sin(t / 110)) * 6) : 0;
    let back = 0;
    if (master) back = small ? 6 : 16;
    const x = Math.min(W - 40, fire + (small ? 24 : 42) + back);
    const y = base - 11 + (small ? 3 : 0) - hop;
    if (sweet) {
      const shake = burning && !still ? Math.round(Math.sin(t / 45) * 3) : 0;
      const at = sweet.over ? [fire + (master ? 17 : 9) + shake, base - 19] : [x - 11, y - 9];
      for (let i = 0; i < 3; i += 1) P.line(x + 4, y + 13 + i, at[0] + 4, at[1] + 4 + i, i === 1 ? INK.B : INK.K);
      marshmallow(P, ...at, heat);
      if (burning) flames(P, at[0] + 1, at[1] + 1, 5, 13 + Math.sin(t / 60) * 3, t, 5);
    }
    if (mode === 'manual') {
      P.box(x - 8, y - 15, 11, 13, PAPER, INK.K);
      P.rect(x, y - 3, 4, 2, INK.K);
      P.art(QUESTION, INK, x - 5, y - 12);
    }
    let art = CREST.left;
    if (mode === 'manual' && !sweet) art = CREST.rest;
    if (!still && Math.floor(t / 340) % 11 === 0) art = CREST.shut;
    if (joy) art = CREST.arms;
    if (burning) art = CREST.wide;
    P.mascot(art, x, y, 2, TINT.crest, SEAM);
  }
}

const TOASTED = ['#fff6d8', '#f6dda6', '#e2a85a', '#a9652f', '#4a2a1c', '#171110'].map(ink);

/** Browner underneath and on the side of the fire. */
function marshmallow(P, x, y, heat) {
  const brown = (v) => pickInk(TOASTED, v > DARK ? 4.7 : v * 2.75, 1, 1);
  const side = brown(Math.min(heat + 0.2, heat > DARK ? 2 : 1.1));
  P.rect(x - 4, y, 10, 9, INK.K);
  P.rect(x - 3, y - 1, 8, 11, INK.K);
  P.rect(x - 3, y, 8, 9, brown(heat));
  P.rect(x + 2, y + 1, 3, 8, side);
  P.rect(x - 3, y + 7, 8, 2, side);
  P.rect(x - 2, y + 1, 2, 1, INK.W);
}

const PAPER = ramp('Www');
const QUESTION = ['.KKK.', 'K...K', '...KK', '..KK.', '.....', '..KK.'];
const YES = ['....h', '...hh', 'h.hh.', 'hhh..', '.h...'];
const NO = ['T...T', '.T.T.', '..T..', '.T.T.', 'T...T'];

/** Two who are here for the warmth, and the ranger, who is on duty in one mode only. In the last there is just their hat. */
function company(P, { base, x }, mode, t) {
  const master = mode === 'master';
  const sit = (who, left, top, wink) => {
    let art = master ? STARTLED[who] : CAST[who];
    if (wink) art = BLINK[who];
    P.mascot(art, left, top, 1, TINT[who], SEAM);
  };
  const left = x - 57 - (master ? 14 : 0);
  sit('bloom', left, base + 1, Math.floor(t / 420) % 9 === 0);
  sit('gem', left + 21, base + 5, Math.floor(t / 380 + 4) % 10 === 0);
  if (mode === 'auto') {
    const [X, Y] = [x - 42, base - 18];
    sit('skiter', X - 13, Y - 1, Math.floor(t / 400) % 12 === 0);
    P.art(HAT, INK, X - 13, Y - 6);
    // Three commands are fine and one is not, with a look at each in between
    const check = Math.floor(t / 1500) % 4;
    if (check !== 1) {
      P.box(X + 7, Y - 13, 11, 10, PAPER, INK.K);
      P.art(check === 3 ? NO : YES, INK, X + 10, Y - 11);
    }
  }
  if (master) P.art(HAT, INK, x + 25, base + 15);
}

/** How far every dot is from the fire, and where the ground begins. */
function clearing({ W, H, base, x: fire }) {
  const far = new Float32Array(W * H);
  for (let y = 0; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) far[y * W + x] = Math.hypot(x - fire, (y - base + 14) * 1.05);
  }
  const ground = Array.from({ length: W }, (_, x) => base + 2 + Math.round(Math.abs((x - W / 2) / (W / 2)) ** 3 * 20 + swell(x, 0.08, 0.8, 7)));
  return { far, ground };
}

const NIGHT = ramp('nNmMQ');
const SOIL = ramp('zgghiJq');
const BARK = ramp('BbnNmMQ');

/** Only what the fire lights can be seen. */
function firelight(P, { W, H }, { far, ground }, reach) {
  for (let y = 0; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) {
      const k = far[y * W + x] / reach;
      if (y >= ground[x]) {
        const sunk = y > H - 9 && (y - H + 9.5) / 9 > grain(x, y);
        if (!sunk) P.dot(x, y, pickInk(SOIL, k * 4.4 + (rnd(x >> 1, y) - 0.5) * 0.8, x, y));
      } else if (k < 1.25 && (k * 3.7 < 3.3 || (4.6 - k * 3.7) * 0.7 > grain(x, y))) {
        P.dot(x, y, pickInk(NIGHT, k * 3.7, x, y));
      }
    }
  }
}

/** Trees round the clearing, brighter on the side that faces the fire. */
function trunks(P, { W, x: fire }, { far, ground }, reach) {
  for (let i = 0; i < 9; i += 1) {
    const x = Math.round(((i + 0.5 + (rnd(i, 2) - 0.5) * 0.7) * W) / 9);
    if (Math.abs(x - fire) < 15) continue;
    const wide = 4 + Math.floor(rnd(i, 3) * 6);
    const foot = ground[clamp(x, 0, W - 1)] + 1;
    for (let y = 0; y < foot; y += 1) {
      for (let j = 0; j < wide; j += 1) {
        if (y < 9 && (9 - y) / 9 > grain(x + j, y)) continue;
        const away = x < fire ? wide - 1 - j : j;
        const k = far[y * W + clamp(x + j, 0, W - 1)] / reach;
        P.dot(x + j, y, pickInk(BARK, k * 3.1 + away * 0.5 + (rnd(x + j, y >> 2) - 0.5) * 1.2, x + j, y));
      }
    }
  }
}
