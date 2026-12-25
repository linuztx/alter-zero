// The dungeon's paints. A letter names an ink, so that a sprite can be typed out
// and a run of shades written as a word. See docs/distribution/website.md *How
// it is drawn*.
import { clamp, ink, mixInk } from './pixels.js';

/** Light to dark in each row; `K` draws every outline. */
export const INK = Object.fromEntries(Object.entries({
  K: '#07070d', k: '#14121c',
  // Parchment and bone
  W: '#fff6d8', w: '#e6d6b4', v: '#b8a584', e: '#7d6c5c',
  // Iron and steel
  S: '#e4e9f2', s: '#b0b9c9', d: '#7b8599', D: '#4f586d', x: '#333a4e', X: '#212636',
  // Gold
  Y: '#fff2a8', y: '#ffd24a', z: '#e59a2b', Z: '#a45a1f', q: '#64321a',
  // Wood
  L: '#f3cf9a', l: '#d8a56c', B: '#cf9760', b: '#a26b3f', n: '#7a4a2e', N: '#57331f', m: '#3c2219', M: '#261511',
  // Fire and blood
  O: '#ffbf7a', o: '#ff9340', p: '#ef6124', P: '#c23f1c', r: '#8a2a1e', R: '#561a1c', t: '#ec4b3c', T: '#a92b33',
  // Water
  U: '#9be0f2', u: '#4fa7d6', c: '#2f6ea6', V: '#23406e',
  // Moss
  G: '#b5dc6a', g: '#79b352', h: '#478a4c', i: '#2c6147', j: '#1c4238',
  // Magic, and roses
  a: '#cdb3f0', A: '#8f6ec4', f: '#5b4290', F: '#37285c', H: '#f39ab8', I: '#b9537f',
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

/** The page's four typefaces, for text drawn on a canvas. */
export const FONT = {
  title: "'Jacquard 24', 'Texturina', serif",
  text: "'Texturina', Georgia, serif",
  code: "'Spline Sans Mono', ui-monospace, Menlo, monospace",
  log: "'VT323', 'Spline Sans Mono', monospace",
};
