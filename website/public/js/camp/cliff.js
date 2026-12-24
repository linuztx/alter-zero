// The headline, cut out of a cliff: wherever the browser put the words of the
// page's <h1>, there is rock. See docs/distribution/website.md *The page*.
import { FONT, INK, ramp } from '../paints.js';
import { Pix, clamp, pickInk, rnd } from '../pixels.js';

const ROCK = ramp('LlopPrR');
/** How far out of the page the cliff stands, in dots. */
const DEEP = 3;
const BESIDE = [[-1, 0], [1, 0], [0, -1], [0, 1]];

/**
 * Cuts `words`, each `{ text, x, y, h }` in dots with its type `size` dots high.
 * Returns the sheet, the lowest baseline, every dot that has grass on it, and
 * where the last full stop would be: that one is left out for a campfire.
 */
export function cutCliff(W, H, words, size) {
  const { rock, base, stop } = letters(W, H, words, size);
  const P = new Pix(W, H);
  const each = (draw) => {
    for (let y = 0; y < H; y += 1) for (let x = 0; x < W; x += 1) if (rock(x, y)) draw(x, y);
  };
  each((x, y) => {
    for (let i = 1; i <= DEEP; i += 1) {
      P.dot(x + i, y + i, INK.R);
      P.dot(x + i + 1, y + i, INK.K);
      P.dot(x + i, y + i + 1, INK.K);
    }
  });
  each((x, y) => {
    for (const [i, j] of BESIDE) if (!rock(x + i, y + j)) P.dot(x + i, y + j, INK.K);
  });
  const tops = [];
  for (let x = 0; x < W; x += 1) {
    const moss = 2 + Math.floor(rnd(x, 9) * 2.4) + (rnd(x >> 1, 3) > 0.8 ? 2 : 0);
    let down = 0;
    for (let y = 0; y < H; y += 1) {
      down = rock(x, y) ? down + 1 : 0;
      if (!down) continue;
      if (down === 1) tops.push([x, y]);
      P.dot(x, y, down > moss ? strata(rock, x, y, base, size) : turf(x, down, moss));
    }
  }
  return { P, base: Math.round(base), stop, tops };
}

/** Writes the words small on a canvas of their own, and says which dots they cover. */
function letters(W, H, words, size) {
  const canvas = document.createElement('canvas');
  canvas.width = W;
  canvas.height = H;
  const g = canvas.getContext('2d', { willReadFrequently: true });
  g.font = `800 ${size}px ${FONT.text}`;
  g.textBaseline = 'alphabetic';
  g.fillStyle = '#000';
  const { fontBoundingBoxAscent: up, fontBoundingBoxDescent: down } = g.measureText('H');
  let base = 0;
  let stop;
  words.forEach(({ text, x, y, h }, i) => {
    const line = y + (h - up - down) / 2 + up;
    const word = i === words.length - 1 ? text.replace(/\.$/, '') : text;
    g.fillText(word, x, line);
    if (word !== text) {
      const after = x + g.measureText(word).width + g.measureText('.').width / 2;
      stop = [Math.round(after), Math.round(line)];
    }
    base = Math.max(base, line);
  });
  const { data } = g.getImageData(0, 0, W, H);
  const rock = (x, y) => x >= 0 && y >= 0 && x < W && y < H && data[(y * W + x) * 4 + 3] > 120;
  return { rock, base, stop };
}

/** Sandstone in beds, lit from the left and darker towards the ground. */
function strata(rock, x, y, base, size) {
  const wave = y + Math.round(Math.sin(x * 0.13) * 1.6 + rnd(x >> 2, 4) * 1.4);
  const bed = ((wave % 11) + 11) % 11;
  const up = clamp((base - y) / (size * 0.75), -0.4, 1);
  let v = 2.35 - up * 0.9 + (rnd(x >> 1, wave >> 1) - 0.5) * 0.8;
  if (bed < 2) v += 1.15;
  if (bed === 5) v += 0.5;
  if (!rock(x + 1, y)) v += 1.4;
  else if (!rock(x + 2, y)) v += 0.6;
  if (!rock(x - 1, y)) v -= 1.3;
  else if (!rock(x - 2, y)) v -= 0.5;
  if (!rock(x, y + 1)) v += 1.2;
  return pickInk(ROCK, v, x, y);
}

function turf(x, down, moss) {
  if (down === 1) return INK.G;
  if (down === 2) return rnd(x, 2) > 0.4 ? INK.G : INK.g;
  return down === moss ? INK.i : INK.h;
}
