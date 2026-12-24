// The fair's paints. A letter names an ink, so that a sprite can be typed out.
// See docs/distribution/website.md *How it is drawn*.
import { clamp, ink, mixInk } from './pixels.js';

/** Sunset at the top of the page to midnight at the bottom. */
export const SKY = [
  '#ffc566', '#ffa35a', '#ff7d5c', '#ef5d6e', '#d0467c', '#a63681', '#7d2b7c',
  '#592270', '#3f1c62', '#2c1650', '#20113f', '#170c30', '#0f0823',
].map(ink);

const inks = (paints) => Object.fromEntries(Object.entries(paints).map(([name, hex]) => [name, ink(hex)]));

/** A capital is the light one of a pair, a small letter its shade; `K` draws every outline. */
export const INK = inks({
  K: '#1a0b1f', k: '#3a1230',
  W: '#fff1d0', w: '#e3c9a0', v: '#b08a62',
  R: '#e5383b', r: '#a81f33', q: '#6e1228',
  Y: '#ffe27a', y: '#ffb62e', o: '#c9761a',
  T: '#1cbba9', t: '#0d7a78', u: '#0a4f56',
  P: '#ff7aa2', p: '#b83a6e', b: '#4a1742',
  B: '#5aaeff', D: '#2a6fc0',
  G: '#8be08f', g: '#3f9b57',
  L: '#d49a58', l: '#a06a36', m: '#6e4323', n: '#43261a',
  S: '#d7ddec', s: '#93a0bd', z: '#5c6788', x: '#343b57',
  V: '#b39cff', c: '#89cbf2',
});

/** Light to dark, for `pickInk`. */
export const RAMP = Object.fromEntries(Object.entries({
  red: 'RRrq', cream: 'WWwv', wood: 'Llmn', teal: 'TTtu', gold: 'YYyo', steel: 'Sszx', pink: 'PPpb', blue: 'BBDx',
}).map(([name, letters]) => [name, [...letters].map((letter) => INK[letter])]));

/** The claw machine's glass, light to dark, and the ring on the slide: Crest shows up best against a night blue. */
export const GLASS = ['#2f63a8', '#234685', '#1b2c62', '#171b45'].map(ink);

const SKY_BLUE = ink('#89dceb');
const BLUE = ink('#89b4fa');

/** Each mascot's colour, as the app wears it; Crest's goes from one blue to another across his width. */
export const TINT = {
  crest: (k) => mixInk(SKY_BLUE, BLUE, clamp(k, 0, 1)),
  bloom: INK.P,
  sprout: INK.G,
  twin: INK.Y,
  skiter: INK.V,
  gem: ink('#7df9d0'),
};

/** The page's three typefaces, for text drawn on a canvas. */
export const FONT = {
  sign: "'Bitcount Prop Double', monospace",
  text: "'Zilla Slab', Rockwell, serif",
  code: "'Sometype Mono', ui-monospace, monospace",
};
