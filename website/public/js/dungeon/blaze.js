// The big fire of the cellar, which is made of letters: the name of whoever feeds
// it, over and over. See docs/distribution/website.md *The page*.
import { FONT } from '../paints.js';
import { clamp } from '../pixels.js';
import { FIRES, OILS } from './oils.js';

/** Under this a square of the fire is out, and up to these it is an ember, then a spark. */
const OUT = 0.05;
const EMBER = 0.1;
const SPARK = 0.17;

const NAMES = Object.values(OILS).map(({ name }) => `${name.toLowerCase().replace(/ /g, '')}~`);
const COLOURS = Object.values(FIRES).map(({ css }) => css);

/**
 * Heat on a grid of `w` by `h` letters, the lowest row first. Each row takes it
 * from the one below, a little cooler and a little to the side, and a letter
 * keeps the colour of the oil that it came from. An oil is its place in `OILS`.
 */
export class Blaze {
  constructor(w, h) {
    this.w = w;
    this.h = h;
    this.heat = new Float32Array(w * h);
    this.oil = new Uint8Array(w * h);
  }

  /** Lets the fire climb a row, with as much heat from below as `feed`. */
  step(oil, feed, t) {
    const { w, h, heat, oil: oils } = this;
    const half = w / 2;
    const middle = (w - 1) / 2;
    for (let y = h - 1; y > 0; y -= 1) {
      const lean = Math.sin(t / 700 + y * 0.16) * 0.22 * (y / h);
      const gust = 0.16 * Math.sin(t / 900 + y * 0.2);
      for (let x = 0; x < w; x += 1) {
        const side = Math.floor(Math.random() * 3) - 1 + Number(Math.random() < gust);
        const from = (y - 1) * w + clamp(x + side, 0, w - 1);
        const narrow = ((x - middle) / half - lean) ** 2 * 0.2 * (y / h);
        heat[y * w + x] = Math.max(0, heat[from] - 0.006 - Math.random() * 0.05 - narrow);
        oils[y * w + x] = oils[from];
      }
    }
    for (let x = 0; x < w; x += 1) {
      const across = (x - middle) / half;
      const lit = Math.abs(across) < 0.94;
      heat[x] = lit ? feed * (1 - across * across * 0.34) * (0.8 + 0.16 * Math.sin(x * 0.8 + t / 620) + Math.random() * 0.12) : 0;
      oils[x] = oil;
    }
  }

  /** Writes it with the middle of its foot at `x`, `y`, a letter being `wide` by `high` pixels. */
  print(g, x, y, wide, high) {
    const { w, h, heat, oil } = this;
    // Setting a colour costs more than writing a letter, so those that share one go together
    const grounds = new Map();
    const letters = new Map();
    const put = (map, key, item) => (map.get(key) ?? map.set(key, []).get(key)).push(item);
    for (let j = 0; j < h; j += 1) {
      for (let i = 0; i < w; i += 1) {
        const hot = heat[j * w + i];
        if (hot < OUT) continue;
        const own = oil[j * w + i];
        const name = NAMES[own];
        const cold = Math.floor(clamp((1 - hot) * 5.4 - 0.3, 0, 5));
        const letter = hot > SPARK ? name[(i + j * 3) % name.length] : hot > EMBER ? '*' : '.';
        const at = [x + (i - (w - 1) / 2) * wide, y - (j + 0.5) * high];
        if (hot > 0.2) put(grounds, COLOURS[own][Math.min(5, cold + 2)], at);
        put(letters, COLOURS[own][cold], [letter, ...at]);
      }
    }
    g.globalAlpha = 0.5;
    for (const [colour, all] of grounds) {
      g.fillStyle = colour;
      for (const [left, top] of all) g.fillRect(left - wide / 2, top - high / 2, wide + 0.5, high + 0.5);
    }
    g.globalAlpha = 1;
    g.font = `700 ${Math.round(high * 0.96)}px ${FONT.code}`;
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    for (const [colour, all] of letters) {
      g.fillStyle = colour;
      for (const one of all) g.fillText(...one);
    }
  }
}
