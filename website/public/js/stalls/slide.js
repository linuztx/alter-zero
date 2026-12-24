// The helter-skelter down the right margin, and Crest in his duck beside
// whatever is being read. See docs/distribution/website.md *The page*.
import { lay } from '../page.js';
import { FONT, INK, RAMP } from '../paints.js';
import { clamp, grain, ink, pickInk } from '../pixels.js';
import { within } from '../stage.js';
import { CREST } from '../mascots.js';
import { duck } from './duck.js';

/** Dots down the page from one turn of the slide to the next. */
export const TURN = 64;
/** Half the width of the tower, and of the slide wound round it, in dots. */
const TOWER = 13;
const SLIDE = 21;
/** CSS pixels to a dot, wherever there is room for the slide. */
const U = 4;
/** Where on his canvas the duck meets the slide, and how far across it he sits: the duck's head is in front of him. */
const SEAT = [30, 44];
const HIM = 26;

/** Where the tower stands on a page of this size, in dots: its middle, its top and its foot. `null` where the margin is too thin. */
export const mastFor = (width, height) => (width < 1000 ? null : {
  x: Math.round(Math.min(width / 2 + 616, width - 100) / U),
  top: 66,
  base: Math.round((height - 120) / U),
});

const turns = (y, mast) => (y / U - mast.top) / TURN;

/** Where the slide is `y` pixels down the page: how many dots from the tower's middle, and whether in front of it. */
export function bend(y, mast) {
  const angle = turns(y, mast) * 2 * Math.PI;
  return { x: Math.round(Math.sin(angle) * (SLIDE - 3)), front: Math.cos(angle) > 0 };
}

/**
 * Where he waits for whoever is reading `y` pixels down the page. There is one place on each turn, in front of the
 * tower: beside it, half of the duck would be off the page.
 */
export function stop(y, mast) {
  const last = Math.floor((mast.base - 26 - mast.top) / TURN);
  return (mast.top + clamp(Math.round(turns(y, mast)), 0, last) * TURN) * U;
}

/**
 * How many pixels he slides in a frame, with `far` to go and `speed` pixels a frame behind him. He pushes off
 * slowly and comes to rest slowly, and hurries when it is a long way. A `dt` of 1 is a frame of the usual length.
 */
export function glide(far, speed, dt) {
  const left = Math.abs(far);
  const push = Math.max(0, speed * Math.sign(far)) + (3 + left * 0.005) * dt;
  return Math.sign(far) * Math.min(left * (1 - Math.exp(-0.17 * dt)), Math.min(push, 46 + left * 0.05) * dt);
}

export class Rider {
  constructor(fair, canvas) {
    this.fair = fair;
    this.canvas = canvas;
    /** Pixels to a frame of the usual length, and how many frames in a row he has sat still. */
    this.speed = 0;
    this.rest = 0;
    fair.stage.play(canvas, 26, (t, still) => this.draw(t, still), canvas.parentNode);
  }

  draw(t, still) {
    const { fair, canvas } = this;
    const { mast } = fair;
    canvas.style.visibility = mast ? 'visible' : 'hidden';
    if (!mast) return;
    const v = this.move(t, still, mast);
    const up = v < -0.6;
    const fast = Math.abs(v) > 5;
    this.rest = Math.abs(v) < 0.4 ? this.rest + 1 : 0;

    const { x, front } = bend(this.y, mast);
    const left = mast.x + x - SEAT[0];
    const { g, H, P } = fair.paper(canvas, U);
    canvas.style.transform = `translate(${left * U}px, ${(Math.round(this.y / U) - SEAT[1]) * U}px)`;

    // It bobs where it waits, and hops on its way back up
    const lift = up ? (t % 240 < 120 ? 1 : 0) : still ? 0 : Math.round(Math.sin(t / 420) * 0.6);
    duck(P, this.face(t, still, fast, up), HIM, SEAT[1] + 2 - lift, up);
    if (!front) P.rect(mast.x - TOWER - 1 - left, 0, TOWER * 2 + 3, H, 0);
    lay(g, P, U);
    if (!still && fast && !up && front) this.shout(g, t, v);
  }

  /** Slides towards whatever is being read, and returns how far that was. */
  move(t, still, mast) {
    const { reading } = this.fair;
    const goal = stop(still || reading < innerHeight * 0.52 ? 0 : reading, mast);
    if (this.y === undefined || still) this.y = goal;
    const dt = clamp(t - (this.t ?? t), 0, 90) / 38;
    this.t = t;
    const v = glide(goal - this.y, this.speed, dt);
    this.speed = dt ? v / dt : 0;
    this.y += v;
    return v;
  }

  face(t, still, fast, up) {
    if (still) return CREST.arms;
    if (fast) return up ? CREST.wide : t % 260 < 130 ? CREST.arms : CREST.flare;
    const { pointer } = this.fair;
    if (this.rest > 50 && pointer.t > 0) return within(this.canvas, pointer)[0] < HIM * U ? CREST.left : CREST.right;
    return t % 4100 < 170 ? CREST.shut : CREST.rest;
  }

