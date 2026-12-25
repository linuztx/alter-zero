// One noodle runs down the whole page, from his pot on the first screen to the
// last guest at closing time. See docs/distribution/website.md *The page*.
import { shades } from '../paints.js';
import { clamp } from '../pixels.js';

/** From its light to its dark edge. */
export const STRAND = shades('#fff3c8', '#ffe09a', '#e8b45c', '#8a5426');

/** Every point along `path`, no further than a dot from the last. */
function walk(path, visit) {
  for (let i = 1; i < path.length; i += 1) {
    const [x, y] = path[i - 1];
    const [toX, toY] = path[i];
    const steps = Math.max(1, Math.ceil(Math.hypot(toX - x, toY - y)));
    for (let k = i === 1 ? 0 : 1; k <= steps; k += 1) visit(x + ((toX - x) * k) / steps, y + ((toY - y) * k) / steps);
  }
}

/** The dots around one that are within `r` of it, for a round brush. */
const BRUSHES = new Map();
function brush(r) {
  if (!BRUSHES.has(r)) {
    const dots = [];
    for (let b = -2; b <= 2; b += 1) for (let a = -2; a <= 2; a += 1) if (a * a + b * b <= r * r + 0.3) dots.push([a, b]);
    BRUSHES.set(r, dots);
  }
  return BRUSHES.get(r);
}

/** Paints a noodle along a path of points: one thick strand, lit from above, with a dark edge. */
export function strand(P, path, r = 1.2) {
  const [light, own, shade, edge] = STRAND;
  for (const [wide, off, c] of [[r + 1, 0, edge], [r, 0.3, shade], [r - 0.5, 0, own]]) {
    const dots = brush(wide);
    walk(path, (x, y) => {
      for (const [a, b] of dots) P.dot(Math.round(x + off) + a, Math.round(y + off) + b, c);
    });
  }
  walk(path, (x, y) => P.dot(Math.round(x - 0.6), Math.round(y - 0.6), light));
}

/** How long a dark mark is, how far from one to the next, and how many ms one takes to crawl a dot. */
const MARK = { long: 5, every: 18, dot: 4.5 };

/** Dark marks that run along a noodle while somebody pulls at the end of it. */
export function crawl(P, path, t) {
  let far = -(t / MARK.dot) % MARK.every;
  for (let i = 1; i < path.length; i += 1) {
    const [x, y] = path[i - 1];
    const [toX, toY] = path[i];
    const steps = Math.max(1, Math.round(Math.hypot(toX - x, toY - y)));
    for (let k = 0; k < steps; k += 1) {
      far += 1;
      if (((far % MARK.every) + MARK.every) % MARK.every < MARK.long) P.dot(Math.round(x + ((toX - x) * k) / steps), Math.round(y + ((toY - y) * k) / steps), STRAND[3]);
    }
  }
}

/** The margin at both sides of the page, as its style sheet has it, in CSS pixels. */
export const gutter = (page) => clamp(page.width * 0.05, 20, 72);

/** How far into its margin the noodle hangs: along the edge of a phone, and in the middle where there is room. */
export const inset = (page) => (gutter(page) < 30 ? 7 : gutter(page) / 2);

/** The page is as wide as this before it is given more margin. */
const WIDEST = 1440;

/** The column it hangs in at the left or the right side of the page, in dots from the window's edge. */
export function lane(page, right) {
  const from = inset(page) + Math.max(0, (page.width - WIDEST) / 2) * 0.5;
  return Math.round((right ? page.width - from : from) / page.dot);
}

/** How often it crosses the page: once between any two sections. */
export const TURNS = 7;

/** How long all of it is, in metres, at 96 pixels to the inch. */
export const metres = (page) => (((page.height + TURNS * (page.width - gutter(page))) / 96) * 0.0254).toFixed(1);

/** How stiff it is, how much of a swing is left after each step, and how many steps there are to a frame. */
const [STIFF, LEFT, STEPS] = [0.42, 0.986, 3];
/** How many points to either side of a finger go along with it. */
const REACH = 7;

/** A noodle that hangs from both of its ends: how far each of its points is from where it rests, and no further than `room` dots. */
export class Cord {
  constructor(points, room) {
    this.at = new Float32Array(points);
    this.speed = new Float32Array(points);
    this.room = room;
  }

  /** Somebody has brushed past one of its points. */
  pluck(point, push) {
    for (let j = -REACH; j <= REACH; j += 1) {
      const i = point + j;
      if (i > 0 && i < this.at.length - 1) this.speed[i] += push * 0.22 * (1 - Math.abs(j) / (REACH + 1));
    }
  }

  /** Moves on by one frame, and returns how far the furthest of its points is out. */
  swing() {
    const { at, speed, room } = this;
    let far = 0;
    for (let step = 0; step < STEPS; step += 1) {
      for (let i = 1; i < at.length - 1; i += 1) speed[i] = (speed[i] + (at[i - 1] + at[i + 1] - 2 * at[i]) * STIFF) * LEFT;
      for (let i = 1; i < at.length - 1; i += 1) {
        at[i] = clamp(at[i] + speed[i], -room, room);
        far = Math.max(far, Math.abs(at[i]));
      }
    }
    return far;
  }
}

/** How long it takes one guest to eat all of it. */
const SLURP = 1900;

/** The noodle itself: whole, on its way up, or eaten. */
export class Noodle {
  constructor(page) {
    this.page = page;
    this.going = false;
    this.eaten = false;
    /** When somebody last began to pull, and when all of it was gone. */
    this.pulledAt = -Infinity;
    this.eatenAt = -Infinity;
    this.listeners = [];
  }

  listen(listener) {
    this.listeners.push(listener);
  }

  tell() {
    for (const listener of this.listeners) listener();
  }

  slurp() {
    if (this.going) return;
    if (this.eaten) {
      this.eaten = false;
    } else if (this.page.stage.calm) {
      this.pulledAt = -Infinity;
      this.eatenAt = -Infinity;
      this.eaten = true;
    } else {
      this.pulledAt = performance.now();
      this.going = true;
      this.page.later('slurp', SLURP, () => {
        this.going = false;
        this.eaten = true;
        this.eatenAt = performance.now();
        this.tell();
      });
    }
    this.tell();
  }
}
