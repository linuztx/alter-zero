// After closing: Crest sweeps up by lantern while nobody is looking, and stands
// very still when somebody is. See docs/distribution/website.md *The page*.
import { bubble, walking } from '../dressing.js';
import { CREST } from '../mascots.js';
import { kept, lay } from '../page.js';
import { FONT, INK, RAMP, TINT } from '../paints.js';
import { Pix, grain, ink, pickInk, rnd } from '../pixels.js';
import { within } from '../stage.js';
import { tower } from './slide.js';

/** What he says to be caught at it. */
const EXCUSES = ['This broom was like this.', 'We are closed.', 'Nice evening.', 'I live here.', 'I was standing here.'];

/** Milliseconds without a movement before he thinks that you have gone. */
const GONE = 1500;
/** Milliseconds he rests at the far end. */
const BREAK = 3200;
const LITTER = [INK.W, INK.Y, INK.P, INK.T, INK.R];

/** Crest and his broom, away from the drawing: where he is, and what is left to sweep. */
export class Sweeper {
  constructor(width, now) {
    this.width = width;
    this.x = width * 0.16;
    this.end = width * (width < 200 ? 0.72 : 0.8);
    this.seen = -Infinity;
    /** When he was last taken by surprise. */
    this.caught = -Infinity;
    this.rest = 0;
    this.litter = this.scatter(now);
  }

  scatter(now) {
    return Array.from({ length: Math.max(10, Math.round(this.width / 11)) }, (_, i) => ({
      x: this.width * (0.12 + rnd(i, now) * 0.7),
      up: (rnd(i, 3) * 3) | 0,
      wide: i % 3 ? 2 : 1,
      hue: LITTER[i % LITTER.length],
    }));
  }

  /** Somebody moved, at `moved`. */
  notice(moved, now) {
    if (!this.watched(now)) this.caught = now;
    this.seen = moved;
  }

  watched(now) { return now - this.seen < GONE; }

  get resting() { return this.rest > 0; }

  /** `dt` more milliseconds of sweeping, or none while he is watched. */
  step(now, dt, t) {
    if (this.watched(now)) return;
    if (this.resting) {
      this.rest -= dt;
      if (this.resting) return;
      this.x = this.width * 0.08;
      this.litter = this.scatter(now);
      return;
    }
    this.x += dt * 0.0085;
    const broom = this.x + 15 + Math.sin(t / 170) * 3;
    this.litter.forEach((bit, i) => {
      const pushed = broom + (i % 7) * 0.8;
      if (bit.x < pushed && bit.x > this.x - 2) bit.x = pushed;
    });
    if (this.x > this.end) this.rest = BREAK;
  }
}

export class Night {
  constructor(fair, section) {
    this.fair = fair;
    this.canvas = section.querySelector('.night');
    this.scene = kept();
    this.excuse = -1;
    fair.stage.play(this.canvas, 18, (t, still) => this.draw(t, still));
  }

