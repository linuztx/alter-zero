// The third way across: it makes a fine skipping rope. See
// docs/distribution/website.md *The page*.
import { DOZE } from '../../mascots.js';
import { INK, shades } from '../../paints.js';
import { ease, ink, lerp } from '../../pixels.js';
import { guest } from '../folk.js';
import { type, typeWide } from '../letters.js';
import { LIT, halo, sky, towers } from '../night.js';
import { strand } from '../noodle.js';
import { huh } from './huh.js';

const [WALL, EDGE, GROUND, KERB] = shades('#1b1640', '#2f2760', '#2a2350', '#5a4c90');

/** How long the rope takes to go round, and how long when somebody watches. */
const [ROUND, FAST] = [900, 620];
/** The jump that goes wrong. */
const TRIPS = 13;

export class Skipping {
  constructor() {
    this.rounds = 0;
    this.at = undefined;
  }

  alley(P, foot) {
    const { w: W, h: H } = P;
    sky(P, H + 30);
    towers(P, H, 61, { wall: WALL, edge: EDGE, lights: LIT, low: 14, high: 32, wide: 34, lit: 0.14 });
    P.rect(0, foot, W, H - foot, GROUND);
    P.rect(0, foot, W, 1, KERB);
    const mid = Math.round(W / 2);
    for (const x of [mid - 66, mid + 66]) {
      if (x < 4 || x > W - 4) continue;
      halo(P, x, 6, 44, ink('#ffe08a'), 0.6, 0.8);
      P.rect(x - 1, 4, 3, foot - 4, INK.K);
      P.rect(x, 5, 1, foot - 5, INK.d);
      P.rect(x - 4, 2, 9, 4, INK.K);
      P.rect(x - 3, 3, 7, 2, INK.Y);
    }
  }

  play(P, { t, still, foot, from, to, pointer, eaten }) {
    const mid = Math.round(P.w / 2);
    if (!still) this.rounds += Math.min(80, t - (this.at ?? t)) / (pointer ? FAST : ROUND);
    this.at = t;
    const turn = (this.rounds % 1) * Math.PI * 2;
    const jump = Math.floor(this.rounds) % TRIPS;
    const trips = jump === TRIPS - 1;
    // Down in front of whoever skips, and up behind them
    const low = Math.cos(turn);
    const rope = () => {
      if (eaten) return;
      const hand = foot - 10;
      const path = [[from, 0]];
      for (let i = 1; i <= 9; i += 1) path.push([lerp(from, mid + 34, ease(i / 9)), lerp(0, hand, i / 9) + Math.sin((i / 9) * Math.PI) * 2]);
      for (let i = 1; i <= 16; i += 1) path.push([lerp(mid + 34, mid - 34, i / 16), hand + Math.sin((i / 16) * Math.PI) * low * (low > 0 ? 10 : 22) - (trips && low > 0.2 ? 2 : 0)]);
      for (let i = 1; i <= 9; i += 1) path.push([lerp(mid - 34, to, ease(i / 9)), lerp(hand, P.h, (i / 9) ** 1.6)]);
      strand(P, path);
    };
    if (low < 0) rope();
    guest(P, 'gem', mid - 9, foot - 12 - (eaten || trips ? 0 : Math.max(0, low) * 7), 1, trips ? DOZE.gem : undefined);
    if (low >= 0) rope();
    const bob = !eaten && Math.sin(turn) > 0 ? 1 : 0;
    guest(P, 'sprout', mid - 50, foot - 12 - bob);
    guest(P, 'bloom', mid + 32, foot - 11 - bob);
    if (eaten) {
      huh(P, mid - 45, foot - 30, t);
      huh(P, mid + 38, foot - 30, t);
      return;
    }
    const count = trips ? 'oops' : String(jump + 1);
    type(P, count, mid - typeWide(count, 16) / 2, 2, 16, INK.Y, INK.K);
  }
}
