// What is down there in the dark, painted as if the sun reached it: `cave.js`
// decides how much of it is ever seen. See docs/distribution/website.md *The page*.
import { INK } from '../paints.js';
import { Pix, ink, pickInk, rnd } from '../pixels.js';

const ramp = (...hexes) => hexes.map(ink);

const WATER = ramp('#14707a', '#0f5e6b', '#0b4d5c', '#093f4e', '#073443');
const RIDGE = ramp('#1b6670', '#12505e', '#0c3f4e');
const STONE = ramp('#c4d6c6', '#93b3ab', '#658e8e', '#446d75', '#2f5260', '#203c4b');
const MOSS = ramp('#8fe39a', '#3f9a6a', '#23684f');
const SAND = ramp('#ffe3a3', '#eac27a', '#c79a5b', '#957149', '#664f3f', '#43383a');
const CORAL = ramp('#ffd0bf', '#ff9a84', '#ff6f59', '#d94b48');
const PINK = ramp('#ffe0ef', '#ff9dc2', '#e35d95', '#a83a78');
const VIOLET = ramp('#e6dcff', '#b39cff', '#8468dd', '#5a43ab');
const SHELL = ramp('#fff0d8', '#e8bfa8', '#b98382', '#7c5566');
const LINING = ramp('#ffb3c7', '#d87ba0', '#8f4b7a');

/** Roughness, the same in every painting: a number from -0.5 to 0.5 for two dots by two. */
const rough = (x, y) => rnd(x >> 1, y >> 1) - 0.5;

/** How far down the sand begins at `x`, in a picture `W` by `H`. */
export function ground(x, W, H, small) {
  const u = (x / W) * (small ? 5 : 12);
  const dunes = Math.sin(u * 1.3 + 1) * 3.4 + Math.sin(u * 2.9) * 2 + Math.sin(u * 6.1 + 2) * 1.1;
  return H * (small ? 0.8 : 0.74) + dunes * (small ? 0.8 : 1.5);
}

export function reef(W, H, small) {
  const P = new Pix(W, H);
  const sand = (x) => ground(x, W, H, small);
  for (let y = 0; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) P.dot(x, y, pickInk(WATER, (y / H) * 4 + Math.sin(x * 0.05) * 0.3, x, y));
  }
  ridge(P);
  if (small) {
    stoneZero(P, W * 0.5, H * 0.47, 30, 37);
  } else {
    stoneZero(P, W * 0.43, H * 0.46, 37, 47);
    column(P, (W * 0.165) | 0, sand, 58);
    stump(P, (W * 0.205) | 0, sand, 34);
    stump(P, (W * 0.6) | 0, sand, 26);
    column(P, (W * 0.705) | 0, sand, 66);
  }
  seabed(P, sand);
  fan(P, W * 0.045, sand, 9, CORAL);
  fan(P, W * 0.3, sand, 8, PINK);
  fan(P, W * 0.555, sand, 7, CORAL);
  fan(P, W * 0.895, sand, 10, VIOLET);
  if (!small) fan(P, W * 0.845, sand, 6, PINK);
  worms(P, (W * 0.33) | 0, sand, 4);
  if (!small) worms(P, (W * 0.925) | 0, sand, 5);
  clam(P, (W * (small ? 0.8 : 0.79)) | 0, sand);
  return P;
}

function ridge(P) {
  for (let x = 0; x < P.w; x += 1) {
    const top = P.h * 0.56 + Math.sin(x * 0.03 + 2) * 7 + Math.sin(x * 0.09) * 3 + rough(x, 1) * 2;
    for (let y = Math.max(0, top | 0); y < P.h; y += 1) P.dot(x, y, pickInk(RIDGE, (y - top) / 18, x, y));
  }
}

/** The big one, leaning a little, and moss along the top of it. */
function stoneZero(P, cx, cy, rx, ry) {
  const [cos, sin] = [Math.cos(0.16), Math.sin(0.16)];
  for (let y = 0; y < P.h; y += 1) {
    for (let x = Math.max(0, (cx - rx - 14) | 0); x < Math.min(P.w, cx + rx + 14); x += 1) {
      const [dx, dy] = [x - cx, y - cy];
      const X = dx * cos + dy * sin;
      const Y = dy * cos - dx * sin;
      const outer = Math.hypot(X / rx, Y / ry);
      const inner = Math.hypot(X / (rx - 15), Y / (ry - 16));
      if (outer > 1 || inner < 1) continue;
      // Cut from fourteen blocks
      const block = (Math.atan2(Y, X) / (2 * Math.PI)) * 14;
      const joint = Math.abs(block - Math.floor(block) - 0.5) > 0.468;
      const edge = (outer > 0.955 ? 1.6 : 0) - (inner < 1.12 ? 0.9 : 0);
      const shade = 1.9 + (X / rx + Y / ry) * 1.15 + edge + rough(x, y) * 0.9;
      P.dot(x, y, joint ? STONE[5] : pickInk(STONE, shade, x, y));
      const mossy = Y < -ry * 0.55 && outer > 0.9 && rnd(x >> 1, 7) > 0.42;
      if (mossy) P.dot(x, y, pickInk(MOSS, 1 + rough(x, y) * 2, x, y));
    }
  }
}