  /** The faster you scroll, the longer it gets. */
  shout(g, t, v) {
    const word = `whe${'e'.repeat(clamp((Math.abs(v) / 6) | 0, 1, 5))}`;
    g.font = `600 24px ${FONT.sign}`;
    g.textAlign = 'center';
    [...word].forEach((c, i) => {
      const x = HIM * U + (i - (word.length - 1) / 2) * 17;
      const y = 96 - Math.abs(Math.sin(t / 90 + i)) * 8;
      g.fillStyle = '#3a1230';
      g.fillText(c, x + 3, y + 3);
      g.fillStyle = '#ffe27a';
      g.fillText(c, x, y);
    });
    g.textAlign = 'left';
  }
}

/** How far round the slide `x` dots from the tower's middle is, as a share of a turn. */
const round = (x) => Math.asin(clamp(x / SLIDE, -1, 1)) / (2 * Math.PI);

/** Paints the tower with the slide wound round it: the half behind first, then the tower, then the half in front. */
export function tower(P, { x: cx, top, base }) {
  for (let x = -SLIDE; x <= SLIDE; x += 1) {
    if (Math.abs(x) < TOWER - 1) continue;
    for (let y = top + TURN * (0.5 - round(x)); y < base - 12; y += TURN) {
      for (let j = 0; j < 8; j += 1) P.dot(cx + x, y + j, j === 0 || j === 7 ? INK.K : j < 3 ? INK.t : INK.u);
    }
  }
  drum(P, cx, top, base);
  roof(P, cx, top);
  chute(P, cx, top, base);
  P.rect(cx - 24, base - 5, 49, 5, INK.K);
  for (let x = -23; x < 24; x += 1) {
    for (let j = 0; j < 3; j += 1) P.dot(cx + x, base - 4 + j, (x + 23) % 8 < 4 ? INK.W : INK.R);
  }
}

function drum(P, cx, top, base) {
  for (let y = top - 18; y < base; y += 1) {
    const band = (y - top) % (TURN / 2);
    for (let x = -TOWER - 1; x <= TOWER + 1; x += 1) {
      const k = x / (TOWER + 0.6);
      const stripe = Math.floor((Math.asin(k) / Math.PI + 0.5) * 7);
      const shade = 0.5 + Math.max(0, k + 0.15) * 1.9 + Math.max(0, -k - 0.6) * 1.2;
      let c = INK.K;
      if (Math.abs(x) <= TOWER && band !== 0 && band !== 3) {
        const ramp = band > 0 && band < 3 ? RAMP.gold : stripe & 1 ? RAMP.cream : RAMP.red;
        c = pickInk(ramp, shade, x + 64, y);
      }
      P.dot(cx + x, y, c);
    }
  }
  // A lit window on every other floor, clear of where he waits
  for (let y = top + 18; y < base - 30; y += TURN) {
    P.rect(cx - 4, y - 1, 8, 11, INK.K);
    P.rect(cx - 3, y - 2, 6, 1, INK.K);
    for (let j = 0; j < 9; j += 1) {
      for (let x = -3; x < 3; x += 1) {
        P.dot(cx + x, y + j, x === -1 || j === 4 ? INK.n : pickInk([INK.Y, INK.y, INK.o], j / 5, x + 8, j));
      }
    }
  }
}

const FLAG = ['RRRRRR..', 'RRWWRRRR', 'RWRRWRR.', 'RWRRWRRR', 'RRWWRR..', 'RRRRRR..'];

function roof(P, cx, top) {
  P.rect(cx - 17, top - 21, 35, 3, INK.K);
  P.rect(cx - 16, top - 20, 33, 1, INK.y);
  for (let j = 0; j < 17; j += 1) {
    const half = 1 + Math.round(j * 0.88);
    for (let x = -half - 1; x <= half + 1; x += 1) {
      const k = x / (half + 1);
      const ramp = Math.floor((k + 1) * 3.4) & 1 ? RAMP.cream : RAMP.red;
      P.dot(cx + x, top - 38 + j, Math.abs(x) > half ? INK.K : pickInk(ramp, 0.4 + Math.max(0, k) * 1.8, x + 64, j));
    }
  }
  P.rect(cx, top - 50, 1, 13, INK.K);
  P.art(FLAG, INK, cx + 1, top - 50);
}

const LIP = ink('#a7f5e6');

/** The half of the slide that runs in front, with its shadow on the tower and bulbs along it. */
function chute(P, cx, top, base) {
  for (let x = -SLIDE; x <= SLIDE; x += 1) {
    for (let y = top + TURN * round(x); y < base - 12; y += TURN) {
      for (let j = 0; j < 10; j += 1) {
        const c = j === 0 || j === 9 ? INK.K
          : j < 3 ? pickInk([INK.u, INK.K], 0.3 + (j - 1) * 0.5, x + 64, j)
            : j === 3 ? LIP
              : pickInk(RAMP.teal, 0.7 + (x / SLIDE) * 1.1 + (j - 4) * 0.22, x + 64, (y + j) | 0);
        P.dot(cx + x, y + j, c);
      }
      if (Math.abs(x) < TOWER) {
        for (let j = 10; j < 14; j += 1) {
          if ((14 - j) / 5 > grain(x + 64, (y + j) | 0)) P.dot(cx + x, y + j, INK.q);
        }
      }
      if ((x + SLIDE) % 6 === 3) P.rect(cx + x, y + 5, 2, 2, INK.Y);
    }
  }
}