  draw(t, still) {
    const { fair, canvas } = this;
    // The dots line up with the ones in the sky, which start from the top of the page
    const s = fair.dot;
    const top = fair.topOf(canvas);
    const off = top % s;
    const { g, w, h, W } = fair.paper(canvas, s);
    const H = Math.ceil((h + off) / s);
    const P = fair.sheet('night', W, H);
    const { mast } = fair;
    const floor = H - 16;
    const { dark, lit, foot } = this.scene([W, H, top, mast?.x, mast?.base], () => stalls(W, H, floor, mast, (top - off) / s));

    const now = performance.now();
    if (!this.sweeper || this.sweeper.width !== W) this.sweeper = new Sweeper(W, now);
    const { sweeper } = this;
    const at = this.watch(sweeper, w, h, now);
    const watched = !still && sweeper.watched(now);
    if (still) sweeper.x = W * 0.36;
    else sweeper.step(now, Math.min(80, now - (this.now ?? now)), t);
    this.now = now;

    const lamp = { x: Math.round(sweeper.x - 7), y: floor - 15, reach: reach(W, t, still) };
    P.copy(dark);
    light(P, lit, lamp);
    for (const bit of sweeper.litter) {
      const lift = Math.abs(bit.x - sweeper.x - 16) < 5 ? bit.up : 0;
      const seen = Math.abs(bit.x - lamp.x) / lamp.reach < 0.8;
      P.rect(Math.round(bit.x), floor - 1 - lift, bit.wide, bit.wide > 1 ? 1 : 2, seen ? bit.hue : ink('#4a3a72'));
    }
    const x = Math.round(sweeper.x);
    const y = floor - 12;
    P.mascot(this.face(sweeper, at / s, now, t, still, watched), x, y, 1, TINT.crest, INK.K);
    broom(P, x, y, floor, watched ? null : sweeper.resting || still ? 0 : Math.sin(t / 170));
    lantern(P, lamp, floor, still || Math.floor(t / 90) % 3);
    // The slide stands in front of him, as it does of everything
    if (mast) P.paste(foot, mast.x - 30, 0);
    lay(g, P, s, 0, -off);

    if (watched && now - sweeper.caught > 380) this.explain(g, x * s + 36, y * s - 84);
    if (sweeper.resting && !watched && !still) {
      g.font = `600 24px ${FONT.sign}`;
      g.fillStyle = '#ffe27a';
      g.fillText('*', (x + 26) * s, (y + 2) * s);
    }
  }

  /** Whoever moves in front of the stalls is noticed. Returns how far across they are, in pixels. */
  watch(sweeper, w, h, now) {
    const { pointer } = this.fair;
    const [x, y] = within(this.canvas, pointer);
    const near = x > 0 && x < w && y > -260 && y < h;
    if (near && this.moved !== undefined && pointer.t > this.moved) sweeper.notice(pointer.t, now);
    this.moved = pointer.t;
    return x;
  }

  face(sweeper, at, now, t, still, watched) {
    if (watched) return now - sweeper.caught < 240 ? CREST.wide : at < sweeper.x + 9 ? CREST.left : CREST.right;
    if (still) return CREST.right;
    if (sweeper.resting) return CREST.shut;
    return walking(t, 170);
  }

  /** A new excuse each time he is caught. */
  explain(g, x, y) {
    const { caught } = this.sweeper;
    if (this.explained !== caught) {
      this.explained = caught;
      this.excuse = (this.excuse + 1) % EXCUSES.length;
    }
    bubble(g, EXCUSES[this.excuse], x, y, 1);
  }
}

/** How far the lantern reaches, in dots; the flame is never quite steady. */
const reach = (W, t, still) => (W < 200 ? 44 : 58) * (still ? 1 : 1 + Math.sin(t / 130) * 0.012 + Math.sin(t / 47) * 0.008);

/** Shows what is lit wherever the lantern reaches. */
function light(P, lit, { x: lx, y: ly, reach: far }) {
  for (let y = 0; y < P.h; y += 1) {
    for (let x = Math.max(0, (lx - far) | 0); x < Math.min(P.w, lx + far); x += 1) {
      const near = 1 - Math.hypot(x - lx, (y - ly) * 1.25) / far;
      if (near <= 0 || near * 1.7 <= grain(x, y)) continue;
      const c = lit.d[y * P.w + x];
      if (c) P.dot(x, y, c);
      else if (near * 0.55 > grain(x + 1, y + 2)) P.dot(x, y, ink('#5b3a63'));
    }
  }
}

/** `sweep` runs from -1 to 1; with nothing given he is holding it, as if it were nothing to do with him. */
function broom(P, x, y, floor, sweep) {
  const hand = sweep === null ? x + 20 : Math.round(x + 16 + sweep * 3);
  const tip = sweep === null ? x + 21 : Math.round(x + 19 + sweep * 4);
  P.line(hand, y - 7, tip, floor - 4, INK.L);
  P.line(hand + 1, y - 7, tip + 1, floor - 4, INK.m);
  for (let j = 0; j < 4; j += 1) P.rect(tip - 2 - (j >> 1), floor - 4 + j, 5 + (j >> 1) * 2, 1, j % 2 ? INK.y : INK.o);
}

