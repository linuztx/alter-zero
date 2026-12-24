// One tall painting behind the whole page: the water, darker with every row,
// and the light of the porthole spilling into it.
// See docs/distribution/website.md *The page*.
import { SEA } from '../paints.js';
import { Pix, grain, ink, pickInk } from '../pixels.js';

/** The picture behind the glass is mostly violet, and so is the water in front of it. */
const GLOW = ['#10143a', '#1c1a57', '#2c2478', '#40309a'].map(ink);

export class Water {
  constructor(dive, canvas) {
    this.dive = dive;
    this.canvas = canvas;
    this.glass = dive.root.querySelector('.glass');
    dive.stage.play(canvas, 0, () => this.draw());
  }

  draw() {
    const { dive, canvas, glass } = this;
    const { dot: s, shade } = dive;
    const P = new Pix(Math.ceil(canvas.clientWidth / s), Math.ceil(canvas.clientHeight / s));
    for (let y = 0; y < P.h; y += 1) {
      const dark = shade(y * s);
      for (let x = 0; x < P.w; x += 1) P.dot(x, y, pickInk(SEA, dark, x, y));
    }
    if (glass) {
      const [left, top, w, h] = [dive.leftOf(glass), dive.topOf(glass), glass.clientWidth, glass.clientHeight].map((v) => v / s);
      glow(P, left, top, w, h, s < 4 ? 16 : 34);
    }
    canvas.width = P.w;
    canvas.height = P.h;
    canvas.getContext('2d').drawImage(P.canvas(), 0, 0);
  }
}

/** Light round a box, for `reach` dots on every side of it. */
function glow(P, left, top, w, h, reach) {
  for (let y = Math.max(0, (top - reach) | 0); y < top + h + reach; y += 1) {
    for (let x = Math.max(0, (left - reach) | 0); x < Math.min(P.w, left + w + reach); x += 1) {
      const away = Math.hypot(Math.max(left - x, x - left - w, 0), Math.max(top - y, y - top - h, 0));
      const light = 1 - away / reach;
      if (light > 0 && light * light * 1.2 > grain(x, y)) P.dot(x, y, pickInk(GLOW, light * 3.2, x + 2, y + 1));
    }
  }
}
