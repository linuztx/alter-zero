// The camp's paints. A letter names an ink, so that a sprite can be typed out
// and a run of shades written as a word. See docs/distribution/website.md *How
// it is drawn*.
import { clamp, ink, mixInk } from './pixels.js';

const inks = (paints) => Object.fromEntries(Object.entries(paints).map(([name, hex]) => [name, ink(hex)]));

/** Light to dark in each row; `K` draws every outline. */
export const INK = inks({
  K: '#12211f', k: '#1d332d',
  // Cream, straw and rope
  W: '#fff6d8', w: '#e9d9ab', v: '#bfa877', e: '#8d7750',
  // Grass and firs, noon to midnight
  G: '#a9cf5d', g: '#74ad4b', h: '#458a47', i: '#2b6b45', j: '#1b5140', J: '#143f36', q: '#0e2f2b', Q: '#0a2322',
  // Wood and earth
  L: '#f0cb8e', l: '#d9a765', B: '#c98f55', b: '#a06a3b', n: '#7a4a2a', N: '#5a3420', m: '#40241a', M: '#291613',
  // Tent canvas, and rock with the sun on it
  O: '#ffb36b', o: '#ff8a3d', p: '#f2661f', P: '#c8451a', r: '#8f2c1c', R: '#5c1c1c',
  // Fire
  Y: '#ffeb9c', y: '#ffcf3f', z: '#f0a326', Z: '#b9701c', t: '#e8432f', T: '#a92a2c',
  // Stone and steel
  S: '#eef0de', s: '#c3cab8', d: '#8f9b8f', D: '#5f6e68', x: '#3d4c49', X: '#27363a',
  // Enamel and water
  U: '#8fd8e0', u: '#4ea6c0', c: '#2f7396', V: '#234c6b',
  // Heather, roses and mint
  a: '#c9b1e8', A: '#7f62a8', f: '#4a3a6a', F: '#f39ab0', H: '#bf5a7c', I: '#7fd6a0', E: '#39937a',
});

/** A run of shades for `pickInk`, written as the letters of its inks. */
export const ramp = (letters) => [...letters].map((letter) => INK[letter]);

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

/** The page's two typefaces, for text drawn on a canvas. */
export const FONT = {
  text: "'National Park', 'Trebuchet MS', sans-serif",
  code: "'Intel One Mono', ui-monospace, Menlo, monospace",
};
