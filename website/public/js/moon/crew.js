// Five of them at their desks, seen from behind, and the paper they throw when
// it works out. See docs/distribution/website.md *How it is drawn*.
import { blocks } from '../mascots.js';
import { INK, SEAM, TINT } from '../paints.js';
import { clamp, ease, rnd } from '../pixels.js';
import { SHADE } from './control.js';
import { shadow } from './ground.js';
import { near } from './near.js';
import { robot } from './robot.js';

const BACKS = {
  bloom: [' ▄█████▄', '▀███████▀', ' ▝▝   ▘▘'],
  sprout: ['    █', '▗▟█████▙▖', ' ▝▛▛▀▜▜▘'],
  twin: [' ██▄▄▄██', '▝▜█████▛▘', '  ▘▘ ▝▝'],
  skiter: ['▗▟█████▙▖', '▝▜█████▛▘', ' ▘▘▝ ▘▝▝'],
  gem: ['  ▄▟█▙▄', '▝▀█████▀▘', '   ▝▀▘'],
};

/** Who sits there, in a wide room and in a narrow one, and where. */
export const SEATS = {
  5: [['bloom', 0.1], ['twin', 0.3], ['sprout', 0.5], ['skiter', 0.7], ['robot', 0.9]],
  3: [['twin', 0.17], ['robot', 0.5], ['gem', 0.83]],
};

/** They are drawn at twice their size, and everybody is 18 dots wide before that. */
const [U, HALF] = [2, 18];
/** How long they cheer, in ms. */
const JOY = 2600;

/** Somebody walks into the camera's picture this often. */
const EVERY = 15000;

/** What the stranger in front of the camera is up to, `ms` after the page was opened: how much of the way in he is, and whether he waves. */
export function visit(ms, still = false) {
  const since = still ? 9400 : (ms + 2500) % EVERY;
  let close = 0;
  if (since >= 6200) close = ease(Math.min(1, (since - 6200) / 1800));
  if (since >= 11600) close = 1 - ease(Math.min(1, (since - 11600) / 1600));
  return { since, near: close, waves: since > 7900 && since < 11500 };
}

function headset(P, x, y) {
  const [rx, ry] = [7.4 * U, 5.4 * U];
  for (let a = Math.PI; a <= Math.PI * 2; a += 0.04) {
    for (let i = 0; i < 3; i += 1) P.dot(x + Math.cos(a) * (rx + i - 1), y + Math.sin(a) * (ry + i - 1), i === 1 ? INK.S : INK.K);
  }
  for (const side of [-1, 1]) {
    const mid = Math.round(x + side * rx);
    P.rect(mid - 2, y - U, 5, 4 * U, INK.K);
    P.rect(mid - 1, y - U + 1, 3, 4 * U - 2, INK.o);
    P.rect(mid - 1, y - U + 1, 1, 4 * U - 2, INK.O);
  }
}

/** A sheet of paper, turning as it falls. */
function paper(P, x, y, turn) {
  const w = [5, 3, 1, 3][turn & 3];
  P.rect(x - 1, y - 1, w + 2, 5, INK.K);
  P.rect(x, y, w, 3, INK.w);
  if (w > 2) P.rect(x + 1, y + 1, w - 2, 1, INK.s);
}

/** He has a screen for a face. He is the only one who sees who is waving up there, and turns round to ask whether you did. */
function robotAt(P, x, y, { t, still, joy, lost, visiting: { since } }) {
  const asks = !lost && since > 9000 && since < 11900;
  const turning = !still && !joy && !lost && ((since > 8860 && since <= 9000) || (since >= 11900 && since < 12040));
  near(P, x, y, U, (Q, mid, foot) => {
    robot(Q, mid, foot, { back: !joy && !asks, turn: turning, face: joy ? 'glad' : 'oh', arms: joy ? 'out' : undefined, lit: still || Math.floor(t / 420) % 2 === 1 });
  });
  if (!turning) headset(P, x, y - 32);
}

/** The crew on a sheet that ends with the room's floor. `won` is how long ago it worked out, in ms. */
export function crew(P, view) {
  const { t, still, step, lost } = view;
  const won = still ? (step === 8 ? 900 : Infinity) : view.won;
  const joy = won < JOY;
  const seats = SEATS[P.w < 160 ? 3 : 5];
  const floor = P.h - 11;
  seats.forEach(([who, share], i) => {
    // In a narrow room the outer two move in, so that nobody loses an ear
    const x = clamp(Math.round(P.w * share), HALF + 3, P.w - HALF - 5);
    // Nobody moves while nobody can hear him
    let hop = !lost && !still && Math.sin(t / 700 + i * 1.9) > 0.7 ? 1 : 0;
    if (joy && !still) hop = Math.abs(Math.sin(won / 150 + i)) * 7 * (1 - won / JOY);
    if (who === 'robot') {
      shadow(P, x - 12, floor, 42, 2, SHADE);
      robotAt(P, x, floor + 1 - hop, { ...view, joy });
      return;
    }
    const high = Math.max(...blocks(BACKS[who]).map(([, y, , h]) => y + h));
    const top = floor - 1 - high * U - hop;
    shadow(P, x - 14, floor, 46, 2, SHADE);
    P.mascot(BACKS[who], x - HALF, top, U, TINT[who], SEAM);
    headset(P, x, Math.round(top + (who === 'sprout' ? 7 : 4) * U));
  });
  if (joy) party(P, won, still, seats.length > 3);
}

function party(P, won, still, wide) {
  if (still) {
    for (let i = 0; i < (wide ? 20 : 9); i += 1) paper(P, P.w * (0.04 + rnd(i, 1) * 0.92), P.h - 11 + rnd(i, 2) * 7, i);
    return;
  }
  for (let i = 0; i < (wide ? 34 : 16); i += 1) {
    const k = (won - rnd(i, 4) * 420) / 1000;
    const y = P.h - 34 - (78 + rnd(i, 2) * 62) * k + 62 * k * k;
    if (k < 0 || y >= P.h - 12) continue;
    paper(P, P.w * (0.06 + rnd(i, 1) * 0.88) + (rnd(i, 3) - 0.5) * 40 * k + Math.sin(k * 5 + i) * 3, y, Math.floor(k * 9 + i));
  }
}
