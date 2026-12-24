// Auto: the coaster runs by itself, but somebody in a high chair reads the list
// first. See docs/distribution/website.md *The page*.
import { CAST, CREST } from '../../mascots.js';
import { kept } from '../../page.js';
import { INK, RAMP, TINT } from '../../paints.js';
import { ease, ink, pickInk } from '../../pixels.js';

const LOOP = 8600;
const TRAIN = ['crest', 'bloom', 'twin'];
/** What the inspector says while it reads. */
const CHECKS = ['Reading the command first.', 'Does this touch anything else?', 'Did they ask for this one?'];

const BEAM = ink('#4d2360');
const DIM = ink('#3a1a52');

const laid = kept();

export function coaster({ P, a, t, floor, still, edge, say, puff }) {
  const at = still ? 1500 : a % LOOP;
  const top = floor - 26;
  far(P, at, t, floor, edge, puff);
  station(P, t, top, floor, still);
  const rails = laid([top], () => lay(top));
  climb(P, rails, floor);
  if (at < 4650) train(P, rails, at, t, still);
  inspector(P, at, top - 25, floor);
  if (at > 450 && at < 2200) say(CHECKS[Math.floor(a / LOOP) % CHECKS.length], 108, top - 45, -1);
  else if (at >= 2200 && at < 3700) say('Fine. Off you go.', 108, top - 45, -1);
}

/** The far side of the track, and the train again once it gets there. */
function far(P, at, t, floor, edge, puff) {
  const track = (x) => 19 + 8 * Math.sin(x * 0.062 + 0.7) + 4 * Math.sin(x * 0.13);
  for (let x = 4; x < edge; x += 10) P.rect(x, track(x) + 2, 1, floor - track(x) - 2, DIM);
  for (let y = 44; y < floor; y += 18) P.rect(0, y, edge, 1, DIM);
  for (let x = 0; x < edge; x += 1) P.rect(x, Math.round(track(x)), 1, 2, x % 6 ? ink('#7a3b86') : ink('#a86bb5'));
  if (at < 4700 || at > 7900) return;
  const head = edge + 4 - ((at - 4700) / 3200) * (edge + 60);
  TRAIN.forEach((who, i) => {
    const x = Math.round(head + i * 10);
    const y = Math.round(track(x)) - 4;
    P.rect(x - 3, y - 4, 7, 4, who === 'crest' ? INK.c : TINT[who]);
    P.dot(x - 2, y - 3, INK.K);
    P.dot(x + 1, y - 3, INK.K);
    P.rect(x - 4, y, 9, 3, INK.K);
    P.rect(x - 3, y, 7, 2, i % 2 ? INK.y : INK.T);
  });
  [...'wheeeeee'].forEach((c, i) => {
    const x = head + 31 + i * 5;
    puff(c, x, track(x) - 9 - Math.abs(Math.sin(t / 110 + i)) * 2, 1 - i / 8, '#ffe27a');
  });
}

/** The near side: flat through the station, then the climb. One entry to a step along the rail, so that the cars keep their distance uphill. */
function lay(top) {
  const height = (x) => (x < 80 ? top : top - 62 * ((x - 80) / 58) ** 1.5);
  const rails = [];
  let along = 1;
  for (let x = -90; x < 190; x += 0.05) {
    along += Math.hypot(0.05, height(x + 0.05) - height(x));
    if (along >= 1) {
      along -= 1;
      rails.push([x, height(x)]);
    }
  }
  return rails;
}

function station(P, t, top, floor, still) {
  for (let x = 0; x < 78; x += 1) {
    P.dot(x, top + 3, INK.K);
    for (let j = 4; j < 8; j += 1) P.dot(x, top + j, pickInk(RAMP.wood, (j - 4) * 0.5 + (x % 13 === 0 ? 1.4 : 0), x, j));
    P.dot(x, top + 8, INK.K);
    for (let y = top + 9; y < floor; y += 1) {
      const brace = (x + y) % 9 === 0 || (x - y + 900) % 9 === 0;
      P.dot(x, y, x % 19 < 2 ? INK.m : brace ? BEAM : ink('#241038'));
    }
    if (x % 9 === 4) P.rect(x, top + 10, 2, 2, still || (Math.floor(t / 260) + x) % 3 ? INK.Y : INK.o);
  }
}

