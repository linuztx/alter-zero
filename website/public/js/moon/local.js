// Somebody lives up here. He is tall and thin and shy, on three feet and in two
// socks, and sat down he is a rock like any other. See
// docs/distribution/website.md *How it is drawn*.
import { DUST, INK, shades } from '../paints.js';
import { Pix, clamp, grain, lerp } from '../pixels.js';

const SKIN = shades('#ffc7a8', '#ff8f74', '#f2574f', '#c93650', '#8d2249', '#6a1b43');
const STONE = [1, 3, 4, 5, 6, 6].map((shade) => DUST[shade]);

/** What there is of him to see: all of him some way off, or only his head close by. A digit of a head is a shade of his skin. */
const FAR = {
  scale: 1,
  neck: { thick: 5, thin: 3, ring: 4 },
  eyes: [[4, 5, 2], [10, 5, 1]],
  head: [
    '.....0011.....',
    '...00001122...',
    '..0000111122..',
    '.000001111223.',
    '00000111112233',
    '00001111112233',
    '01111111122333',
    '01111111222334',
    '.1111122223344',
    '..22223333444.',
    '....333444....',
  ],
};
const NEAR = {
  scale: 1.75,
  neck: { thick: 7, thin: 4.4, ring: 5 },
  eyes: [[7, 9, 4], [17, 9, 3]],
  head: [
    '.........0000001........',
    '......0000001111122.....',
    '....00000001111111222...',
    '...00000001111331122233.',
    '..000000011113311022233.',
    '..0000000111110011222333',
    '.00000001111111111222333',
    '.00000011111111111222333',
    '000000111111111111222334',
    '000001111111111112222334',
    '000011111111111112223344',
    '011111111111111112223344',
    '011111111111111122233344',
    '.1111111111111222233444.',
    '.1111111112222222334444.',
    '..2222222222223333444...',
    '....33333333333444444...',
    '........44444444........',
  ],
};

/** The shade across a limb of his, from its lit side at 0 to 1, and `k` darker. */
const skin = (v, k = 0) => SKIN[clamp(Math.round(1 + v * 2.6 + k), 1, 4)];

/** Big enough for an arm across the biggest ball there is. */
const scrap = new Pix(140, 180);

/** One part of him, on a sheet of its own first, so that it gets a dark line all round. Nothing is drawn from the row `ground` down. */
function part(P, x, y, w, h, paint, { ground = Infinity, line = INK.K } = {}) {
  const [left, top, wide, tall] = [Math.round(x), Math.round(y), Math.ceil(w), Math.ceil(h)];
  scrap.clear();
  paint(scrap);
  const { d, w: row } = scrap;
  for (let j = 0; j < Math.min(tall, ground - top); j += 1) {
    for (let i = 0; i < wide; i += 1) {
      const k = j * row + i;
      if (d[k]) P.dot(left + i, top + j, d[k]);
      else if (line && ((i > 0 && d[k - 1]) || (i < wide - 1 && d[k + 1]) || (j > 0 && d[k - row]) || (j < tall - 1 && d[k + row]))) P.dot(left + i, top + j, line);
    }
  }
}

/** A tube from `a` past `b` to `c`, `fat(k)` dots thick `k` of the way along. `dye(v, k)` is its colour, `v` of the way across. */
function tube(S, a, b, c, fat, dye) {
  const n = Math.ceil((Math.hypot(b[0] - a[0], b[1] - a[1]) + Math.hypot(c[0] - b[0], c[1] - b[1])) * 2.6) + 1;
  for (let i = 0; i <= n; i += 1) {
    const k = i / n;
    const [x, y] = [0, 1].map((axis) => (1 - k) ** 2 * a[axis] + 2 * (1 - k) * k * b[axis] + k * k * c[axis]);
    const wide = Math.max(1, Math.round(fat(k)));
    for (let q = 0; q < wide; q += 1) S.dot(Math.round(x - wide / 2) + q, Math.round(y), dye((q + 0.5) / wide, k));
  }
}

