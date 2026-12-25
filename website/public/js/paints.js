// The Moon page's paints. A letter names an ink, so that a sprite can be typed
// out and a run of shades written as a word. See docs/distribution/website.md
// *How it is drawn*.
import { clamp, ink, mixInk } from './pixels.js';

/** Light to dark in each row; `K` draws every outline. */
export const INK = Object.fromEntries(Object.entries({
  K: '#0a0812', k: '#1a1630',
  // Paper and paint
  w: '#ffffff', W: '#fff6e8',
  // Hulls and helmets
  S: '#e6e6f0', s: '#b9bccf', d: '#7f839c', D: '#565a74', x: '#33344a', X: '#1b1c2e',
  // Foil and flame
  Y: '#fff0a8', y: '#ffd04a', z: '#e39a24', Z: '#a5611c', q: '#6a3a1c',
  // Everything orange, down to red
  O: '#ffc08a', o: '#ff8a3d', p: '#e2661f', P: '#a8401c', R: '#6a2416', t: '#ff5a4a', T: '#b02a2e',
  // Glass and solar panels
  U: '#d6f4ff', u: '#6cc4f0', c: '#2a6fa8', V: '#183f70',
  // Whatever grows, and lamps that say go
  G: '#c8f07a', g: '#74d670', h: '#2f9a5a', i: '#1d5a44',
  a: '#dcc8ff', A: '#9a7ad6', f: '#5c4a9c', F: '#352a63', H: '#ffb3c8', I: '#e0688c',
  // Crates
  L: '#ffe2b0', l: '#e0b070', B: '#e0a868', b: '#a8703c', n: '#6c4426', N: '#3c2618',
  // Screens
  Q: '#8ff0d8', m: '#1f4a58', M: '#0d2430',
}).map(([name, hex]) => [name, ink(hex)]));

/** A run of shades for `pickInk`, written as the letters of its inks. */
export const ramp = (letters) => [...letters].map((letter) => INK[letter]);

/** A run of shades that no letters name. */
export const shades = (...hexes) => hexes.map(ink);

/** The ground, from full sun to a shadow with a little light in it. */
export const DUST = shades('#fffaf0', '#f0e7e0', '#d9cfd4', '#b9afc0', '#938aa3', '#6d6585', '#4b4564', '#312c46', '#1e1a30');

/** The sky, from straight up to the horizon. There is no air to make it blue. */
export const NIGHT = shades('#05050c', '#0a0a18', '#131228', '#1f1a3c');

/** White paint, crumpled foil and a fire, each from its lit side to its dark one. */
export const HULL = ramp('wSsdDx');
export const FOIL = ramp('YyzZq');
export const GLOW = ramp('YyoP');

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

/** The page's typefaces, for text drawn on a canvas. */
export const FONT = {
  code: "'Martian Mono', ui-monospace, Menlo, monospace",
  dial: "'Handjet', 'Martian Mono', monospace",
};

/** How wide `text` is in the code typeface, `size` pixels high: every letter of it is as wide as the others. */
export const codeWide = (text, size) => text.length * size * 0.7;
