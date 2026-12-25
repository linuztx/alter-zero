// The visitor's own light: a small cold spark that goes where the pointer goes,
// and what can only be read by it. See docs/distribution/website.md *The page*.
import { FONT, INK } from '../paints.js';
import { clamp, rnd } from '../pixels.js';
import { within } from '../stage.js';
import { HUE, lamp } from './light.js';

/** A finger has nothing to say about where it is after this many ms. */
const FRESH = 2600;

export class Wisp {
  constructor(page, box) {
    this.page = page;
    this.box = box;
    /** Whether it is with the visitor rather than wandering. */
    this.mine = false;
  }

  /** Moves it on by a frame in a scene of `w` by `h` CSS pixels, which is what `x` and `y` are in too. */
  fly(w, h, t, still) {
    this.x ??= w * 0.55;
    this.y ??= h * 0.3;
    if (still) {
      this.mine = false;
      this.x = w * 0.62;
      this.y = h * 0.16;
      return;
    }
    const { pointer } = this.page;
    const fresh = pointer.mouse || performance.now() - pointer.t < FRESH;
    const [x, y] = fresh ? within(this.box, pointer) : [-1, -1];
    this.mine = x >= 0 && y >= 0 && x <= w && y <= h;
    const to = this.mine
      ? { x, y, haste: 0.4 }
      : { x: w * (0.52 + 0.4 * Math.sin(t / 5200 + w)), y: h * (0.36 + 0.26 * Math.sin(t / 3700 + 1)), haste: 0.05 };
    this.x += (to.x - this.x) * to.haste;
    this.y += (to.y - this.y) * to.haste;
  }

  /** The light it gives, in dots of `s` pixels. */
  light(s, reach, strength = 0.85) {
    return lamp(this.x / s, this.y / s, reach, strength, HUE.wisp);
  }

  draw(P, s, t) {
    const x = Math.round(this.x / s);
    const y = Math.round(this.y / s);
    const twinkle = Math.floor(t / 110) % 4;
    P.rect(x, y, 2, 2, INK.W);
    for (const [a, b] of [[-2, 0], [3, 1], [0, -2], [1, 3]]) P.dot(x + a, y + b, INK.U);
    if (twinkle % 2) {
      const far = twinkle > 1 ? 1 : 0.7;
      for (const [a, b] of [[-3, -3], [4, -3], [-3, 4], [4, 4]]) P.dot(x + a * far, y + b * far, INK.u);
    }
  }
}

/**
 * Words somebody scratched into the wall. They show only as far as the light of
 * `lamps` falls on them, each with an `x`, `y`, `reach` and `strength` in CSS
 * pixels; `base` is how much of them can be made out in the dark.
 */
export function scratch(g, text, x, y, lamps, { tilt = 0, size = 15, base = 0 } = {}) {
  g.save();
  g.translate(x, y);
  g.rotate(tilt);
  g.font = `600 ${size}px ${FONT.code}`;
  g.textAlign = 'left';
  g.textBaseline = 'middle';
  const wide = g.measureText('m').width;
  [...text].forEach((letter, i) => {
    let seen = base;
    for (const one of lamps) seen += one.strength * clamp(1 - Math.hypot(one.x - x - i * wide, one.y - y) / one.reach, 0, 1) * 1.5;
    if (letter === ' ' || seen < 0.03) return;
    const clear = Math.min(1, seen);
    const down = rnd(i, x) * 1.6;
    g.fillStyle = `rgb(7 7 13 / ${(clear * 0.8).toFixed(2)})`;
    g.fillText(letter, i * wide, 2 + down);
    g.fillStyle = `rgb(222 232 248 / ${(clear * 0.92).toFixed(2)})`;
    g.fillText(letter, i * wide, down);
  });
  g.restore();
}
