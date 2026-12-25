// Between two places: the underside of one piece of the Moon, a gap of black
// space, and one long leap over it that the scroll drives.
// See docs/distribution/website.md *The page*.
import { Layers, painting } from '../layers.js';
import { CREST, WALK } from '../mascots.js';
import { FONT, INK, codeWide, shades } from '../paints.js';
import { Pix, clamp, ink, pickInk, rnd } from '../pixels.js';
import { skyline, space } from './ground.js';
import { ODDITIES, Thief, cow, pizza } from './oddities.js';
import { wear } from './suits.js';

const ROCK = shades('#cfc6d2', '#a79eb4', '#857c98', '#645c7c', '#48415f', '#312b46', '#201c33');
const TRAIL = ink('#a99ccf');

/** How deep the ground is on the way across, in dots, for whoever goes east. */
const DEEP = [[0, 24], [0.12, 17], [0.3, 11], [0.46, 15], [0.62, 9], [0.8, 14], [0.92, 20], [1, 26]];

/** How many pixels of what comes next he leaps over as well, which `.hop` is taller for. */
const OVER = 56;

/** Where a scene of him, `W` by `H` dots of `s` pixels, has what floats in it, and its caption: the middle of that, half its width and its size in pixels. */
function place(name, W, H, s) {
  const { note, west } = ODDITIES[name];
  const size = W > 200 ? 14 : 12.5;
  const half = Math.ceil(codeWide(note, size) / 2 / s) + 2;
  const x = Math.round(W * (west ? 0.3 : 0.7));
  return { x, y: Math.round((H - 14) * 0.62) - (name === 'pizza' ? 4 : 0), size, half, mid: clamp(x, half + 4, W - half - 4) };
}

/** The strip as it is without anybody in it. Returns the box its caption goes in, wherever that floats to. */
export function sill(P, name, s) {
  const { w: W, h: H } = P;
  const { seed, west, foot: under } = ODDITIES[name];
  const { y, half, mid } = place(name, W, H + Math.ceil(OVER / s), s);
  const words = { x: mid - half, y: y + under, w: half * 2, h: 8 };
  space(P, 0, H, { seed: 30 + seed, flat: true, dense: 0.004, clear: [[mid - half - 3, y - 14, half * 2 + 6, 36]] });
  const points = DEEP.map(([k, deep]) => [west ? 1 - k : k, deep]).sort(([a], [b]) => a - b);
  const deep = skyline(W, points, 3.4, seed * 3 + 2);
  const depth = (x) => deep[clamp(Math.floor(x), 0, W - 1)];

  for (let x = 0; x < W; x += 1) {
    const foot = Math.round(deep[x]);
    for (let j = 0; j < foot; j += 1) {
      // Layers of rock, each with a light line along it
      const layer = j * 0.21 + Math.sin(x * 0.03 + seed * 2) * 0.9 + Math.sin(x * 0.09 + j * 0.06) * 0.3;
      const n = Math.floor(layer);
      let v = 0.9 + (j / 26) * 3.4 + rnd(n, seed) * 1.1 + (rnd(x >> 1, j) - 0.5) * 0.8;
      if (layer - n < 0.16) v += 1.3;
      if (j > foot - 4) v += 0.9;
      P.dot(x, j, j >= foot - 1 ? INK.K : pickInk(ROCK, v, x, j));
    }
  }
  // Pebbles in it, and some that have come out
  for (let i = 0; i < W / 16; i += 1) {
    const [x, r] = [rnd(i, seed + 3) * W, 1 + rnd(i, 5) * 2.4];
    const j = 3 + rnd(i, seed + 4) * (depth(x) - 6);
    if (j <= 3) continue;
    P.disc(x, j, r, ROCK[1]);
    P.disc(x + 0.6, j + 0.6, Math.max(0.5, r - 1), ROCK[3]);
  }
  for (let i = 0; i < W / 22; i += 1) {
    const x = Math.round(rnd(i, seed + 13) * W);
    const j = Math.round(depth(x) + 3 + rnd(i, 14) * 9);
    const r = 1 + Math.round(rnd(i, 15) * 2);
    if (Math.abs(x - mid) < half + 3 && j > y - 18) continue;
    P.rect(x - 1, j - 1, r + 2, r + 1, INK.K);
    P.rect(x, j - 1, r, r, ROCK[2]);
    P.dot(x, j - 1, ROCK[0]);
  }
  return words;
}

/** Where he is when he has done `k` of the way over a strip: from one side of the page to the other, or `west`. */
export function arc(k, { W, H, west, high = 28 }) {
  const x = -14 + k * (W + 28);
  return [west ? W - x : x, H - 3 - (1 - (2 * k - 1) ** 2) * (H - 3 - high)];
}

