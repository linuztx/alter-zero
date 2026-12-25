// The place he has landed in, and everything in it that stands still. See
// docs/distribution/website.md *How it is drawn*.
import { INK } from '../paints.js';
import { ink, rnd } from '../pixels.js';
import { gangway, hatch, pile } from './bay.js';
import { giant } from './giant.js';
import { boulder, dust, halo, hills, shadow, skyline, space } from './ground.js';
import { bayOf, plan } from './yard.js';

/** The mountains behind it: how far across, and how high. */
const RANGE = [[0, 13], [0.1, 8], [0.22, 18], [0.35, 7], [0.5, 9], [0.62, 4], [0.75, 13], [0.9, 7], [1, 14]];

/** The craters nobody could miss: how far to the right, how far away and how big. */
const CRATERS = [
  [-2.42, 5, 0.7], [2.73, 5.4, 0.78], [0.43, 8.6, 0.68], [-5.83, 10.4, 1.25], [6.57, 11.6, 1.25], [-1.61, 15, 1.25],
  [3.97, 19, 1.46], [-11.16, 21, 2.39], [14.26, 25, 2.81], [0.99, 29, 2.29], [-6.2, 33, 2.39],
];

/** The Earth's own light. */
const EARTHLIGHT = ink('#4aa0ff');

/** A box of the page in dots of `s` pixels, `more` of them wider on every side. */
const inDots = ({ x, y, w, h }, s, more = 0) => ({ x: x / s - more, y: y / s - more, w: w / s + 2 * more, h: h / s + 2 * more });
const listed = ({ x, y, w, h }) => [x, y, w, h];

/** One box round a row of links, with room for its stars to end. */
function round(boxes) {
  const [left, top] = [Math.min(...boxes.map(({ x }) => x)), Math.min(...boxes.map(({ y }) => y))];
  const right = Math.max(...boxes.map(({ x, w }) => x + w));
  const bottom = Math.max(...boxes.map(({ y, h }) => y + h));
  return [left - 3, top - 2, right - left + 6, bottom - top + 4];
}

/** What `plan` wants to know of the yard, from boxes of the page. */
export function yardOf({ s, yard, panel, sign }) {
  const from = (box) => inDots({ ...box, x: box.x - yard.x, y: box.y - yard.y }, s);
  return { W: Math.ceil(yard.w / s), H: Math.ceil(yard.h / s), s, panel: from(panel), sign: from(sign) };
}

/**
 * Paints all of it on `P`, `s` pixels to the dot, for a window `width` wide.
 * `words`, `menu`, `panel`, `sign`, `globe` and `yard` are where the page has
 * them, in pixels. Returns the row of the horizon and the other rocket's screen.
 */
export function scenery(P, view) {
  const { s, width, words, menu, yard } = view;
  const at = plan(yardOf(view));
  const [ox, oy] = [Math.round(yard.x / s), Math.round(yard.y / s)];
  const horizon = oy + at.horizon;
  const down = P.h - horizon;
  const [panel, sign, globe] = [view.panel, view.sign, view.globe].map((box) => inDots(box, s));

  const quiet = words.map((box) => listed(inDots(box, s)));
  if (menu.length) quiet.push(round(menu.map((box) => inDots(box, s))));
  space(P, 0, P.h, { tall: horizon + 6, clear: quiet });
  halo(P, globe.x + globe.w / 2, globe.y + globe.h / 2, globe.w * 0.86, EARTHLIGHT, 0.5);

  // The Moon is small enough for the horizon to bend
  const top = Float32Array.from({ length: P.w }, (_, x) => horizon + ((x - P.w * 0.47) / (P.w * 0.53)) ** 2 * 7);
  hills(P, top, skyline(P.w, RANGE, 1.6, 5));
  const clear = [listed(inDots(view.sign, s, 5))];
  dust(P, {
    top, clear, seed: 4, eye: P.w * 0.47, high: (211 * down) / 62, back: (3.4 * down) / 62, big: CRATERS,
    swept: [[sign.x - 14, sign.y - 9, sign.w + 32, sign.h + 18]],
  });
  broom(P, Math.round(sign.x + sign.w) + 9, Math.round(sign.y + sign.h) + 5);
  boulders(P, horizon, clear);
  if (panel.y + panel.h > horizon - 24) legs(P, panel, horizon);

  const { rocket, flag, tin } = at;
  let tip;
  if (width <= 900) tip = oy + (s === 3 ? 4 : 2);
  else if (width < 1181) tip = 26;
  const { screen } = giant(P, ox + rocket.x, oy + rocket.y, rocket.w, tip);
  shadow(P, ox + flag.x + 1, oy + flag.y + 1, 34, 1);
  shadow(P, ox + tin.x - 3, oy + tin.y, Math.round(64 * tin.k), Math.round(3 * tin.k));
  const bay = bayOf(at);
  gangway(P, bay, ox, oy);
  hatch(P, bay, 0, false, ox, oy);
  pile(P, bay, ox, oy);
  return { horizon, screen };
}

function boulders(P, horizon, clear) {
  const down = P.h - horizon;
  for (let i = 0; i < P.w / 14; i += 1) {
    const near = rnd(i, 71);
    const [x, y, size] = [rnd(i, 70) * P.w, horizon + 9 + near * (down - 12), 0.5 + near * 1.1];
    if (clear.some(([left, top, w, h]) => x > left - 6 && x < left + w && y > top && y < top + h + 6)) continue;
    boulder(P, x, y, (3 + rnd(i, 72) * 5) * size, (2 + rnd(i, 73) * 3) * size);
  }
}

/** The panel is a sign, and stands on two legs of its own. */
function legs(P, { x, y, w, h }, horizon) {
  for (const across of [0.16, 0.8]) {
    const [left, top] = [Math.round(x + w * across), Math.round(y + h) - 3];
    const foot = Math.max(top + 8, horizon + 16);
    shadow(P, left + 2, foot + 1, 46, 1);
    P.rect(left - 1, top, 6, foot - top, INK.K);
    P.rect(left, top, 4, foot - top, INK.d);
    P.rect(left, top, 1, foot - top, INK.S);
    P.rect(left + 3, top, 1, foot - top, INK.D);
    P.rect(left - 4, foot, 12, 3, INK.K);
    P.rect(left - 3, foot, 10, 1, INK.S);
    P.rect(left - 3, foot + 1, 10, 1, INK.d);
  }
}

const STRAW = [INK.y, INK.z, INK.Y];

/** Somebody keeps the place tidy. The dust is smooth in front of it. */
function broom(P, x, y) {
  shadow(P, x - 3, y, 26, 0);
  for (let i = 0; i < 27; i += 1) {
    const across = x + Math.round(i * 0.4);
    P.rect(across - 1, y - 1 - i, 4, 1, INK.K);
    P.dot(across, y - 1 - i, INK.B);
    P.dot(across + 1, y - 1 - i, INK.n);
  }
  for (let j = 0; j < 7; j += 1) {
    const half = 3 + (j >> 1);
    for (let i = -half; i <= half; i += 1) {
      let c = STRAW[(i + 9) % 3];
      if (Math.abs(i) === half || j === 6) c = INK.K;
      else if (j < 2) c = INK.t;
      P.dot(x + i - (j >> 2), y - 2 + j, c);
    }
  }
}
