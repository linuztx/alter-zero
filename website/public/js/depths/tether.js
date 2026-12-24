// How much line: Crest out of the bell in a glass helmet, as far down as the
// permission mode lets him go. See docs/distribution/website.md *The page*.
import { bubbles, speech, strand, voice } from '../dressing.js';
import { CREST } from '../mascots.js';
import { dial, lay } from '../page.js';
import { INK, RAMP, TINT } from '../paints.js';
import { clamp, ink, pickInk } from '../pixels.js';

/** What he says in each mode, one line after another. */
export const SAYS = {
  manual: ['May I edit app.rs?', 'May I run the tests?', 'May I ask GitHub?'],
  edit: ['Edited app.rs.', 'May I run the tests?', 'Edited main.rs.'],
  auto: ['Edited app.rs.', 'Looked at the log.', 'Reviewer, is this OK?', 'It is. Running it.'],
  master: ['Edited app.rs.', 'Ran the tests.', 'Deployed. Nobody asked.', 'Wheee.'],
};
const MODES = Object.keys(SAYS);

/** CSS pixels to a dot, whatever the window. */
const U = 4;
/** Milliseconds to a line, and to a letter of it. */
const LINE = 2600;
const LETTER = 38;
/** Where the line comes off the drum, in dots. */
const DRUM = 19;

export class Tether {
  constructor(dive, section) {
    this.dive = dive;
    this.canvas = section.querySelector('.diver');
    this.modes = section.querySelectorAll('[data-mode]');
    /** How far down he is, in dots, and how fast that changes. */
    this.y = undefined;
    this.speed = 0;
    this.press = dial(section, 'mode', (mode) => this.pick(mode));
    this.pick('auto');
    dive.stage.play(this.canvas, 20, (t, still) => this.draw(t, still));
  }

  pick(mode) {
    this.mode = mode;
    this.since = performance.now();
    this.press(mode);
    this.dive.stage.changed();
  }

  /** How far down the line for mode `i` lets him, in dots: beside its button, unless those are under the picture. */
  reach(i) {
    return (this.dive.dot < 4 ? 74 + i * 52 : this.modes[i].offsetTop + 56) / U;
  }

  draw(t, still) {
    const { dive, canvas, mode } = this;
    const { g, w, W, P } = dive.paper(canvas, U);
    const age = performance.now() - this.since;
    const free = mode === 'master';
    const small = dive.dot < 4;
    const cx = Math.round(small ? W * 0.34 : 42);
    this.sink(this.reach(MODES.indexOf(mode)), still);
    // Cut loose, he drifts off to one side
    const adrift = !free ? 0 : still ? 1 : Math.min(1, age / 1600);
    const waft = (ms, dots) => (still ? 0 : Math.sin(t / ms) * dots);
    const x = Math.round(cx + waft(1400, 3) + adrift * (12 + waft(1900, 12)));
    const y = Math.round(this.y + waft(900, 2) + adrift * waft(1300, 5));

    const [first, last] = [this.reach(0), this.reach(MODES.length - 1)];
    winch(P, cx, 7 - Math.round((clamp(this.y, first, last) - first) / Math.max(1, last - first) * 4));
    if (free) cutLine(P, cx, last - 46, t);
    else line(P, cx, x, y - 11, t);
    if (!small) this.marks(P);
    helmet(P, x, y, !free);
    const beat = still ? 0 : Math.floor(age / LINE);
    const text = SAYS[mode][beat % SAYS[mode].length];
    P.mascot(face(text, free, beat, t, still), x - 9, y - 6, 1, TINT.crest);
    lay(g, P, U);

    const said = still ? text : text.slice(0, Math.floor((age % LINE) / LETTER));
    if (said) speak(g, text, said, x * U, (y + 17) * U, w);
    bubbles(g, 5, t, still, 2600, (k, i) => [(x + 17) * U + Math.sin(k * 8 + i) * 8, (y - 6) * U - k * 130]);
  }

  sink(goal, still) {
    if (this.y === undefined || still) {
      this.y = goal;
      this.speed = 0;
    }
    this.speed = (this.speed + (goal - this.y) * 0.02) * 0.88;
    this.y += this.speed;
  }

