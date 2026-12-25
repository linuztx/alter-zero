// What is up there without anybody on it: a black sky, hills, craters, boulders
// and dust. The sun is low on the left, and there is no air to soften a shadow.
// See docs/distribution/website.md *How it is drawn*.
import { DUST, NIGHT, shades } from '../paints.js';
import { clamp, grain, ink, lerp, mixInk, pickInk, rnd } from '../pixels.js';

const SHADOW = ink('#2b2640');
const STARS = shades('#ffffff', '#ffd9b0', '#a9c8ff');
const TWINKLE = ink('#5c6a9c');

/** The heights of a rough line, one for each of `W` columns, through `points` of [share of the way across, height]. */
export function skyline(W, points, rough, seed) {
  const line = new Float32Array(W);
  let n = 0;
  for (let x = 0; x < W; x += 1) {
    const k = x / W;
    while (n < points.length - 2 && k > points[n + 1][0]) n += 1;
    const [[from, low], [to, high]] = [points[n], points[n + 1]];
    let v = lerp(low, high, clamp((k - from) / (to - from || 1), 0, 1));
    let [size, often] = [rough, 0.045];
    for (let octave = 0; octave < 4; octave += 1) {
      const q = x * often + seed * 17;
      const i = Math.floor(q);
      v += (lerp(rnd(i, seed + octave), rnd(i + 1, seed + octave), q - i) - 0.5) * size * 2;
      often *= 2.3;
      size *= 0.52;
    }
    line[x] = v;
  }
  return line;
}

export function star(P, x, y, bright, i, foot) {
  P.dot(x, y, mixInk(STARS[i % 3], NIGHT[1], 0.15 + bright * 0.7));
  if (bright >= 0.05) return;
  for (const [dx, dy] of [[-1, 0], [1, 0], [0, -1], [0, 1]]) if (y + dy < foot) P.dot(x + dx, y + dy, TWINKLE);
}

/**
 * The sky from row `y0` down to `y1`, with `dense` stars to a dot of it, and none in the `clear` boxes, where words go.
 * It gets a little lighter over the `tall` rows down to the horizon, unless it is `flat`.
 */
export function space(P, y0, y1, { seed = 0, tall = y1 - y0, flat = false, dense = 0.0052, clear = [] } = {}) {
  for (let y = y0; y < y1; y += 1) {
    for (let x = 0; x < P.w; x += 1) P.dot(x, y, pickInk(NIGHT, flat ? 0 : ((y - y0) / tall) * 3 - 0.4, x, y));
  }
  const n = Math.round(P.w * (y1 - y0) * dense);
  for (let i = 0; i < n; i += 1) {
    const [x, y] = [rnd(i, 1 + seed) * P.w, y0 + rnd(i, 2 + seed) * (y1 - y0)];
    const hidden = clear.some(([left, top, w, h]) => x > left - 2 && x < left + w + 2 && y > top - 2 && y < top + h + 2);
    if (!hidden) star(P, x, y, rnd(i, 3 + seed), i, y1);
  }
}

/** How far a crater's rim reaches, in radii. */
const RIM = 1.7;

/**
 * The ground, seen from a little above, from the row that `top` gives for each
 * column down to the foot of the sheet. The eye is over column `eye`, `high`
 * says how far up it is, `back` how far behind the foot of the picture and `zoom`
 * how close it looks. There are as many small `craters` as it is told, and `big`
 * ones where they are listed as [across, away, radius], but none that touch a
 * `clear` box. The `swept` boxes are smooth, `feather` dots in from their edge.
 * `tone` is how dark flat ground is, and `fall` how much darker it gets for each
 * row nearer by.
 */
export function dust(P, { top, eye = P.w / 2, high = 211, back = 3.4, zoom = 232, seed = 0, craters = 130, big = [], clear = [], swept = [], feather = 9, tone = 1.7, fall = 0.026 }) {
  const { w: W, h: H } = P;
  const [lean, tip] = [new Float32Array(W * H), new Float32Array(W * H)];
  const [first, last] = [Math.min(...top), Math.max(...top)];
  const away = (down) => high / (down + back);
  const holes = [...big];
  const near = away(H - first);
  for (let i = 0; i < craters; i += 1) {
    const z = near * 1.02 + rnd(i, 3 + seed) ** 2 * 44;
    const across = ((rnd(i, 1 + seed) * W * 1.1 - W * 0.05 - eye) / zoom) * z;
    holes.push([across, z, (0.05 + rnd(i, 2 + seed) ** 4 * 0.3) * (0.8 + z * 0.045)]);
  }
  for (const [across, z, r] of holes) {
    const R = r * RIM;
    const nearest = high / Math.max(0.5, z - R) - back;
    const farthest = high / (z + R) - back;
    const [px, wide] = [eye + (across * zoom) / z, (R * zoom) / z];
    if (clear.some(([x, y, w, h]) => px + wide > x && px - wide < x + w && first + nearest > y && first + farthest < y + h)) continue;
    for (let y = Math.max(0, Math.floor(first + farthest)); y <= Math.min(H - 1, Math.ceil(last + nearest)); y += 1) {
      const row = away(Math.max(0.1, y - first));
      const from = Math.max(0, Math.floor(eye + ((across - R) * zoom) / row) - 3);
      const to = Math.min(W - 1, Math.ceil(eye + ((across + R) * zoom) / row) + 3);
      for (let x = from; x <= to; x += 1) {
        const down = y - top[x];
        if (down < 0) continue;
        const own = away(down);
        const [a, b] = [(((x - eye) * own) / zoom - across) / r, (own - z) / r];
        const q = Math.sqrt(a * a + b * b);
        if (q >= RIM) continue;
        // The floor is a bowl, and the rim a slope the other way
        const steep = q < 1 ? 0.68 + 0.4 * q * q : (-0.2857 * (1 - (q - 1) / 0.7)) / q;
        lean[y * W + x] += a * steep;
        tip[y * W + x] += b * steep;
      }
    }
  }
  for (let x = 0; x < W; x += 1) {
    for (let y = Math.max(0, Math.ceil(top[x])); y < H; y += 1) {
      const down = y - top[x];
      const z = away(down);
      const X = ((x - eye) * z) / zoom;
      const [long, slow] = [Math.cos(X * 1.4 + z * 0.5), Math.cos(X * 0.42 - z * 0.33 + 2)];
      const k = y * W + x;
      const n = rnd(x, y);
      let v = tone - (lean[k] + long * 0.042 + slow * 0.034) * 6.4 + (tip[k] + long * 0.015 - slow * 0.026) * 1.6 + down * fall;
      if (n > 0.95) v += 1;
      else if (n < 0.03) v -= 1;
      v = clamp(v, 0, 7.9);
      for (const [left, above, w, h] of swept) {
        const inside = Math.min(x - left, left + w - x, (y - above) * 1.4, (above + h - y) * 1.4);
        if (inside > feather) v = 1;
        else if (inside > 0) v = lerp(v, 1.02, inside / feather);
      }
      P.d[k] = pickInk(DUST, v, x, y);
    }
  }
}