function lantern(P, { x, y }, floor, bright) {
  P.rect(x - 1, y - 7, 3, 1, INK.K);
  P.rect(x - 2, y - 6, 1, 3, INK.K);
  P.rect(x + 2, y - 6, 1, 3, INK.K);
  P.rect(x - 3, y - 3, 7, 2, INK.K);
  P.rect(x - 3, y - 1, 7, 6, INK.K);
  P.rect(x - 2, y - 1, 5, 6, INK.y);
  P.rect(x - 1, y, 3, 4, bright ? INK.Y : INK.W);
  P.rect(x - 3, y + 5, 7, 2, INK.K);
  P.rect(x, y + 7, 1, floor - y - 7, INK.K);
}

const SHADE = ['#2c2150', '#211840', '#181130', '#110b24'].map(ink);
const EARTH = ['#a07a5c', '#7a5674', '#4d3866', '#2f2450'].map(ink);
const HUES = ['red', 'teal', 'gold', 'blue', 'pink'];

/** The shuttered stalls, twice: as the night has them, and as the lantern finds them. */
function stalls(W, H, floor, mast, above) {
  const dark = new Pix(W, H);
  const lit = new Pix(W, H);
  const both = (x, y, d, l) => {
    dark.dot(x, y, d);
    lit.dot(x, y, l);
  };
  for (let x = 0; x < W; x += 1) {
    both(x, floor, ink('#3a2c62'), ink('#ffd9a0'));
    for (let y = floor + 1; y < H; y += 1) {
      const v = (y - floor) / 9 + (rnd(x >> 2, y) - 0.5) * 0.7;
      both(x, y, pickInk(SHADE, 0.8 + v, x, y), pickInk(EARTH, 0.3 + v, x, y));
    }
  }
  const apart = W < 200 ? 64 : 92;
  for (let i = 0; 8 + i * apart < W - 30; i += 1) {
    stall(both, 8 + i * apart, floor - 46 - (i % 2) * 5, apart - 26, floor, RAMP[HUES[i % HUES.length]]);
  }
  // A string of lamps, all of them out
  for (let a = 0; a * 58 < W + 58; a += 1) {
    for (let u = 0; u < 58; u += 1) {
      const k = u / 58;
      const x = a * 58 + u - 12;
      const y = 4 + Math.round(4 * k * (1 - k) * 8);
      both(x, y, SHADE[2], INK.n);
      for (let n = 0; n < 9 && u % 9 === 4; n += 1) both(x - 1 + (n % 3), y + 1 + ((n / 3) | 0), SHADE[0], ink('#8d7a8a'));
    }
  }
  // The foot of the slide, cut out of its own sheet so that it can go on top
  const foot = new Pix(60, H);
  if (mast) tower(foot, { x: 30, top: mast.top - Math.round(above), base: mast.base - Math.round(above) });
  return { dark, lit, foot };
}

function stall(both, left, top, wide, floor, ramp) {
  for (let x = 0; x < wide; x += 1) {
    const cream = Math.floor(x / 8) % 2;
    const side = x === 0 || x === wide - 1;
    for (let y = top; y < floor; y += 1) {
      const d = y - top;
      if (d < 11 + (x % 8 > 1 && x % 8 < 6 ? 2 : 0)) {
        both(left + x, y, cream ? SHADE[0] : SHADE[1], pickInk(cream ? RAMP.cream : ramp, 1 + d / 8, x, y));
      } else if (side || d < 14) {
        both(left + x, y, SHADE[3], INK.K);
      } else if (d < 34) {
        const slat = d % 3 === 0;
        both(left + x, y, slat ? SHADE[3] : SHADE[2], slat ? ink('#5a4a5c') : ink('#8a7682'));
      } else {
        both(left + x, y, d === 34 ? SHADE[0] : SHADE[2], d === 34 ? INK.L : pickInk(RAMP.wood, 1.2, x, y));
      }
    }
  }
  both((left + wide / 2) | 0, top + 23, SHADE[3], INK.K);
}
