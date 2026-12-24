// Manual: a coin-operated rocket, and every coin is a yes.
// See docs/distribution/website.md *The page*.
import { CREST } from '../../mascots.js';
import { INK, RAMP, TINT } from '../../paints.js';
import { ease, pickInk } from '../../pixels.js';

const LOOP = 6400;
/** What it stops to ask, a different one each time round. */
const ASKS = ['May I run the tests?', 'May I edit app.rs?', 'May I ask GitHub?'];

export function rocket({ P, a, t, floor, still, say }) {
  const at = a % LOOP;
  const going = !still && (at < 2400 || at > 5400);
  const tilt = going ? Math.sin(t / 190) * 0.15 : -0.02;
  const lift = going ? Math.round(Math.abs(Math.sin(t / 190)) * 2) : 0;
  const x = 47;
  const y = floor - 40;
  stand(P, x, floor, going, t);
  body(P, x, y - lift, tilt);
  const cheering = at > 5400 || (going && t % 2100 < 700);
  const face = still ? CREST.right : cheering ? CREST.arms : at > 2400 ? CREST.right : CREST.rest;
  P.mascot(face, x - 17, y - lift - 20 - Math.round(8 * tilt), 1, TINT.crest, INK.K);
  box(P, x + 42, floor, going);
  if (!still && at > 4300 && at < 5400) {
    const k = (at - 4300) / 900;
    if (k < 1) coin(P, x + 51, floor - 74 + ease(k) * 48, Math.abs(Math.cos(at / 90)));
    if (ease(k) < 0.7) say('Yes', x + 62, floor - 92, 1);
  }
  if (still || (at > 2500 && at < 4300)) say(ASKS[Math.floor(a / LOOP) % ASKS.length], x - 4, y - 37, 0);
}

function stand(P, x, floor, going, t) {
  P.rect(x - 24, floor - 14, 48, 14, INK.K);
  for (let i = -23; i < 23; i += 1) {
    for (let j = 1; j < 13; j += 1) {
      P.dot(x + i, floor - 14 + j, j < 3 ? INK.y : pickInk(RAMP.blue, 0.4 + (i + 23) / 26, i + 40, j));
    }
  }
  for (let i = -18; i < 20; i += 8) {
    P.rect(x + i, floor - 8, 3, 3, (Math.floor(t / 200) + i) % 16 === 0 || !going ? INK.y : INK.W);
  }
  P.rect(x - 3, floor - 31, 6, 17, INK.K);
  P.rect(x - 2, floor - 31, 2, 17, INK.S);
  P.rect(x, floor - 31, 2, 17, INK.z);
}

function body(P, x, y, tilt) {
  const put = (i, j, c) => P.dot(Math.round(x + i), Math.round(y + j + i * tilt), c);
  for (let i = -30; i <= 32; i += 1) {
    const half = i > 8 ? 9 * Math.sqrt(Math.max(0, 1 - ((i - 8) / 25) ** 2)) : 9 - Math.max(0, -i - 14) * 0.32;
    for (let j = -half | 0; j <= half; j += 1) {
      const edge = j <= -half + 1 || j >= half - 1 || i === -30 || i > 31;
      const c = i > 18 ? pickInk(RAMP.gold, 0.5 + j / 9, i + 40, j + 40)
        : i > 13 ? INK.W
          : pickInk(RAMP.red, 0.8 + j / 8, i + 40, j + 40);
      put(i, j, edge ? INK.K : c);
    }
  }
  // Fins
  for (let j = 0; j < 13; j += 1) {
    for (let i = 0; i < 11 - j * 0.55; i += 1) {
      const edge = i < 1 || j === 0 || j === 12;
      put(i - 32, j * 0.9 - 14, edge ? INK.K : INK.y);
      put(i - 32, 13 - j * 0.9, edge ? INK.K : INK.o);
    }
  }
  // Porthole
  for (let j = -4; j <= 4; j += 1) {
    for (let i = -4; i <= 4; i += 1) {
      const d = Math.hypot(i, j);
      if (d < 4.6) put(i + 4, j, d > 3.3 ? INK.K : INK.B);
    }
  }
}

function box(P, x, floor, going) {
  P.rect(x, floor - 34, 18, 34, INK.K);
  for (let i = 1; i < 17; i += 1) {
    for (let j = 1; j < 33; j += 1) P.dot(x + i, floor - 34 + j, j < 4 ? INK.W : pickInk(RAMP.teal, 0.3 + i / 9, x + i, j));
  }
  P.rect(x + 4, floor - 25, 10, 5, INK.K);
  P.rect(x + 8, floor - 24, 2, 3, going ? INK.o : INK.Y);
  P.rect(x + 4, floor - 14, 10, 8, INK.K);
  P.rect(x + 5, floor - 13, 8, 6, INK.u);
}

/** A coin seen edge on at 0 and full face at 1. */
function coin(P, x, y, face) {
  for (let j = -5; j <= 5; j += 1) {
    const half = Math.round(Math.sqrt(30 - j * j) * face);
    for (let i = -half; i <= half; i += 1) {
      P.dot(x + i, y + j, Math.abs(i) === half || Math.abs(j) === 5 ? INK.o : i < 0 ? INK.Y : INK.y);
    }
  }
}