/** The rails, and the trestle under them. */
function climb(P, rails, floor) {
  for (let i = 172; i < rails.length && rails[i][1] >= 0; i += 9) {
    const [x, y] = rails[i];
    P.rect(x, y + 3, 1, floor - y - 3, ink('#8a4b9a'));
    const next = rails[i + 9];
    if (next) P.line(Math.round(x), Math.round(y + 6), Math.round(next[0]), Math.round(Math.min(floor - 1, next[1] + 26)), BEAM);
  }
  const seen = rails.filter(([, y]) => y > -4);
  for (const [x, y] of seen) P.rect(x, y, 1, 3, INK.K);
  seen.forEach(([x, y], i) => P.dot(x, y + 1, i % 5 ? ink('#ffb3c8') : INK.R));
}

function train(P, rails, at, t, still) {
  // In from the left, a wait while the list is read, and away
  const front = at < 700 ? -20 + 170 * ease(at / 700) : at < 2700 ? 150 : 150 + 200 * ((at - 2700) / 1900) ** 1.8;
  TRAIN.forEach((who, i) => {
    const rail = rails[Math.round(front - i * 22)];
    if (!rail || rail[1] < -20) return;
    const x = Math.round(rail[0]);
    const y = Math.round(rail[1]) - 3;
    const face = at > 2700 ? CREST.arms : !still && t % 3300 < 160 ? CREST.shut : CREST.right;
    P.mascot(who === 'crest' ? face : CAST[who], x - 9, y - 15, 1, TINT[who], INK.K);
    for (let j = 0; j < 8; j += 1) {
      for (let e = -10; e <= 10; e += 1) {
        const c = pickInk(i % 2 ? RAMP.gold : RAMP.teal, 0.5 + j / 6, e + 40, j + 40);
        P.dot(x + e, y - 7 + j, j === 0 || j === 7 || Math.abs(e) === 10 ? INK.K : c);
      }
    }
    P.rect(x - 7, y, 3, 2, INK.K);
    P.rect(x + 5, y, 3, 2, INK.K);
  });
}

/** Gem, in a cap, with a clipboard and three things to tick. */
function inspector(P, at, y, floor) {
  for (const [head, foot] of [[92, 87], [106, 111]]) {
    [INK.K, INK.L, INK.K].forEach((c, j) => P.line(head + j, y + 12, foot + j, floor - 1, c));
  }
  for (let step = y + 19; step < floor - 3; step += 7) {
    const out = ((step - y - 12) / (floor - y - 13)) * 5;
    P.rect(94 - out, step, 12 + out * 2, 2, INK.K);
    P.rect(94 - out, step, 12 + out * 2, 1, INK.l);
  }
  P.rect(89, y + 12, 21, 3, INK.K);
  P.rect(90, y + 13, 19, 1, INK.y);
  P.mascot(CAST.gem, 91, y, 1, TINT.gem, INK.K);
  P.rect(95, y - 3, 11, 3, INK.K);
  P.rect(96, y - 5, 9, 3, INK.B);
  P.rect(94, y - 1, 13, 1, INK.K);
  P.rect(78, y - 2, 11, 13, INK.K);
  P.rect(79, y - 1, 9, 11, INK.W);
  P.rect(82, y - 3, 3, 2, INK.y);
  for (let j = 0; j < 3; j += 1) {
    P.rect(82, y + 1 + j * 3, 5, 1, INK.v);
    if (at > 900 + j * 420) P.rect(80, y + 1 + j * 3, 1, 1, INK.g);
  }
}
