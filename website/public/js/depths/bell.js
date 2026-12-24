// The diving bell, with Crest in it: it hangs under the boat, keeps beside
// whatever is being read, and ends up on the seabed.
// See docs/distribution/website.md *The page*.
import { bubbles } from '../dressing.js';
import { CREST } from '../mascots.js';
import { lay } from '../page.js';
import { FONT, INK, RAMP, TINT } from '../paints.js';
import { Pix, clamp, ease, grain, ink, pickInk } from '../pixels.js';
import { within } from '../stage.js';
import { bed, drained } from './seabed.js';

/** CSS pixels to a dot, whatever the window. */
const U = 4;
/** How far the lower edge of the canvas is under the place where the bell hangs, in pixels. */
const UNDER = 150;
/** How deep the sea is, in metres: as deep as it gets anywhere. */
const DEEPEST = 10935;

/** Where the bell hangs while the middle of the window is at `reading` and its lower edge at `low`. */
export function berth(reading, low, height, first, last) {
  const beside = clamp(reading + 40, first, last);
  return beside + (last - beside) * ease((low - height + 420) / 400);
}

/** What the gauge says a `share` of the way down. The page is not to scale: it would be a long one. */
export const metres = (share) => Math.round(clamp(share, 0, 1) ** 2.3 * DEEPEST);

export class Bell {
  constructor(dive, canvas) {
    this.dive = dive;
    this.canvas = canvas;
    this.seabed = dive.root.querySelector('.seabed');
    /** The sections that show him somewhere else. */
    this.outings = dive.root.querySelectorAll('#line, #dark');
    this.pod = pod();
    dive.stage.play(canvas, 24, (t, still) => this.draw(t, still), dive.root);
  }

  draw(t, still) {
    const { dive, canvas } = this;
    const { g, w, h, H, P } = dive.paper(canvas, U);
    const route = this.route();
    const last = route.at(-1);
    const speed = this.sink(route[0].y, last.y, still);
    const x = along(route, dive.depth) + (still ? 0 : Math.sin(t / 1500) * 5);
    canvas.style.transform = `translate3d(${Math.round(x - w / 2)}px, ${Math.round(dive.depth - h + UNDER)}px, 0)`;

    const [left, top] = [10, H - 62];
    this.rope(P, left + 22, top, route[0].y, speed, t);
    P.paste(this.pod, left, top);
    P.rect(left + 12, top + 30, 21, 6, BENCH);
    if (this.isOut(dive.depth)) sign(P, left, top);
    else P.mascot(this.face(t, still, speed, w), left + 14, top + 22, 1, TINT.crest);
    P.dot(left + 13, top + 21, INK.G);
    P.rect(left + 14, top + 20, 3, 1, INK.G);
    lay(g, P, U);

    // No water, no bubbles
    const n = drained(dive.unplugged) > 0.8 ? 0 : 6;
    bubbles(g, n, t, still, 3800, (k, i) => [w / 2 + 74 + Math.sin(k * 9 + i) * 9, h - 90 - k * 300], 2);
    gauge(g, w / 2, top * U - 29, metres((dive.depth - dive.waterline) / (last.y - dive.waterline)));
  }

  /** The three places it swings between on its way down: the boat, the right margin and the sand. */
  route() {
    const { dive, seabed } = this;
    const { width, narrow, dot: s, hero } = dive;
    const aground = width * (narrow ? 0.84 : 0.915);
    const sand = bed(aground / s, Math.ceil(seabed.clientHeight / s)) * s;
    return [
      dive.mooring,
      { x: width * (narrow ? 0.84 : 0.918), y: hero.clientHeight + 200 },
      { x: aground, y: dive.topOf(seabed) + sand - 98 },
    ];
  }

  /** Lowers it, or hauls it up, some of the way to where it ought to be, and returns how far. */
  sink(first, last, still) {
    const { dive } = this;
    const { narrow, height, low } = dive;
    let goal = first;
    if (!still) goal = narrow ? (low > height - 420 ? last : first) : berth(dive.reading, low, height, first, last);
    // Under a narrow page there is no margin to go down, so it is at one end or the other
    if (narrow && Math.abs(goal - dive.depth) > 1600) dive.depth = goal === last ? last - 420 : first;
    if (still || dive.depth === undefined) dive.depth = goal;
    const moved = (goal - dive.depth) * 0.13;
    dive.depth += moved;
    return moved;
  }

