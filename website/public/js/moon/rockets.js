// The benchmark's four rockets, their flames, and the pads and the stand under
// them. His is the tin can; the others are drawn alike, so that only what is
// measured differs. See docs/distribution/website.md *The page*.
import { HULL, INK, ramp, shades } from '../paints.js';
import { Pix, pickInk, rnd } from '../pixels.js';
import { shadow } from './ground.js';
import { lander } from './lander.js';

/** What each of the other three looks like. Their noses differ too: a point, a dome and a flat cap, by `round` and by how `high` they are for their width. */
const LIVERY = [undefined,
  { w: 19, high: 1.25, pointed: true, nose: ramp('uuc'), body: ramp('wSsdDx'), band: ramp('ucV'), port: ramp('Uuc') },
  { w: 22, high: 0.8, nose: ramp('IPR'), body: ramp('wLlBnN'), band: ramp('opP'), port: ramp('Uuc') },
  { w: 25, high: 0.55, checked: true, nose: ramp('dDx'), body: ramp('SsdDxX'), band: ramp('DxX'), port: ramp('Yyo') },
];

const made = new Map();

/** Something that is painted once for each of its `sizes`. */
function once(sizes, paint) {
  const key = sizes.join();
  if (!made.has(key)) made.set(key, paint());
  return made.get(key);
}

/** One of the others, `tall` dots high, with fins that reach `side` dots out. Returns its sheet, the column of its middle and the row of its foot. */
export function rocket(kind, tall, side) {
  const h = Math.round(tall);
  return once(['rocket', kind, h, side], () => {
    const { w, high, pointed, checked, nose, body, band, port } = LIVERY[kind];
    const P = new Pix(w + side * 2, h + 3);
    const cap = Math.min(Math.round(w * high), Math.round(h * 0.42));
    const [foot, mid] = [h - 5, side + (w - 1) / 2];

    const fins = Math.min(22, Math.round(h * 0.36));
    for (const way of [-1, 1]) {
      for (let j = 0; j < fins; j += 1) {
        const half = 1 + (j / fins) * (side - 2);
        const [x, y] = [Math.round(way < 0 ? side - half : side + w - 1), foot - fins + j + 2];
        P.rect(x - (way < 0 ? 1 : 0), y, Math.round(half) + 2, 1, INK.K);
        let c = band[2];
        if (way < 0) c = band[j % 6 < 2 ? 1 : 0];
        P.rect(x, y, Math.max(1, Math.round(half)), 1, c);
      }
    }

    /** How wide it is `j` rows down, to either side. */
    const width = (j) => {
      if (j >= cap) return w / 2;
      const k = (j + 1) / cap;
      return (w / 2) * (pointed ? k ** 0.72 : Math.sqrt(1 - (1 - k) ** 2));
    };
    for (let j = 0; j < foot; j += 1) {
      const half = width(j);
      const up = foot - j;
      const ringed = (up > 6 && up < 11) || (j > cap + 2 && j < cap + 6);
      for (let i = 0; i < w; i += 1) {
        const out = Math.abs(i + 0.5 - w / 2);
        if (out > half) continue;
        // The sun is on its left, a little way in
        const v = Math.abs(i / w - 0.3) * 6.2 + (i / w > 0.3 ? 0.4 : 0);
        const square = checked && up > 14 && up < 26 && (Math.floor(i / (w / 4)) + (up > 20 ? 1 : 0)) % 2 === 1;
        let c = pickInk(body, Math.min(4.9, v), side + i, j);
        if (out > half - 1.1 || j === 0 || j === cap) c = INK.K;
        else if (j < cap) c = pickInk(nose, v * 0.55, side + i, j);
        else if (ringed || square) c = pickInk(band, v * 0.5, side + i, j);
        P.dot(side + i, j, c);
      }
    }
    P.rect(side + 3, foot, w - 6, 1, INK.K);
    P.rect(side + 5, foot + 1, w - 10, 3, INK.K);
    P.rect(side + 6, foot + 1, w - 12, 2, INK.d);
    for (let i = 0, y = cap + 13; y < foot - 28 && i < 9; y += 15, i += 1) {
      P.disc(mid, y, 3.7, INK.K);
      P.disc(mid, y, 2.7, (x, j) => pickInk(port, (j - y + 3) / 3, x, j));
    }
    return { P, mid: Math.round(mid), foot: h };
  });
}

/** His, `k` times its size, on a sheet of its own. Its `roof` is the highest row that he can stand on. */
export const tin = (k) => once(['tin', k], () => {
  const P = new Pix(Math.round(60 * k), Math.round(62 * k));
  const mid = Math.round(30 * k);
  lander(P, mid, P.h - 4, k, { shadow: false });
  const wide = (y) => P.d.subarray(y * P.w, (y + 1) * P.w).filter(Boolean).length;
  const roof = [...Array(P.h).keys()].find((y) => wide(y) >= 15 * k);
  return { P, mid, foot: P.h - 2, roof };
});

const FLAME = ramp('wYyop');

/** A flame of just this `long`, `half` as wide at the top. */
export function jet(P, x, y, half, long, t, seed) {
  for (let j = 0; j < long; j += 1) {
    const k = j / Math.max(1, long);
    const out = Math.max(0.5, half * (1 - k ** 1.6) * (0.8 + 0.2 * Math.sin(t / 60 + j * 0.8 + seed)));
    for (let i = Math.round(-out); i <= out; i += 1) {
      const flicker = (rnd(i, j + Math.floor(t / 70)) - 0.5) * 0.7;
      P.dot(x + i, y + j, pickInk(FLAME, (Math.abs(i) / out) * 1.9 + k * 2.2 + flicker, x + i, y + j));
    }
  }
}

