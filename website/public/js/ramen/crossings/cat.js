// The second way across: the cat has been watching it for a while, and somebody
// swings on it. See docs/distribution/website.md *The page*.
import { DOZE } from '../../mascots.js';
import { INK, shades } from '../../paints.js';
import { ease, ink, lerp, pickInk, rnd } from '../../pixels.js';
import { cat, guest } from '../folk.js';
import { halo } from '../night.js';
import { strand } from '../noodle.js';
import { huh } from './huh.js';

const BRICK = shades('#4b3f78', '#3d3266', '#302755', '#241d44');
const [JOINT, PAPER, SHINE, GROUND, KERB] = shades('#1a1536', '#ffcf7a', '#ffe9b0', '#17122e', '#5a4c90');

/** How often the cat gives it a push, and how long its paw is out. */
const [PUSH, PAW] = [1500, 220];

export class Cat {
  constructor() {
    /** How far the swing is out, how fast it goes, and which push was the last. */
    this.out = 0;
    this.speed = 0;
    this.pushes = 0;
  }

  alley(P, foot) {
    const { w: W, h: H } = P;
    for (let y = 0; y < H; y += 1) {
      const row = Math.floor(y / 5);
      for (let x = 0; x < W; x += 1) {
        const along = x + (row & 1) * 6;
        const joint = y % 5 === 0 || along % 12 === 0;
        P.dot(x, y, joint ? JOINT : pickInk(BRICK, 1 + rnd(Math.floor(along / 12), row) * 1.4 + (y / H) * 0.8, x, y));
      }
    }
    halo(P, W * 0.5, 6, 74, ink('#ffb060'), 0.6, 0.5);
    for (const window of [0.16, 0.84]) {
      const x = Math.round(W * window);
      P.rect(x - 14, 5, 28, 18, INK.K);
      P.rect(x - 13, 6, 26, 16, PAPER);
      P.rect(x - 13, 6, 26, 3, SHINE);
      P.rect(x - 1, 6, 2, 16, INK.K);
      P.rect(x - 13, 13, 26, 1, INK.K);
      P.rect(x - 16, 23, 32, 2, INK.N);
    }
    P.rect(0, foot, W, H - foot, GROUND);
    P.rect(0, foot, W, 1, KERB);
    const mid = Math.round(W / 2);
    for (const [x, w] of [[mid - 30, 22], [mid + 14, 18]]) {
      P.rect(x, foot - 9, w, 9, INK.K);
      P.rect(x + 1, foot - 8, w - 2, 8, INK.b);
      P.rect(x + 1, foot - 5, w - 2, 1, INK.N);
      P.rect(x + 1, foot - 8, w - 2, 1, INK.B);
    }
  }

  play(P, { t, still, foot, from, to, pointer, eaten }) {
    const { w: W, h: H } = P;
    const mid = Math.round(W / 2);
    const push = Math.floor(t / PUSH);
    if (!still && push !== this.pushes) {
      this.pushes = push;
      this.speed += pointer ? 1.6 : 0.9;
    }
    this.speed = (this.speed - this.out * 0.05) * 0.965;
    this.out += this.speed;
    if (!eaten) {
      const path = [[from, 0]];
      for (let i = 1; i <= 8; i += 1) path.push([lerp(from, mid - 34, ease(i / 8)), Math.sin((i / 8) * Math.PI) * 5 + (3 * i) / 8]);
      for (let i = 1; i <= 14; i += 1) {
        const hang = Math.sin((i / 14) * Math.PI);
        path.push([mid - 34 + (i / 14) * 48 + this.out * hang * 2.2, 3 + hang * 15]);
      }
      for (let i = 1; i <= 8; i += 1) path.push([lerp(mid + 14, to, ease(i / 8)), 3 + Math.sin((i / 8) * Math.PI) * 6 + (H - 3) * (i / 8) ** 3]);
      strand(P, path);
    }
    cat(P, mid - 26, foot - 18);
    if (eaten) huh(P, mid - 22, foot - 38, t);
    else if (!still && (t % PUSH < PAW || (pointer && Math.floor(t / 170) % 2))) {
      P.rect(mid - 16, foot - 17, 6, 3, INK.K);
      P.rect(mid - 15, foot - 16, 5, 2, INK.o);
      P.dot(mid - 11, foot - 16, INK.W);
    }
    // The hooks it hangs on
    for (const x of [mid - 34, mid + 14]) {
      P.rect(x - 2, 1, 5, 2, INK.K);
      P.rect(x - 1, 1, 3, 5, INK.K);
      P.rect(x, 1, 1, 4, INK.s);
    }
    guest(P, 'gem', mid + 15, foot - 20, 1, !still && Math.floor(t / 240) % 11 === 0 ? DOZE.gem : undefined);
  }
}
