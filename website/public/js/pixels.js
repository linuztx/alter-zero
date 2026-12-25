// Fat pixels: a `Pix` is a small sheet of colours that is blown up without
// smoothing. See docs/distribution/website.md *How it is drawn*.
import { blocks } from './mascots.js';

export const clamp = (v, low, high) => (v < low ? low : v > high ? high : v);

/** 0 to 1, slow at both ends. */
export const ease = (k) => (k < 0 ? 0 : k > 1 ? 1 : k * k * (3 - 2 * k));

export const lerp = (a, b, k) => a + (b - a) * k;

/** The same "random" number for the same pair, so a painting comes out the same every time. */
export const rnd = (a, b) => {
  const s = Math.sin(a * 127.1 + b * 311.7) * 43758.5453;
  return s - Math.floor(s);
};

/** Noise without corners, between 0 and 1. */
export const smooth = (x, y, seed) => {
  const [i, j] = [Math.floor(x), Math.floor(y)];
  const [u, v] = [ease(x - i), ease(y - j)];
  const row = (k) => lerp(rnd(i, k + seed), rnd(i + 1, k + seed), u);
  return lerp(row(j), row(j + 1), v);
};

/** `#rrggbb` as the one number a canvas keeps for that pixel. */
export const ink = (hex) => {
  const n = parseInt(hex.slice(1), 16);
  return ((255 << 24) | ((n & 255) << 16) | (n & 0xff00) | (n >> 16)) >>> 0;
};

export const mixInk = (a, b, k) => {
  const channel = (shift) => (((a >> shift) & 255) * (1 - k) + ((b >> shift) & 255) * k) | 0;
  return ((255 << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0)) >>> 0;
};

const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

/** The weave: a threshold between 0 and 1 for each place on a 4 by 4 tile. */
export const grain = (x, y) => (BAYER[(y & 3) * 4 + (x & 3)] + 0.5) / 16;

/** The shade `v` steps along a ramp of inks; a shade between two is a weave of both. */
export const pickInk = (ramp, v, x, y) => {
  const top = ramp.length - 1.001;
  const at = clamp(v, 0, top);
  const step = at | 0;
  return at - step > grain(x, y) ? ramp[step + 1] : ramp[step];
};

export class Pix {
  constructor(w, h) {
    this.w = w;
    this.h = h;
    this.d = new Uint32Array(w * h);
  }

  dot(x, y, c) {
    x |= 0;
    y |= 0;
    if (x >= 0 && y >= 0 && x < this.w && y < this.h) this.d[y * this.w + x] = c;
  }

  at(x, y) {
    x |= 0;
    y |= 0;
    return x >= 0 && y >= 0 && x < this.w && y < this.h ? this.d[y * this.w + x] : 0;
  }

  rect(x, y, w, h, c) {
    x |= 0;
    y |= 0;
    const right = Math.min(this.w, x + (w | 0));
    const bottom = Math.min(this.h, y + (h | 0));
    for (let j = Math.max(0, y); j < bottom; j += 1) {
      for (let i = Math.max(0, x); i < right; i += 1) this.d[j * this.w + i] = c;
    }
  }

  line(x0, y0, x1, y1, c) {
    const n = Math.max(Math.abs(x1 - x0), Math.abs(y1 - y0), 1);
    for (let i = 0; i <= n; i += 1) {
      this.dot(Math.round(x0 + ((x1 - x0) * i) / n), Math.round(y0 + ((y1 - y0) * i) / n), c);
    }
  }

  /** A disc of one ink, or of whatever `c` gives for each place in it. */
  disc(cx, cy, r, c) {
    for (let y = Math.floor(cy - r); y <= cy + r; y += 1) {
      for (let x = Math.floor(cx - r); x <= cx + r; x += 1) {
        if ((x - cx) ** 2 + (y - cy) ** 2 <= r * r) this.dot(x, y, typeof c === 'function' ? c(x, y) : c);
      }
    }
  }

  /** The same, but `rx` dots to either side and `ry` up and down. */
  oval(cx, cy, rx, ry, c) {
    for (let y = Math.floor(cy - ry); y <= cy + ry; y += 1) {
      for (let x = Math.floor(cx - rx); x <= cx + rx; x += 1) {
        if (((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2 <= 1) this.dot(x, y, typeof c === 'function' ? c(x, y) : c);
      }
    }
  }

  /** A box with an edge, lit from above: `ramp` is its light, its own colour and its shade. */
  box(x, y, w, h, [light, own, shade], edge) {
    this.rect(x, y, w, h, edge);
    this.rect(x + 1, y + 1, w - 2, h - 2, own);
    this.rect(x + 1, y + 1, w - 2, 1, light);
    this.rect(x + 1, y + h - 2, w - 2, 1, shade);
    this.rect(x + w - 2, y + 2, 1, h - 3, shade);
  }

  /** A sprite typed as rows of letters; a letter with no ink is left clear. */
  art(rows, inks, x, y, flipped = false) {
    x = Math.round(x);
    y = Math.round(y);
    rows.forEach((row, j) => {
      for (let i = 0; i < row.length; i += 1) {
        const c = inks[row[i]];
        if (c) this.dot(x + (flipped ? row.length - 1 - i : i), y + j, c);
      }
    });
  }

  /**
   * One of the app's mascots, `u` dots to a quarter cell. `tint` is an ink, or gives one for how far across he is.
   * A `seam` goes round him and into his eyes, so that he stands out from whatever is behind.
   */
  mascot(art, x, y, u, tint, seam) {
    const left = Math.round(x);
    const top = Math.round(y);
    if (seam) for (const [i, j] of [[-u, 0], [u, 0], [0, -u], [0, u]]) this.mascot(art, left + i, top + j, u, seam);
    for (const [bx, by, bw, bh] of blocks(art)) {
      for (let i = 0; i < bw * u; i += 1) {
        const c = typeof tint === 'function' ? tint((bx * u + i) / (18 * u)) : tint;
        this.rect(left + bx * u + i, top + by * u, 1, bh * u, c);
      }
    }
  }

  /** Lays another sheet over this one; where that one is clear, this one shows. */
  paste(sheet, x, y, flipped = false) {
    x = Math.round(x);
    y = Math.round(y);
    for (let j = 0; j < sheet.h; j += 1) {
      for (let i = 0; i < sheet.w; i += 1) {
        const c = sheet.d[j * sheet.w + (flipped ? sheet.w - 1 - i : i)];
        if (c) this.dot(x + i, y + j, c);
      }
    }
  }

  clear() {
    this.d.fill(0);
  }

  /** Begins again as another sheet of the same size. */
  copy(sheet) {
    this.d.set(sheet.d);
  }

  /** Mixes `k` of an ink into everything that is on the sheet. */
  dim(c, k) {
    this.d.forEach((own, i) => {
      if (own) this.d[i] = mixInk(own, c, k);
    });
  }

  /** The sheet as a picture a canvas takes. The two share their dots, so it never has to be made again. */
  get image() {
    this.made ||= new ImageData(new Uint8ClampedArray(this.d.buffer), this.w, this.h);
    return this.made;
  }

  /** The sheet as a canvas, ready to be drawn at any size. */
  canvas() {
    if (!this.cv) {
      this.cv = document.createElement('canvas');
      this.cv.width = this.w;
      this.cv.height = this.h;
    }
    this.cv.getContext('2d').putImageData(this.image, 0, 0);
    return this.cv;
  }
}