const [MINE, THEIRS] = [shades('#fff6c4', '#ffd45a', '#efae30', '#a86a18'), shades('#ffffff', '#ece6ec', '#cfc8d8', '#8f89a6')];

/** A pad, with its name on the front of it: `mine` is yellow. */
export function slab(P, { x, y, w, h }, mine) {
  const shade = mine ? MINE : THEIRS;
  shadow(P, x + w - 6, y + h - 1, Math.min(34, Math.round(w * 0.5)), 3);
  for (let j = 0; j < 6; j += 1) {
    const inset = 6 - j;
    P.rect(x + inset - 1, y - 6 + j, w - inset * 2 + 2, 1, INK.K);
    if (j) P.rect(x + inset, y - 6 + j, w - inset * 2, 1, j === 1 ? shade[0] : shade[1]);
  }
  P.rect(x - 1, y, w + 2, h, INK.K);
  for (let j = 1; j < h - 1; j += 1) {
    for (let i = 0; i < w; i += 1) {
      let c = pickInk(shade, 0.9 + (j / h) * 1.1, x + i, y + j);
      if (j < 2) [c] = shade;
      else if (j > h - 3) c = shade[3];
      P.dot(x + i, y + j, c);
    }
  }
  for (let i = 0; i < w; i += 1) if (i % 8 < 4) P.rect(x + i, y + 2, 1, 2, mine ? INK.P : INK.d);
  P.rect(x, y + 4, w, 1, INK.K);
}

const BRASS = ramp('YyzZq');

/** A beam over all four pads with an engine hanging from it over each, and two legs on each: its top is the sheet's, and the pads are `down` below that. */
export function stand(P, pads, down, small) {
  const [first, last] = [pads[0].x, pads[3].x + pads[3].w];
  for (const { x, w } of pads) {
    for (const left of [x + 1, x + w - 4]) {
      for (let y = 6; y < down - 5; y += 1) {
        P.rect(left - 1, y, 5, 1, INK.K);
        P.dot(left, y, INK.O);
        P.dot(left + 1, y, INK.o);
        P.dot(left + 2, y, INK.P);
      }
      P.rect(left - 3, down - 6, 9, 3, INK.K);
      P.rect(left - 2, down - 6, 7, 1, INK.o);
    }
  }
  P.rect(first - 2, 0, last - first + 4, 8, INK.K);
  P.rect(first - 1, 1, last - first + 2, 6, INK.R);
  for (let x = first - 1; x <= last; x += 1) {
    const step = (((x - first) % 8) + 8) % 8;
    P.dot(x, 2 + (step < 4 ? step : 8 - step), INK.o);
    P.dot(x, 1, INK.O);
    P.dot(x, 6, INK.p);
  }
  pads.forEach(({ mid }, i) => {
    const shade = i ? HULL : BRASS;
    const long = small ? 5 : 8;
    P.rect(mid - 4, 7, 9, 3, INK.K);
    P.rect(mid - 3, 7, 7, 2, shade[2]);
    for (let j = 0; j < long; j += 1) {
      const half = 2.5 + (j / long) * (small ? 4 : 6);
      for (let out = Math.round(-half) - 1; out <= half + 1; out += 1) {
        const c = Math.abs(out) > half ? INK.K : pickInk(shade, (out / half + 1) * 1.9 + (j === long - 1 ? 1 : 0), mid + out, j);
        P.dot(mid + out, 9 + j, c);
      }
    }
  });
}

const GLASS = shades('#16284a', '#1d3a68', '#2a5590');

/** A magnifying glass of `r` dots, with a big look at his. Returns its sheet and where its middle is on that. */
export const lens = (r) => once(['lens', r], () => {
  const P = new Pix(r * 2 + 36, r * 2 + 20);
  const c = r + 3;
  for (let i = 0; i < 26; i += 1) {
    for (let j = -2; j < 3; j += 1) {
      let shade = j < 0 ? INK.B : INK.b;
      if (Math.abs(j) > 1) shade = INK.K;
      else if (i < 4) shade = INK.s;
      P.dot(c + r * 0.68 + i * 0.9 + j * 0.5, c + r * 0.72 + i * 0.62 - j * 0.8, shade);
    }
  }
  for (const [reach, shade] of [[r + 2, INK.K], [r + 1, INK.S], [r, INK.K]]) P.disc(c, c, reach, shade);
  P.disc(c, c, r - 1, (x, y) => pickInk(GLASS, ((x - c + y - c + r * 2) / r) * 0.6, x, y));
  const { P: ship } = tin(r > 14 ? 0.5 : 0.38);
  for (let y = 0; y < ship.h; y += 1) {
    for (let x = 0; x < ship.w; x += 1) {
      const [left, top] = [c - (ship.w >> 1) + x, c - (ship.h >> 1) + y + 1];
      if (ship.at(x, y) && Math.hypot(left - c, top - c) < r - 1) P.dot(left, top, ship.at(x, y));
    }
  }
  for (let turn = -2.7; turn < -1.9; turn += 0.05) P.dot(c + Math.cos(turn) * (r - 3), c + Math.sin(turn) * (r - 3), INK.w);
  return { P, x: c, y: c };
});