/** A foot whose sole is on the row `y` + 4, in a sock or without, pointing to the left with a `side` of -1. */
function foot(P, x, y, side, sock, ground) {
  const [left, top] = [Math.round(x), Math.round(y)];
  part(P, left - 6, top - 1, 12, 9, (S) => {
    for (let j = 0; j < 5; j += 1) {
      for (let i = 0; i < 3; i += 1) {
        let c = skin((i + 0.5) / 3, 0.3);
        if (sock && j % 2) c = i === 2 ? INK.p : INK.o;
        else if (sock) c = i === 2 ? INK.s : INK.w;
        S.dot(5 + i, 1 + j, c);
      }
    }
    // Its toes, with a gap between them if they are bare
    for (const [i, j] of [[1, 3], [1, 4], [2, 4]]) {
      let c = i === 2 ? INK.K : skin(0.4, 0.3);
      if (sock && i === 2) c = INK.o;
      else if (sock) c = j === 4 ? INK.s : INK.w;
      S.dot(side > 0 ? 7 + i : 5 - i, 1 + j, c);
    }
  }, { ground });
}

/** One of his arms: from his `shoulder` to [across, down, and how far its elbow is out and down]. */
function arm(P, side, [x, y], [across, down, out = 0, sag = 3], ground) {
  const from = [x + side, y];
  const hand = [x + across, y + down];
  const elbow = [(from[0] + hand[0]) / 2 + out, (from[1] + hand[1]) / 2 + sag];
  limb(P, [from, elbow, hand], { thick: 2, tone: 0.2, spread: 0.75, long: 3, margin: 6, ground });
}

/** An arm with three fingers on the end of it. */
function limb(P, joints, { thick, tone, spread, long, margin, light = SKIN[2], ground }) {
  const [xs, ys] = [0, 1].map((axis) => joints.map((joint) => joint[axis]));
  const [left, top] = [xs, ys].map((list) => Math.round(Math.min(...list) - margin));
  part(P, left, top, Math.max(...xs) - left + 9, Math.max(...ys) - top + 9, (S) => {
    const [a, b, [x, y]] = joints.map((joint) => [joint[0] - left, joint[1] - top]);
    tube(S, a, b, [x, y], () => thick, (v) => skin(v, tone));
    const way = Math.atan2(y - b[1], x - b[0]);
    for (const turn of [-spread, 0, spread]) {
      for (let r = 0; r < long; r += 1) {
        const [fx, fy] = [x + Math.cos(way + turn) * r, y + Math.sin(way + turn) * r];
        S.dot(fx, fy, light);
        if (thick > 2 && r < 3) S.dot(fx + 1, fy, SKIN[2]);
      }
    }
  }, { ground });
}

/** What each of his eyes does, the big one first. */
const EYES = {
  none: [], one: ['open'], blink: ['shut'],
  open: ['open', 'open'], shut: ['shut', 'shut'], glad: ['glad', 'glad'], squint: ['squint', 'squint'],
};

/** An eye `r` dots about its middle. Shut it is a thin line, and glad a thin arch. */
function eye(P, x, y, r, how, small, [lx, ly], brow) {
  if (how === 'shut' || how === 'glad') {
    for (let i = -r; i <= r; i += 1) {
      const end = Math.abs(i) === r;
      let down = end ? 1 : 0;
      if (how === 'shut') down = end && r > 1 ? 0 : 1;
      P.dot(x + i, y + down, INK.K);
    }
    return;
  }
  const [wide, pupil] = small ? [3, 1] : [4, 2];
  const [left, top] = [x - (small ? 1 : 2), y - (small ? 1 : 2)];
  const across = left + Math.round(((lx + 1) / 2) * (wide - pupil));
  P.rect(left, top - 1, wide, 1, brow);
  if (how === 'squint') {
    P.rect(left, top + wide - 2, wide, 2, INK.w);
    P.rect(left, top + wide - 3, wide, 1, INK.K);
    P.rect(across, top + wide - 2, pupil, pupil, INK.K);
    return;
  }
  P.rect(left, top, wide, wide, INK.w);
  P.rect(across, top + Math.round(((ly + 1) / 2) * (wide - pupil)), pupil, pupil, INK.K);
}

