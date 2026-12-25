// Things near the visitor are twice the size, with their corners filled in
// rather than blocky. See docs/distribution/website.md *How it is drawn*.
import { Pix } from '../pixels.js';

const [WIDE, HIGH] = [76, 48];
const bench = new Pix(WIDE, HIGH);
/** Where on the bench a figure stands: his middle, and the ground under him. */
const [MID, FOOT] = [WIDE / 2, HIGH - 4];

/** Lays a sheet on another at twice its size. A dot between two alike joins them, so that a slope stays one. */
export function twice(P, sheet, x, y) {
  const at = (i, j) => (i < 0 || j < 0 || i >= sheet.w || j >= sheet.h ? 0 : sheet.d[j * sheet.w + i]);
  for (let j = 0; j < sheet.h; j += 1) {
    for (let i = 0; i < sheet.w; i += 1) {
      const [own, up, left, right, down] = [at(i, j), at(i, j - 1), at(i - 1, j), at(i + 1, j), at(i, j + 1)];
      if (!own && !up && !left && !right && !down) continue;
      const corner = (a, b, c, d) => (a === b && b !== c && a !== d ? a : own);
      const four = [corner(left, up, right, down), corner(up, right, left, down), corner(left, down, up, right), corner(down, right, left, up)];
      four.forEach((c, k) => { if (c) P.dot(x + i * 2 + (k & 1), y + j * 2 + (k >> 1), c); });
    }
  }
}

/** Has `paint(P, x, y)` draw a figure with its middle over `x` and its feet at `y`, with `u` dots to a dot of its own: 1 far away, 2 close by. */
export function near(P, x, y, u, paint) {
  if (u === 1) {
    paint(P, Math.round(x), Math.round(y));
    return;
  }
  bench.clear();
  paint(bench, MID, FOOT);
  twice(P, bench, Math.round(x) - MID * 2, Math.round(y) - FOOT * 2);
}
