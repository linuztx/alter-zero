// Memory, on the first floor: each agent stands on a bridge over the lava, which
// sags by what it holds while it waits. See docs/distribution/website.md *The page*.
import { BENCH } from '../facts.js';
import { CREST } from '../mascots.js';
import { INK, SEAM, TINT, shades } from '../paints.js';
import { clamp, ink, mixInk, pickInk, rnd } from '../pixels.js';
import { guide, knight } from './folk.js';
import { HUE, lamp } from './light.js';
import { STONE } from './stone.js';

/** How deep the heaviest of them hangs, in dots. */
const DEEPEST = { small: 25, wide: 46 };
/** How far above the floor the lava ends. */
const LAVA = 12;

/** How far down the middle of a bridge hangs with `value` MiB on it, in dots: one scale for all four. */
export const depthOf = (value, small) => (value / Math.max(...BENCH.memory.values)) * (small ? DEEPEST.small : DEEPEST.wide);

/** How high up a bridge is tied. */
const tied = ({ top }, small) => top + (small ? 32 : 37);

const DARK = shades('#4a3440', '#33242f', '#221823', '#150f19');

/** The crack in the hall that the bridges hang across, by day. */
export function chasm(P, { all, stage, cols }) {
  for (let i = 0; i < all.length; i += cols) {
    const { top, floor } = all[i];
    for (let y = top - 4; y < floor; y += 1) {
      const left = stage.x - 4 + Math.sin(y * 0.22) * 2 + rnd(y >> 1, 3) * 2;
      const right = stage.x + stage.w + 3 - Math.sin(y * 0.19) * 2 - rnd(y >> 1, 4) * 2;
      for (let x = 0; x < P.w; x += 1) {
        const inside = Math.min(x - left, right - x);
        if (inside > 0) P.dot(x, y, pickInk(DARK, clamp((floor - LAVA - y) / 26, 0, 2.6) + rnd(x >> 2, y >> 2) * 0.6, x, y));
        else if (inside > -4) P.dot(x, y, pickInk(STONE.hall, 1.2 + (4 + inside) * 0.5, x, y));
      }
    }
    // What is left of the ceiling
    for (let x = Math.ceil(stage.x - 2); x < stage.x + stage.w + 2; x += 1) {
      const low = top + 10 + rnd(x >> 2, 8) * 9 * Math.abs(Math.sin(x * 0.13));
      for (let y = top - 4; y < low; y += 1) P.dot(x, y, pickInk(STONE.hall, 3.2 + rnd(x, y), x, y));
    }
  }
}

export const lightBridges = ({ all, small }) => all.map(({ mid, floor }) => (
  { ...lamp(mid, floor - LAVA + 6, small ? 46 : 78, 0.8, HUE.lava), rests: true }));

const HOT = shades('#fff2a8', '#ffd24a', '#ff9340', '#ef6124', '#c23f1c', '#8a2a1e');

function lava(P, { stage, t }, floor) {
  const top = floor - LAVA;
  for (let x = Math.ceil(stage.x - 1); x < stage.x + stage.w + 1; x += 1) {
    const wave = top + Math.round(Math.sin(x * 0.13 + t / 900) * 0.8 + Math.sin(x * 0.05 - t / 1400));
    for (let y = wave; y < floor; y += 1) {
      const glow = Math.sin(x * 0.09 + y * 0.4 + t / 700) * 1.1 + (rnd(x >> 1, y) - 0.5) * 0.6;
      P.dot(x, y, pickInk(HOT, 1.2 + (y - top) * 0.34 + glow, x, y));
    }
  }
}

export function drawBridges(P, at) {
  const { all, cols, small, t, still } = at;
  rule(P, at);
  for (let i = 0; i < all.length; i += cols) lava(P, at, all[i].floor);
  for (const bay of all) {
    const { agent, mid } = bay;
    const y = Math.round(bridge(P, bay, at));
    if (agent) {
      knight(P, mid, y, agent, { shadow: false, shut: !still && Math.floor(t / 300 + agent * 5) % 14 === 0 });
      continue;
    }
    // He jumps up and down on his, and it hardly notices
    const up = still ? 0 : Math.floor(Math.max(0, Math.sin(t / 210)) * 5);
    const art = up > 1 ? CREST.arms : CREST.rest;
    if (small) P.mascot(art, mid - 9, y - 12 - up, 1, TINT.crest, SEAM);
    else guide(P, mid - 3, y, t, { shadow: false, up, art });
  }
}

/** One bridge, with its posts and its ropes. Returns how low its middle is. */
function bridge(P, bay, { across, small, grow, age, still }) {
  const { mid, value } = bay;
  const top = tied(bay, small);
  const span = across / 2 - 5;
  // It bounces a little when somebody has just stepped on it
  const bounce = still ? 0 : Math.sin(clamp(age / 260, 0, 12)) * 0.12 * (1 - grow);
  const sag = depthOf(value, small) * (grow + bounce);
  const left = Math.round(mid - across / 2);
  for (const x of [mid - span, mid + span]) {
    P.rect(x - 2, top - 16, 5, 22, INK.K);
    P.rect(x - 1, top - 15, 3, 20, INK.n);
    P.rect(x - 1, top - 15, 1, 20, INK.B);
  }
  for (let x = Math.round(mid - span); x <= mid + span; x += 1) {
    const out = Math.abs(x - mid) / span;
    const y = Math.round(top + sag * (1 - Math.min(1, out) ** 2));
    const plank = (((x - left) % 6) + 6) % 6;
    P.dot(x, y - 12 + Math.round((1 - out) * 2), INK.l);
    if (plank < 5) {
      P.rect(x, y, 1, 3, plank ? INK.b : INK.B);
      P.dot(x, y + 3, INK.K);
      P.dot(x, y - 1, INK.K);
    }
    if ((x - left) % 12 === 0) for (let i = 1; i < 11; i += 1) P.dot(x, y - i, INK.n);
  }
  return top + sag;
}

/** Marks for every hundred MiB, down the wall behind them. */
const MARKS = [100, 200, 300, 400];
const CHALK = ink('#ffd98a');

function rule(P, { all, cols, stage, small }) {
  for (let i = 0; i < all.length; i += cols) {
    for (const value of MARKS) {
      const y = Math.round(tied(all[i], small) + depthOf(value, small));
      for (let x = Math.round(stage.x + (small ? 0 : 18)); x < stage.x + stage.w; x += small ? 5 : 4) {
        for (let k = 0; k < 2; k += 1) P.dot(x + k, y, mixInk(P.at(x + k, y), CHALK, 0.17));
      }
    }
  }
}

/** What is written beside the marks, and where, in dots. On a phone there is room for every other one. */
export function marks({ all, cols, stage, small }) {
  const written = [];
  for (let i = 0; i < all.length; i += cols) {
    for (const value of MARKS) {
      if (small && value % 200) continue;
      written.push({ text: value === MARKS.at(-1) ? `${value} ${BENCH.memory.unit}` : `${value}`, x: stage.x, y: tied(all[i], small) + depthOf(value, small) });
    }
  }
  return written;
}
