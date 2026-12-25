// The fifth way across: somebody else wants it. See
// docs/distribution/website.md *The page*.
import { DOZE } from '../../mascots.js';
import { INK, shades } from '../../paints.js';
import { ease, ink, lerp } from '../../pixels.js';
import { guest } from '../folk.js';
import { LIT, halo, sky, towers } from '../night.js';
import { strand } from '../noodle.js';
import { stranger } from '../strangers.js';
import { huh } from './huh.js';

const [WALL, EDGE] = shades('#1b1640', '#2f2760');

/** Where the yeti, Bloom and Sprout stand, in dots from the middle: closer together where there is less room. */
const TEAMS = [[120, [-50, 12, 30]], [180, [-57, 17, 37]], [Infinity, [-60, 32, 54]]];

export class Tug {
  alley(P, foot) {
    const { w: W, h: H } = P;
    sky(P, H + 40);
    towers(P, H, 71, { wall: WALL, edge: EDGE, lights: LIT, low: 10, high: 26, wide: 26, lit: 0.12 });
    for (let x = 0; x < W; x += 1) {
      const k = (x / 64) % 1;
      P.dot(x, 3 + 24 * k * (1 - k), INK.K);
    }
    for (let i = 0; i < W / 32; i += 1) {
      const x = 16 + i * 32;
      halo(P, x, 10.5, 13, ink('#ff7a3c'), 0.7);
      P.disc(x, 10.5, 3.4, INK.K);
      P.disc(x, 10.5, 2.4, i % 2 ? INK.o : INK.t);
      P.dot(x, 10.5, INK.Y);
    }
    P.rect(0, foot, W, H - foot, INK.m);
    P.rect(0, foot, W, 1, INK.b);
    for (let x = 0; x < W; x += 13) P.rect(x, foot + 1, 1, H - foot, INK.M);
    P.rect(W / 2 - 1, foot, 2, H - foot, INK.y);
  }

  play(P, { t, still, foot, from, to, pointer, eaten }) {
    const { w: W, h: H } = P;
    const mid = Math.round(W / 2);
    const [yeti, bloom, sprout] = TEAMS.find(([wide]) => W < wide)[1];
    // Neither side is winning. Whoever watches makes one of them try harder
    let pull = 0;
    if (!still && !eaten) pull = Math.round(Math.sin(t / 1300) * 6 + Math.sin(t / 330) * 2 + (pointer ? Math.sign(pointer.x - mid || 1) * 7 : 0));
    const y = foot - 9;
    const lean = !eaten && Math.floor(t / 130) % 2 === 1;
    if (!eaten) {
      const [a, b] = [mid - 40 + pull, mid + bloom + 2 + pull];
      const path = [[from, 0]];
      for (let i = 1; i <= 10; i += 1) path.push([lerp(from, b + (W < 180 ? 20 : 30), ease(i / 10)), lerp(0, y, i / 10)]);
      path.push([b, y]);
      for (let i = 1; i <= 12; i += 1) path.push([lerp(b, a, i / 12), y + Math.sin((i / 12) * Math.PI) * 0.7]);
      path.push([a - 14, y + 1]);
      for (let i = 1; i <= 8; i += 1) path.push([lerp(a - 16, to, ease(i / 8)), lerp(y + 2, H, (i / 8) ** 1.4)]);
      strand(P, path);
      // A ribbon marks the middle of it
      P.rect(mid + pull - 1, y - 2, 3, 8, INK.K);
      P.rect(mid + pull, y - 1, 1, 6, INK.t);
      P.rect(mid + pull - 1, y + 3, 3, 3, INK.t);
    }
    const beat = still ? 0 : Math.floor(t / 420) % 14;
    let look = 1;
    if (eaten) look = 0;
    else if (beat > 10) look = -1;
    // It could do this in its sleep, and does
    stranger(P, 'fur', mid + yeti + (W < 180 ? 0 : 2) + pull, foot, { look, shut: beat > 5 && beat < 9 });
    for (const [who, x, up] of [['bloom', bloom, 11], ['sprout', sprout, 12]]) guest(P, who, mid + x + pull + lean, foot - up, 1, lean ? DOZE[who] : undefined);
    if (eaten) huh(P, mid + 40, foot - 30, t);
  }
}
