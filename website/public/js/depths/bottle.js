// While you sleep: throw in a bottle and it comes back with another answer in
// it. See docs/distribution/website.md *The page*.
import { bubbles } from '../dressing.js';
import { lay } from '../page.js';
import { INK, RAMP } from '../paints.js';
import { ease, grain, ink, pickInk, rnd } from '../pixels.js';

/** Milliseconds from the throw until one letter takes the place of another, and until the next bottle. */
export const SWAP = 2300;
const TRIP = 4200;

/**
 * What a throw looks like `age` milliseconds later: how far the paper is `open`
 * and the bottle `down`, whether a letter is in it, and whether a cork is.
 */
export function voyage(age) {
  let open = 1;
  if (age < 2900) open = Math.max(0, 1 - age / 700);
  else if (age < 3800) open = (age - 2900) / 900;
  let down = 0;
  if (age < 1500) down = (age / 1500) ** 1.8;
  else if (age < SWAP) down = 1;
  else if (age < 3000) down = (1 - (age - SWAP) / 700) ** 2;
  return { open, down, full: age > 1500 && age < 3000, corked: (age > 700 && age < 2950) || open < 1 };
}

export class Bottle {
  constructor(dive, section) {
    this.dive = dive;
    this.canvas = section.querySelector('.bottle');
    this.letter = section.querySelector('.letter');
    this.notes = section.querySelectorAll('.note');
    /** Which of them is up here, and when somebody last asked for another. */
    this.up = 0;
    this.thrown = -Infinity;
    section.querySelector('.throw').addEventListener('click', () => this.throw());
    dive.stage.play(this.canvas, 24, (t, still) => this.draw(t, still));
  }

  throw() {
    const { dive } = this;
    if (dive.stage.calm) {
      this.next();
      return;
    }
    if (performance.now() - this.thrown < TRIP) return;
    this.thrown = performance.now();
    dive.later('letter', SWAP, () => this.next());
  }

  next() {
    this.up = (this.up + 1) % this.notes.length;
    this.notes.forEach((note, i) => { note.hidden = i !== this.up; });
    this.dive.stage.changed();
  }

  draw(t, still) {
    const { dive, canvas, letter } = this;
    const { g, s, H, P } = dive.paper(canvas);
    const age = still ? Infinity : performance.now() - this.thrown;
    const { open, down, full, corked } = voyage(age);

    const [left, top] = [Math.round(letter.offsetLeft / s), Math.round(letter.offsetTop / s)];
    const [wide, high] = [Math.round(letter.clientWidth / s), Math.round(letter.clientHeight / s)];
    const shown = Math.round(10 + (high - 10) * ease(open));
    letter.style.clipPath = open < 1 ? `inset(0 0 ${Math.max(0, (high - shown + 3) * s)}px 0)` : '';
    letter.style.opacity = open > 0 ? 1 : 0;
    if (open > 0) paper(P, left, top, wide, shown);

    const x = Math.max(13, Math.round(left * 0.42));
    const y = Math.round(H * (0.5 + down * 0.75) + (still ? 0 : Math.sin(t / 800) * 1.6));
    glass(P, x, y);
    if (corked) {
      P.rect(x - 3, y - 31, 7, 6, INK.l);
      P.rect(x - 3, y - 31, 7, 1, INK.L);
    }
    if (full) roll(P, x, y);
    lay(g, P, s);
    // It goes down in a hurry
    const [n, ms, sway] = age < 3000 ? [12, 900, 34] : [4, 3200, 12];
    bubbles(g, n, t, still, ms, (k, i) => [x * s + Math.sin(i * 5 + k * 6) * sway - 4, (y - 30) * s - k * 150]);
  }
}

const UNDER_IT = ink('#c9a871');

/** A sheet of old paper with ragged sides, rolled up a little at both ends. */
function paper(P, left, top, w, h) {
  const { paper: inks } = RAMP;
  for (let y = 2; y < h; y += 1) {
    for (let x = 0; x < w; x += 1) {
      const edge = Math.min(x, w - 1 - x) - rnd(y >> 1, x < 9 ? 1 : 2) * 1.6;
      if (edge < 0) continue;
      const curl = (y < 9 ? (9 - y) * 0.13 : 0) + (h - y < 8 ? (8 - h + y) * 0.15 : 0);
      P.dot(left + x, top + y, edge < 1 ? inks[3] : pickInk(inks, 1 + curl + rnd(x >> 2, y >> 2) * 0.22, x, y));
    }
  }
  for (const [y, shadow] of [[top - 2, 7], [top + h - 4, -1]]) {
    for (let j = 0; j < 7; j += 1) {
      for (let x = -2; x < w + 2; x += 1) {
        const rim = x < 0 || x > w || j === 0 || j === 6;
        const shade = 0.2 + j * 0.55 + (x < 3 || x > w - 4 ? 1 : 0);
        P.dot(left + x, y + j, rim ? inks[4] : pickInk(inks, shade, x + 9, j));
      }
    }
    P.rect(left, y + shadow, w, 1, UNDER_IT);
  }
}

function glass(P, cx, cy) {
  const { bottle } = RAMP;
  for (let y = -26; y < 24; y += 1) {
    const half = y < -14 ? 4 : y < -5 ? 4 + Math.round(Math.sin(((y + 14) / 9) * (Math.PI / 2)) * 6) : 10;
    for (let x = -half; x <= half; x += 1) {
      const u = (x + half) / (2 * half);
      let c = INK.g;
      // You can see through it, most of the way
      if (grain(cx + x, y + 40) > 0.42 || y > 19) c = pickInk(bottle, 1.4 + u * 2 + (y > 14 ? 0.6 : 0), x + 20, y + 40);
      if (u > 0.16 && u < 0.3) [c] = bottle;
      if (Math.abs(x) === half || y === 23 || y === -26) c = INK.K;
      P.dot(cx + x, cy + y, c);
    }
  }
  P.rect(cx - 5, cy - 25, 11, 3, INK.K);
  P.rect(cx - 4, cy - 24, 9, 1, bottle[1]);
}

/** The letter inside, with a ribbon round it. */
function roll(P, x, y) {
  P.rect(x - 4, y - 6, 9, 24, RAMP.paper[1]);
  P.rect(x + 2, y - 6, 3, 24, RAMP.paper[3]);
  P.rect(x - 4, y + 4, 9, 2, INK.e);
}