  /** A dotted line to each mode, the chosen one lit. */
  marks(P) {
    MODES.forEach((mode, i) => {
      const y = Math.round(this.reach(i));
      for (let x = 72; x < 95; x += 4) P.rect(x, y, 2, 1, mode === this.mode ? INK.Y : INK.M);
    });
  }
}

/** The drum the line is wound on, `turns` of it thick. */
function winch(P, cx, turns) {
  const { steel } = RAMP;
  P.rect(cx - 15, 0, 31, 3, INK.K);
  P.rect(cx - 14, 0, 29, 2, steel[2]);
  P.rect(cx - 13, 3, 3, 14, steel[3]);
  P.rect(cx + 11, 3, 3, 14, steel[3]);
  for (let j = -8; j <= 8; j += 1) {
    const round = Math.abs(j);
    for (let i = -9; i <= 9; i += 1) {
      if (Math.abs(i) > 7) P.dot(cx + i, 11 + j, pickInk(steel, 1 + round * 0.3, i + 40, j + 40));
      else if (round < turns) P.dot(cx + i, 11 + j, (i + j) & 1 ? ROPE[0] : ROPE[1]);
      else if (round < 4) P.dot(cx + i, 11 + j, steel[4]);
    }
  }
}

const ROPE = ['#d8f3e6', '#7fb7ae'].map(ink);

/** The line from the drum at `cx` to the clip on his helmet, with some slack in it. */
function line(P, cx, x, end, t) {
  for (let y = DRUM; y < end; y += 1) {
    const u = (y - DRUM) / Math.max(1, end - DRUM);
    strand(P, Math.round(cx + (x - cx) * u * u + Math.sin(u * 5 + t / 800) * 1.6 * Math.sin(u * Math.PI)), y);
  }
}

/** What is left of it when there is nobody on the end, frayed where it was cut. */
function cutLine(P, cx, end, t) {
  for (let y = DRUM; y < end; y += 1) {
    const u = (y - DRUM) / Math.max(1, end - DRUM);
    const x = Math.round(cx + Math.sin(u * 5 + t / 800) * 2.5 * u);
    strand(P, x, y);
    if (y > end - 5) {
      P.dot(x - 1, y, ROPE[1]);
      P.dot(x + 1 + (y & 1), y, ROPE[0]);
    }
  }
}

const INSIDE = ['#073745', '#0a4452'].map(ink);
const RIM = ink('#5fb8c4');

/** A glass bowl big enough for his crown, with a brass clip for the line when there is one. */
function helmet(P, x, y, clip) {
  for (let j = -11; j <= 11; j += 1) {
    const half = Math.round(14 * Math.sqrt(1 - (j / 11.6) ** 2));
    P.rect(x - half, y + j, half * 2 + 1, 1, INSIDE[j > 4 ? 1 : 0]);
  }
  for (let i = 0; i < 90; i += 1) {
    const a = (i / 90) * 2 * Math.PI;
    P.dot(Math.round(x + Math.cos(a) * 15), Math.round(y + Math.sin(a) * 12), Math.sin(a * 2 + 1) > 0.1 ? INK.G : RIM);
  }
  P.rect(x - 11, y - 7, 3, 1, INK.G);
  P.rect(x - 12, y - 6, 1, 3, INK.G);
  if (!clip) return;
  P.rect(x - 3, y - 15, 7, 3, INK.Y);
  P.rect(x - 3, y - 13, 7, 1, INK.y);
}

/** He looks up at whoever he is asking. */
function face(text, free, beat, t, still) {
  if (still) return CREST.rest;
  if (free) return beat % 2 ? CREST.arms : CREST.flare;
  if (t % 3700 < 170) return CREST.shut;
  return text.includes('?') ? CREST.right : CREST.rest;
}

/** As much of the line as he has `said`, under him at `x`, on a plate with a tail up to his helmet. */
function speak(g, text, said, x, y, w) {
  const wide = voice(g, text, 25);
  const left = clamp(x - 20, 4, w - wide - 4);
  speech(g, said, left, y, wide, 36);
  g.fillStyle = '#f3fff9';
  g.fillRect(x, y - 12, 8, 12);
  g.fillRect(x - 4, y - 8, 4, 8);
}
