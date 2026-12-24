// The ground between two scenes: a path across it, the earth under it, and the
// treetops of the next scene in front. Crest walks each one as it is read.
// See docs/distribution/website.md *How it is drawn*.
import { kept, lay } from '../page.js';
import { FONT, INK, SEAM, TINT, ramp } from '../paints.js';
import { Pix, clamp, grain, ink, pickInk, rnd } from '../pixels.js';
import { CREST, WALK } from '../mascots.js';
import { FIR, fir, swell } from './nature.js';
import { lantern, raccoon } from './props.js';

/** How far above the ground its canvas starts, in CSS pixels, so that he is whole at the top of a slope. */
export const HEADROOM = 60;

/** Each stretch by the section it leads to: what grows on it, what it is made of, where its signpost stands. */
const STRETCHES = [
  { to: 'bag', says: 'His bag', post: 0.3, turf: ramp('Gg'), soil: ramp('nNmmMM'), firs: FIR.day, into: ink('#2b6b45'), who: fox },
  { to: 'stories', says: 'Ghost stories', post: 0.56, turf: ramp('ij'), soil: ramp('NmmMMM'), firs: FIR.dusk, into: INK.q, who: eyes },
  { to: 'fire', says: 'The fire', post: 0.36, turf: ramp('jJ'), soil: ramp('mmMMqq'), firs: FIR.night, into: INK.Q, dark: true },
  { to: 'night', says: 'Trail camera', post: 0.6, turf: ramp('jJ'), soil: ramp('mMMqQQ'), firs: FIR.night, into: ink('#06100f'), dark: true },
  { to: 'stove', says: 'Coffee', post: 0.4, turf: ramp('Jq'), soil: ramp('mMMMqq'), firs: FIR.night, into: ink('#2a2450'), dark: true, who: thief },
  { to: 'here', says: 'Site 5', post: 0.5, turf: ramp('Gg'), soil: ramp('bnNNmm'), firs: FIR.mid, into: INK.j },
];

export class Trail {
  constructor(camp) {
    this.stretches = STRETCHES.map((ground, i) => new Stretch(camp, ground, i + 1));
  }
}

/** Where the path runs on a stretch `W` by `H` dots: down one way, then the other. */
export const pathOn = (n, W, H) => (x) =>
  H * 0.4 + (x / W - 0.5) * headingOf(n) * Math.min(12, W * 0.06) + swell(x, 0.04, 1.6, n * 2 + 1);

/** 1 to the right, -1 to the left. */
const headingOf = (n) => (n % 2 ? -1 : 1);

class Stretch {
  constructor(camp, ground, n) {
    this.camp = camp;
    this.ground = ground;
    this.n = n;
    this.heading = headingOf(n);
    this.canvas = camp.root.querySelector(`#to-${ground.to} canvas`);
    this.earth = kept();
    this.him = { along: undefined, walked: 0, moved: 0, seen: 0, way: 1 };
    camp.stage.play(this.canvas, 20, (t, still) => this.draw(t, still));
  }

  draw(t, still) {
    const { g, w, s, W, H: all, P } = this.camp.paper(this.canvas);
    const top = Math.round(HEADROOM / s);
    const H = all - top;
    const path = pathOn(this.n, W, H);
    const ground = (x) => Math.round(top + path(x));
    const post = Math.round(W * this.ground.post);
    signpost(g, this.ground.says, post, ground(post), s, this.heading, w);

    this.ground.who?.(P, W, ground, t);
    if (still) this.rest(t);
    else this.walk(t, W, this.canvas.clientHeight - HEADROOM);
    const { along, walked, moved, way } = this.him;
    if (along > 0.005 && along < 0.995) {
      const right = this.heading > 0;
      let x = right ? -34 + along * (W + 50) : W + 16 - along * (W + 50);
      if (still) x = post + (right ? -48 : 16);
      hiker(P, Math.round(x), ground(clamp(x + 9, 0, W - 1)), {
        facing: way * this.heading, walked, rested: still ? 0 : t - moved, t, dark: this.ground.dark,
      });
    }
    P.paste(this.earth([W, H], () => this.dig(W, H, path)), 0, top);
    lay(g, P, s);
  }

  rest(t) {
    Object.assign(this.him, { along: 0.5, moved: t });
  }