/** Hills along the horizon `top`, `tall` dots high in each column. */
export function hills(P, top, tall) {
  for (let x = 0; x < P.w; x += 1) {
    const foot = top[x] + 1;
    const head = Math.round(foot - tall[x]);
    const slope = tall[Math.min(P.w - 1, x + 5)] - tall[Math.max(0, x - 5)];
    for (let y = Math.max(0, head); y < foot; y += 1) P.dot(x, y, pickInk(DUST, clamp(3.2 - slope * 0.42 + (y - head) * 0.09, 0.8, 6.4), x, y));
  }
}

/** The shadow of something at `x`, `y`: `long` dots to the right, and `thick` to either side of it. */
export function shadow(P, x, y, long, thick, c = SHADOW) {
  const [left, mid] = [Math.round(x), Math.round(y)];
  for (let j = -thick; j <= thick; j += 1) {
    const cut = Math.round((Math.abs(j) / (thick + 0.6)) ** 2 * long * 0.3);
    for (let i = -2 + cut; i < long - cut; i += 1) P.dot(left + i, mid + j, c);
  }
}

/** A boulder that lies at `y`, with its middle over `x`. */
export function boulder(P, x, y, w, h) {
  const [mid, foot] = [Math.round(x), Math.round(y)];
  const wide = Math.max(3, Math.round(w));
  const tall = Math.max(2, Math.round(h));
  shadow(P, mid + 1, foot, Math.round(wide * 1.2 + 2), tall > 4 ? 1 : 0);
  for (let j = 0; j < tall; j += 1) {
    const k = (tall - j - 0.5) / tall;
    const half = (wide / 2) * Math.sqrt(1 - k * k * 0.9);
    const [from, to] = [Math.round(mid - half), Math.round(mid + half)];
    for (let i = from; i < to; i += 1) {
      const q = (i - from + 0.5) / (to - from) + (1 - k) * 0.3;
      let step = 6;
      if (i === from || (j === 0 && q < 0.5)) step = 0;
      else if (q < 0.4) step = 2;
      else if (q < 0.75) step = 4;
      P.dot(i, foot - tall + 1 + j, DUST[step]);
    }
  }
}

/** How long kicked dust is in the air, in ms. */
const FLIGHT = 620;

/** Dust that was kicked up at `x`, `y` `age` ms ago. Without air it flies like a thrown ball, and lies down again all at once. */
export function kick(P, x, y, age, grains, far, seed = 1) {
  if (age < 0 || age > FLIGHT) return;
  const k = age / FLIGHT;
  for (let i = 0; i < grains; i += 1) {
    const reach = (0.35 + rnd(i, 2) * 0.65) * far;
    const X = x + (rnd(i, seed) < 0.5 ? -1 : 1) * reach * k * (1 + rnd(i, 4));
    const Y = y - reach * 0.55 * k * (1 - k) * 4 * (0.5 + rnd(i, 5));
    P.dot(X, Y, DUST[1 + (i % 4)]);
    if (i % 3 === 0) P.dot(X + 1, Y, DUST[3]);
  }
}

/** Light of one colour round a place, `r` dots far and `k` strong. It only shows on what is there. */
export function halo(P, x, y, r, c, k) {
  for (let b = Math.max(0, Math.floor(y - r)); b <= Math.min(P.h - 1, y + r); b += 1) {
    for (let a = Math.max(0, Math.floor(x - r)); a <= Math.min(P.w - 1, x + r); a += 1) {
      const d = Math.hypot(a - x, b - y) / r;
      const own = P.at(a, b);
      if (d >= 1 || !own) continue;
      const share = Math.floor(k * (1 - d) ** 2 * 7 + grain(a, b) * 0.9) / 7;
      if (share > 0) P.dot(a, b, mixInk(own, c, Math.min(share, 0.95)));
    }
  }
}
