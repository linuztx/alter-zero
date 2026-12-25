// What words are written on: white enamel with a screw in every corner, and a
// page out of a ring binder. See docs/distribution/website.md *How it is drawn*.
import { painting } from '../layers.js';
import { INK, shades } from '../paints.js';
import { Pix, pickInk, rnd } from '../pixels.js';

const ENAMEL = shades('#ffffff', '#f6f0ee', '#e3dde4', '#b9b3c6', '#8b86a2');

function enamel(w, h) {
  const P = new Pix(w, h);
  for (let y = 0; y < h; y += 1) {
    for (let x = 0; x < w; x += 1) {
      const [a, b] = [Math.min(x, w - 1 - x), Math.min(y, h - 1 - y)];
      if (a + b < 3) continue;
      // Light comes from the top left, so its edge there is bright
      const edge = Math.min(a, b, a + b - 2);
      const lit = x < 4 || y < 3;
      let c = pickInk(ENAMEL, 0.9 + (y / h) * 0.9 + (rnd(x, y) - 0.5) * 0.25, x, y);
      if (edge < 1 || a + b === 3) c = INK.K;
      else if (edge < 2) c = lit ? ENAMEL[0] : ENAMEL[4];
      else if (edge < 3) c = lit ? ENAMEL[0] : ENAMEL[3];
      P.dot(x, y, c);
    }
  }
  for (const [x, y] of [[4, 4], [w - 7, 4], [4, h - 7], [w - 7, h - 7]]) {
    P.rect(x, y, 3, 3, ENAMEL[4]);
    P.rect(x, y, 2, 2, ENAMEL[3]);
    P.dot(x + 1, y + 1, INK.K);
  }
  return P;
}

const PAPER = shades('#fffdf6', '#f8f1e2', '#ece1cb', '#c9b998');

/** How much of each ring stands above the page, and how far across the page they are: three, or two where it is narrow. */
const [ABOVE, RINGS, FEWER] = [5, [0.12, 0.5, 0.88], [0.2, 0.8]];

function card(w, h) {
  const P = new Pix(w, h);
  for (let y = ABOVE; y < h; y += 1) {
    for (let x = 0; x < w; x += 1) {
      const [a, b] = [Math.min(x, w - 1 - x), Math.min(y - ABOVE, h - 1 - y)];
      if (a + b < 1) continue;
      let c = pickInk(PAPER, 0.6 + (y / h) * 0.7 + (rnd(x, y) - 0.5) * 0.3, x, y);
      if (Math.min(a, b) < 1) c = INK.K;
      else if (Math.min(a, b) < 2 && (x > w - 4 || y > h - 4)) c = PAPER[3];
      P.dot(x, y, c);
    }
  }
  for (const across of w < 160 ? FEWER : RINGS) {
    for (const wire of [-7, 0, 7]) {
      const x = Math.round(w * across) + wire;
      P.rect(x - 2, ABOVE + 3, 6, 5, INK.K);
      P.rect(x - 1, 0, 4, ABOVE + 5, INK.K);
      P.rect(x, 1, 1, ABOVE + 5, INK.w);
      P.rect(x + 1, 1, 1, ABOVE + 5, INK.d);
    }
  }
  return P;
}

export const PLATES = { enamel, card };

/** Keeps the canvas behind a panel painted: its `data-plate` says with what. */
export function plate(page, canvas) {
  painting(page, canvas, PLATES[canvas.dataset.plate]);
}