  isOut(depth) {
    return [...this.outings].some((section) => {
      const top = this.dive.topOf(section);
      return depth > top + 60 && depth < top + section.clientHeight - 60;
    });
  }

  /** It swings when the bell is in a hurry, and fades out upwards once the boat is too far away to see. */
  rope(P, x, end, first, speed, t) {
    const { dive } = this;
    const boat = P.h - (dive.depth - dive.waterline + UNDER) / U;
    const start = Math.max(dive.narrow ? 27 : 0, boat);
    const near = dive.depth < first + 60;
    const swing = Math.min(3, Math.abs(speed) * 0.15);
    for (let y = start; y < end + 1; y += 1) {
      if (near || (y - start) / 60 > grain(0, y)) P.dot(x + Math.round(Math.sin(y * 0.05 + t / 700) * swing), y, INK.D);
    }
  }

  face(t, still, speed, w) {
    const { dive } = this;
    if (still) return CREST.rest;
    if (dive.cheering) return t % 300 < 150 ? CREST.arms : CREST.flare;
    if (Math.abs(speed) > 9) return CREST.wide;
    if (t % 4100 < 170) return CREST.shut;
    if (performance.now() - dive.pointer.t > 6000) return CREST.rest;
    const [x] = within(this.canvas, dive.pointer);
    return x < w * 0.38 ? CREST.left : x > w * 0.62 ? CREST.right : CREST.rest;
  }
}

/** How far across the page the route is at `depth`. */
function along(route, depth) {
  const [from, to] = depth < route[1].y ? route : route.slice(1);
  return from.x + (to.x - from.x) * ease((depth - from.y) / (to.y - from.y));
}

const BENCH = ink('#0b5260');
const GLASS = ink('#06323d');

/** The bell itself, painted once: a brass dome with a window, on three feet. */
function pod() {
  const P = new Pix(44, 50);
  const { gold } = RAMP;
  const row = (y, half, worn = 0) => {
    for (let x = -half; x <= half; x += 1) {
      const shade = Math.abs((x / half + 1) / 2 - 0.28) * 5.4 + (y > 32 ? 0.5 : 0) + worn;
      P.dot(22 + x, y, Math.abs(x) === half ? INK.k : pickInk(gold, shade, x + 50, y));
    }
  };
  // The shackle
  P.rect(20, 0, 5, 1, INK.k);
  P.rect(19, 1, 1, 4, INK.k);
  P.rect(25, 1, 1, 4, INK.k);
  P.rect(17, 5, 11, 2, INK.k);
  for (let y = 7; y < 16; y += 1) row(y, Math.round(17 * Math.sqrt(1 - ((16.5 - y) / 10) ** 2)));
  for (let y = 16; y < 40; y += 1) row(y, 17);
  for (let y = 40; y < 44; y += 1) row(y, 20, 1.1);
  P.rect(5, 16, 35, 1, INK.k);
  P.rect(5, 38, 35, 1, INK.k);
  for (let i = 0; i < 8; i += 1) {
    P.dot(7 + i * 4.3, 14, gold[0]);
    P.dot(7 + i * 4.3, 41, gold[0]);
  }
  for (const x of [4, 20, 37]) P.rect(x, 44, 4, 5, INK.k);
  P.rect(1, 48, 43, 2, INK.k);
  P.rect(9, 19, 27, 18, INK.k);
  P.rect(10, 18, 25, 20, INK.k);
  P.rect(11, 20, 23, 16, GLASS);
  P.rect(12, 19, 21, 18, GLASS);
  return P;
}

const OUT = ['rrr.r.r.rrr', 'r.r.r.r..r.', 'r.r.r.r..r.', 'rrr.rrr..r.'];

/** What hangs in the window while he is out. */
function sign(P, left, top) {
  P.rect(left + 14, top + 23, 17, 9, INK.F);
  P.art(OUT, INK, left + 17, top + 25);
  for (const x of [18, 26]) P.dot(left + x, top + 22, RAMP.iron[1]);
}

function gauge(g, x, y, deep) {
  const text = `${deep.toLocaleString('en-US')} m`;
  g.font = `700 14px ${FONT.code}`;
  g.textBaseline = 'middle';
  g.textAlign = 'left';
  const wide = g.measureText(text).width;
  g.fillStyle = '#04222b';
  g.fillRect(x - wide / 2 - 9, y - 13, wide + 18, 26);
  g.fillStyle = '#ffd95a';
  g.fillText(text, x - wide / 2, y + 1);
}
