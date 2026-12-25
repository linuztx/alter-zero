// What words are written on here, wood and paper, and the walls it all hangs on.
// See docs/distribution/website.md *How it is drawn*.
import { painting } from '../layers.js';
import { INK, shades } from '../paints.js';
import { Pix, ink, pickInk, rnd } from '../pixels.js';
import { ROOMS, bricks, planks, tiles } from './walls.js';

const DARK = shades('#4a2a3c', '#3a2036', '#2a1730', '#1d1026');
const CREAM = shades('#fffaf0', '#fff3dc', '#f8e6c4', '#ecd2a4', '#c9a06c');
const WHITE = shades('#ffffff', '#fffaf0', '#fbedd2', '#efd8b0');
const CASE = shades('#ff8a6a', '#ea4a40', '#c42a38', '#8f1a34', '#5e1530');
const KNOB = shades('#fff6e6', '#f0dfc2', '#c9ad88');

/** A wooden plate with a nail in each corner. */
function board(w, h, seed = 0) {
  const P = new Pix(w, h);
  for (let y = 0; y < h; y += 1) {
    for (let x = 0; x < w; x += 1) {
      const [right, bottom] = [w - 1 - x, h - 1 - y];
      const edge = Math.min(x, y, right, bottom);
      if (Math.min(x, right) + Math.min(y, bottom) === 0) continue;
      let dot = INK.K;
      if (edge === 1) dot = y < 2 || x < 2 ? INK.b : INK.q;
      else if (edge === 2) dot = y < 4 || x < 4 ? INK.n : INK.m;
      else if (edge > 2) dot = pickInk(DARK, 1.5 + Math.sin((y + seed) * 0.9 + Math.sin(x * 0.05 + seed) * 1.6) * 0.5 + rnd(y, seed) * 0.5, x, y);
      P.dot(x, y, dot);
    }
  }
  for (const x of [4, w - 6]) {
    for (const y of [4, h - 6]) {
      P.rect(x, y, 2, 2, INK.y);
      P.dot(x + 1, y + 1, INK.Z);
    }
  }
  return P;
}

/** A sheet from the menu: cream, inside two red lines that step round the corners. */
function menu(w, h) {
  const P = new Pix(w, h);
  for (let y = 0; y < h; y += 1) {
    for (let x = 0; x < w; x += 1) {
      const [across, down] = [Math.min(x, w - 1 - x), Math.min(y, h - 1 - y)];
      const edge = Math.min(across, down);
      const corner = across < 6 && down < 6;
      const line = corner ? edge === 5 || edge === 3 : edge === 3 || edge === 5;
      let dot = pickInk(CREAM, 0.9 + rnd(x >> 1, y >> 1) * 0.5 + (rnd(x, y) - 0.5) * 0.5, x, y);
      if (edge === 0) dot = INK.K;
      else if (line) dot = INK.T;
      P.dot(x, y, dot);
    }
  }
  return P;
}

/** How far up the foot of a slip is torn, dot by dot. */
const TORN = [0, 1, 2, 3, 2, 1];
/** The colours that orders come in. */
const ORDERS = [INK.T, INK.c, INK.h];

/** A slip of paper in a clip, with a band of colour across its top. */
function slip(w, h, seed = 0) {
  const P = new Pix(w, h);
  for (let x = 0; x < w; x += 1) {
    const foot = h - 2 - TORN[x % 6];
    for (let y = 3; y <= foot; y += 1) {
      const edge = x === 0 || x === w - 1 || y === 3 || y >= foot - (x % 6 === 3 ? 0 : 1);
      let dot = pickInk(WHITE, 0.8 + rnd(x >> 1, y >> 1) * 0.6, x, y);
      if (edge) dot = INK.K;
      else if (y < 9) dot = y === 8 ? INK.r : ORDERS[seed];
      P.dot(x, y, dot);
    }
  }
  const m = w >> 1;
  P.rect(m - 9, 0, 18, 7, INK.K);
  P.rect(m - 8, 1, 16, 5, INK.s);
  P.rect(m - 8, 1, 16, 1, INK.S);
  P.rect(m - 2, 2, 4, 3, INK.d);
  return P;
}

/** How far the television's screen is from its sides and from its foot, and how tall the aerial is on top of it, in dots. The style sheet has the same. */
export const SCREEN = { side: 6, foot: 14, aerial: 11 };
/** How far a corner of the case is cut away, row by row. */
const ROUND = [5, 3, 2, 1, 1];

