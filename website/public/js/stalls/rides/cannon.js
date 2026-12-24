// Master: a cannon. See docs/distribution/website.md *The page*.
import { CREST } from '../../mascots.js';
import { INK, RAMP, TINT } from '../../paints.js';
import { ink, pickInk, rnd } from '../../pixels.js';

const LOOP = 6200;
/** When it goes off, and how long he is in the air. */
const BANG = 1700;
const FLIGHT = 1500;
const CRIES = ['Deployed.', 'Tests ran themselves.', 'Nobody asked!'];

/** Which way the barrel points. */
const DX = Math.cos(0.8);
const DY = -Math.sin(0.8);
const PIVOT = 26;

export function cannon({ P, a, t, floor, still, say, puff }) {
  const at = still ? 2350 : a % LOOP;
  const y = floor - 14;
  const bed = Math.min(98, P.w - 29);
  mattress(P, bed, floor);
  const flown = (at - BANG) / FLIGHT;
  if (flown > 0 && flown < 1) fly(P, flown, y, bed, floor, still, CRIES[Math.floor(a / LOOP) % CRIES.length], say, puff);
  else if (flown >= 1) land(P, (at - BANG - FLIGHT) / 1000, bed, floor, t, say, puff);
  barrel(P, -9, at > BANG && at < BANG + 300 ? 3 : 0, y);
  if (at < BANG) wait(P, at / BANG, t, y, at);
  wheel(P, floor - 11);
  if (at > BANG && at < BANG + 1300) smoke((at - BANG) / 1300, y, puff);
}

function mattress(P, x, floor) {
  P.rect(x, floor - 9, 26, 9, INK.K);
  for (let i = 0; i < 24; i += 1) {
    for (let j = 0; j < 7; j += 1) P.dot(x + 1 + i, floor - 8 + j, i % 6 < 3 ? pickInk(RAMP.cream, 0.5 + j / 5, i, j) : INK.B);
  }
}

function fly(P, k, from, bed, floor, still, cry, say, puff) {
  const x = PIVOT + 16 + k * (bed - PIVOT - 3);
  const y = from - 16 + k * (floor + 2 - from) - 192 * k * (1 - k);
  const [X, Y] = [Math.round(x), Math.round(y)];
  P.mascot(CREST.flare, X - 9, Y - 6, 1, TINT.crest);
  for (let i = 1; i < 9 && !still; i += 1) {
    puff('.+*o'[i % 4], x - i * 5, y + i * 4.4 * (1 - k * 2), (1 - i / 9) * 0.8, '#ffe27a');
  }
  if (k > 0.12 && k < 0.85) say(cry, X, Y - 21, X > 60 ? -1 : 1);
}

/** Flat, then wide-eyed, then ready to go again; `z` seconds after touching down. */
function land(P, z, bed, floor, t, say, puff) {
  const face = z < 0.25 ? CREST.squashed : z < 1.6 ? CREST.wide : t % 3000 < 170 ? CREST.shut : CREST.rest;
  const bounce = z < 0.5 ? (Math.abs(Math.sin(z * 2 * Math.PI)) * 6) | 0 : 0;
  P.mascot(face, bed + 4, floor - 20 - bounce, 1, TINT.crest);
  for (let i = 0; i < 6 && z < 0.6; i += 1) {
    const turn = i * 1.05;
    puff('*', bed + 13 + Math.cos(turn) * (8 + z * 26), floor - 14 + Math.sin(turn) * (5 + z * 14), 1 - z / 0.6, '#fff1d0');
  }
  if (z > 0.7 && z < 2.4) say('Again.', bed + 13, floor - 36, -1);
}

const METAL = ['#8a5bc4', '#5a3a94', '#37215f'].map(ink);

/** The barrel from `from` dots along it to its mouth, `kick` dots back when it has just gone off. */
function barrel(P, from, kick, y) {
  for (let u = from; u < 25; u += 1) {
    const half = u < 0 ? Math.sqrt(Math.max(0, 81 - u * u)) : u > 20 ? 9 : 8 - u * 0.06;
    for (let v = -9; v <= 9; v += 1) {
      if (Math.abs(v) > half) continue;
      const band = u > 20 || u === 3;
      const c = Math.abs(v) > half - 1.2 || u === 24 ? INK.K
        : pickInk(band ? RAMP.gold : METAL, (band ? 0.8 : 0.9) + v / 9, u + 40, v + 40);
      const x = PIVOT - kick + DX * u - DY * v;
      const at = Math.round(y + DY * u + DX * v);
      // Twice, half a dot apart, since a slanted row of dots leaves gaps
      P.dot(Math.round(x), at, c);
      P.dot(Math.round(x + 0.5), at, c);
    }
  }
}

/** Crest looks out over the edge while the fuse burns; `k` is how much of it has. */
function wait(P, k, t, y, at) {
  P.mascot(at % 1200 < 170 ? CREST.shut : CREST.wide, Math.round(PIVOT + DX * 27) - 9, Math.round(y + DY * 27) - 9, 1, TINT.crest);
  barrel(P, 16, 0, y);
  const fx = PIVOT - 13 - (1 - k) * 11;
  const fy = y - 3 + (1 - k) * 10;
  P.line(PIVOT - 8, y - 5, Math.round(fx), Math.round(fy), INK.w);
  for (let i = 0; i < 4; i += 1) {
    const turn = t / 40 + (i * Math.PI) / 2;
    P.rect(fx + Math.cos(turn) * 3, fy + Math.sin(turn) * 3, 1, 1, i % 2 ? INK.Y : INK.R);
  }
  P.rect(fx, fy, 2, 2, INK.W);
}

function wheel(P, y) {
  for (let j = -10; j <= 10; j += 1) {
    for (let e = -10; e <= 10; e += 1) {
      const d = Math.hypot(e, j);
      const spoke = Math.abs(e) < 1.3 || Math.abs(j) < 1.3 || Math.abs(Math.abs(e) - Math.abs(j)) < 1.4;
      if (d >= 10.4 || (d >= 3 && d <= 6.6 && !spoke)) continue;
      const edge = d > 9.2 || (d > 6.6 && d < 7.4);
      P.dot(PIVOT - 3 + e, y + j, edge ? INK.K : pickInk(RAMP.wood, 0.6 + (e + j) / 14, e + 40, j + 40));
    }
  }
}

function smoke(k, y, puff) {
  for (let i = 0; i < 26; i += 1) {
    const turn = -0.8 + (rnd(i, 1) - 0.5) * 1.5;
    const out = 8 + (22 + rnd(i, 2) * 26) * Math.sqrt(k);
    const c = '@%#*o.'[Math.min(5, (k * 6 + rnd(i, 3) * 2) | 0)];
    puff(c, PIVOT + DX * 24 + Math.cos(turn) * out, y + DY * 24 + Math.sin(turn) * out - k * 6, 1 - k, ['#fff1d0', '#ffcb45', '#ff9d58'][i % 3]);
  }
}
