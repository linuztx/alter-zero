// The app's own screen, wherever the page shows it. See
// docs/distribution/website.md *The page*.
import { say } from '../page.js';

/** A terminal scrolls by whole lines: what no longer fits goes from the top, and the banner goes first. */
export function tidy(screen) {
  const roll = screen.querySelector('.roll');
  const lines = [...roll.querySelectorAll('.hello, .tale[data-on=true] .ln')];
  for (const line of lines) line.hidden = false;
  for (const line of lines) {
    if (roll.offsetHeight <= screen.clientHeight) return;
    line.hidden = true;
  }
}

/** A braille cell starts here, and a bit for each of its eight dots counts up from that. */
const BRAILLE = 0x2800;
/** Its two lowest dots are the floor. */
const FLOOR = 192;
/** The dots of a cell's left and right half, from the top down. */
const HALVES = [[1, 2, 4, 64], [8, 16, 32, 128]];
/** How long the ball takes one way, and for one hop, in ms, and how many half cells it goes. */
const [WAY, HOP, FAR] = [1200, 600, 14];

/** The app's spinner called gravity, `t` ms in: a ball hopping along eight cells and back. */
export function gravity(element, t) {
  const cells = [...element.children];
  const there = (t % (WAY * 2)) / WAY;
  const k = there > 1 ? 2 - there : there;
  const at = Math.floor(k * FAR);
  const fall = (t % HOP) / HOP;
  const low = 3 - Math.round(8 * fall * (1 - fall));
  const bits = cells.map(() => FLOOR);
  for (const half of [at, at + 1]) bits[half >> 1] |= HALVES[half & 1][low] | HALVES[half & 1][low - 1];
  const ink = `rgb(137 ${Math.floor(220 - 40 * k)} ${Math.floor(235 + 15 * k)})`;
  cells.forEach((cell, i) => {
    say(cell, String.fromCharCode(BRAILLE + bits[i]));
    cell.style.color = i === at >> 1 || i === (at + 1) >> 1 ? ink : '';
  });
}
