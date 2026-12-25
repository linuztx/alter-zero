// The ship has fourteen rooms, and what alter-zero does is in twelve of them.
// See docs/distribution/website.md *How it is drawn*.
import { shades } from '../paints.js';
import { Pix } from '../pixels.js';
import { DOWNSTAIRS } from './downstairs.js';
import { HIGH, WIDE, walls } from './indoors.js';
import { UPSTAIRS } from './upstairs.js';

/** The two paints on the walls of each, in the order of the rooms. */
const PAINTS = {
  plan: shades('#ffd98c', '#f2b860'), inside: shades('#9adfe0', '#6fc0c8'),
  goal: shades('#ffb199', '#ee8d74'), skills: shades('#c9e08c', '#a5c566'), servers: shades('#d9c2f5', '#b99ce2'), rewind: shades('#ffe9b8', '#eccb86'),
  sessions: shades('#bfe4ff', '#93c6ee'), background: shades('#ffc98f', '#eda462'), secrets: shades('#cdd6e6', '#a9b5cc'), hooks: shades('#ffe07a', '#eebf45'),
  pictures: shades('#ffd3de', '#f0aebf'), mascots: shades('#b9ecd6', '#8bd3b5'), storage: shades('#e3c79c', '#c6a470'), empty: shades('#e6e0ea', '#c9c1d2'),
};
const PAINTERS = { ...UPSTAIRS, ...DOWNSTAIRS };

export const ROOMS = Object.keys(PAINTS);

const kept = new Map();
let sheet;

/**
 * One room, with its corner at `x`, `y`. The light is on where a visitor looks `now` and where they have been (`lit`).
 * `age` is how many ms ago they looked in, and where nothing may move everybody stands `still`.
 */
export function room(P, key, x, y, { t, now = false, lit = now, still = false, age = Infinity }) {
  if (!PAINTS[key]) throw new Error(`the ship has no room for "${key}"`);
  const kind = `${key} ${now} ${lit}`;
  if (!kept.has(kind)) kept.set(kind, walls(PAINTS[key], ROOMS.indexOf(key), { lit: lit || now, now }));
  sheet ||= new Pix(WIDE, HIGH);
  sheet.copy(kept.get(kind));
  PAINTERS[key](sheet, { t, now, lit, still, age, on: now && !still });
  P.paste(sheet, x, y);
}
