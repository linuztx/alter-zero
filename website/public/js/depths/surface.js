// The surface: the sky, the boat and the swell, and the light that comes down
// through it. See docs/distribution/website.md *The page*.
import { swell } from '../dressing.js';
import { CAST } from '../mascots.js';
import { kept, lay } from '../page.js';
import { INK, SEA, SKY } from '../paints.js';
import { Pix, grain, ink, pickInk, rnd } from '../pixels.js';
import { within } from '../stage.js';
import { Shoal } from './shoal.js';

export class Surface {
  constructor(dive, hero) {
    this.dive = dive;
    this.sea = hero.querySelector('.sea');
    this.foam = hero.querySelector('.foam');
    this.shoal = new Shoal();
    this.flat = kept();
    dive.stage.play(this.sea, 18, (t, still) => this.drawSea(t, still));
    // Over the headline, so that the letters stand in the water
    dive.stage.play(this.foam, 18, (t) => this.drawFoam(t));
  }

  drawSea(t, still) {
    const { dive, sea } = this;
    const { g, s, W, H, P } = dive.paper(sea);
    const { narrow, mooring, shade } = dive;
    const line = Math.round(dive.waterline / s);
    P.copy(this.flat([W, H, line, dive.height], () => calmSea(W, H, line, (y) => shade(y * s))));
    shafts(P, line, (y) => shade(y * s), narrow, t);
    waves(P, line, t);
    cloud(P, W * 0.27, line * 0.4);
    if (!narrow) cloud(P, W * 0.9, line * 0.62);
    gulls(P, line, t, still);
    if (narrow) {
      buoy(P, Math.round(W * 0.86), line + Math.round(still ? 0 : Math.sin(t / 800) * 1.3));
    } else {
      const hop = !still && dive.cheering ? Math.abs(Math.sin(t / 130)) * 4 : 0;
      const y = line + Math.round(still ? 0 : Math.sin(t / 900) * 1.2);
      // From the bell on, the rope is in the bell's own picture
      const end = ((dive.depth ?? mooring.y) - 130) / s;
      boat(P, Math.round(mooring.x / s), y, line, end, hop, t, still);
    }
    lay(g, P, s);
    const [rx, ry] = narrow ? [112, 146] : [158, 212];
    this.shoal.draw(g, mooring.x, mooring.y, rx, ry, t, still ? [-9999, -9999] : within(sea, dive.pointer));
  }

  drawFoam(t) {
    const { dive, foam } = this;
    const { g, h, s, W, P } = dive.paper(foam);
    const line = Math.round(dive.waterline / s);
    // Its dots lie on the sea's
    foam.style.top = `${line * s - h / 2}px`;
    for (let x = 0; x < W; x += 1) {
      const y = h / 2 / s + Math.round(swell(x, t));
      const thick = rnd(x >> 1, Math.floor(t / 420));
      P.dot(x, y, INK.W);
      if (thick > 0.25) P.dot(x, y + 1, FROTH[0]);
      if (thick > 0.62) P.dot(x, y + 2, FROTH[1]);
    }
    lay(g, P, s);
  }
}

const FROTH = ['#c4f7e8', '#7fdccd'].map(ink);

/** What never moves: the sky, down to `line`, and the water under it. */
function calmSea(W, H, line, shade) {
  const P = new Pix(W, H);
  for (let y = 0; y < H; y += 1) {
    const [ramp, v] = y < line + 4 ? [SKY, (y / line) * 5.2] : [SEA, shade(y)];
    for (let x = 0; x < W; x += 1) P.dot(x, y, pickInk(ramp, v, x, y));
  }
  return P;
}

/** Shafts of light, leaning; on a wide page they keep off the words. */
function shafts(P, line, shade, narrow, t) {
  const rays = Array.from({ length: P.w + P.h }, (_, i) =>
    Math.max(0, Math.sin(i * 0.075 + t / 4100) * Math.sin(i * 0.031 - t / 6300) + 0.12));
  for (let y = line + 3; y < P.h; y += 1) {
    const dark = shade(y);
    const fading = 1 - (y - line) / (P.h - line);
    for (let x = narrow ? 0 : (P.w * 0.3) | 0; x < P.w; x += 1) {
      const aside = narrow ? 0.34 : Math.min(1, (x / P.w - 0.3) * 2.4);
      const light = rays[(x + (y - line) * 0.5) | 0] * fading * aside * 2.1;
      if (light > 0.06) P.dot(x, y, pickInk(SEA, Math.max(0.6, dark - light), x, y));
    }
  }
}

function waves(P, line, t) {
  for (let x = 0; x < P.w; x += 1) {
    const top = line + Math.round(swell(x, t));
    for (let y = line - 4; y < top; y += 1) P.dot(x, y, pickInk(SKY, 4.6, x, y));
    for (let y = top; y < line + 5; y += 1) P.dot(x, y, SEA[y < top + 2 ? 0 : 1]);
  }
}

const CLOUD = ink('#fffdf1');
const CLOUD_SHADE = ink('#ffe3a1');

function cloud(P, x, y) {
  for (const [i, j, w, h] of [[0, 0, 9, 4], [6, -3, 12, 7], [15, -5, 11, 9], [24, -2, 10, 6], [32, 1, 7, 3]]) {
    P.rect(x + i, y + j, w, h, CLOUD);
  }
  P.rect(x + 2, y + 4, 35, 1, CLOUD_SHADE);
}

