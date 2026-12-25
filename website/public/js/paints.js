// The ramen stall's paints. A letter names an ink, so that a sprite can be typed
// out and a run of shades written as a word. See docs/distribution/website.md
// *How it is drawn*.
import { clamp, ink, mixInk } from './pixels.js';

/** Light to dark in each row; `K` draws every outline. */
export const INK = Object.fromEntries(Object.entries({
  K: '#0b0a1a', k: '#171334',
  // Paper, steamed buns and bone
  W: '#fff6e6', w: '#f0dfc2', v: '#c9ad88', e: '#8a6d58',
  // Steel
  S: '#e9eef5', s: '#b9c3d2', d: '#8089a0', D: '#4f5873', x: '#343a58', X: '#20233f',
  // Lamplight
  Y: '#fff0a8', y: '#ffd23f', z: '#f0a02c', Z: '#b0641c', q: '#6a3524',
  // Wood
  L: '#ffe2a0', l: '#e0ab62', B: '#d8935a', b: '#b8693c', n: '#8a4a2c', N: '#6a3524', m: '#4a2219', M: '#2c1416',
  // Fire, lacquer and chillies
  O: '#ffcf8a', o: '#ff9a4a', p: '#f2661f', P: '#c2431c', r: '#a02038', R: '#5e1530', t: '#ff4438', T: '#d8323c',
  // Curtains and rain
  U: '#8fe0ff', u: '#53b8ff', c: '#2c6cc0', V: '#1f3a78',
  // Greens
  G: '#b7e06a', g: '#6fbf52', h: '#3f8f4c', i: '#2b6648', j: '#1c4238',
  // Neon
  a: '#cdb3f0', A: '#8f6ec4', f: '#5b4290', F: '#37285c', H: '#ff8fb4', I: '#d14a86',
}).map(([name, hex]) => [name, ink(hex)]));

/** A run of shades for `pickInk`, written as the letters of its inks. */
export const ramp = (letters) => [...letters].map((letter) => INK[letter]);

/** A run of shades that no letters name. */
export const shades = (...hexes) => hexes.map(ink);

const SKY_BLUE = ink('#89dceb');
const BLUE = ink('#89b4fa');

/** Each mascot's colour; Crest's goes from one blue to another across his width, as in the app. */
export const TINT = {
  crest: (k) => mixInk(SKY_BLUE, BLUE, clamp(k, 0, 1)),
  bloom: ink('#ff8fae'),
  sprout: ink('#a6e06a'),
  twin: ink('#cba6f7'),
  skiter: ink('#ffb06b'),
  gem: ink('#6fe3c4'),
};

/** The dark line round every mascot, and his eyes. */
export const SEAM = ink('#0b1a22');

/** The page's five typefaces, for text drawn on a canvas. */
export const FONT = {
  title: "'Dela Gothic One', 'Arial Black', sans-serif",
  text: "'Zen Maru Gothic', 'Hiragino Maru Gothic ProN', sans-serif",
  hand: "'Yusei Magic', 'Comic Sans MS', cursive",
  code: "'M PLUS 1 Code', ui-monospace, Menlo, monospace",
  dots: "'DotGothic16', 'Courier New', monospace",
};