/** The same close by, where there is room for it to be round. */
function roundEye(P, x, y, r, how, small, [lx, ly]) {
  if (how === 'shut') {
    for (let i = -r; i <= r; i += 1) P.dot(x + i, y + (Math.abs(i) === r ? 0 : 1), INK.K);
    return;
  }
  for (let j = -r - 1; j <= r + 1; j += 1) {
    for (let i = -r - 1; i <= r + 1; i += 1) {
      const d = Math.hypot(i, j);
      if (d <= r + 0.45) P.dot(x + i, y + j, d > r - 0.6 ? INK.K : INK.w);
    }
  }
  const pupil = small ? 2 : 3;
  const room = r - 1 - pupil / 2;
  const [cx, cy] = [Math.round(x + lx * room - (pupil - 1) / 2), Math.round(y + ly * room - (pupil - 1) / 2)];
  P.rect(cx, cy, pupil, pupil, INK.K);
  if (!small) P.dot(cx, cy, INK.w);
}

/** His neck, which is most of him and has rings, from the row `hip` up to `chin`. */
function neck(P, x, hip, chin, { scale, neck: { thick, thin, ring } }, out, ground) {
  const [left, top] = [x - 9 * scale, chin - 4];
  const [dx, dy] = [Math.round(left), Math.round(top)];
  const [from, to] = [[x - dx, hip + 1.4 * scale - dy], [x - dx, chin - dy - 2]];
  const run = from[1] - to[1];
  const fat = (k) => (k < 0.1 && out ? lerp(3, thick, k * 10) : lerp(thick, thin, Math.min(1, k * 2)));
  const ringed = (v, k) => {
    if (k > 0.88) return skin(v, 0.9);
    return skin(v, Math.floor(k * run + 1) % ring === 0 ? 0.8 : 0);
  };
  part(P, left, top, 18 * scale, from[1] + 5 * scale, (S) => tube(S, from, [from[0], (from[1] + to[1]) / 2], to, fat, ringed), { ground });
}

/** His head, which turns to stone from the top as `hue` goes from 1 to 0. */
function head(P, x, chin, { head: rows, eyes: places }, { hue, eyes, look, rim }, ground) {
  const how = EYES[eyes];
  if (!how) throw new Error(`the local has no eyes for "${eyes}"`);
  const [w, h] = [rows[0].length, rows.length];
  const [left, top] = [Math.round(x - w / 2), Math.round(chin - h + 2)];
  part(P, left - 1, top - 1, w + 2, h + 2, (S) => {
    rows.forEach((row, j) => [...row].forEach((shade, i) => {
      if (shade === '.') return;
      const alive = hue >= 1 || grain(i, j) < hue * 1.3 - ((h - j) / h) * 0.3;
      S.dot(i + 1, j + 1, (alive ? SKIN : STONE)[shade]);
    }));
  }, { ground, line: hue > 0.5 || rim ? INK.K : 0 });
  const paint = h > 11 ? roundEye : eye;
  how.forEach((what, i) => {
    const [ex, ey, r] = places[i];
    paint(P, left + ex, top + ey, r, what, i > 0, look, (hue > 0.5 ? SKIN : STONE)[4]);
  });
}

/** Where he is when `up` of him is out of the ground: the rows of his hip and chin, and the first one he may not be seen in. */
function stand(y, up, { scale, head: { length } }, long, hides) {
  const [hip, reach] = [13 * scale, long * scale];
  const down = Math.round((1 - up) * (hip + reach - 2 + hides));
  return { sunk: down, hip: y + down - hip, chin: y + down - hip - reach, ground: up < 1 ? y + 1 : Infinity, length };
}

/**
 * All of him, with his middle over `x` and his feet on the ground at `y`.
 *
 * `up` is how much of him is out of the ground and `hue` how much of him is not a rock. `neck` is how long that is, and
 * `stance` how far apart his feet are; `step` counts his steps, `floor` says how much lower the ground is so far from his
 * middle, and `lift` how high he holds each foot. `left` and `right` are where his hands are, from his shoulder, and how his
 * elbows bend; `eyes` is one of `EYES` and `look` where they look. A `rim` keeps the line round him while he is a rock.
 * Returns where his shoulder is, for an arm that goes further than these do.
 */
