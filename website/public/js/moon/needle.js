// The needle of the radio. It runs to wherever it is wanted, straight across
// everybody in between, unless a hand has it. See docs/distribution/website.md
// *The page*.
import { clamp } from '../pixels.js';

/** Stations it passes in a second: this many, or this share of the way that is left, whichever is more. */
const [SLOWEST, SHARE] = [7, 3.4];
/** The longest a frame may count for, in ms: it does not run while nobody sees it. */
const FRAME = 80;

export class Needle {
  constructor() {
    this.at = 0;
    this.held = false;
  }

  /** Moves it on towards station `to` at the time `t`, and says whether it has just got there. */
  run(to, t, still = false) {
    const dt = clamp(t - (this.t ?? t), 0, FRAME) / 1000;
    this.t = t;
    const left = to - this.at;
    if (!left) return false;
    const step = Math.max(SLOWEST, Math.abs(left) * SHARE) * dt;
    if (!still && step < Math.abs(left)) {
      this.at += Math.sign(left) * step;
      return false;
    }
    this.at = to;
    return true;
  }
}