/** The stall's old television, which is where one can watch him work. */
function tv(w, h) {
  const P = new Pix(w, h);
  const { side, foot, aerial } = SCREEN;
  const stand = w * 0.62;
  for (const [x, tip, y] of [[stand, stand - 30, 1], [stand + 4, stand + 32, 0]]) {
    [INK.K, INK.s, INK.K].forEach((c, i) => P.line(x + i, aerial, tip + i, y + 1, c));
    P.rect(tip - 1, y, 4, 3, INK.K);
    P.rect(tip, y, 2, 2, INK.S);
  }
  P.rect(stand - 6, aerial - 3, 17, 4, INK.K);
  P.rect(stand - 5, aerial - 2, 15, 3, INK.x);

  for (let y = aerial; y < h; y += 1) {
    const down = Math.min(y - aerial, h - 1 - y);
    const cut = ROUND[down] ?? 0;
    for (let x = cut; x < w - cut; x += 1) {
      const across = Math.min(x, w - 1 - x);
      let dot = pickInk(CASE, 1 + ((y - aerial) / (h - aerial)) * 1.1 + (y > h - foot ? 0.5 : 0) - (across < side - 2 ? 0 : 0.2), x, y);
      if (across === cut || down === 0 || (down < 5 && across < (ROUND[down - 1] ?? 0))) dot = INK.K;
      else if (across === cut + 1 && y < h - 6) [dot] = CASE;
      else if (down === 1) dot = CASE[y < h / 2 ? 0 : 4];
      P.dot(x, y, dot);
    }
  }
  [[3, INK.K], [2, ink('#3a3f5c')], [1, INK.K]].forEach(([out, c]) => P.rect(side - out, aerial + side - out, w - 2 * side + 2 * out, h - aerial - side - foot + 2 * out, c));

  // The loudspeaker, two knobs and a light
  const y = h - foot + 5;
  for (let x = side; x < w * 0.42; x += 3) {
    P.rect(x, y, 1, foot - 9, INK.K);
    P.rect(x + 1, y, 1, foot - 9, CASE[3]);
  }
  for (const [x, turned] of [[w - side - 5, 0.6], [w - side - 19, 2.4]]) {
    P.disc(x, y + 2.4, 5, INK.K);
    P.disc(x, y + 2.4, 4, (i, j) => pickInk(KNOB, (j - y + 2) / 4, i, j));
    P.line(x, y + 2, x + Math.cos(turned) * 3.4, y + 2 - Math.sin(turned) * 3.4, INK.K);
  }
  P.rect(w - side - 34, y + 1, 5, 4, INK.K);
  P.rect(w - side - 33, y + 2, 3, 2, INK.G);
  return P;
}

export const PLATES = { board, menu, slip, tv };

/** A wall with a line along its top and its foot. */
const between = (paint, top, foot) => (w, h) => {
  const P = new Pix(w, h);
  paint(P);
  top.forEach((c, i) => P.rect(0, i, w, 1, c));
  foot.forEach((c, i) => P.rect(0, h - foot.length + i, w, 1, c));
  return P;
};
const many = (count, c) => Array.from({ length: count }, () => c);

export const WALLS = {
  night: between((P) => bricks(P, ROOMS.night, { k: 1.3 }), [], [ink('#5a4c90'), ...many(5, ink('#17122e'))]),
  honey: between((P) => planks(P, ROOMS.honey, 30, 3), many(3, INK.N), many(3, INK.N)),
  tile: between((P) => tiles(P, ROOMS.tile, 12), many(3, INK.N), [ink('#4fa39a'), ...many(7, ink('#0e2f35'))]),
  red: between((P) => planks(P, ROOMS.red, 34, 9), [...many(3, INK.K), INK.z], [INK.z, ...many(3, INK.K)]),
  pale: between((P) => tiles(P, ROOMS.pale, 14), many(3, INK.N), many(3, INK.N)),
};

/** Keeps the canvas behind a panel or a section painted: `data-plate` says with what, and `data-seed` which one of it. */
export function plate(page, canvas) {
  const { plate: kind, seed = 0 } = canvas.dataset;
  const paint = WALLS[kind] ?? PLATES[kind];
  // A panel has an edge to show, and a wall must reach past the section's
  painting(page, canvas, (w, h) => paint(w, h, Number(seed)), WALLS[kind] ? Math.ceil : Math.round);
}
