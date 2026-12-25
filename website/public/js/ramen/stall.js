// The stall, in the layers it is stacked from: what stands behind the cook, and
// what stands in front of him. And the big place across the street, which isn't
// ready. See docs/distribution/website.md *How it is drawn*.
import { INK, shades } from '../paints.js';
import { mixInk, pickInk, rnd } from '../pixels.js';
import { RAMEN, glyph } from './letters.js';
import { halo } from './night.js';

/** How high the roof and the counter are over the street, in dots. */
export const STALL = { roof: 90, counter: 29 };

/** The wood behind him, with the lamps on it. */
export const WALL = shades('#fff0b8', '#ffd886', '#ffb35c', '#e8803e', '#b4532f');
const [SHELF, UNDER] = shades('#9c5030', '#7a3826');
/** What stands on his shelves. */
export const JARS = shades('#3f7f6a', '#d8323c', '#f4e6c4', '#4b6fa8', '#8a4a2c');

/** The lit back wall between `left` and `right`, with two shelves that leave room for his head. When he has `sold` out there is nothing on them. */
export function stallBack(P, left, right, foot, { sold = false } = {}) {
  const mid = (left + right) / 2;
  halo(P, mid, foot - 41, 96, INK.o, 0.75, 0.8);
  for (let y = foot - 69; y < foot - 25; y += 1) {
    for (let x = left; x < right; x += 1) P.dot(x, y, pickInk(WALL, Math.hypot((x - mid - 6) / 58, (y - foot + 45) / 30) * 3.1, x, y));
  }
  for (const y of [foot - 57, foot - 47]) {
    P.rect(left + 4, y, right - left - 8, 1, SHELF);
    P.rect(left + 4, y + 1, right - left - 8, 1, UNDER);
    const jars = sold ? 0 : Math.floor((right - left - 12) / 6.7);
    for (let i = 0; i < jars; i += 1) {
      const x = left + 7 + i * 6.7;
      if (x > mid - 36 && x < mid + 16) continue;
      const c = JARS[Math.floor(rnd(i, y) * JARS.length)];
      const h = 3 + Math.floor(rnd(i, y + 1) * 5);
      P.rect(x, y - h, 3, h, c);
      P.dot(x, y - h, mixInk(c, INK.W, 0.5));
    }
  }
}

const PEWTER = shades('#8d97a8', '#c9d3df', '#5c667a', '#dfe7ee', '#4a5366');

/** A stock pot `w` dots wide. */
export function pot(P, x, y, w) {
  const [own, light, dark, rim, under] = PEWTER;
  P.rect(x - 1, y, w + 2, 18, INK.K);
  P.rect(x, y + 1, w, 17, own);
  P.rect(x, y + 1, 5, 17, light);
  P.rect(x + w - 6, y + 1, 6, 17, dark);
  P.rect(x - 3, y, w + 6, 2, rim);
  P.rect(x - 3, y + 2, w + 6, 1, under);
}

const [REDS, CREAMS] = [shades('#ff5a52', '#d8323c', '#a02038'), shades('#fff3dc', '#ffdcb0', '#c99a86')];
const [COUNTER, BOARD, HUB, SPOKES] = shades('#f0b06a', '#85452d', '#5a3326', '#1c1426');
/** How far each scallop of the awning hangs down. */
const SCALLOP = [0, 1, 2, 3, 3, 3, 2, 1, 0];

