// Startup, on the first floor: each agent waits behind a gate, which is up at
// the moment that agent would be ready for the first letter.
// See docs/distribution/website.md *The page*.
import { CREST } from '../mascots.js';
import { INK, ramp, shades } from '../paints.js';
import { clamp, ease, pickInk } from '../pixels.js';
import { sconce } from './fire.js';
import { flameOf, guide, knight, zed } from './folk.js';
import { HUE, lamp } from './light.js';

/** How many times slower than life the lever is, unless somebody asks for the real thing. */
export const SLOW = 10;
/** When all of the gates have been up for a moment, in the agents' own milliseconds. */
export const LAST = 540;

/** How far up a gate is, from 0 to 1, `run` ms after the lever, for an agent that takes `value`. */
export const raised = (run, value) => clamp(run / value, 0, 1);

/** How far whoever is behind it has come out, in the same way. The knights are not in a hurry. */
const outside = (run, value, agent) => ease(clamp((run - value) / (agent ? 40 : 14), 0, 1));

const STEP = shades('#8a7468', '#5f5058', '#40363f');
const DEPTH = shades('#5a4a4c', '#3d333c', '#241f2b');

/** What is seen through an open doorway, by day. */
export const doorway = ({ mid, floor, half, tall }) => (x, y) => {
  const up = floor - y;
  const side = Math.abs(x - mid) / half;
  return up < 7 ? pickInk(STEP, up * 0.3 + side, x, y) : pickInk(DEPTH, side * 1.6 + up / tall, x, y);
};

/** Where the torches hang: at the pillars, or between the two doors of a row on a phone. */
function torches({ all, stage, small, cols, across }) {
  const places = [];
  for (let row = 0; row < all.length / cols; row += 1) {
    const { top } = all[row * cols];
    if (small) places.push({ x: Math.round(stage.x + stage.w / 2), y: top + 34 });
    else for (let i = 0; i <= cols; i += 1) places.push({ x: Math.round(stage.x + across * i), y: top + 34 });
  }
  return places;
}

/** What Crest does with himself once he is out: `ms` is how long ago the lever was pulled, by a visitor's own clock. */
function pastime({ run, still, real, t }) {
  const ms = real ? run : run * SLOW;
  const joy = !still && ms < 1500;
  const bored = !still && !real && ms > 2700 && ms < 5600;
  let art = CREST.right;
  if (joy) art = CREST.arms;
  else if (bored) art = CREST.asleep;
  else if (!still && Math.floor(t / 300) % 12 === 0) art = CREST.shut;
  return { ms, bored, joy, art, up: joy ? Math.floor(Math.abs(Math.sin(ms / 110)) * 6) : 0 };
}

const stepsOut = (floor, out) => floor - 1 + Math.round(out * 12);

export function lightGates(at) {
  const lamps = torches(at).map(({ x, y }, i) => ({ ...lamp(x, y - 10, 58, 0.58, HUE.fire, i), rests: true }));
  const { all, run, still } = at;
  for (const { agent, mid, floor, value } of all) {
    const up = raised(run, value);
    if (up > 0) lamps.push({ ...lamp(mid, floor - 22, 46 * Math.min(1, up * 1.3), 0.95), rests: up * 1.3 >= 1 });
    if (agent || up <= 0) continue;
    const out = still ? 1 : outside(run, value, agent);
    const { joy, up: hop } = pastime(at);
    const torch = flameOf(mid - 3, stepsOut(floor, out) - hop);
    lamps.push({ ...lamp(torch.x, torch.y, 40, 0.7), rests: out === 1 && !joy });
  }
  return lamps;
}

export function drawGates(P, at) {
  const { all, run, still, t } = at;
  for (const bay of all) {
    const { agent, mid, floor, value } = bay;
    const up = raised(run, value);
    const out = still ? 1 : outside(run, value, agent);
    const y = stepsOut(floor, out);
    if (agent) {
      const sways = still || up < 1 ? 0 : Math.round(Math.sin(out * 9) * 0.6);
      knight(P, mid + sways, y, agent, {
        shut: !still && Math.floor(t / 300 + agent * 5) % 14 === 0,
        up: up >= 1 && out < 1 ? Math.floor(out * 6) % 2 : 0,
      });
    } else if (run < 0) {
      guide(P, mid - 3, floor + 1, t, { shadow: false, art: Math.floor(t / 300) % 12 === 0 ? CREST.shut : CREST.rest });
    } else {
      const { ms, bored, art, up: hop } = pastime(at);
      guide(P, mid - 3, y, t, { art, up: hop });
      for (let i = 0; bored && i < 3; i += 1) if ((ms / 700) % 3 > i) zed(P, mid + 4 + i * 5, y - 30 - i * 7, i ? 2 : 1, INK.W);
    }
    gate(P, bay, up, up > 0 && up < 1 && !still ? Math.floor(performance.now() / 60) % 2 : 0);
  }
  for (const { x, y } of torches(at)) sconce(P, x, y, true, t);
}

const BAR = ramp('sdD');
const RAIL = ramp('sDK');

/** An iron gate `up` from 0 to 1 of its way, seen only through its own doorway. `shake` rattles it. */
function gate(P, { mid, floor, half, tall }, up, shake) {
  const lift = Math.round((ease(up) * 0.15 + up * 0.85) * (tall + 6));
  const spring = floor - tall + half;
  for (let y = floor - tall - 1; y < floor - lift; y += 1) {
    const own = y + lift;
    const rail = (own - floor + 260) % 13;
    for (let x = mid - half; x <= mid + half; x += 1) {
      if ((y < spring ? Math.hypot(x - mid, y - spring) : Math.abs(x - mid)) > half) continue;
      const bar = (((x + shake - mid + 28) % 8) + 8) % 8;
      if (own >= floor - 3) {
        // It ends in spikes
        if (bar < 4 && Math.abs(bar - 1) <= floor - 1 - own) P.dot(x, y, bar === 1 ? INK.S : INK.d);
      } else if (bar < 3) {
        P.dot(x, y, rail < 3 && bar === 1 ? INK.S : BAR[bar]);
      } else if (rail < 3) {
        P.dot(x, y, RAIL[rail]);
      } else if (bar === 3) {
        P.dot(x, y, INK.K);
      }
    }
  }
}
