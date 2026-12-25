// One of the rocks by the flag is not a rock. It has a look when nobody is near,
// and forgets itself when somebody jumps. See docs/distribution/website.md
// *The page*.
import { clamp } from '../pixels.js';

/** How often he has a look round, in ms, and from when to when he does. */
const [EVERY, OPENS, SHUTS] = [9000, 2200, 7200];

/** How far he comes out to watch a jump, how deep he goes when he is startled, and for how long, in ms. */
const [WATCHES, DIVES, HIDES] = [0.24, -0.22, 2600];

/** Out of the ground by this much he has two eyes, and not one. */
const TWO_EYES = 0.07;

export class Rock {
  constructor(t) {
    this.born = t;
    this.t = t;
    this.up = 0;
    this.startledAt = -Infinity;
    /** Where nothing moves, a click only shuts his eyes, or opens them again. */
    this.asleep = false;
    this.seen = { near: false, jumping: false };
  }

  get hides() { return this.t - this.startledAt < HIDES; }
  /** Whether he is watching somebody in the air. */
  get rapt() { return this.seen.jumping && !this.seen.near && !this.hides; }

  /** Time goes on to `t`. Somebody may be `near` him, or `jumping` where he can see it. */
  watch(t, seen) {
    const ms = clamp(t - this.t, 0, 120);
    this.t = t;
    this.seen = seen;
    let to = 0;
    if (this.hides) to = DIVES;
    else if (this.rapt) to = WATCHES;
    this.up += (to - this.up) * Math.min(1, ms / 170);
  }

  startle() {
    this.startledAt = this.t;
    this.asleep = !this.asleep;
  }

  /** The way to look at something that is `x` to his right and `y` below him. */
  towards({ x, y }) {
    const way = Math.atan2(y + 9 + this.up * 48, x + (this.up > 0.1 ? 0 : 5));
    return [Math.cos(way), Math.sin(way)];
  }

  /** What there is of him to see, while Crest is so far to his right and below him. */
  pose(crest) {
    const beat = (this.t - this.born) % EVERY;
    const awake = this.rapt || (beat > OPENS && beat < SHUTS);
    const out = this.up > TWO_EYES;
    let eyes = out ? 'open' : 'one';
    if (this.seen.near || this.hides || !awake) eyes = 'none';
    else if (Math.floor(this.t / 130) % 27 === 0) eyes = out ? 'shut' : 'blink';
    let look = [0.9, -0.3];
    if (this.rapt) look = this.towards(crest);
    else if (beat < 3600) look = [1, -0.3];
    else if (beat < 5200) look = [-1, -0.3];
    return { up: this.up, hue: clamp(this.up * 5.5, 0, 1), eyes, look };
  }

  stillPose(crest) {
    return { up: 0, hue: 0, eyes: this.asleep ? 'none' : 'one', look: this.towards(crest) };
  }
}
