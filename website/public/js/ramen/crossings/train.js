// The sixth way across: the last train goes over, and everything on the line
// blows about. See docs/distribution/website.md *The page*.
import { INK, TINT, shades } from '../../paints.js';
import { lerp, rnd } from '../../pixels.js';
import { LIT, halo, sky, stars, towers } from '../night.js';
import { strand } from '../noodle.js';

const [WALL, EDGE, BRIDGE, RAIL, ARCH, SIDE, STRIPE] = shades('#171334', '#2a2358', '#241d4a', '#6a5aa8', '#110e26', '#d9e3ee', '#3f8f6a');

const [CARS, LONG] = [5, 46];
/** How many ms the train takes for a dot. */
const PACE = 5.4;
const RIDERS = ['bloom', 'twin', 'gem', 'skiter'];

export class Train {
  alley(P) {
    const { w: W, h: H } = P;
    sky(P, H + 6);
    stars(P, H, W / 7, 90);
    towers(P, H, 81, { wall: WALL, edge: EDGE, lights: LIT, low: 12, high: 25, wide: 25, lit: 0.15 });
    P.rect(0, H - 12, W, 12, BRIDGE);
    P.rect(0, H - 12, W, 1, RAIL);
    P.rect(0, H - 11, W, 1, INK.K);
    for (let x = 0; x < W; x += 26) {
      P.disc(x + 13, H + 2, 9, ARCH);
      P.rect(x + 4, H - 1, 19, 2, ARCH);
    }
    for (let x = 5; x < W; x += 60) {
      P.rect(x, 3, 1, H - 15, INK.K);
      P.rect(x, 6, 9, 1, INK.K);
    }
    P.rect(0, 8, W, 1, INK.K);
  }

  play(P, { t, still, from, to, eaten }) {
    const { w: W, h: H } = P;
    const long = CARS * LONG + 10;
    const x = still ? Math.round(W * 0.2) : Math.round(W + 20 - ((t / PACE) % (W + long + 260)));
    const here = x < W && x + long > 0;
    if (here) this.cars(P, x, H - 29);
    if (eaten) return;
    const path = [[from, 0]];
    for (let i = 1; i <= 40; i += 1) {
      const k = i / 40;
      const across = lerp(from, to, k);
      const blown = here && across > x - 30 && across < x + long + 60;
      const wave = Math.sin(k * 26 - t / 90) * (blown ? 3.4 : here ? 0.5 : 0.075);
      path.push([across, 9 * Math.min(1, k * 8) + 3 * Math.sin(k * Math.PI) + wave + (H - 9) * Math.max(0, (k - 0.9) * 10) ** 1.6]);
    }
    path.push([to, H + 1]);
    strand(P, path);
  }

  cars(P, x, top) {
    for (let i = 0; i < CARS; i += 1) {
      const left = x + i * LONG;
      P.rect(left, top, 45, 16, INK.K);
      P.rect(left + 1, top + 1, 43, 14, SIDE);
      P.rect(left + 1, top + 1, 43, 1, INK.W);
      P.rect(left + 1, top + 11, 43, 2, STRIPE);
      P.rect(left + 1, top + 14, 43, 1, INK.d);
      for (let k = 0; k < 4; k += 1) {
        P.rect(left + 4 + k * 10, top + 4, 7, 6, INK.K);
        P.rect(left + 5 + k * 10, top + 5, 5, 4, INK.Y);
        if (rnd(i, k) > 0.5) P.rect(left + 6 + k * 10, top + 7, 3, 2, TINT[RIDERS[Math.floor(rnd(k, i + 5) * 4)]]);
      }
    }
    P.rect(x - 1, top + 3, 2, 12, INK.K);
    P.rect(x + 1, top + 11, 2, 2, INK.Y);
    halo(P, x - 8, top + 12, 16, INK.Y, 0.7, 0.5);
  }
}