const WINGS_UP = ['N...N', '.N.N.', '..N..'];
const GLIDING = ['.....', 'NN.NN', '..N..'];

function gulls(P, line, t, still) {
  for (let i = 0; i < 4; i += 1) {
    const x = P.w * (0.485 + i * 0.028) + (still ? 0 : Math.sin(t / 5200 + i) * 12);
    const y = line * (0.3 + rnd(i, 3) * 0.2) + (still ? 0 : Math.sin(t / 1900 + i * 2) * 3);
    P.art(!still && Math.sin(t / 260 + i * 1.7) > 0 ? WINGS_UP : GLIDING, INK, x | 0, y | 0);
  }
}

/** The flag, a zero on it, blowing one way and the other. */
const FLAG = [
  ['.WWWWWWWWW', 'WWWWRRRWWW', 'WWWWRWRWWW', 'WWWWRWRWW.', 'WWWWRRRWW.', 'WWWWWWWWW.'],
  ['WWWWWWWWW.', 'WWWRRRWWWW', 'WWWRWRWWWW', 'WWWRWRWWWW', 'WWWRRRWWW.', '.WWWWWWWW.'],
];
const PENNANT = ['WWWWWWW.', 'WWRRRWWW', 'WWRWRWWW', 'WWRWRWW.', 'WWRRRWWW', 'WWWWWWW.'];

/** In a narrow window there is no room for a boat. */
function buoy(P, x, y) {
  P.rect(x - 1, y - 34, 2, 14, INK.N);
  P.art(PENNANT, INK, x + 1, y - 34);
  for (let j = 0; j < 20; j += 1) {
    const half = 3 + Math.round(j * 0.34);
    const band = j > 6 && j < 12;
    P.rect(x - half, y - 20 + j, half * 2, 1, band ? INK.C : j ? INK.R : INK.N);
    P.rect(x + half - 3, y - 20 + j, 3, 1, band ? INK.c : INK.r);
  }
  P.rect(x - 13, y - 1, 26, 5, INK.Y);
  P.rect(x - 13, y + 3, 26, 1, INK.y);
  P.rect(x - 11, y + 4, 22, 3, INK.r);
  // Its chain goes down out of sight
  for (let j = 7; j < 60; j += 1) if (grain(0, y + j) > j / 60) P.dot(x, y + j, INK.D);
}

const PANE = ink('#7fe0dc');
const SMOKE = ink('#ffeec2');
const KEEL = ink('#5a2a22');
/** Bloom, against the sun. */
const SAILOR = ink('#d6336c');

/** The boat over the bell at `x`, floating at `y`, with the crane's rope going down to `end`. */
function boat(P, x, y, line, end, hop, t, still) {
  const left = x - 66;
  for (let j = 0; j < 13; j += 1) {
    const bow = Math.round(j * j * 0.06 + j * 0.35);
    const stern = 73 - Math.round(j * 0.55);
    P.rect(left + bow, y - 8 + j, stern - bow, 1, j < 2 ? INK.C : j < 7 ? INK.R : j < 10 ? INK.r : KEEL);
  }
  P.rect(left + 1, y - 9, 73, 1, INK.N);
  for (let i = 0; i < 5; i += 1) P.rect(left + 20 + i * 9, y - 5, 2, 2, INK.C);
  // Cabin and funnel
  P.rect(left + 9, y - 24, 22, 15, INK.C);
  P.rect(left + 27, y - 24, 4, 15, INK.c);
  P.rect(left + 7, y - 27, 26, 3, INK.R);
  P.rect(left + 7, y - 25, 26, 1, INK.r);
  for (const pane of [11, 19]) {
    P.rect(left + pane, y - 21, 6, 6, PANE);
    P.rect(left + pane, y - 21, 6, 1, INK.N);
    P.dot(left + pane + 1, y - 19, INK.C);
  }
  P.rect(left + 15, y - 36, 6, 9, INK.Y);
  P.rect(left + 15, y - 33, 6, 2, INK.N);
  P.rect(left + 20, y - 36, 1, 9, INK.y);
  for (let i = 0; i < 5 && !still; i += 1) {
    const k = (t / 3400 + i / 5) % 1;
    P.rect(left + 16 - k * 16 + Math.sin(i * 3 + k * 6) * 2, y - 38 - k * 13, 2 + k * 3, 2 + k * 2, k < 0.5 ? CLOUD : SMOKE);
  }
  P.rect(left + 2, y - 30, 1, 21, INK.N);
  P.art(FLAG[still ? 0 : Math.floor(t / 260) % 2], INK, left - 8, y - 31);
  P.mascot(CAST.bloom, left + 35, y - 21 - hop, 1, SAILOR);
  // The crane, and the rope from it
  P.line(left + 57, y - 9, left + 65, y - 30, INK.N);
  P.line(left + 58, y - 9, left + 66, y - 30, INK.N);
  P.line(left + 72, y - 9, left + 66, y - 28, INK.N);
  P.rect(left + 61, y - 31, 9, 2, INK.N);
  P.rect(left + 65, y - 29, 3, 3, INK.Y);
  for (let j = y - 26; j < Math.min(P.h, end | 0); j += 1) P.dot(x, j, j < line ? INK.N : INK.D);
}
