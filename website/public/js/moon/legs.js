// How everybody gets about where they weigh a sixth: a jump lasts three seconds,
// and a walk is a row of slow hops. See docs/distribution/website.md *The page*.
import { clamp, lerp } from '../pixels.js';

/** How long a jump lasts, in ms. */
export const AIR = 3000;

/** How high somebody is, `age` ms after a jump that takes him `high` up. */
export function height(age, high) {
  const k = age / AIR;
  return k > 0 && k < 1 ? 4 * k * (1 - k) * high : 0;
}

/** Until when in a jump he can still go head over heels, how often, and how long a quarter turn takes him. */
const [LATEST, MOST, QUARTER] = [2500, 3, 170];

export class Jump {
  constructor() {
    this.at = -Infinity;
    this.flips = 0;
    this.from = 0;
  }

  age(now) {
    return now - this.at;
  }

  /** Off he goes, or if he is up there already, he goes head over heels once more. Says which. */
  go(now) {
    const age = this.age(now);
    if (age >= LATEST) {
      this.at = now;
      this.flips = 0;
      return 'jumps';
    }
    if (!this.flips) this.from = age;
    this.flips = Math.min(MOST, this.flips + 1);
    return 'flips';
  }

  /** How many quarter turns he has made in the air. */
  turns(now) {
    const age = this.age(now);
    if (!this.flips || age >= AIR) return 0;
    return Math.floor(clamp((age - this.from) / QUARTER, 0, this.flips * 4));
  }
}

/** How long a hop of a walk lasts, in ms, and how far and how high it goes. */
const [HOP, FAR, UP] = [360, 15, 8];

export class Walk {
  constructor() {
    this.trip = undefined;
    this.prints = 0;
  }

  /** Where he is going, or went last. */
  get to() { return this.trip?.to; }
  get walks() { return Boolean(this.trip) && this.trip.landed < this.trip.hops; }
  /** How long it takes him all in all, in ms. */
  get lasts() { return this.trip.hops * HOP; }

  /** He sets off when it is `at`. */
  go(from, to, at) {
    const hops = Math.max(1, Math.round(Math.hypot(to.x - from.x, (to.y - from.y) * 1.5) / FAR));
    this.trip = { from, to, at, hops, landed: 0 };
  }

  stop() {
    this.trip = undefined;
  }

  /** Where he is, how far off the ground and which way he is going, or nothing when he is not on his way. */
  at(now) {
    if (!this.trip) return undefined;
    const { from, to, at, hops, landed } = this.trip;
    const k = Math.max(0, (now - at) / HOP);
    if (k >= hops) return undefined;
    return {
      x: lerp(from.x, to.x, k / hops),
      y: lerp(from.y, to.y, k / hops),
      hop: Math.sin((k % 1) * Math.PI) * UP,
      way: Math.sign(to.x - from.x) || 1,
      foot: landed % 2,
    };
  }

  /** Every place where he has come down since this was last asked, with the foot he did it on. */
  landed(now) {
    if (!this.trip) return [];
    const { trip } = this;
    const prints = [];
    while (trip.landed < Math.min(Math.floor((now - trip.at) / HOP), trip.hops)) {
      trip.landed += 1;
      const k = trip.landed / trip.hops;
      prints.push({
        x: Math.round(lerp(trip.from.x, trip.to.x, k)),
        y: Math.round(lerp(trip.from.y, trip.to.y, k)),
        way: trip.to.x < trip.from.x ? -1 : 1,
        foot: this.prints % 2,
      });
      this.prints += 1;
    }
    return prints;
  }
}

/** How long it takes one of the others to move over, how much later the next one goes, and how high they hop, twice. */
const [MOVES, NEXT, SKIPS] = [640, 130, 6];

/** Where the others stand, and how they get from one place to another. */
export class Posts {
  constructor(places) {
    this.from = places;
    this.to = places;
    this.when = -Infinity;
  }

  /** They are to be at `places`, and set off when it is `when`. */
  send(places, when, now) {
    this.from = this.to.map((_, i) => this.at(i, now));
    this.to = places;
    this.when = when;
  }

  at(i, now) {
    const [from, to] = [this.from[i], this.to[i]];
    const k = clamp((now - this.when - i * NEXT) / MOVES, 0, 1);
    const moves = k > 0 && k < 1 && (from.x !== to.x || from.y !== to.y);
    return {
      x: Math.round(lerp(from.x, to.x, k)),
      y: Math.round(lerp(from.y, to.y, k)),
      hop: moves ? Math.abs(Math.sin(k * Math.PI * 2)) * SKIPS : 0,
    };
  }
}