/** One of the temple's columns, `h` tall, with its capital. */
function column(P, x, sand, h) {
  const bottom = sand(x) + 3;
  shaft(P, x, bottom, h, (i, y) => (y < 5 ? 6 : 5) >= Math.abs(i), (y) => (y > 4 && y < 7 ? 1.4 : 0));
  P.rect(x - 8, bottom - h - 3, 17, 4, STONE[1]);
}

/** One that has lost its top. */
function stump(P, x, sand, h) {
  shaft(P, x, sand(x) + 3, h, (i, y) => (y < 5 ? rnd(i, 3) * 6 <= y : Math.abs(i) <= 5), () => 0);
}

function shaft(P, x, bottom, h, there, shadow) {
  for (let y = (bottom - h) | 0; y < bottom; y += 1) {
    const down = y - bottom + h;
    for (let i = -6; i <= 6; i += 1) {
      if (!there(i, down)) continue;
      const shade = 1 + (i + 5) * 0.32 + (i & 1 ? 0.7 : 0) + rough(x + i, y) * 0.6 + shadow(down);
      P.dot(x + i, y, pickInk(STONE, shade, x + i, y));
    }
  }
}

function seabed(P, sand) {
  for (let x = 0; x < P.w; x += 1) {
    const top = sand(x);
    for (let y = top | 0; y < P.h; y += 1) {
      const ripple = Math.sin((x + y * 2) * 0.22) > 0.8 ? 0.8 : 0;
      P.dot(x, y, pickInk(SAND, (y - top) * 0.13 + rough(x, y) * 0.9 + ripple - (y - top < 1 ? 0.6 : 0), x, y));
    }
  }
}

/** Fan coral: every branch ends in three shorter ones. */
function fan(P, x, sand, length, inks) {
  const grow = (x0, y0, angle, l, more) => {
    if (more < 0 || l < 1.5) return;
    const x1 = x0 + Math.cos(angle) * l;
    const y1 = y0 + Math.sin(angle) * l;
    P.line(x0, y0, x1, y1, inks[Math.min(3, more)]);
    if (more > 1) P.line(x0 + 1, y0, x1 + 1, y1, inks[3]);
    [-0.52, 0.06, 0.5].forEach((turn, i) => grow(x1, y1, angle + turn + (rnd(x0 | 0, i) - 0.5) * 0.5, l * 0.72, more - 1));
  };
  grow(x, sand(x) + 2, -Math.PI / 2, length, 4);
}

const PLUME = ['.R.R.', 'RERER', '.RER.'];

/** Tube worms, `n` of them, with their plumes out. */
function worms(P, x, sand, n) {
  for (let i = 0; i < n; i += 1) {
    const left = x + i * 4;
    const h = 8 + rnd(i, x) * 11;
    const top = sand(left) + 2 - h;
    P.rect(left, top, 3, h, INK.C);
    P.rect(left + 2, top, 1, h, TUBE_SHADE);
    P.art(PLUME, INK, left - 1, top - 3);
  }
}

const TUBE_SHADE = ink('#c7ad88');

/** Wide open, for Gem to sit in. */
function clam(P, x, sand) {
  const y = sand(x) + 2;
  const rib = (i) => (i + 40) % 5 < 1;
  for (let j = 0; j < 7; j += 1) {
    const half = 13 - Math.round(j * j * 0.22);
    for (let i = -half; i <= half; i += 1) P.dot(x + i, y - 5 + j, pickInk(SHELL, j * 0.35 + (rib(i) ? 1 : 0), x + i, j));
  }
  for (let j = 0; j < 15; j += 1) {
    const half = Math.round(14 * Math.sqrt(1 - (1 - j / 15) ** 2 * 0.94));
    for (let i = -half; i <= half; i += 1) {
      const lip = Math.abs(i) > half - 2 || j < 2;
      P.dot(x + i, y - 24 + j, lip ? SHELL[1] : pickInk(LINING, 0.3 + (rib(i) ? 0.9 : 0) + j * 0.1, x + i, j));
    }
  }
}
