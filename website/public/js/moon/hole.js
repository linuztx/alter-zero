// A black hole. What is in it stays in it. See docs/distribution/website.md
// *How it is drawn*.
import { GLOW, INK } from '../paints.js';
import { grain, pickInk } from '../pixels.js';

/** How far its ring of light goes, in radii. */
const RING = 2.5;

/** One `r` dots across from its middle, with a ring that is seen nearly from the side and turns with `t`. */
export function hole(P, x, y, r, t) {
  const far = r * RING;
  const turned = t / 900;
  for (let v = -Math.ceil(r * 1.7); v <= r * 1.7; v += 1) {
    for (let u = -Math.ceil(far); u <= far; u += 1) {
      const d = Math.hypot(u, v);
      const [X, Y] = [x + u, y + v];
      if (d < r) {
        P.dot(X, Y, d > r - 1.2 ? INK.o : INK.K);
        continue;
      }
      const rim = d < r + 2.6 ? 1.5 - (d - r) / 2.6 : 0;
      const e = Math.hypot(u / far, v / (r * 0.62));
      const disc = e < 1 && e > 0.3 ? (1 - e) * 1.9 : 0;
      const light = Math.max(rim, disc);
      if (light <= 0) continue;
      const swirl = Math.sin(Math.atan2(v / 0.25, u) * 3 + d * 0.5 - turned * 5) * 0.24;
      const k = light + swirl - (u > 0 ? 0.16 : -0.12);
      if (k > grain(X & 3, Y & 3) * 0.75 + 0.05) P.dot(X, Y, pickInk(GLOW, (1.15 - k) * 3.3, X, Y));
    }
  }
  // The near side of the ring crosses in front
  for (let u = -Math.ceil(far); u <= far; u += 1) {
    const k = 1 - Math.abs(u) / far;
    const deep = r * 0.2 * (0.35 + k * 0.75);
    for (let j = 0; j < deep; j += 1) {
      if (k + Math.sin(u * 0.35 - turned * 7) * 0.15 <= grain((x + u) & 3, j & 3) * 0.5) continue;
      P.dot(x + u, y + r * 0.16 + j, j === 0 && Math.abs(u) < far * 0.7 ? INK.Y : pickInk(GLOW, 1 + (j / deep) * 1.4 + (1 - k) * 1.1, x + u, y + j));
    }
  }
}
