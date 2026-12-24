// Edit: a bumper car that goes where it likes until it meets a barrier.
// See docs/distribution/website.md *The page*.
import { CREST } from '../../mascots.js';
import { INK, RAMP, TINT } from '../../paints.js';
import { ease, pickInk } from '../../pixels.js';

const LOOP = 7600;
const EDITED = ['Edited app.rs.', 'Edited main.rs.'];
const ASKS = ['May I run the tests?', 'May I open a pull request?'];

export function bumper({ P, a, t, floor, still, say }) {
  const at = still ? 3500 : a % LOOP;
  const time = Math.floor(a / LOOP) % 2;
  // The mesh overhead that the car draws its power from
  for (let x = 0; x < 122; x += 1) {
    P.dot(x, 6, INK.z);
    P.dot(x, 3, INK.x);
    if (x % 5 === 0) P.rect(x, 3, 1, 5, INK.x);
  }
  const x = Math.round(drive(at));
  const y = floor - 6;
  const jog = (at < 3200 || at > 5300) && t % 180 < 90 ? 1 : 0;
  P.rect(x - 15, 8, 1, floor - 32, INK.K);
  P.rect(x - 14, 8, 1, floor - 32, INK.S);
  if (!still && Math.floor(t / 70) % 3 === 0) {
    for (const [dx, dy] of [[0, -2], [-3, 1], [3, 1], [-5, 4], [5, 3]]) P.rect(x - 15 + dx, 8 + dy, 2, 1, INK.Y);
  }
  const face = at > 3200 && at < 5000 ? CREST.right : at > 5300 && at < 6400 ? CREST.arms : t % 3700 < 170 ? CREST.shut : CREST.rest;
  P.mascot(face, x - 9, y - 24 - jog, 1, TINT.crest, INK.K);
  car(P, x, y, jog);
  barrier(P, 92, floor - 16, at > 5000 ? ease((at - 5000) / 300) - ease((at - 7100) / 300) : 0);
  if (!still && at > 500 && at < 2300) say(EDITED[time], x + 2, y - 43, 0);
  if (at > 3300 && at < 4900) say(ASKS[time], x, y - 43, 0);
}

/** Round and about, up to the barrier, through it once it lifts, and in again from the left. */
function drive(at) {
  if (at < 2600) return 45 + Math.sin((at / 2600) * 3 * Math.PI) * 19;
  if (at < 3200) return 45 + ease((at - 2600) / 600) * 15;
  if (at < 5300) return 60;
  if (at < 6400) return 60 + ((at - 5300) / 1100) ** 2 * 90;
  return -40 + ease((at - 6500) / 1100) * 85;
}

function car(P, x, y, jog) {
  for (let i = -23; i <= 23; i += 1) {
    const top = -14 + (i < -10 ? -4 : i > 14 ? 3 : 0) + Math.max(0, Math.abs(i) - 18);
    for (let j = top; j <= 0; j += 1) {
      const c = i === 14 || i === 15 ? INK.W : pickInk(RAMP.pink, 0.5 + (j + 14) / 10, i + 60, j + 60);
      P.dot(x + i, y + j - jog, j === top ? INK.K : c);
    }
  }
  P.rect(x - 25, y - 4 - jog, 51, 6, INK.K);
  P.rect(x - 24, y - 3 - jog, 49, 1, INK.z);
  P.rect(x + 18, y - 9 - jog, 4, 3, INK.Y);
  P.rect(x - 16, y + 2, 7, 3, INK.K);
  P.rect(x + 9, y + 2, 7, 3, INK.K);
}

/** Down at 0, up at 1. */
function barrier(P, x, y, up) {
  P.rect(x, y - 6, 6, 22, INK.K);
  P.rect(x + 1, y - 5, 4, 20, INK.y);
  for (let i = 0; i < 26; i += 1) {
    const px = x + 2 - Math.cos(up * 1.35) * i;
    const py = y - 2 - Math.sin(up * 1.35) * i;
    P.rect(px, py - 1, 1, 4, INK.K);
    P.rect(px, py, 1, 2, Math.floor(i / 5) % 2 ? INK.W : INK.R);
  }
}
