// The other rocket. It is still loading. See docs/distribution/website.md
// *How it is drawn*.
import { GLOW, HULL, INK, ramp, shades } from '../paints.js';
import { clamp, mixInk, pickInk } from '../pixels.js';
import { shadow } from './ground.js';

const PALE = [...HULL, INK.X];
const CHECK = shades('#5a5c74', '#44465e', '#33344a', '#222338', '#17182a', '#101120');
const NOSE = ramp('OopPR');
const [LIT_FIN, DARK_FIN] = [ramp('opP'), ramp('PRN')];
const BELL = ramp('sdDx');

/**
 * Standing at `y` with its left side at `x`, `w` dots wide. It goes on past the top of the sheet, or it ends at row `top` in a red nose.
 * Returns its `screen` as [left, top, width, height] and its `ports` as [middle, middle, radius].
 */
export function giant(P, x, y, w, top) {
  const size = (v) => Math.round((v * w) / 62);
  shadow(P, x + size(8), y + size(4), size(120), size(5));
  fins(P, x, y, w, size);
  hull(P, x, y, w, top, size);
  for (const nozzle of [6, 24, 42]) {
    for (let j = 0; j < size(11); j += 1) {
      const flare = j * 0.42;
      P.rect(x + size(nozzle) - flare, y - size(9) + j, size(14) + flare * 2, 1, INK.K);
      P.rect(x + size(nozzle) + 1 - flare, y - size(9) + j, size(14) - 2 + flare * 2, 1, pickInk(BELL, nozzle / 20 + j * 0.05, nozzle, j));
    }
  }
  const screen = [x + size(7), y - size(86), size(48), size(27)];
  const [left, head, wide, tall] = screen;
  P.rect(left - 1, head - 1, wide + 2, tall + 2, INK.K);
  P.rect(left, head, wide, tall, INK.M);
  P.rect(left, head, wide, 1, INK.m);
  const ports = [];
  for (let py = head - size(16); py > (top === undefined ? -6 : top + size(38)); py -= size(19)) {
    for (const across of [16, 40]) {
      const [cx, R] = [x + size(across), (4.6 * w) / 62];
      P.disc(cx, py, R + 1.2, INK.K);
      P.disc(cx, py, R, (a, b) => pickInk(GLOW, ((b - py + R) / R) * 0.95, a, b));
      ports.push([cx, py, R]);
    }
  }
  return { screen, ports };
}

function fins(P, x, y, w, size) {
  const tall = size(58);
  for (const lit of [true, false]) {
    const edge = lit ? x : x + w;
    for (let j = 0; j < tall; j += 1) {
      const half = size(2) + j * 0.46;
      const left = lit ? edge - half : edge - 2;
      let c = pickInk(DARK_FIN, (j / tall) * 1.5, edge, j);
      if (lit) c = j < 2 ? INK.O : pickInk(LIT_FIN, 0.5 + (j / tall) * 1.2 + (j % size(12) > size(12) - 3 ? 0.8 : 0), edge, j);
      P.rect(left, y - tall + j, half + 2, 1, INK.K);
      P.rect(left + 1, y - tall + j, half, 1, c);
    }
  }
}

function hull(P, x, y, w, top, size) {
  for (let i = 0; i < w; i += 1) {
    const round = Math.abs(i / w - 0.3) * 6.2 + (i / w > 0.3 ? 0.5 : 0);
    const off = Math.abs(i + 0.5 - w / 2);
    for (let j = Math.max(0, top ?? 0); j < y - size(8); j += 1) {
      const up = y - j;
      /** How far down from its tip this is. */
      const down = top === undefined ? Infinity : j - top;
      const half = (w / 2) * (down < size(46) ? Math.sqrt(1 - (1 - down / size(46)) ** 2) : 1);
      if (off > half) continue;
      const odd = Math.floor(i / (w / 6)) & 1;
      const dark = (up > size(44) && up < size(58) && odd) || (up > size(30) && up <= size(44) && !odd);
      const seam = up % size(37);
      let c = pickInk(dark ? CHECK : PALE, Math.min(round, dark ? 4.9 : 5.9), x + i, j);
      if (i === 0 || i === w - 1 || off > half - 1.2 || down === 0 || down === size(30)) c = INK.K;
      else if (down < size(30)) c = pickInk(NOSE, Math.min(round * 0.9, 3.9), x + i, j);
      else if (seam === size(23)) c = mixInk(c, INK.K, 0.45);
      else if (seam === size(23) - 1 && !dark) c = mixInk(c, INK.w, 0.5);
      P.dot(x + i, j, c);
    }
  }
}

/** What its screen says, one after the other. */
export const SIGNS = ['LOADING', 'STILL LOADING', 'NEARLY', 'LOADING AGAIN'];

const [BLOCKS, BEAT, BEATS] = [9, 520, 44];

/** How far it is at time `t`: how many blocks are `lit`, `of` how many. It gets to the last one and thinks of something else. */
export function progress(t, still = false) {
  const beat = still ? 7 : Math.floor(t / BEAT) % BEATS;
  const done = Math.min(BLOCKS - 1, Math.floor(beat / 4));
  return {
    lit: done + (beat % 2),
    of: BLOCKS,
    says: SIGNS[still ? 0 : Math.floor(t / BEAT / BEATS) % SIGNS.length],
  };
}

/** The blocks on its screen. The words are type, on a canvas of their own. */
export function sign(P, [x, y, w, h], t, still) {
  const { lit, of } = progress(t, still);
  const wide = Math.floor((w - 8) / of);
  const [left, top] = [Math.round(x + (w - wide * of) / 2), Math.round(y + h * 0.6)];
  for (let i = 0; i < of; i += 1) P.rect(left + i * wide, top, wide - 1, Math.round(h * 0.24), i < lit ? INK.Q : INK.m);
}

/** What it says, set in type on the pen `g`, as big as the screen has room for; `s` pixels to the dot. */
export function words(g, [x, y, w, h], s, says, font) {
  const size = h * s * 0.4;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  g.font = `600 ${size}px ${font}`;
  const room = (w - 8) * s;
  g.font = `600 ${clamp((size * room) / g.measureText(says).width, 1, size)}px ${font}`;
  g.fillStyle = '#8ff0d8';
  g.fillText(says, (x + w / 2) * s, (y + h * 0.33) * s);
}
