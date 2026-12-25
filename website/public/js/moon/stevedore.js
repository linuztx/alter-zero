// The robot's rounds: a crate from the pile, up the ramp, through the hatch and
// back for the next. It has been going on for a while. See
// docs/distribution/website.md *The page*.
import { clamp, ease } from '../pixels.js';
import { SPILT } from './bay.js';

/** How long a round takes him, in ms. */
export const ROUND = 7400;

/** How long he looks at a crate he has dropped, and how long he waves. */
const [LOOKS, WAVES] = [2700, 1300];

/** On his way down again. */
const RETURNS = 4500;

/**
 * Where he is `ms` into a round: how far `up` the ramp, from 0 to 1, how far
 * `open` the door is and whether there is a `load` behind it, and his pose. He
 * comes down again from as far up as he got, `from`.
 */
export function shift(ms, from = 1) {
  const now = { up: 0, open: 0, load: false, pose: { face: 'up', look: [0, 0] } };
  const { pose } = now;
  if (ms < 900) {
    // He bends his knees and lifts it
    pose.look = [ms < 500 ? 1 : 0, 0];
    pose.arms = ms > 420 ? 'up' : undefined;
    pose.crate = ms > 520;
    pose.up = ms > 420 && ms < 640 ? 1 : 0;
  } else if (ms < 3500) {
    now.up = ease((ms - 900) / 2600);
    now.open = clamp((ms - 2700) / 500, 0, 1);
    Object.assign(pose, { arms: 'up', crate: true, look: [-1, 0] });
  } else if (ms < RETURNS) {
    now.up = 1;
    now.open = 1 - clamp((ms - 3700) / 420, 0, 1);
    now.load = true;
    if (ms < 4300) Object.assign(pose, { arms: 'up', look: [0, -1] });
    if (ms > 4250) pose.face = 'glad';
  } else if (ms < 6300) {
    now.up = (1 - ease((ms - RETURNS) / 1800)) * from;
    pose.look = [1, 0];
  } else {
    // And he takes a breath
    pose.face = ms > 6700 && ms < 6900 ? 'nap' : 'up';
    pose.look = [ms < 6700 ? 1 : 0, 0];
    pose.up = ms > 6900 ? -1 : 0;
  }
  return now;
}

/** What he looks like `ms` after he dropped one. */
const sorry = (ms) => (ms < 1500 ? { face: 'oh', arms: 'out', look: [-1, ms > 600 ? 1 : 0] } : { face: 'sad', look: [-1, 1], up: -1 });

export class Stevedore {
  constructor() {
    this.at = 1500;
    this.from = 1;
    this.t = undefined;
    this.wavedAt = -Infinity;
    /** The crate on the ground: when he let go of it, and how far up the ramp he was. */
    this.dropped = undefined;
    this.take(shift(this.at));
  }

  take({ up, open, load, pose }) {
    Object.assign(this, { up, open, load, pose });
  }

  /** How long ago he dropped one, in ms. */
  since(t) {
    return this.dropped ? t - this.dropped.at : Infinity;
  }

  /** He works on until `t`, unless there is something to look at. */
  work(t, { gawks = false } = {}) {
    const ms = clamp(t - (this.t ?? t), 0, 120);
    this.t = t;
    const since = this.since(t);
    if (this.dropped && since > SPILT) this.dropped = undefined;
    else if (this.dropped && !this.dropped.over && since > LOOKS) {
      this.dropped.over = true;
      this.at = RETURNS;
      this.from = this.dropped.up;
    }
    if (since < LOOKS) {
      this.take({ up: this.dropped.up, open: 0, load: false, pose: sorry(since) });
      return;
    }
    const waves = t - this.wavedAt < WAVES;
    if (!gawks && !waves) {
      if (this.at + ms >= ROUND) this.from = 1;
      this.at = (this.at + ms) % ROUND;
    }
    this.take(shift(this.at, this.from));
    if (gawks) Object.assign(this.pose, { face: 'oh', look: [-1, -1] });
    else if (waves) {
      this.pose.face = 'glad';
      if (!this.pose.crate) Object.assign(this.pose, { arms: 'out', up: Math.floor(t / 160) % 2 });
    }
  }

  /** Where nothing moves he is half way up, looking at the visitor's side of things. */
  rest() {
    this.take(shift(2100));
    if (this.dropped) this.take({ up: this.up, open: 0, load: false, pose: sorry(LOOKS) });
  }

  /** Somebody pokes him. With his hands full he drops what is in them; otherwise he waves. Says which. */
  poke(t) {
    if (this.dropped) return 'busy';
    if (!this.pose.crate) {
      this.wavedAt = t;
      return 'waves';
    }
    this.dropped = { at: t, up: this.up };
    return 'drops';
  }
}
