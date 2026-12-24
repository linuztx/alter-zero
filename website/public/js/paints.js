// The dive's paints. A letter names an ink, so that a sprite can be typed out.
// See docs/distribution/website.md *How it is drawn*.
import { clamp, ink, mixInk } from './pixels.js';

const ramp = (...hexes) => hexes.map(ink);

/** The water, from the surface to the seabed. */
export const SEA = ramp(
  '#5fd0be', '#2ca9a1', '#148189', '#0d6c79', '#0a5868', '#084658',
  '#063649', '#052939', '#041d2b', '#03131f', '#020c15', '#02080f',
);

/** The sky, from the top of the page to the horizon. */
export const SKY = ramp('#ffbd2b', '#ffc83f', '#ffd35a', '#ffdf7d', '#ffeba8', '#fff6d3');

/** A small letter is the shade of its capital. Outlines are `N` in the sun, `K` under water and `k` round brass. */
export const INK = Object.fromEntries(Object.entries({
  N: '#0b2b35', K: '#0b1c23', k: '#3a210b',
  W: '#ffffff', F: '#f3fff9', C: '#fff3d6', c: '#e3bf84',
  R: '#f0593f', r: '#c23d31', E: '#ff9a84', e: '#e5483a',
  Y: '#ffd23f', y: '#d9900f', L: '#eac27a', l: '#c79a5b',
  G: '#c9f5ff', g: '#0a4452', D: '#04222b', M: '#1b7f88',
}).map(([name, hex]) => [name, ink(hex)]));

/** Light to dark, for `pickInk`. */
export const RAMP = {
  gold: ramp('#fff0a3', '#ffdd55', '#ffc727', '#eda41b', '#c57a12', '#8a4d10'),
  brass: ramp('#fff0a3', '#ffd95a', '#f2b233', '#cc8420', '#93571a', '#5c3414'),
  copper: ramp('#ffe9c9', '#f7bd8a', '#e08e52', '#b96534', '#823f22', '#4f2417'),
  iron: ramp('#c3d3d3', '#93abb0', '#657f87', '#435c66', '#2a404a', '#1a2c35'),
  steel: ramp('#c3d3d3', '#8fb0b3', '#5f838a', '#3b5d66', '#223f49'),
  red: ramp('#ff8a6b', '#f0593f', '#c23d31'),
  paper: ramp('#fffbea', '#fff0cf', '#f1d9a6', '#d3b27a', '#9c7a4d'),
  bottle: ramp('#c9ffe9', '#6fd9b8', '#3aa58f', '#217a72', '#125158'),
  tank: ramp('#d6fff0', '#8fe6d6', '#3fb6ae', '#1f7f86', '#12545f'),
};

/** Each mascot's colour, for whatever is written about it. */
export const HUE = {
  twin: '#ffd23f', skiter: '#b39cff', bloom: '#ff7fa8', crest: '#89cbf2', sprout: '#7fd98a', gem: '#7df9d0',
};

const SKY_BLUE = ink('#89dceb');
const BLUE = ink('#89b4fa');

/** The same in inks, except that Crest's goes from one blue to another across his width, as the app wears it. */
export const TINT = {
  ...Object.fromEntries(Object.entries(HUE).map(([who, hex]) => [who, ink(hex)])),
  crest: (k) => mixInk(SKY_BLUE, BLUE, clamp(k, 0, 1)),
};

/** The page's three typefaces, for text drawn on a canvas. */
export const FONT = {
  sign: "Handjet, 'Arial Narrow', sans-serif",
  text: "B612, 'Segoe UI', Verdana, sans-serif",
  code: "'Red Hat Mono', ui-monospace, monospace",
};
