// One tall painting behind the whole page: sunset at the gate, midnight at the
// bottom, a plank floor between one stall and the next, and the slide down the
// side. Where there are no stalls the fair has closed, and it is only night.
// See docs/distribution/website.md *The page*.
import { kept } from '../page.js';
import { INK, RAMP, SKY } from '../paints.js';
import { Pix, clamp, grain, ink, mixInk, pickInk, rnd } from '../pixels.js';
import { tower } from './slide.js';

/** What the stars keep clear of, so that nothing twinkles behind the words. */
const WORDS = 'h1, h2, p, table, code, button, figure, .links, canvas[role=img]';

export class Sky {
  constructor(fair, canvas) {
    this.fair = fair;
    this.canvas = canvas;
    this.painted = kept();
    fair.stage.play(canvas, 0, () => this.draw());
  }

  draw() {
    const { fair, canvas } = this;
    const { clientWidth: w, clientHeight: h } = canvas;
    const floors = [...fair.root.querySelectorAll('section, footer')].map((floor) => fair.topOf(floor));
    this.painted([w, h, ...floors], () => {
      const s = fair.dot;
      const P = new Pix(Math.ceil(w / s), Math.ceil(h / s));
      if (floors.length) this.open(P, s, w, h, floors);
      else this.closed(P, s, h);
      canvas.width = P.w;
      canvas.height = P.h;
      canvas.getContext('2d').drawImage(P.canvas(), 0, 0);
    });
  }

  open(P, s, w, h, floors) {
    const [gate] = floors;
    // How far down the page each shade of the sky has been reached
    shade(P, s, [
      [0, 0.2], [gate * 0.3, 1.1], [gate * 0.62, 2.6], [gate, 4.3], [gate + 500, 6], [gate + 1500, 7.7],
      [h * 0.62, 9.4], [h * 0.86, 11], [h, 11.7],
    ]);
    this.stars(P, s, (y) => (y - gate * 0.8) / (h * 0.5) + 0.1);
    clouds(P, w);
    grass(P, Math.round((h - 122) / s));
    floors.forEach((top, i) => deck(P, Math.round(top / s), i));
    if (this.fair.mast) tower(P, this.fair.mast);
  }

  closed(P, s, h) {
    shade(P, s, [[0, 9.4], [h, 11.7]]);
    this.stars(P, s, () => 1);
  }

  /** They come out as it gets dark: `out` is the share of them to be seen so many pixels down the page. */
  stars(P, s, out) {
    const { fair } = this;
    const words = [...fair.root.querySelectorAll(WORDS)].map((element) => {
      const x = fair.leftOf(element);
      const y = fair.topOf(element);
      return [x / s - 5, y / s - 5, (x + element.offsetWidth) / s + 5, (y + element.offsetHeight) / s + 5];
    });
    const hues = [ink('#c98fd0'), ink('#e8c5e6'), INK.W];
    for (let i = 0; i < (P.w * P.h) / 620; i += 1) {
      const x = (rnd(i, 1) * P.w) | 0;
      const y = (rnd(i, 2) * P.h) | 0;
      if (words.some(([x0, y0, x1, y1]) => x > x0 && x < x1 && y > y0 && y < y1)) continue;
      if (rnd(i, 3) > out(y * s)) continue;
      const c = hues[(rnd(i, 4) * 3) | 0];
      P.dot(x, y, c);
      if (rnd(i, 5) > 0.86) {
        P.rect(x - 1, y, 3, 1, c);
        P.rect(x, y - 1, 1, 3, c);
      }
    }
  }
}

/** Shades the sky from one of `stops` to the next, each a place down the page and how dark it is by then. */
function shade(P, s, stops) {
  for (let y = 0, i = 0; y < P.h; y += 1) {
    while (i < stops.length - 2 && y * s > stops[i + 1][0]) i += 1;
    const [[from, a], [to, b]] = [stops[i], stops[i + 1]];
    const dark = a + (b - a) * clamp((y * s - from) / (to - from), 0, 1);
    for (let x = 0; x < P.w; x += 1) P.d[y * P.w + x] = pickInk(SKY, dark, x, y);
  }
}

const CLOUD = ['#ffe3a8', '#ffcf8e', '#ffb08a'].map(ink);