export function local(P, x, y, {
  up = 1, hue = 1, neck: long = 12, stance = 6.6, step, floor = () => 0, lift = [0, 0, 0], socks = [1, 0, 1], left, right, eyes = 'open', look = [0, 0], rim = false,
} = {}) {
  const { sunk, hip, chin, ground } = stand(y, up, FAR, long, 3);
  const out = up > 0.3;
  // Three legs, like a stool. The one in the middle is the nearest
  const leg = (i) => {
    const wide = [-1, 1, 0][i] * stance;
    const swing = (step ?? 0) * 6.283 + i * 2.094;
    const [sway, rise] = step === undefined ? [0, 0] : [Math.cos(swing) * 1.6, Math.max(0, Math.sin(swing)) * 2.6];
    const ankle = [x + wide + sway, y + sunk + floor(wide + sway) - (i === 2 ? 4 : 5.4) - rise - lift[i]];
    const hub = [x + [-1.2, 1.2, 0][i], hip];
    const [ox, oy] = [Math.round(Math.min(ankle[0], hub[0]) - 8), Math.round(hip - 3)];
    const knee = [i === 2 ? ankle[0] : ankle[0] + wide * 0.34, hip + (i === 2 ? 1 : -1.4)];
    const joints = [hub, knee, ankle].map(([a, b]) => [a - ox, b - oy]);
    part(P, ox, oy, Math.abs(ankle[0] - hub[0]) + 16, ankle[1] - oy + 3, (S) => tube(S, ...joints, () => 2, (v) => skin(v, i === 1 ? 0.7 : 0.25)), { ground });
    foot(P, ...ankle, i ? 1 : -1, socks[i], ground);
  };
  if (out) {
    leg(0);
    leg(1);
  }
  neck(P, x, hip, chin, FAR, out, ground);
  if (out) leg(2);
  const shoulder = [x, lerp(hip + 1.4, chin - 2, 0.42)];
  if (up >= 0.5) {
    if (left) arm(P, -1, shoulder, left, ground);
    if (right) arm(P, 1, shoulder, right, ground);
  }
  head(P, x, chin, FAR, { hue, eyes, look, rim }, ground);
  return shoulder;
}

/** The same close by, and never more than his head and neck out of the dust. */
export function lurker(P, x, y, { up = 0, hue = 1, eyes = 'open', look = [0, 0] } = {}) {
  const { hip, chin, ground } = stand(y, up, NEAR, 12, 5);
  neck(P, x, hip, chin, NEAR, false, ground);
  head(P, x, chin, NEAR, { hue, eyes, look, rim: false }, ground);
}

/** Only his arm, out of a hole at `a`, past `b` to `c`. `shut` closes his fingers. */
export function reach(P, a, b, c, shut) {
  limb(P, [a, b, c], { thick: 3, tone: 0.2, spread: shut ? 0.42 : 0.85, long: 5, margin: 7, light: SKIN[1] });
}

/** Two eyes in the dark, the big one on the left. */
export function lurking(P, x, y, [lx, ly], shut) {
  const [left, top] = [Math.round(x), Math.round(y)];
  if (shut) {
    P.rect(left - 6, top, 4, 1, INK.d);
    P.rect(left + 2, top, 3, 1, INK.d);
    return;
  }
  P.rect(left - 6, top - 1, 5, 3, INK.w);
  P.rect(left - 5, top - 2, 3, 5, INK.w);
  P.rect(left + 2, top - 1, 4, 2, INK.w);
  P.rect(left + 3, top - 2, 2, 4, INK.w);
  const row = top - (ly < 0 ? 1 : 0);
  P.rect(left - (lx < 0 ? 5 : 4), row, 2, 2, INK.K);
  P.rect(left + (lx < 0 ? 2 : 4), row, 2, 1, INK.K);
}
