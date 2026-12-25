// The rock between two floors, cut open: a passage runs through it, and Crest
// goes along it as the page is read. See docs/distribution/website.md *The page*.
import { Layers } from '../layers.js';
import { CREST, WALK } from '../mascots.js';
import { FONT, INK } from '../paints.js';
import { clamp, ease, grain, mixInk, pickInk, rnd } from '../pixels.js';
import { flameOf, guide, zed } from './folk.js';
import { HUE, Room, kindle, lamp } from './light.js';
import { ALIVE, RELICS } from './relics.js';
import { STONE, bricks } from './stone.js';
import { Wisp } from './wisp.js';

/** From the entrance down. The further down, the older the code; `how` is the way he takes, and `find` what lies in the rock. */
export const TUNNELS = [
  { how: 'stairs', look: 'gate', year: '2023', note: '// TODO: write some tests', find: 'bones' },
  { how: 'cart', look: 'hall', year: '2019', note: '// nobody knows what this does', find: 'rack' },
  { how: 'stairs', look: 'vault', year: '2014', note: "// it works, don't ask", find: 'shell' },
  { how: 'slide', look: 'pit', year: '2009', note: '// ask Dave', find: 'dave' },
  { how: 'cart', look: 'ward', year: '2004', note: '// almost done', find: 'crt' },
  { how: 'stairs', look: 'cellar', year: '1998', note: '// fix before 2000', find: 'rex' },
  { how: 'up', look: 'cellar', year: 'Today', note: '// all tests pass', find: 'roots' },
];

/** How much brighter it is in here than on a floor: there is little to see it by. */
const DARK = [0.24, 0.26, 0.38];
/** The height of the passage, and where the high end of it is. */
const HEADROOM = 30;
const HIGH = 32;
/** How far off the ground he is, on wheels and on a mat. */
const LIFT = { cart: 6, slide: 3 };
/** He walks in from this far outside, and out as far. */
const OUTSIDE = 40;

/** The way through a slab of `W` by `H` dots, from the left if it goes `right`. A place on it is so many dots from where he comes in. */
export class Passage {
  constructor(how, right, W, H) {
    Object.assign(this, { how, right, W, H });
    this.wide = W > 200;
    this.stairs = how === 'stairs' || how === 'up';
    [this.from, this.to] = how === 'up' ? [H - 7, HIGH] : [HIGH, H - 7];
    this.steps = Math.round(Math.abs(this.to - this.from) / 3);
  }

  /** How much of the way down is done at `q`: it is level where he comes in, and where he leaves. */
  done(q) {
    const level = this.wide ? 0.2 : 0.12;
    return clamp((q / this.W - level) / (1 - level * 2), 0, 1);
  }

  floorAt(q) {
    const k = this.done(q);
    const part = this.stairs ? clamp(Math.floor(k * (this.steps + 1)) / this.steps, 0, 1) : ease(k) * 0.35 + k * 0.65;
    return Math.round(this.from + (this.to - this.from) * part);
  }

  /** From a place on it to a column of the slab, and back. */
  x(q) {
    return this.right ? q : this.W - 1 - q;
  }

  /** The floor in a column of the slab. */
  under(x) {
    return this.floorAt(this.x(clamp(x, 0, this.W - 1)));
  }
}

/** Somebody who is told where to be, from 0 to 1 along a way, and goes there at his own pace. */
export class Walker {
  constructor() {
    this.at = undefined;
    /** How far he has gone in all, in dots. */
    this.walked = 0;
    this.turned = 1;
  }

  /** `pace` is how much of the way he does in a second, at most; the way is `long` dots. */
  follow(want, t, pace, long) {
    this.at ??= want;
    this.restedAt ??= t;
    const gap = want - this.at;
    const ms = Math.min(80, t - (this.seenAt ?? t));
    this.seenAt = t;
    const most = (clamp(Math.abs(gap) * 3.4, 0.1, pace) * ms) / 1000;
    const step = clamp(gap, -most, most);
    if (Math.abs(step) < 1e-5) return;
    this.at += step;
    this.walked += Math.abs(step) * long;
    this.turned = Math.sign(step);
    this.restedAt = t;
  }

