// One chest: its wood, its gold bands and its lid, and what two of them get up to
// when they think nobody is looking. See docs/distribution/website.md *The page*.
import { INK, ramp } from '../paints.js';
import { Pix, pickInk, rnd } from '../pixels.js';
import { under } from './folk.js';
import { CAT, CHESTS, LOOT } from './loot.js';

/** How far a chest reaches to each side of its middle, and up from its ledge, in dots. */
export const CHEST = { w: 18, h: 29 };
/** The box itself, without its lid. */
const WIDE = 31;
const HIGH = 13;
/** Where the top of the box is on a picture of a chest that has its lid up. */
const TOP = 15;

/** Where the gold bands go round. */
const BANDS = [2, 25];

/** How much of a rounded edge is missing from its first rows. */
const round = (row, by) => Math.max(0, by - row);

function box(P, wood, seed) {
  P.rect(0, TOP, WIDE, HIGH, INK.K);
  for (let y = 1; y < HIGH - 1; y += 1) {
    for (let x = 1; x < WIDE - 1; x += 1) {
      P.dot(x, TOP + y, y === 6 ? wood[2] : pickInk(wood, 0.5 + (y / 12) * 0.9 + rnd(x >> 2, y + seed) * 0.7, x, y));
    }
  }
  for (const x of BANDS) {
    P.rect(x, TOP + 1, 4, 11, INK.z);
    P.rect(x, TOP + 1, 1, 11, INK.Y);
    P.rect(x + 3, TOP + 1, 1, 11, INK.Z);
  }
  P.rect(1, TOP + 1, WIDE - 2, 1, INK.z);
}

const BAND = { 0: INK.Y, 3: INK.Z };

function shutLid(P, wood, seed) {
  const top = TOP - 9;
  for (let y = 0; y < 10; y += 1) {
    const cut = round(y, 3);
    for (let x = cut; x < WIDE - cut; x += 1) {
      const band = BANDS.find((from) => x >= from && x < from + 4);
      let c = pickInk(wood, y * 0.17 + rnd(x >> 2, y + seed) * 0.6, x, y);
      if (band !== undefined) c = BAND[x - band] ?? INK.z;
      if (y === 0 || y === 9 || x === cut || x === WIDE - 1 - cut) c = INK.K;
      P.dot(x, top + y, c);
    }
  }
  // The lock
  P.rect(12, TOP - 3, 7, 8, INK.K);
  P.rect(13, TOP - 2, 5, 6, INK.y);
  P.rect(13, TOP - 2, 5, 1, INK.Y);
  P.rect(15, TOP, 1, 3, INK.K);
}

const LINING = ramp('nNmM');
const THROAT = ramp('TrR');
const GLOW = ramp('YyzZ');

/** The lid stands up behind the box, and it is bright inside. */
function openLid(P, wood, what) {
  const bites = what === 'mimic';
  for (let y = 0; y < 12; y += 1) {
    const cut = round(y, 2);
    for (let x = cut; x < WIDE - cut; x += 1) {
      let c = bites ? pickInk(THROAT, y * 0.22, x, y) : pickInk(LINING, 2.4 - y * 0.2, x, y);
      if (x < 3 || x > WIDE - 4) c = wood[1];
      if (y < 3) c = wood[0];
      if (y === 0 || y === 11 || x === cut || x === WIDE - 1 - cut) c = INK.K;
      P.dot(x, y, c);
    }
  }
  P.rect(0, TOP - 4, WIDE, 5, INK.K);
  if (bites) {
    face(P);
    return;
  }
  for (let x = 1; x < WIDE - 1; x += 1) P.rect(x, TOP - 3, 1, 3, pickInk(GLOW, Math.abs(x - 15) / 6, x, 0));
  if (what === 'cat') P.art(CAT, INK, 8, TOP - 8);
}

function face(P) {
  for (let i = 0; i < 7; i += 1) {
    P.art(['WWW', '.W.', '.w.'], INK, 2 + i * 4, 11);
    P.art(['.w.', '.W.', 'WWW'], INK, 2 + i * 4, TOP - 1);
  }
  for (const [x, pupil] of [[6, 9], [19, 20]]) {
    P.rect(x, 3, 6, 6, INK.K);
    P.rect(x + 1, 4, 4, 4, INK.Y);
    P.rect(pupil, 5, 2, 3, INK.K);
  }
}

const pictures = new Map();

/** A chest shut or open, painted once. */
function picture(what, open) {
  const name = `${what} ${open}`;
  if (!pictures.has(name)) {
    const P = new Pix(WIDE, TOP + HIGH);
    const seed = CHESTS.indexOf(what) * 7;
    const wood = ramp(LOOT[what].wood);
    box(P, wood, seed);
    if (open) openLid(P, wood, what);
    else shutLid(P, wood, seed);
    pictures.set(name, P);
  }
  return pictures.get(name);
}

/** A chest with its middle at `x` on a ledge at `y`, its `lid` up from 0 to 1. `peek` is when it thinks nobody is looking. */
export function chest(P, x, y, what, lid, t, { still = false, peek = false } = {}) {
  const open = lid >= 0.5;
  const chews = what === 'mimic' && open && !still && Math.floor(t / 90) % 14 < 3;
  const shakes = (lid > 0 && lid < 1) || chews ? (Math.floor(t / 40) % 2 ? 1 : -1) : 0;
  const left = x - 15 + shakes;
  const top = y - HIGH;
  under(P, x, y, 17);
  P.paste(picture(what, open), left, top - TOP);
  if (open && what === 'mimic') tongue(P, left + 11, top - 2, still ? 0 : Math.round(Math.sin(t / 200) * 2));
  if (open && what === 'cat' && !still && Math.floor(t / 420) % 9 === 0) nap(P, left + 10, top - 4);
  if (!open && peek && what === 'mimic') squint(P, left, top);
  if (!open && peek && what === 'cat') tail(P, left + 30, top - 1, still ? 0 : Math.sin(t / 380));
}

function tongue(P, x, y, out) {
  P.rect(x, y, 10, 13 + out, INK.K);
  P.rect(x + 1, y, 8, 12 + out, INK.H);
  P.rect(x + 4, y + 1, 1, 9 + out, INK.I);
}

/** She shuts her eyes for a moment. */
function nap(P, x, y) {
  for (const eye of [x, x + 4]) {
    P.rect(eye, y, 2, 2, INK.p);
    P.rect(eye, y + 1, 2, 1, INK.K);
  }
}

function squint(P, x, y) {
  for (const eye of [x + 5, x + 21]) {
    P.rect(eye, y - 1, 6, 2, INK.K);
    P.rect(eye + 2, y - 1, 2, 1, INK.Y);
  }
  P.rect(x + 9, y + 5, 5, 6, INK.K);
  P.rect(x + 10, y + 5, 3, 5, INK.H);
}

function tail(P, x, y, sway) {
  for (let i = 0; i < 9; i += 1) {
    const at = x + Math.round(i * 0.5 + sway * i * 0.22);
    P.rect(at - 1, y - i, 4, 2, INK.K);
    P.rect(at, y - i, 2, 2, i % 3 === 2 ? INK.P : INK.o);
  }
}
