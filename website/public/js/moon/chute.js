// Parachutes, in the air and after that. See docs/distribution/website.md *How it is drawn*.
import { INK, ramp, shades } from '../paints.js';
import { clamp, ink, lerp, pickInk } from '../pixels.js';

const SAIL = shades('#ffffff', '#f3ece6', '#d8ccd4', '#a99bb4');
const SILK = ramp('OopP');
const LINE = ink('#e8dfe8');

/** One gore is white, the next is orange. */
const gore = (n) => (n % 2 ? SILK : SAIL);
const GORES = 7;
/** Where the lines are tied to the rim, from its middle. */
const TIES = [-1, -0.62, -0.2, 0.2, 0.62, 1];

/**
 * A parachute with its rim on the row `y`, `wide` dots to either side of `x` and
 * `high` over it. Every gore of it sags a little. If there is something `below`
 * it, its lines run down to that.
 */
export function chute(P, x, y, wide, high, below) {
  const [mid, rim] = [Math.round(x), Math.round(y)];
  const [rx, ry] = [Math.max(2, Math.round(wide)), Math.max(2, high)];
  if (below) for (const k of TIES) P.line(mid + k * rx, rim - 1, ...below, LINE);
  for (let i = -rx; i <= rx; i += 1) {
    const u = i / (rx + 0.5);
    const at = (Math.asin(u) / Math.PI + 0.5) * GORES;
    const n = Math.floor(at);
    const top = Math.round(rim - Math.sqrt(1 - u * u) * ry);
    const low = Math.round(rim - Math.sin((at - n) * Math.PI) * Math.min(2.4, ry * 0.2));
    for (let j = top; j <= low; j += 1) {
      const edge = j === top || j === low || Math.abs(i) === rx;
      P.dot(mid + i, j, edge ? INK.K : pickInk(gore(n), clamp(0.2 + (u + 0.7) * 1.25 + ((j - top) / (ry + 1)) * 0.7, 0, 3), mid + i, j));
    }
  }
}

/** What is left of the `n`th of them on the water: `half` dots to either side, and it moves with the waves. */
export function spread(P, x, y, half, { n = 0, t = 0, still = false } = {}) {
  for (let i = -half; i <= half; i += 1) {
    const u = i / half;
    const high = Math.round(Math.sqrt(1 - u * u) * 3);
    const wave = still ? 0 : Math.round(Math.sin(t / 700 + i * 0.3 + n) * 0.7);
    P.rect(x + i, y - high + wave - 1, 1, high + 2, INK.K);
    P.rect(x + i, y - high + wave, 1, high, pickInk(gore(Math.floor((u + 1) * 3.5)), 1 + u, i, n));
  }
}

/** His three: which side of him each one is on, how much higher it flies and how big it is. */
const THREE = [[-1, -2, 0.92], [1, 0, 0.92], [0, -9, 1]];
/** How wide and how high the biggest is, how far apart they fly and how high over him. */
const sizes = (small) => (small ? [17, 13, 20, 24] : [23, 18, 29, 30]);
/** How far they are ever to either side of where he comes down, with him swinging under them, and over the neck of his capsule. */
export const reach = (small) => (small ? { across: 46, over: 46 } : { across: 60, over: 57 });

/**
 * All of them over the neck of his capsule, which is at `x`, `y`. `open` says how
 * far they have unfolded, from 0 to 1. After that the wind takes them, `down` of
 * the way to the water beside him, on the row `sea`.
 */
export function three(P, x, y, { open, down, sea, small, t, still }) {
  const [wide, high, apart, up] = sizes(small);
  THREE.forEach(([side, higher, size], n) => {
    const [rx, ry] = [wide * size * lerp(0.3, 1, open), high * size * lerp(0.5, 1, open)];
    const wind = still ? 0 : Math.sin(t / 800 + n) * 1.2 * (1 - down);
    const [flies, over] = [x + side * apart * open + wind, y - up * lerp(0.7, 1, open) + higher];
    const [lies, low] = [x + (small ? 26 + n * 7 : 44 + n * 17), sea + n * 4];
    if (down < 1) chute(P, lerp(flies, lies, down), lerp(over, low, down), lerp(rx, rx * 0.8, down), lerp(ry, 3, down), down > 0.5 ? undefined : [Math.round(x), y]);
    else spread(P, lies, low, Math.round(rx * 0.8), { n, t, still });
  });
}
