// The others, on the road up the hill with everything they need: a bundle for
// every 12.3 MiB of memory at idle. See docs/distribution/website.md *The page*.
import { AGENTS, BENCH } from '../facts.js';
import { FONT } from '../paints.js';
import { clamp, ease, lerp, rnd } from '../pixels.js';
import { bundle, mule } from './props.js';

/** What a mule can carry. */
const LOAD = 6;

/** An agent's memory in bundles as big as Alter Zero's, which is one. */
export const bundlesOf = (agent) => Math.round(BENCH.memory.values[agent] / BENCH.memory.values[0]);

/** The train from its head back, in dots: a flag before each agent's mules. */
export const TRAIN = (() => {
  const flags = [];
  const mules = [];
  let x = 0;
  for (const agent of [1, 2, 3]) {
    flags.push({ label: AGENTS[agent], x: x - 4 });
    for (let left = bundlesOf(agent); left > 0; left -= LOAD) {
      mules.push({ x, load: Math.min(LOAD, left), seed: flags.length + mules.length });
      x -= 30;
    }
    x -= 22;
  }
  return { flags, mules, long: -x };
})();

/** How strong the wind is, from 0 to 1, `age` ms after somebody asked for it. */
export function windAt(age) {
  if (age < 0) return 0;
  if (age < 300) return age / 300;
  if (age < 2300) return 1;
  return Math.max(0, 1 - (age - 2300) / 1300);
}

/** By when every bundle is back on its mule. */
export const CALM_AGAIN = 4300;

/** Where a bundle is that belongs at `x`, `y`: blown off, down on the road at `ground`, and brought back. */
export function blown(age, id, x, y, ground) {
  const off = age - 260 - rnd(id, 1) * 500;
  if (off <= 0 || age >= CALM_AGAIN) return [x, y];
  const k = clamp(off / 1500, 0, 1);
  const back = clamp((age - 3000 - rnd(id, 7) * 700) / 560, 0, 1);
  const landed = ground - 3 - rnd(id, 4) * 5;
  const high = Math.sin(k * Math.PI) * (24 + rnd(id, 3) * 46);
  return [
    lerp(x + (24 + rnd(id, 2) * 90) * k, x, ease(back)),
    lerp(lerp(y, landed, k * k) - high, y, ease(back)) - Math.sin(back * Math.PI) * 16,
  ];
}

/** Draws whoever is on this part of the road, `walked` dots along it, and returns their flags as [label, x, y]. */
export function caravan(P, { road, walked, t, age, wind }) {
  const base = road + 9;
  const round = Math.max(TRAIN.long + 26, P.w + 90);
  /** The road joins up at both ends, out of sight: whoever has left on the right comes in again on the left. */
  const on = (x) => {
    const at = (P.w * (P.w > 260 ? 0.815 : 0.8) + x + walked) % round;
    const seen = at > P.w + 40 ? at - round : at;
    return seen < -44 || seen > P.w + 16 ? undefined : seen;
  };
  for (const { x, load, seed } of TRAIN.mules) {
    const at = on(x);
    if (at === undefined) continue;
    mule(P, at, base, wind > 0.1 ? undefined : (walked / 11 + seed * 0.37) % 1, {
      t, seed, blink: Math.floor(t / 300 + seed * 3) % 13 === 0, ear: Math.floor(t / 260 + seed * 5) % 17 === 0,
    });
    for (let i = 0; i < load; i += 1) {
      const id = seed * 6 + i;
      const [X, Y] = blown(age, id, at + 1 + (i % 3) * 6, base - 19 - Math.floor(i / 3) * 5, base);
      bundle(P, Math.round(X), Math.round(Y), id);
    }
  }
  return TRAIN.flags.map(({ label, x }) => [label, on(x), base - 33]).filter(([, at]) => at !== undefined).map(([label, at, y]) => [label, at + 14, y]);
}

/** An agent's name on a flag at `x`, `y` in CSS pixels. Its letters ride the waves of the cloth. */
export function flag(g, label, x, y, s, wind, t) {
  g.font = `700 16px ${FONT.text}`;
  g.textAlign = 'left';
  g.textBaseline = 'middle';
  const long = Math.ceil((g.measureText(label).width + 22) / s) * s;
  const left = Math.round(x / s) * s;
  const top = Math.round(y / s) * s;
  const high = 7 * s;
  const wave = (i) => Math.round(Math.sin(i / 26 - t / (300 - wind * 200)) * (0.4 + wind * 1.6) * Math.min(1, i / 40)) * s;
  g.fillStyle = '#12211f';
  g.fillRect(left - s, top - s, s, 14 * s);
  g.fillRect(left + long, top - s, s, high + 2 * s);
  for (let i = 0; i < long; i += s) {
    g.fillStyle = '#12211f';
    g.fillRect(left + i, top + wave(i) - s, s, high + 2 * s);
    g.fillStyle = '#fff6d8';
    g.fillRect(left + i, top + wave(i), s, high);
  }
  g.fillStyle = '#12211f';
  let i = 11;
  for (const letter of label) {
    g.fillText(letter, left + i, top + high / 2 + 1 + wave(i));
    i += g.measureText(letter).width;
  }
}
