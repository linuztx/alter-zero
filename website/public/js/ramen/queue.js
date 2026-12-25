// The line at the door: whoever is at the front hands Crest a ticket and goes in.
// See docs/distribution/website.md *The page*.
import { CAST, CREST, DOZE } from '../mascots.js';
import { INK, shades } from '../paints.js';
import { Pix, clamp, ease, ink, lerp, pickInk, rnd } from '../pixels.js';
import { cook, guest } from './folk.js';
import { MAKERS } from './makers.js';
import { WALL } from './stall.js';

const GUESTS = Object.keys(CAST).filter((who) => who !== 'crest');
const COLOURS = Object.values(MAKERS).map(({ colour }) => ink(colour));
const BRICK = shades('#6a5aa8', '#564890', '#443876');
const CLOTH = shades('#4458b4', '#2a3a86', '#141c46');

/** The three who wait after `sold` tickets, from the door to the corner. */
export const line = (sold) => [0, 1, 2].map((place) => GUESTS[(sold - 1 + place) % GUESTS.length]);

/** When a ticket has reached him, when they walk on, and how long that takes, in ms. */
const [TAKEN, MOVE, WALK] = [520, 500, 700];
/** Until when he is glad about it, and has closed his eyes for a moment. */
const [GLAD, PLEASED] = [900, 1700];

/** The doorway with its curtain, and the street. */
function door(W, H) {
  const P = new Pix(W, H);
  const foot = H - 5;
  P.rect(0, foot - 39, 54, 40, INK.K);
  P.rect(1, foot - 38, 52, 39, INK.n);
  P.rect(1, foot - 38, 52, 1, INK.b);
  P.rect(3, foot - 36, 48, 37, INK.K);
  for (let y = foot - 35; y < foot; y += 1) {
    for (let x = 4; x < 50; x += 1) P.dot(x, y, pickInk(WALL, Math.hypot((x - 27) / 27, (y - foot + 16) / 20) * 2.6, x, y));
  }
  for (let i = 0; i < 4; i += 1) {
    const x = 4 + Math.round(i * 11.6);
    P.rect(x, foot - 35, 11, 8, CLOTH[1]);
    P.rect(x, foot - 35, 1, 8, CLOTH[0]);
    P.rect(x, foot - 28, 11, 1, CLOTH[2]);
  }
  P.rect(0, foot, W, 5, INK.K);
  P.rect(0, foot, W, 1, ink('#5a4c90'));
  P.rect(0, foot + 1, W, 4, ink('#1d1838'));
  return P;
}

/** The corner that the rest of the line is behind. */
function corner(H) {
  const P = new Pix(14, 40);
  for (let y = 0; y < 40; y += 1) {
    const row = Math.floor(y / 5);
    for (let x = 0; x < 14; x += 1) {
      const along = x + (row & 1) * 4;
      let dot = pickInk(BRICK, 0.4 + rnd(along >> 3, row) * 1.6, x, y);
      if (x === 0 || y === 0) dot = INK.K;
      else if (y % 5 === 4 || along % 8 === 0) dot = ink('#1a1536');
      P.dot(x, y, dot);
    }
  }
  return { sheet: P, y: H - 45 };
}

/** A ticket in somebody's hands. */
function ticket(P, x, y, w, colour) {
  P.rect(x - 1, y - 1, w + 2, 6, INK.K);
  P.rect(x, y, w, 4, INK.W);
  P.rect(x, y, 2, 4, colour);
}

/** Everybody, `age` ms after ticket number `sold` in `colour` was handed over. */
export function queue(P, { colour, sold, age, t, still, keep = (_, paint) => paint() }) {
  const { w: W, h: H } = P;
  const foot = H - 5;
  P.copy(keep('door', () => door(W, H)));
  const walked = ease(clamp((age - MOVE) / WALK, 0, 1));
  const places = [9, 57, W - 25, W + 14];
  const walking = walked > 0 && walked < 1;
  // From the back to the front, so that whoever is nearer to the door is in front
  line(sold).map((who, place) => ({ who, place })).reverse().forEach(({ who, place }) => {
    // The first of them is inside by then
    if (place === 0 && walked >= 1) return;
    const x = lerp(places[place + 1], places[place], walked);
    const number = sold - 1 + place;
    const hop = walking ? Math.round(Math.abs(Math.sin(age / 70 + place)) * 2) : 0;
    const blinks = !still && Math.floor(t / 280 + number * 5) % 19 === 0;
    guest(P, who, x, foot - 24 - hop + (who === 'gem' ? 1 : 0), 2, blinks ? DOZE[who] : undefined);
    if (place) ticket(P, Math.round(x) + 14, foot - 30, 9, COLOURS[(number * 7 + 3) % COLOURS.length]);
  });
  const wall = keep('corner', () => corner(H));
  P.paste(wall.sheet, W - 14, wall.y);
  if (age < TAKEN) {
    const k = ease(age / TAKEN);
    ticket(P, Math.round(lerp(70, 20, k)), Math.round(lerp(foot - 31, foot - 28, k) - Math.sin(k * Math.PI) * 6), 11, colour);
  }
  const beat = still ? 0 : t;
  let art = CREST.rest;
  if (age < GLAD) art = CREST.arms;
  else if (age < PLEASED || Math.floor(beat / 270) % 18 === 4) art = CREST.asleep;
  else if (Math.floor(beat / 2300) % 3 === 1) art = CREST.right;
  cook(P, 8, foot - 24 - (age < GLAD ? Math.round(Math.abs(Math.sin(age / 140)) * 2) : 0), 2, art);
}
