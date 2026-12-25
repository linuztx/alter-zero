// The fourth way across: a string is a string. See
// docs/distribution/website.md *The page*.
import { DOZE } from '../../mascots.js';
import { INK, shades } from '../../paints.js';
import { ease, ink, lerp, pickInk, rnd } from '../../pixels.js';
import { guest } from '../folk.js';
import { halo } from '../night.js';
import { strand } from '../noodle.js';
import { huh } from './huh.js';

const CURTAIN = shades('#7a1f3c', '#5e1733', '#43112a', '#2a0c1f');
const NOTES = [['.####', '.#..#', '.#..#', '##.##', '##.##'], ['..##', '..#.', '..#.', '###.', '##..']];

/** How long a beat is, on which of eight they play, and how long a note is in the air. */
const BEAT = 700;
const TUNE = [1, 1, 0, 1, 1, 1, 0, 0];
const RINGS = 1500;

export class Banjo {
  constructor() {
    /** How far the string is out, how fast it goes, and which beat was the last. */
    this.out = 0;
    this.speed = 0;
    this.beat = undefined;
    this.notes = [];
    /** On which side of the string the pointer was. */
    this.above = undefined;
  }

  alley(P, foot) {
    const { w: W, h: H } = P;
    for (let y = 0; y < H; y += 1) for (let x = 0; x < W; x += 1) P.dot(x, y, pickInk(CURTAIN, 1 + (y / H) * 1.6 + (x % 9 < 1 ? 1 : 0), x, y));
    const mid = Math.round(W / 2);
    halo(P, mid, 0, 96, ink('#ff9a6a'), 0.8, 0.5);
    P.rect(0, foot, W, H - foot, INK.M);
    P.rect(0, foot, W, 1, INK.b);
    // A loudspeaker on either side
    for (const x of [mid - 84, mid + 72]) {
      if (x < 2 || x > W - 14) continue;
      P.rect(x, foot - 16, 13, 16, INK.K);
      P.rect(x + 1, foot - 15, 11, 14, INK.x);
      P.disc(x + 6, foot - 6, 4, INK.K);
      P.disc(x + 6, foot - 6, 2, INK.D);
      P.disc(x + 6, foot - 12, 2, INK.K);
    }
  }

  pluck(t, mid, hard) {
    this.speed = 5 * hard;
    this.notes.push({ t, x: mid + (rnd(t, 1) - 0.5) * 60, art: NOTES[Math.floor(rnd(t, 2) * 2)] });
  }

  play(P, { t, still, foot, from, to, pointer, eaten }) {
    const mid = Math.round(P.w / 2);
    const [a, b, y] = [mid - 46, mid + 46, foot - 15];
    this.speed = (this.speed - this.out * 0.9) * 0.93;
    this.out += this.speed * 0.5;
    this.notes = this.notes.filter((note) => t - note.t < RINGS);
    if (!still && !eaten) {
      const beat = Math.floor(t / BEAT);
      if (beat !== this.beat && TUNE[beat % TUNE.length]) this.pluck(t, mid, 1);
      this.beat = beat;
      const above = pointer && pointer.y < y;
      if (pointer && this.above !== undefined && above !== this.above && Math.abs(pointer.x - mid) < 50) this.pluck(t, mid, 1.6);
      this.above = above;
    }

    for (const x of [a, b]) {
      P.rect(x - 2, y - 5, 5, foot - y + 5, INK.K);
      P.rect(x - 1, y - 4, 3, foot - y + 4, INK.b);
      P.disc(x, y - 6, 2, INK.K);
      P.dot(x, y - 6, INK.y);
    }
    // It goes from one side to the other, whichever they are
    const [first, second] = from < to ? [a, b] : [b, a];
    if (!eaten) {
      const path = [[from, 0]];
      for (let i = 1; i <= 8; i += 1) path.push([lerp(from, first, ease(i / 8)), lerp(0, y, i / 8)]);
      for (let i = 1; i <= 24; i += 1) path.push([lerp(first, second, i / 24), y + Math.sin((i / 24) * Math.PI) * this.out * Math.cos(t / 22) * 0.8]);
      for (let i = 1; i <= 8; i += 1) path.push([lerp(second, to, ease(i / 8)), lerp(y, P.h, (i / 8) ** 1.5)]);
      strand(P, path);
    }
    const nod = !eaten && Math.floor(t / 350) % 2 === 1;
    guest(P, 'twin', mid - 26, foot - 11 - nod, 1, nod ? DOZE.twin : undefined);
    guest(P, 'skiter', mid + 8, foot - 11 - !nod);
    if (eaten) {
      huh(P, mid - 20, foot - 30, t);
      return;
    }
    for (const note of this.notes) {
      const k = (t - note.t) / RINGS;
      P.art(note.art, { '#': note.art === NOTES[0] ? INK.H : INK.Y }, note.x + Math.sin(k * 7) * 3, y - 3 - k * 18);
    }
  }
}
