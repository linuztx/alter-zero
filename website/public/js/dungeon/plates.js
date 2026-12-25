// What words are written on down here: iron and parchment.
// See docs/distribution/website.md *How it is drawn*.
import { show } from '../layers.js';
import { INK, ramp, shades } from '../paints.js';
import { Pix, ink, pickInk, rnd } from '../pixels.js';

const RIM = ramp('SsdDxX');
const SOOT = shades('#1b1a28', '#14131e', '#0e0d16');
const SHEET = shades('#fff3d6', '#f8e4b8', '#edd096', '#d3a868', '#9a6a3c', '#5b3520');

/** An iron plate with a riveted rim, dark in the middle. */
function iron(w, h) {
  const P = new Pix(w, h);
  for (let y = 0; y < h; y += 1) {
    for (let x = 0; x < w; x += 1) {
      const [right, bottom] = [w - 1 - x, h - 1 - y];
      // The corners are cut off
      if (Math.min(x, right) + Math.min(y, bottom) < 2) continue;
      const lit = y < 5 || x < 5;
      const edge = Math.min(x, y, right, bottom);
      let dot;
      if (edge === 0 || edge === 5) dot = INK.K;
      else if (edge === 1) dot = RIM[lit ? 1 : 3];
      else if (edge < 4) dot = pickInk(RIM, 2.2 + (rnd(x >> 1, y >> 1) - 0.5) * 1.6 + (lit ? 0 : 0.9), x, y);
      else if (edge === 4) dot = RIM[lit ? 4 : 2];
      else dot = pickInk(SOOT, 0.5 + rnd(x, y) * 0.7 + (y / h) * 0.8, x, y);
      P.dot(x, y, dot);
    }
  }
  const rivets = Math.max(2, Math.round(w / 34));
  for (let i = 0; i < rivets; i += 1) {
    for (const y of [2, h - 4]) {
      const x = Math.round(5 + (i * (w - 12)) / (rivets - 1));
      P.rect(x - 1, y - 1, 4, 4, INK.K);
      P.rect(x, y, 2, 2, INK.s);
      P.dot(x, y, INK.W);
    }
  }
  return P;
}

/** A sheet of parchment with a torn edge and a stain. `seed` tears it. */
function paper(w, h, seed = 1) {
  const P = new Pix(w, h);
  const torn = (i, side) => Math.round(rnd(i >> 1, seed + side) * 1.6 + rnd(i >> 3, seed + side + 9) * 1.4);
  for (let y = 0; y < h; y += 1) {
    for (let x = 0; x < w; x += 1) {
      const edge = Math.min(x - torn(y, 1), y - torn(x, 2), w - 1 - x - torn(y, 3), h - 1 - y - torn(x, 4));
      if (edge < 0) continue;
      const stain = Math.max(0, 1 - Math.hypot(x - w * 0.82, y - h * 0.2) / 26) * 0.5;
      const worn = edge < 7 ? (7 - edge) * 0.42 : 0;
      P.dot(x, y, edge === 0 ? INK.K : pickInk(SHEET, worn + 0.35 + rnd(x, y) * 0.5 + rnd(x >> 3, y >> 2) * 0.35 + stain, x, y));
    }
  }
  return P;
}

/** A sheet of parchment that hangs from a pin. */
function pinned(w, h, seed) {
  const P = paper(w, h, seed);
  const x = w >> 1;
  P.disc(x + 1, 7, 2, ink('#9a6a3c'));
  P.disc(x, 6, 2, ink('#5a0f14'));
  P.rect(x - 1, 5, 3, 3, ink('#c8323a'));
  P.dot(x - 1, 5, ink('#ffb0a0'));
  return P;
}

export const PLATES = { iron, paper, pinned };

/** Smaller than this, in dots, there is nothing to see. */
const LEAST = 8;

/** Keeps the canvas behind a panel painted: `data-plate` says with what, and `data-seed` which sheet of it. */
export function plate(page, canvas) {
  const panel = canvas.parentNode;
  const { plate: kind, seed } = canvas.dataset;
  page.stage.play(panel, 0, () => {
    const s = page.dot;
    const [w, h] = [Math.round(panel.clientWidth / s), Math.round(panel.clientHeight / s)];
    if (w >= LEAST && h >= LEAST) show(canvas, PLATES[kind](w, h, Number(seed)), s);
  });
}
