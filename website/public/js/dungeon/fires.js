// CPU, on the first floor: each agent has a fire to keep going, as big as what it
// needs of the processor. See docs/distribution/website.md *The page*.
import { BENCH } from '../facts.js';
import { CREST } from '../mascots.js';
import { FONT, INK, SEAM, TINT, shades } from '../paints.js';
import { grain, lerp, mixInk, pickInk, rnd } from '../pixels.js';
import { flames } from './fire.js';
import { knight, stare, zed } from './folk.js';
import { HUE, lamp } from './light.js';

/** The biggest fire there is room for under an arch. */
const HIGHEST = 58;

/** How high the fire of an agent burns, in dots, under an arch `tall` dots high: the biggest of the four just fits. */
export const heat = (metric, value, tall) => (value / Math.max(...BENCH[metric].values)) * Math.min(HIGHEST, tall - 6);

const BEHIND = shades('#6d5b63', '#51434f', '#372e3b');

/** What is seen under an arch, by day. */
export const alcove = ({ mid, half }) => (x, y) => pickInk(BEHIND, (Math.abs(x - mid) / half) * 2 + (rnd(x >> 2, y >> 1) - 0.5) * 0.6, x, y);

/** Where a fire stands, and whoever it belongs to. */
const hearth = ({ mid, floor }, small) => ({ x: mid + (small ? 11 : 15), foot: floor + 9, knight: mid - (small ? 9 : 11) });

/** What doesn't move, painted with the hall: the fire baskets, those who keep them, and the moonlight Crest sleeps in. */
export function furnish(P, { all, small, metric }) {
  for (const bay of all) {
    const { agent, mid, floor, tall } = bay;
    const at = hearth(bay, small);
    if (agent) {
      basket(P, at.x, at.foot);
      // With their eyes shut: open ones can be seen in the dark
      knight(P, at.knight, floor + 11, agent, { shut: true });
    } else if (metric === 'idle') {
      const top = floor - tall;
      for (let y = top; y < floor + 10; y += 1) {
        const middle = mid - 3 + (y - top) * 0.06;
        const half = 9 + (y - top) * 0.16;
        for (let x = Math.round(middle - half); x < middle + half; x += 1) {
          if (grain(x, y) < 0.5 - (Math.abs(x - middle) / half) * 0.34) P.dot(x, y, mixInk(P.at(x, y) || INK.X, INK.U, 0.34));
        }
      }
    }
  }
}

export function lightFires({ all, small, metric, grow }) {
  return all.flatMap((bay) => {
    const { agent, mid, floor, tall, value } = bay;
    if (agent) {
      const most = Math.min(HIGHEST, tall - 6);
      const hot = heat(metric, value, tall) * grow;
      const { x, foot } = hearth(bay, small);
      return [{ ...lamp(x, foot - 14 - hot * 0.5, 20 + hot * 1.35, 0.55 + (hot / most) * 0.7), rests: grow === 1 }];
    }
    const lamps = metric === 'idle'
      ? [lamp(mid - 3, floor - 14, 42, 1.25, HUE.wisp), lamp(mid - 3, floor - tall + 4, 20, 0.8, HUE.wisp)]
      : [lamp(mid + 6, floor - 2, 36, 1.15)];
    return lamps.map((one) => ({ ...one, rests: true }));
  });
}

export function drawFires(P, { all, small, metric, grow, t, still }) {
  for (const bay of all) {
    const { agent, mid, floor, tall, value } = bay;
    const at = hearth(bay, small);
    if (agent) {
      const hot = heat(metric, value, tall) * grow;
      if (hot > 0.4) flames(P, at.x, at.foot - 13, Math.max(1, Math.round(2 + hot * 0.11)), Math.max(1, hot), t, agent);
      if (metric === 'editing' && (still || Math.floor(t / 300 + agent * 5) % 14)) stare(P, at.knight, floor + 11);
      if (metric === 'idle' && !still) snore(P, (t / 1300 + agent * 0.7) % 3, (i) => [mid - (small ? 4 : 8) + i * 5, floor - 30 - i * 7, i > 1 ? 2 : 1], INK.w);
    } else if (metric === 'idle') {
      P.mascot(CREST.asleep, mid - (small ? 17 : 20), floor - 13, 2, TINT.crest, SEAM);
      grate(P, mid - 10, floor - tall + 2);
      if (!still) snore(P, (t / 1600) % 3, (i) => [mid + (small ? 11 + i * 3 : 17 + i * 4), floor - 17 - i * 6, 1], INK.W);
    } else {
      const blink = !still && Math.floor(t / 300) % 14 === 0;
      P.mascot(blink ? CREST.shut : CREST.right, mid - (small ? 17 : 20), floor - 13, 2, TINT.crest, SEAM);
      match(P, mid + (small ? 16 : 21), floor, t);
    }
  }
}

/** The Zs of somebody asleep: `far` of the three are out, and `place` says where each is and how big. */
function snore(P, far, place, colour) {
  for (let i = 0; i < 3; i += 1) if (far > i) zed(P, ...place(i), colour);
}

/** A window with bars, which is where the moon comes in. */
function grate(P, x, y) {
  P.rect(x, y, 15, 5, INK.K);
  for (let i = 0; i < 5; i += 1) P.rect(x + 1 + i * 3, y + 1, 2, 3, i % 2 ? INK.U : INK.W);
}

function match(P, x, floor, t) {
  P.rect(x, floor + 2, 1, 6, INK.l);
  P.rect(x - 1, floor + 2, 1, 6, INK.K);
  P.rect(x + 1, floor + 2, 1, 6, INK.K);
  P.rect(x, floor + 1, 1, 1, INK.t);
  flames(P, x, floor, 1, 2, t, 2);
}

function basket(P, x, y) {
  P.rect(x - 7, y - 13, 15, 5, INK.K);
  P.rect(x - 6, y - 12, 13, 3, INK.D);
  P.rect(x - 6, y - 12, 13, 1, INK.s);
  for (const side of [-5, 5]) P.line(x + side, y - 8, x + side * 1.2, y, INK.K);
  P.rect(x - 1, y - 8, 3, 8, INK.K);
  P.rect(x, y - 8, 1, 7, INK.d);
  P.rect(x - 4, y - 14, 9, 1, INK.P);
}

/** What they are typing, a letter at a time. */
const DRAFT = 'refactor the parser please';
/** How many letters are in the air over each fire, and how long one takes to fall. */
const FALLING = 4;
const FALL = 1500;

/** While they type, every letter goes into the fire. */
export function typing(g, { all, small, t }, s) {
  g.font = `700 ${small ? 14 : 17}px ${FONT.code}`;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  for (const bay of all) {
    const x = (bay.agent ? hearth(bay, small).x : bay.mid + (small ? 16 : 21)) * s;
    const bottom = (bay.floor - (bay.agent ? 6 : 1)) * s;
    const top = bottom - (small ? 90 : 170);
    for (let i = 0; i < FALLING; i += 1) {
      const n = t / FALL + i / FALLING + bay.agent * 0.1;
      const k = n % 1;
      const letter = DRAFT[(Math.floor(n) * FALLING + i) % DRAFT.length];
      if (letter === ' ') continue;
      const seen = k < 0.15 ? k / 0.15 : k > 0.85 ? (1 - k) / 0.15 : 1;
      g.fillStyle = `rgb(255 246 216 / ${seen.toFixed(2)})`;
      g.fillText(letter, x + Math.sin(k * 5 + i) * 7, lerp(top, bottom, k * k));
    }
  }
}