/** The posts, the counter on its two wheels, and the striped roof. */
export function stallFront(P, left, right, foot) {
  const mid = (left + right) / 2;
  const wide = right - left;
  for (const x of [left, right - 5]) {
    P.rect(x - 1, foot - 75, 7, 78, INK.K);
    P.rect(x, foot - 75, 5, 77, INK.n);
    P.rect(x, foot - 75, 2, 77, INK.b);
  }
  P.rect(left - 7, foot - 29, wide + 14, 6, INK.K);
  P.rect(left - 6, foot - 28, wide + 12, 2, COUNTER);
  P.rect(left - 6, foot - 26, wide + 12, 2, INK.b);
  P.rect(left, foot - 23, wide, 19, INK.q);
  for (let x = left; x < right; x += 9) {
    P.rect(x, foot - 23, 1, 19, INK.m);
    P.rect(x + 1, foot - 23, 1, 19, BOARD);
  }
  P.rect(left, foot - 5, wide, 2, INK.K);
  for (const x of [left + 16, right - 16]) {
    P.oval(x, foot - 4, 8, 8, INK.K);
    P.oval(x, foot - 4, 6.4, 6.4, HUB);
    P.oval(x, foot - 4, 4.6, 4.6, SPOKES);
    P.rect(x - 5, foot - 4, 11, 1, INK.n);
    P.rect(x, foot - 9, 1, 11, INK.n);
  }

  for (let y = 0; y < 17; y += 1) {
    const from = left - 15 + (16 - y) * 1.15;
    const to = right + 15 - (16 - y) * 1.15;
    for (let x = Math.round(from); x < to; x += 1) {
      const stripe = Math.floor((x - mid) / (6.2 + y * 0.18) + 100) & 1;
      const edge = y === 0 || x < from + 1 || x > to - 2;
      P.dot(x, foot - 90 + y, edge ? INK.K : pickInk(stripe ? REDS : CREAMS, y / 7.5, x, y));
    }
  }
  P.rect(left - 16, foot - 73, wide + 32, 1, INK.K);
  for (let x = left - 14; x < right + 14; x += 1) {
    const at = (x - mid) / 9.2 + 100;
    P.rect(x, foot - 72, 1, 1 + SCALLOP[Math.floor((at % 1) * 9)], Math.floor(at) & 1 ? INK.r : CREAMS[2]);
  }
}

const [CLOTH, HEM, TOP] = shades('#2a3a86', '#141c46', '#4458b4');

/** Four short curtains with the word on them, `tall` dots long. */
export function curtains(P, x, y, t, tall = 17) {
  RAMEN.forEach((kana, i) => {
    const left = x + i * 17;
    const sway = Math.sin(t / 700 + i * 0.9) * 0.8;
    for (let j = 0; j < tall; j += 1) {
      const over = Math.round((sway * j) / (tall - 1));
      P.rect(left + over, y + j, 16, 1, j === tall - 1 ? HEM : CLOTH);
      P.dot(left + over, y + j, TOP);
    }
    glyph(P, kana, left + 4 + Math.round(sway / 2), y + 4, INK.W);
  });
}

export function stool(P, x, y) {
  P.rect(x + 5, y + 1, 3, 12, INK.K);
  P.rect(x, y, 13, 3, INK.K);
  P.rect(x + 1, y, 11, 2, INK.T);
}

const [FRONT, CORNER, FRAME, DOOR, LAST, GAP, HANDLE, AWNING, FOLD] = shades('#0f0d26', '#322a5e', '#241d4a', '#1a1538', '#3a2c62', '#2f2658', '#5a4c90', '#2f2560', '#241c4c');

/** The place across the street, from `left` to `right`: big, blue and dark. */
export function bigPlace(P, left, right, top, foot) {
  P.rect(left, top, right - left, foot - top, FRONT);
  P.rect(left, top, right - left, 1, CORNER);
  P.rect(right - 1, top, 1, foot - top, CORNER);
  P.rect(left, top, 1, foot - top, CORNER);
  const doors = Math.max(2, Math.floor((right - left - 8) / 30));
  const each = (right - left - 8) / doors;
  for (let i = 0; i < doors; i += 1) {
    const x = Math.round(left + 5 + i * each);
    const w = Math.round(each) - 5;
    const half = x + (w >> 1);
    P.rect(x, foot - 25, w, 25, FRAME);
    P.rect(x + 1, foot - 24, w - 2, 24, i === doors - 1 ? LAST : DOOR);
    P.rect(half, foot - 24, 1, 24, GAP);
    P.rect(half - 3, foot - 13, 2, 4, HANDLE);
  }
  for (let x = left; x < right; x += 1) for (let y = foot - 32; y < foot - 26; y += 1) P.dot(x, y, (x >> 3) & 1 ? AWNING : FOLD);
}