  /** Follows the reader across, no faster than he can walk. */
  walk(t, W, high) {
    const { him, camp } = this;
    const line = camp.topOf(this.canvas) + HEADROOM + high * 0.3;
    const wanted = clamp((camp.reading - line + 300) / 600, 0, 1);
    him.along ??= wanted;
    const gap = wanted - him.along;
    const pace = (clamp(Math.abs(gap) * 3.2, 0.1, 0.62) * Math.min(80, t - (him.seen || t))) / 1000;
    const step = clamp(gap, -pace, pace);
    him.seen = t;
    him.along += step;
    if (Math.abs(step) > 1e-5) {
      him.walked += Math.abs(step) * (W + 60);
      him.moved = t;
      him.way = Math.sign(step);
    }
  }

  /** The earth, and the firs in front of it. */
  dig(W, H, path) {
    const { n, ground: { turf, soil, firs, into } } = this;
    const P = new Pix(W, H);
    for (let x = 0; x < W; x += 1) {
      const top = Math.round(path(x));
      const roots = 4 + rnd(x, n) * 3;
      for (let y = top; y < H; y += 1) {
        const down = y - top;
        let c = down < 2 ? turf[0] : turf[1];
        if (down >= roots) c = pickInk(soil, (down - 4) * 0.16 + (rnd(x >> 1, y) - 0.5) * 0.7, x, y);
        P.dot(x, y, c);
      }
      if (rnd(x, n + 40) > 0.8) P.rect(x, top - (rnd(x, n + 41) > 0.5 ? 2 : 1), 1, 2, turf[0]);
    }
    for (let i = 0; i < W / 13; i += 1) {
      const x = rnd(i, n + 3) * W;
      const y = path(x) + 8 + rnd(i, n + 4) * H * 0.3;
      P.rect(x, y, 2 + rnd(i, 5) * 3, 1 + rnd(i, 6) * 1.4, i % 2 ? soil[0] : soil.at(-1));
    }
    if (n === 1) chest(P, Math.floor(W * 0.62), path);
    for (let x = -4, i = 0; x < W + 8; i += 1) {
      const h = H * (0.26 + rnd(i, n + 60) * 0.34) * (i % 5 === 0 ? 1.25 : 1);
      fir(P, Math.round(x), H + 3, Math.round(h), firs, i + n * 40);
      x += 7 + rnd(i, n + 61) * 11;
    }
    for (let x = 0; x < W; x += 1) {
      for (let y = H - 5; y < H; y += 1) if ((y - H + 6) / 6 > grain(x, y)) P.dot(x, y, into);
    }
    return P;
  }
}

/** What somebody buried under the first stretch. */
function chest(P, x, path) {
  const y = Math.floor(path(x) + 12);
  P.box(x, y, 34, 15, ramp('dDx'), INK.K);
  P.rect(x + 14, y + 5, 6, 6, INK.K);
  P.rect(x + 15, y + 6, 4, 4, INK.y);
}

const NAP = 5200;

/**
 * Crest on foot with all he owns on his back, his feet at `y`. `walked` is how
 * far he has come and `rested` how long he has stood; after a while he nods off.
 */
export function hiker(P, x, y, { facing, walked = 0, rested = 0, t = 0, dark = false }) {
  const right = facing > 0;
  const going = rested < 120;
  const napping = rested > NAP;
  const step = Math.floor(walked / 5) % 4;
  let art = CREST[right ? 'right' : 'left'];
  if (going) art = WALK[right ? 'right' : 'left'][step];
  else if (napping) art = CREST.squashed;
  else if (rested > 1500 && Math.floor(t / 400) % 8 === 0) art = CREST.shut;
  else if (rested > 900) art = CREST.rest;
  const top = y - 21 - (going && step % 2 ? 1 : 0) + (napping ? 4 : 0);
  pack(P, right ? x - 9 : x + 34, top);
  P.mascot(art, x, top, 2, TINT.crest, SEAM);
  if (dark && !napping) {
    const hand = right ? x + 35 : x - 7;
    P.line(hand + 4, top + 6, hand + 4, top + 9, INK.K);
    lantern(P, hand, top + 8, true, t);
  }
  if (napping) for (let i = 0; i < 3; i += 1) if ((t / 900) % 3 > i) snore(P, x + 34 + i * 6, top - 4 - i * 7, 1 + (i > 0));
}