  /** How many ms he has been standing still. */
  resting(t) {
    return t - this.restedAt;
  }
}

export class Tunnel {
  constructor(page, slab, n) {
    this.page = page;
    this.slab = slab;
    this.n = n;
    Object.assign(this, TUNNELS[n - 1]);
    this.box = slab.querySelector('.scene');
    this.layers = new Layers(page, this.box);
    this.room = new Room(DARK);
    this.wisp = new Wisp(page, this.box);
    this.him = new Walker();
    page.stage.play(this.box, 20, (t, still) => this.draw(t, still), slab);
  }

  draw(t, still) {
    const { page, layers, room, wisp, him } = this;
    const { w, h, s, W, H, sheets: [P] } = layers.begin();
    const way = new Passage(this.how, this.n % 2 === 1, W, H);
    room.show(P, t, [], (day) => rock(day, way, this), glimmers(way));

    const want = clamp((page.reading - page.topOf(this.slab) - h * 0.3 + 320) / 640, 0, 1);
    if (still) him.at = 0.5;
    else him.follow(want, t, way.stairs ? 0.5 : 0.8, W + OUTSIDE * 2);
    const q = him.at * (W + OUTSIDE * 2) - OUTSIDE;
    const here = {
      q, x: way.x(q), y: way.floorAt(clamp(q + 4, 0, W - 1)), way,
      face: way.right ? him.turned : -him.turned, rest: still ? 0 : him.resting(t), still,
    };
    here.moving = !still && here.rest < 120;

    const draw = { stairs: climb, up: climb, cart: ride, slide }[this.how];
    const near = q > -34 && q < W + 34;
    if (near) {
      const torch = flameOf(here.x, here.y - (LIFT[this.how] ?? 0), here.face);
      kindle(P, room.day, lamp(torch.x, torch.y, 92 * (still ? 1 : 1 + Math.sin(t / 83 + this.n) * 0.03), 1.12));
    }
    wisp.fly(w, h, t, still);
    kindle(P, room.day, wisp.light(s, 38, 0.8));
    ALIVE[this.find]?.(P, relicAt(way), t, still);
    if (near) draw(P, here, him, t);
    if (wisp.mine) wisp.draw(P, s, t);
    layers.show();
    layers.keep(0, [], (g) => this.write(g, way, s));
  }

  /** The year, and what somebody wrote in the code that year. */
  write(g, { right, wide, W, H, x, how }, s) {
    const left = wide ? Math.max(18, Math.round((W - 324) / 2)) : 6;
    const across = (right ? left : W - 1 - left) * s;
    const down = (how === 'up' ? 15 : H - 17) * s - (wide ? 8 : 12);
    const letter = (text, atX, atY, colour, drop) => {
      g.strokeText(text, atX, atY + 1);
      g.fillStyle = OUTLINE;
      if (drop) g.fillText(text, atX, atY + drop);
      g.fillStyle = colour;
      g.fillText(text, atX, atY);
    };
    g.textAlign = right ? 'left' : 'right';
    g.textBaseline = 'middle';
    g.lineJoin = 'round';
    g.lineWidth = 6;
    g.strokeStyle = OUTLINE;
    g.font = `400 ${wide ? 58 : 44}px ${FONT.title}`;
    letter(this.year, across, down, '#ffe6b4', 4);
    const past = (g.measureText(this.year).width + 22) * (right ? 1 : -1);
    g.font = `600 ${wide ? 17 : 14}px ${FONT.code}`;
    letter(this.note, wide ? across + past : across, wide ? down + 6 : down + 34, '#e6edfa');
  }
}

const OUTLINE = '#07070d';
const relicAt = (way) => Math.floor(way.x(way.W * 0.8));

/** The light that is there without him: a little on what lies in the rock, and the morning at the end of the last one. */
function glimmers(way) {
  const { W, wide } = way;
  const up = way.how === 'up';
  return [
    lamp(way.x(W * 0.8), up ? 48 : 14, wide ? 46 : 38, 0.8, HUE.wisp),
    lamp(way.x(W * 0.17), up ? 16 : 54, wide ? 60 : 44, 0.42, HUE.wisp),
    ...(up ? [lamp(way.x(W + 6), 14, W * 0.5, 1.25, HUE.dawn)] : []),
  ];
}