/** How many pixels of scrolling the leap takes, how far he goes in a second at the most, and where he hangs when nothing may move. */
const [SCROLL, HASTE, HANGS] = [760, 0.55, 0.4];

export class Leap {
  /** A strip has a picture of the ground in it, `.sill`, and one of him over that, `.hop`, which goes on over what comes next. */
  constructor(page, strip) {
    this.page = page;
    this.strip = strip;
    this.name = strip.dataset.odd;
    this.layers = new Layers(page, strip.querySelector('.hop'));
    /** How far he is, which way he last went, and when he last moved. */
    [this.along, this.way, this.moved, this.t] = [this.wanted, 1, 0, 0];
    this.thief = new Thief();
    painting(page, strip.querySelector('.sill canvas'), (W, H, s) => {
      const P = new Pix(W, H);
      sill(P, this.name, s);
      return P;
    }, Math.ceil);
    page.stage.play(this.layers.box, 20, (t, still) => this.draw(t, still), strip);
  }

  /** How far the scroll says he should be. */
  get wanted() {
    const { page, strip, layers } = this;
    return clamp((page.reading - page.topOf(strip) - layers.box.clientHeight * 0.4 + SCROLL / 2) / SCROLL, 0, 1);
  }

  draw(t, still) {
    const { s, h, W, H, sheets: [P] } = this.layers.begin();
    const { west = false } = ODDITIES[this.name];
    this.go(t, still);
    const size = { W, H, west, high: h > 220 ? 31 : 28 };
    const [x, y] = arc(this.along, size);
    // Dots where he has been
    for (let i = 0; i * 0.024 < this.along - 0.035; i += 1) {
      const [px, py] = arc(i * 0.024, size).map(Math.round);
      P.dot(px, py - 8, TRAIL);
    }
    const { x: ox, y: oy } = place(this.name, W, H, s);
    const float = oy + (still ? 0 : Math.round(Math.sin(t / 900) * 1.5));
    this.oddity(P, ox, float, { t, still, by: [x, y], roomy: W > 200 });
    if (this.along > 0.001 && this.along < 0.999) wear(P, 'crest', this.looks(t, still, west), x, y, 1);
    this.layers.show();
    this.caption(s, W, H, float);
  }

  go(t, still) {
    const passed = Math.min(80, t - this.t);
    this.t = t;
    if (still) {
      this.along = HANGS;
      return;
    }
    const step = clamp(this.wanted - this.along, (-HASTE * passed) / 1000, (HASTE * passed) / 1000);
    this.along += step;
    if (Math.abs(step) > 1e-4) [this.way, this.moved] = [Math.sign(step), t];
  }

  /** He walks backwards when the page is scrolled back up, and looks about when it isn't scrolled at all. */
  looks(t, still, west) {
    if (still) return CREST.arms;
    const ahead = west ? 'left' : 'right';
    if (this.way < 0) return WALK[ahead][Math.floor(t / 180) % 2 ? 1 : 3];
    const over = this.along > 0.3 && this.along < 0.7;
    if (t - this.moved > 700) return Math.floor(t / 400) % 8 === 0 ? CREST.asleep : CREST[ahead];
    return over ? CREST.arms : CREST[ahead];
  }

  oddity(P, x, y, { t, still, by, roomy }) {
    const [cx, cy] = by;
    if (this.name === 'ball') this.thief.move(P, x, y, { t, still, along: this.along, by, roomy });
    else if (this.name === 'cow') cow(P, x, y, { near: Math.hypot(cx - x, cy - 8 - y) < 26, right: cx > x });
    else pizza(P, x, y, still ? NaN : t);
  }

  /** Its caption hangs on it, so that it floats up and down with it. */
  caption(s, W, H, float) {
    const { note, foot } = ODDITIES[this.name];
    const { mid, half, size } = place(this.name, W, H, s);
    const [x, line] = [mid * s, (float + foot + 5) * s];
    this.layers.keep(0, [line, x], (g) => {
      g.font = `500 ${size}px ${FONT.code}`;
      g.textAlign = 'center';
      g.textBaseline = 'alphabetic';
      [g.lineWidth, g.lineJoin, g.strokeStyle, g.fillStyle] = [6, 'round', '#05050c', '#e6d9ff'];
      g.strokeText(note, x, line);
      g.fillText(note, x, line);
    }, { x: x - half * s, y: line - size * 1.6, w: half * s * 2, h: size * 2.4 });
  }
}