/** Clouds, still lit from below. */
function clouds(P, w) {
  const puff = (x, y, n, seed) => {
    for (let i = 0; i < n; i += 1) {
      const wide = (10 + rnd(i, seed) * 16) | 0;
      const top = y - ((rnd(i, seed + 1) * 5) | 0);
      for (let j = 0; j < 7; j += 1) {
        const inset = j === 0 ? 2 : 0;
        for (let k = inset; k < wide - inset; k += 1) {
          const at = x + i * 9 + k;
          P.dot(at, top + j, pickInk(CLOUD, j / 3, at, j));
        }
      }
    }
  };
  if (w > 760) {
    puff(P.w * 0.5, 26, 4, 3);
    puff(P.w * 0.02, 21, 3, 8);
    puff(P.w * 0.77, 40, 3, 5);
  } else {
    puff(P.w * 0.55, 30, 3, 3);
  }
}

const TIP = ink('#3fae6b');
const GRASS = ['#2b8a5a', '#1d6a52', '#154a48', '#10303a'].map(ink);

function grass(P, ground) {
  for (let y = ground - 6; y < P.h; y += 1) {
    for (let x = 0; x < P.w; x += 1) {
      const edge = ground + Math.round(Math.sin(x * 0.07) * 1.4 + Math.sin(x * 0.19) * 0.8);
      const blade = (rnd(x, 9) * 4) | 0;
      if (y < edge - blade) continue;
      P.dot(x, y, y < edge ? TIP : pickInk(GRASS, (y - edge) / 8 + rnd(x >> 2, y) * 0.5, x, y));
    }
  }
}

const PLANK = ink('#f0bd7c');
/** Dots from one post to the next along a string of flags or lamps. */
const SPAN = 58;

/** A floor of the fair: planks, with flags strung up under one and lamps under the next. */
function deck(P, y, i) {
  for (let x = 0; x < P.w; x += 1) {
    const tone = 0.4 + rnd((x / 15) | 0, i) * 1.3;
    P.dot(x, y, INK.K);
    P.dot(x, y + 1, PLANK);
    for (let j = 2; j < 6; j += 1) {
      P.dot(x, y + j, x % 15 === 0 ? INK.n : pickInk(RAMP.wood, tone + (j - 2) * 0.22, x, y + j));
    }
    P.dot(x, y + 6, INK.K);
    for (let j = 7; j < 10; j += 1) if (grain(x, y + j) > (j - 6) / 4) P.dot(x, y + j, INK.K);
    if (x % 15 === 3) P.dot(x, y + 3, INK.K);
  }
  for (let a = 0; a <= Math.ceil(P.w / SPAN); a += 1) {
    for (let u = 0; u < SPAN; u += 1) {
      const k = u / SPAN;
      const x = a * SPAN - 20 + u;
      const line = y + 7 + Math.round(4 * k * (1 - k) * 7);
      P.dot(x, line, INK.K);
      if (i % 2 === 0 && u % 8 === 4) flag(P, x, line + 1, a * 7 + (u >> 3));
      if (i % 2 === 1 && u % 9 === 4) lamp(P, x, line, a + ((u / 9) | 0));
    }
  }
}

const FLAGS = [['R', 'r'], ['W', 'w'], ['T', 't'], ['Y', 'y'], ['P', 'p'], ['B', 'D']];

function flag(P, x, y, n) {
  const [light, shade] = FLAGS[n % 6];
  for (let j = 0; j < 7; j += 1) {
    const half = 3 - (j >> 1);
    for (let d = -half; d <= half; d += 1) P.dot(x + d, y + j, INK[d > 0 ? shade : light]);
  }
}

const LAMPS = [INK.Y, INK.P, INK.T, INK.y];

function lamp(P, x, y, n) {
  const hue = LAMPS[n % 4];
  for (let j = -5; j <= 6; j += 1) {
    for (let d = -5; d <= 5; d += 1) {
      const away = Math.hypot(d, j - 1);
      if (away >= 5 || (1 - away / 5) * 0.5 <= grain(x + d, y + j)) continue;
      const behind = P.d[clamp(y + 2 + j, 0, P.h - 1) * P.w + clamp(x + d, 0, P.w - 1)];
      P.dot(x + d, y + 2 + j, mixInk(hue, behind, 0.55));
    }
  }
  P.dot(x, y + 1, INK.K);
  P.rect(x - 1, y + 2, 3, 3, hue);
  P.dot(x, y + 5, hue);
  P.dot(x, y + 3, INK.W);
}