/** On foot: up or down the steps, and asleep on them when nothing happens for long. */
function climb(P, { q, x, y, way, face, rest, moving, still }, him, t) {
  const step = Math.floor(him.walked / 5) % 4;
  const asleep = rest > 6000;
  const tread = way.done(q) * (way.steps + 1);
  let up = 0;
  if (moving && tread > 0 && tread < way.steps + 1) up = Math.floor(Math.sin((tread % 1) * Math.PI) * 3);
  else if (moving) up = step % 2;
  let art = face > 0 ? CREST.right : CREST.left;
  if (asleep) art = CREST.asleep;
  else if (moving) art = WALK[face > 0 ? 'right' : 'left'][step];
  else if (rest > 900 && Math.floor(t / 400) % 8 === 0) art = CREST.shut;
  else if (rest > 2600) art = CREST.rest;
  guide(P, x, y, t, { face, art, up, shadow: false });
  if (!asleep || still) return;
  const breath = (t / 900) % 3;
  for (let i = 0; i < 3; i += 1) {
    if (breath > i) zed(P, x + (face > 0 ? -26 : 20) - i * 5 * face, y - 29 - i * 6, i ? 2 : 1, INK.W);
  }
}

/** In a cart, with both hands up. */
function ride(P, { x, y, face, moving }, him, t) {
  const floor = y - (moving && Math.floor(him.walked / 6) % 3 === 0 ? 1 : 0);
  let art = CREST.rest;
  if (moving) art = CREST.arms;
  else if (Math.floor(t / 400) % 9 === 0) art = CREST.shut;
  guide(P, x, floor - LIFT.cart, t, { face, art, shadow: false });
  P.rect(x - 21, floor - 13, 43, 11, INK.K);
  P.rect(x - 20, floor - 12, 41, 9, INK.D);
  P.rect(x - 20, floor - 12, 41, 2, INK.s);
  P.rect(x - 20, floor - 5, 41, 2, INK.x);
  for (const i of [-14, 0, 13]) P.rect(x + i, floor - 12, 2, 9, INK.d);
  for (const i of [-13, 13]) {
    P.disc(x + i, floor - 2, 3, INK.K);
    P.disc(x + i, floor - 2, 2, INK.d);
    P.dot(x + i + Math.round(Math.cos(him.walked / 3)), floor - 2 + Math.round(Math.sin(him.walked / 3)), INK.K);
  }
  if (!moving) return;
  const now = Math.floor(t);
  for (let i = 0; i < 5; i += 1) P.dot(x - face * (18 + rnd(i, now) * 12), floor - rnd(now, i) * 6, i % 2 ? INK.y : INK.o);
}

/** On a mat, down a slide. */
function slide(P, { x, y, face, moving }, him, t) {
  guide(P, x, y - LIFT.slide, t, { face, art: moving ? CREST.arms : CREST.rest, shadow: false, up: moving ? Math.floor(him.walked / 8) % 2 : 0 });
  for (let i = -20; i <= 20; i += 1) {
    const thick = Math.round(Math.sqrt(1 - (i / 21) ** 2) * 5);
    const top = y - 5 + (5 - thick) / 2;
    let own = INK.T;
    if (Math.abs(i) > 18) own = INK.K;
    else if (i === 0 || Math.abs(i) === 9) own = INK.y;
    P.rect(x + i, top, 1, thick, own);
    P.dot(x + i, top, INK.K);
    P.dot(x + i, y - 1, INK.K);
  }
  if (!moving) return;
  const now = Math.floor(t);
  for (let i = 0; i < 4; i += 1) P.dot(x - face * (22 + rnd(i, now) * 10), y - 1 - rnd(now, i) * 4, INK.v);
}

