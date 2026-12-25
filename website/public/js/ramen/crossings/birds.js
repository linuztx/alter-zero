// The first way across: over the wires, where the sparrows sit. See
// docs/distribution/website.md *The page*.
import { INK, shades } from '../../paints.js';
import { ease, lerp } from '../../pixels.js';
import { LIT, sky, stars, towers } from '../night.js';
import { strand } from '../noodle.js';

const [WALL, EDGE] = shades('#171334', '#282150');
/** Where the poles are, as shares of the width, and where the sparrows sit. */
const POLES = [0.24, 0.76];
const SEATS = [0.33, 0.41, 0.46, 0.58, 0.64];

const SITS = ['..KKKK.....', '.KBBBBK....', 'KyKWBWBKKK.', '.KWWWWBbbbK', '.KWWWWWBKK.', '..KKKKKK...', '...y..y....'];
const PECKS = ['...........', '....KKKK...', '..KKBBbbKK.', '.KBBWWWBbbK', '.KKWKWWWKK.', 'KyKKKKKKK..', '....y..y...'];
const FLIES = ['.KK.....KK.', 'KBbK...KbBK', '.KBbKKKbBK.', '..KbBBBbK..', '.KyKWWWK...', '....KKK....'];

export class Birds {
  constructor() {
    /** How far each of them still is from settling down again. */
    this.up = SEATS.map(() => 0);
  }

  alley(P) {
    const { w: W, h: H } = P;
    sky(P, H + 16);
    stars(P, H + 10, W / 6, 40);
    towers(P, H, 51, { wall: WALL, edge: EDGE, lights: LIT, low: 6, high: 22, wide: 30, lit: 0.1 });
    for (const pole of POLES) {
      const x = Math.round(W * pole);
      P.rect(x - 1, 5, 4, H, INK.K);
      P.rect(x, 5, 2, H, INK.N);
      P.rect(x - 11, 9, 24, 3, INK.K);
      P.rect(x - 10, 10, 22, 1, INK.n);
      for (const out of [-9, 10]) {
        P.rect(x + out - 1, 6, 3, 3, INK.K);
        P.dot(x + out, 7, INK.S);
      }
    }
    for (const down of [12, 18]) {
      for (let x = 0; x < W; x += 1) {
        const k = ((((x / W - POLES[0]) / (POLES[1] - POLES[0])) % 1) + 1) % 1;
        P.dot(x, down + 16.8 * k * (1 - k), INK.K);
      }
    }
  }

  play(P, { t, from, to, pointer, eaten }) {
    const { w: W, h: H } = P;
    const [a, b] = POLES.map((pole) => Math.round(W * pole));
    const sag = (x) => {
      const k = (x - a) / (b - a);
      return 8 + (k > 0 && k < 1 ? 52 * k * (1 - k) : 0);
    };
    if (!eaten) {
      const path = [[from, 0], [from - 1, 3]];
      for (let i = 1; i <= 6; i += 1) path.push([lerp(from, b, i / 6), 3 + Math.sin((i / 6) * Math.PI) * 5 + (i / 6) * 5]);
      for (let i = 1; i <= 20; i += 1) path.push([lerp(b, a, i / 20), sag(lerp(b, a, i / 20))]);
      for (let i = 1; i <= 8; i += 1) path.push([lerp(a, to, ease(i / 8)), 8 + (H - 8) * (i / 8) ** 1.5]);
      strand(P, path);
    }
    SEATS.forEach((seat, i) => {
      const x = Math.round(W * seat);
      const y = eaten ? 18 : sag(x) - 1;
      const scared = pointer && Math.hypot(pointer.x - x, pointer.y - y) < 16;
      this.up[i] = scared ? 1 : Math.max(0, this.up[i] - 0.05);
      const high = this.up[i];
      let art = SITS;
      if (high > 0.02 && Math.floor(t / 70) % 2) art = FLIES;
      else if (!high && i === 2 && Math.floor(t / 300) % 7 < 2) art = PECKS;
      P.art(art, INK, x - 5, y - 7 - Math.sin((high * Math.PI) / 2) * 9, i % 2 === 1);
    });
  }
}
