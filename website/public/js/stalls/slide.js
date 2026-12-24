// The helter-skelter down the right margin, and Crest in his ring beside
// whatever is being read. See docs/distribution/website.md *The page*.
import { lay } from '../page.js';
import { FONT, GLASS, INK, RAMP, TINT } from '../paints.js';
import { Pix, clamp, grain, ink, pickInk } from '../pixels.js';
import { within } from '../stage.js';
import { CREST } from '../mascots.js';

/** Dots down the page from one turn of the slide to the next. */
export const TURN = 64;
/** Half the width of the tower, and of the slide wound round it, in dots. */
const TOWER = 13;
const SLIDE = 21;
/** CSS pixels to a dot, wherever there is room for the slide. */
const U = 4;

/** Where the tower stands on a page of this size, in dots: its middle, its top and its foot. `null` where the margin is too thin. */
export const mastFor = (width, height) => (width < 1000 ? null : {
  x: Math.round(Math.min(width / 2 + 616, width - 100) / U),
  top: 66,
  base: Math.round((height - 120) / U),
});

const turns = (y, mast) => (y / U - mast.top) / TURN;

/** Whether the slide passes in front of the tower `y` pixels down the page. */
export const inFront = (y, mast) => Math.cos(turns(y, mast) * 2 * Math.PI) > 0;

/** He never waits behind the tower: a stop on the far side slides on to the next one in front. */
export function parking(y, mast, first, last) {
  const part = turns(y, mast) - Math.floor(turns(y, mast));
  return clamp(part > 0.12 && part < 0.9 ? y + (0.9 - part) * TURN * U : y, first, last);
}

/**
 * The ring he slides in. On the stripes his blue is no brighter than what is behind it,
 * so he sits in the dark, as he does in the claw machine.
 */
function ring() {
  const P = new Pix(31, 21);
  for (let j = 0; j < P.h; j += 1) {
    for (let i = 0; i < P.w; i += 1) {
      const [x, y] = [(i - 15) / 15.5, (j - 10) / 10.5];
      const d = Math.hypot(x, y);
      if (d > 1) continue;
      // Light catches it along the top left, in two strokes
      const glint = d > 0.72 && d < 0.84 && y < -0.35 && x > -0.75 && x < 0.1 && Math.abs(x + 0.22) > 0.08;
      const tube = pickInk(GLASS, 0.75 + j / 9 + Math.abs(d - 0.74) * 3, i, j);
      P.dot(i, j, d > 0.9 || d < 0.6 ? INK.K : glint ? INK.B : tube);
    }
  }
  return P;
}

export class Rider {
  constructor(fair, canvas) {
    this.fair = fair;
    this.canvas = canvas;
    this.ring = ring();
    /** How many frames in a row he has sat still. */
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

    const angle = turns(this.y, mast) * 2 * Math.PI;
    const front = Math.cos(angle) > 0;
    const left = Math.round(mast.x + Math.sin(angle) * (SLIDE - 3)) - 30;
    const { g, H, P } = fair.paper(canvas, U);
    canvas.style.transform = `translate(${left * U}px, ${(Math.round(this.y / U) - 44) * U}px)`;

    P.paste(this.ring, 15, 26);
    P.mascot(this.face(t, still, fast, up), 21, 31 + (up && t % 240 < 120 ? -1 : 0), 1, TINT.crest, INK.K);
    if (!front) P.rect(mast.x - TOWER - 1 - left, 0, TOWER * 2 + 3, H, 0);
    lay(g, P, U);
    if (!still && fast && !up && front) this.shout(g, t, v);
  }

  /** Slides towards whatever is being read, and returns how far that was. */
  move(t, still, mast) {
    const { reading } = this.fair;
    const first = mast.top * U;
    const last = (mast.base - 26) * U;
    const at = clamp(reading < innerHeight * 0.52 ? first : reading, first, last);
    const goal = still ? first : parking(at, mast, first, last);
    if (this.y === undefined || still) this.y = goal;
    const dt = clamp(t - (this.t ?? t), 0, 90) / 38;
    const pace = (46 + Math.abs(goal - this.y) * 0.03) * dt;
    const v = clamp((goal - this.y) * (1 - Math.exp(-0.17 * dt)), -pace, pace);
    this.t = t;
    this.y += v;
    return v;
  }

  face(t, still, fast, up) {
    if (still) return CREST.arms;
    if (fast) return up ? CREST.wide : t % 260 < 130 ? CREST.arms : CREST.flare;
    const { pointer } = this.fair;
    if (this.rest > 50 && pointer.t > 0) return within(this.canvas, pointer)[0] < 120 ? CREST.left : CREST.right;
    return t % 4100 < 170 ? CREST.shut : CREST.rest;
  }

  /** The faster you scroll, the longer it gets. */
  shout(g, t, v) {
    const word = `whe${'e'.repeat(clamp((Math.abs(v) / 6) | 0, 1, 5))}`;
    g.font = `600 24px ${FONT.sign}`;
    g.textAlign = 'center';
    [...word].forEach((c, i) => {
      const x = 120 + (i - (word.length - 1) / 2) * 17;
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
  // A lit window on every other floor
  for (let y = top + 44; y < base - 30; y += TURN) {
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