/** The slab by day: rock in layers, the passage, and what lies in it. */
function rock(P, way, { n, look, how, find }) {
  const { W, H } = way;
  const stone = STONE[look];
  const floor = Array.from({ length: W }, (_, x) => way.under(x));
  const roof = floor.map((y, x) => y - HEADROOM - Math.round(Math.sin(x * 0.09 + n) * 1.4 + rnd(x >> 2, n) * 2));
  // The back wall of the passage is brick, further off than the rock
  bricks(P, 0, 0, W, H, look, { wide: 14, high: 7, seed: n });
  for (let i = 0; i < P.d.length; i += 1) P.d[i] = mixInk(P.d[i], INK.K, 0.45);
  for (let x = 0; x < W; x += 1) {
    for (let y = 0; y < H; y += 1) {
      if (y >= roof[x] && y < floor[x]) continue;
      const band = y * 0.19 + Math.sin(x * 0.021 + n * 2) * 1.3 + Math.sin(x * 0.06 + y * 0.05) * 0.5;
      let shade = 1.6 + rnd(Math.floor(band), n) * 1.7 + (rnd(x >> 1, y) - 0.5) * 0.8;
      if (band - Math.floor(band) < 0.14) shade += 1.2;
      if (y === floor[x]) shade -= 1.7;
      else if (y === floor[x] + 1) shade -= 0.6;
      else if (y === roof[x] - 1) shade += 1.6;
      P.dot(x, y, pickInk(stone, shade, x, y));
    }
  }
  // Stones
  for (let i = 0; i < W / 9; i += 1) {
    const [x, y, r] = [rnd(i, n + 3) * W, rnd(i, n + 4) * H, 1 + rnd(i, 5) * 3];
    const ground = floor[clamp(Math.floor(x), 0, W - 1)];
    if (y <= ground + 4 && y >= ground - 38) continue;
    P.disc(x, y, r, stone[2]);
    P.disc(x - 0.6, y - 0.6, r - 1, stone[1]);
  }
  if (how === 'cart') rails(P, floor);
  if (way.stairs) treads(P, floor, stone[4]);
  if (how === 'cart' || how === 'slide') props(P, floor, roof);
  RELICS[find](P, relicAt(way), W);
  if (how === 'up') sink(P);
}

/** The foot of the last slab goes dark: it is a long way up to the light. */
function sink(P) {
  for (let up = 0; up < 10; up += 1) {
    const y = P.h - 1 - up;
    for (let x = 0; x < P.w; x += 1) {
      const share = clamp(Math.ceil((1 - up / 10) * 4 - grain(x, up)) / 4, 0, 1) * 0.9;
      P.dot(x, y, mixInk(P.at(x, y), INK.K, share));
    }
  }
}

function rails(P, floor) {
  floor.forEach((y, x) => {
    if (x % 7 < 3) P.rect(x, y, 1, 3, INK.N);
    P.dot(x, y - 1, INK.s);
    P.dot(x, y, INK.D);
  });
}

/** The upright of each step. */
function treads(P, floor, dark) {
  for (let x = 1; x < floor.length; x += 1) {
    const [before, here] = [floor[x - 1], floor[x]];
    for (let y = Math.min(before, here); y < Math.max(before, here); y += 1) P.dot(here > before ? x - 1 : x, y, dark);
  }
}

/** Timber that holds the roof up. */
function props(P, floor, roof) {
  const W = floor.length;
  const count = Math.max(2, Math.round(W / 74));
  const of = (list, x) => list[clamp(x, 0, W - 1)];
  for (let i = 0; i < count; i += 1) {
    const x = Math.round(((i + 0.5) * W) / count);
    const top = Math.round(Math.min(of(roof, x - 14), of(roof, x + 14)));
    for (const side of [-15, 13]) {
      const high = of(floor, x + side) - top;
      P.rect(x + side - 1, top, 5, high, INK.K);
      P.rect(x + side, top, 3, high, INK.n);
      P.rect(x + side, top, 1, high, INK.b);
    }
    P.rect(x - 18, top - 2, 37, 6, INK.K);
    P.rect(x - 17, top - 1, 35, 4, INK.n);
    P.rect(x - 17, top - 1, 35, 1, INK.b);
  }
}
