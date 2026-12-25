// What comes down, what the street makes of it, and what goes up again as steam.
// See docs/distribution/website.md *How it is drawn*.
import { INK, FONT } from '../paints.js';
import { clamp, grain, ink, mixInk, rnd } from '../pixels.js';

const [WET, KERB, RIPPLE, DROP] = [ink('#120f28'), ink('#3a3064'), ink('#cfe4ff'), ink('#bcd6ff')];

/** A flat ring, as points round its middle. */
const RING = Array.from({ length: 16 }, (_, i) => [Math.cos(i / 2.55), Math.sin(i / 2.55) * 0.38]);

/** Where a street of `w` by `h` dots has puddles: 1 for each dot of one. */
export function puddles(w, h) {
  const map = new Uint8Array(w * h);
  for (let y = 0; y < h; y += 1) {
    for (let x = 0; x < w; x += 1) map[y * w + x] = Math.sin(x * 0.045 + y * 0.21) + Math.sin(x * 0.021 - y * 0.13 + 2) > -0.25 ? 1 : 0;
  }
  return map;
}

/**
 * The street from `foot` down: whatever stands above it, upside down and running.
 * `drops` make rings on it, except where it is `dry`.
 */
export function reflect(P, foot, t, { wet = puddles(P.w, P.h - foot), drops = false, dry = () => false } = {}) {
  const { w: W, h: H, d: dots } = P;
  const sway = Float32Array.from({ length: W }, (_, x) => Math.sin(x * 0.06) * 1.4);
  for (let y = foot; y < H; y += 1) {
    const down = y - foot;
    const row = Math.max(0, Math.round(foot - 2 - down * 1.75)) * W;
    const far = 0.6 + down * 0.09;
    const beat = down * 0.9 + t / 320;
    for (let x = 0; x < W; x += 1) {
      if (!down) {
        dots[y * W + x] = KERB;
        continue;
      }
      const above = dots[row + clamp(x + Math.round(Math.sin(beat + sway[x]) * far), 0, W - 1)];
      const murk = (wet[down * W + x] ? 0.34 : 0.7) + down * 0.007 + (grain(x, y) - 0.5) * 0.12;
      dots[y * W + x] = mixInk(above, WET, clamp(murk, 0, 0.92));
    }
  }
  if (!drops) return;
  for (let i = 0; i < W / 12; i += 1) {
    const at = t / 420 + rnd(i, 71);
    const n = Math.floor(at);
    const age = at % 1;
    const [x, y] = [rnd(i + n * 31, 5) * W, foot + 4 + rnd(i + n * 17, 6) * (H - foot - 7)];
    if (dry(x, y)) continue;
    for (const [a, b] of RING) {
      const [rx, ry] = [x + a * age * 5, y + b * age * 5];
      if (ry > foot) P.dot(rx, ry, mixInk(P.at(rx, ry) || INK.K, RIPPLE, 0.5 * (1 - age)));
    }
  }
}

/** `count` drops on their way down to `foot`, slanted by the wind. None falls where it is `dry`. */
export function rain(P, foot, t, count, dry = () => false) {
  const span = foot + 60;
  for (let i = 0; i < count; i += 1) {
    const speed = 0.16 + rnd(i, 8) * 0.12;
    const top = ((rnd(i, 7) * span + t * speed) % span) - 30;
    const left = rnd(i, 6) * (P.w + foot * 0.2) - top * 0.18;
    const long = 4 + rnd(i, 9) * 5;
    for (let k = 0; k < long; k += 1) {
      const [x, y] = [left - k * 0.18, top + k];
      if (y > foot || dry(x, y)) break;
      const own = P.at(x, y);
      if (own) P.dot(x, y, mixInk(own, DROP, 0.34));
    }
  }
}

const PUFFS = '°oO@*~';

/** Steam, in type: each of its `puffs` is a character that swells, drifts `wide` to either side and goes out `tall` pixels up. */
export function steam(g, x, y, { puffs, wide, tall, size, tone = '255, 244, 226' }, t) {
  g.font = `700 ${size}px ${FONT.code}`;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  for (let i = 0; i < puffs; i += 1) {
    const k = (t / 3400 + i / puffs + rnd(i, x) * 0.1) % 1;
    const solid = 0.95 * Math.sin(Math.min(1, 0.12 + k * 0.94) * Math.PI);
    g.fillStyle = `rgba(${tone}, ${solid.toFixed(3)})`;
    g.fillText(PUFFS[(i + Math.floor(k * 5)) % PUFFS.length], x + Math.sin(k * 5 + i * 2.1 + t / 900) * wide * (0.35 + k) + k * size * 1.2, y - k * tall);
  }
}