/** His pack from the side, with the mat rolled up on top. */
function pack(P, x, y) {
  P.rect(x, y + 1, 12, 15, INK.K);
  P.rect(x + 1, y + 2, 10, 13, INK.t);
  P.rect(x + 1, y + 2, 10, 2, INK.o);
  P.rect(x + 1, y + 12, 10, 3, INK.T);
  P.rect(x + 3, y + 8, 6, 5, INK.T);
  P.rect(x + 3, y + 8, 6, 1, INK.y);
  P.rect(x - 1, y - 4, 14, 6, INK.K);
  P.rect(x, y - 3, 12, 4, INK.u);
  P.rect(x, y - 3, 12, 1, INK.U);
  for (const i of [3, 8]) P.rect(x + i, y - 3, 1, 4, INK.W);
}

/** A Z, `u` dots thick and four times that across. */
export function snore(P, x, y, u, c = INK.W) {
  P.rect(x, y, 4 * u, u, c);
  P.line(x + 4 * u - 1, y + 1, x, y + 4 * u - 2, c);
  P.rect(x, y + 4 * u - 1, 4 * u, u, c);
}

/** The name of the next scene on a board with a point. It is nailed to a `post` that stands on `foot`, both in dots. */
function signpost(g, text, post, foot, s, heading, wide) {
  const fill = (c, ...box) => {
    g.fillStyle = c;
    g.fillRect(...box);
  };
  const x = post * s;
  fill('#12211f', x, (foot - 19) * s, 4 * s, 21 * s);
  fill('#a06a3b', x + s, (foot - 18) * s, 2 * s, 20 * s);
  fill('#c98f55', x + s, (foot - 18) * s, s, 20 * s);

  g.font = `800 ${s < 4 ? 15 : 18}px ${FONT.text}`;
  const right = heading > 0;
  const long = Math.ceil((g.measureText(text).width + 34) / s) * s;
  const high = 8 * s;
  const left = Math.round((right ? Math.min(x - 5 * s, wide - long - 20) : Math.max(20, x + 9 * s - long)) / s) * s;
  const top = (foot - 17) * s;
  fill('#12211f', left - s, top - s, long + 2 * s, high + 2 * s);
  fill('#7a4a2a', left, top, long, high);
  fill('#a06a3b', left, top, long, s);
  fill('#40241a', left, top + high - s, long, s);
  for (let i = 0; i < 5; i += 1) {
    const reach = 6 - Math.abs(i - 2) * 2;
    const tip = right ? left + long : left - reach * s;
    fill('#12211f', right ? tip : tip - s, top + (i * 1.75 - 0.4) * s, (reach + 1) * s, 2.2 * s);
    fill('#7a4a2a', tip, top + (i * 1.6 + 0.2) * s, reach * s, 1.6 * s);
  }
  g.fillStyle = '#ffeb9c';
  g.textAlign = 'left';
  g.textBaseline = 'middle';
  g.fillText(text, left + 17, top + high / 2 + 1.5);
}

const FOX = [
  '................K..K..',
  '...............KpKKpK.',
  '..KKKK.........KooooK.',
  '.KWWWWK......KKooKooKK',
  '.KWoooK.KKKKKKoooooWWK',
  '..KoooKKooooooooooWWK.',
  '...KKoooooooooooooKK..',
  '....KooooooooooooK....',
  '....KopKKKKKKKKoopK...',
  '....KoK.......KoKK....',
  '....KK........KK......',
];

/** A fox who is only passing. */
function fox(P, W, ground, t) {
  const x = Math.round(W * 0.74 + Math.sin(t / 2400) * 10);
  const hop = Math.floor(Math.abs(Math.sin(t / 240)) * 3);
  P.art(FOX, INK, x, ground(x) - 10 - hop, Math.cos(t / 2400) < 0);
}

/** Two pairs of eyes that would rather not say whose they are. */
function eyes(P, W, ground, t) {
  const x = Math.round(W * 0.82);
  for (const i of [0, 26]) {
    if (Math.floor(t / 340 + i) % 9 === 0) continue;
    for (const j of [0, 5]) P.rect(x + i + j, ground(x) - 6, 2, 2, INK.Y);
  }
}

/** The raccoon, looking over the edge. */
function thief(P, W, ground, t) {
  const x = Math.round(W * (W < 260 ? 0.05 : 0.2));
  raccoon(P, x, ground(x) - 14, { head: true, shut: Math.floor(t / 400) % 8 === 0 });
}
