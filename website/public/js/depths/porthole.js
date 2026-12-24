// The porthole: a brass ring round a picture of a real session, and a sight
// that settles on whatever part of it is being talked about.
// See docs/distribution/website.md *The page*.
import { dial, lay } from '../page.js';
import { RAMP } from '../paints.js';
import { clamp, grain, ink, pickInk } from '../pixels.js';
import { fit, within } from '../stage.js';

/** The picture's width, in its own pixels. */
const PICTURE = 914;

/** Where the parts are, in the picture's own pixels: left, top, right, bottom. */
export const PARTS = {
  picture: [22, 121, 872, 599],
  step: [22, 706, 893, 737],
  list: [40, 737, 572, 801],
  footer: [38, 884, 893, 934],
};

/** The part at a point of the picture, if there is one near enough. */
export const partAt = (x, y) => Object.keys(PARTS).find((part) => {
  const [left, top, right, bottom] = PARTS[part];
  return x > left - 20 && x < right + 20 && y > top - 6 && y < bottom + 6;
});

/** How far the brass canvas sticks out round the glass on every side, in pixels: `.brass` in `style.css`. */
const OUTSIDE = 24;

export class Porthole {
  constructor(dive, section) {
    this.dive = dive;
    this.brass = section.querySelector('.brass');
    this.picture = section.querySelector('.glass img');
    this.sight = section.querySelector('.sight');
    /** The corners of the sight, on their way to the part it is after. */
    this.box = null;
    this.press = dial(section, 'part', (part) => this.pick(part));
    for (const button of section.querySelectorAll('button[data-part]')) {
      button.addEventListener('mouseenter', () => this.pick(button.dataset.part));
    }
    for (const type of ['pointermove', 'pointerdown']) {
      section.querySelector('.glass').addEventListener(type, (event) => this.peer(event));
    }
    this.pick('picture');
    dive.stage.play(this.brass, 0, () => this.drawBrass());
    dive.stage.play(this.sight, 24, (t, still) => this.drawSight(t, still));
  }

  pick(part) {
    if (part === this.part) return;
    this.part = part;
    this.press(part);
    this.dive.stage.changed();
  }

  peer({ type, pointerType, clientX, clientY }) {
    // A finger that moves is scrolling the page
    if (pointerType === 'touch' && type === 'pointermove') return;
    const [x, y] = within(this.picture, { x: clientX, y: clientY });
    const scale = PICTURE / this.picture.clientWidth;
    const part = partAt(x * scale, y * scale);
    if (part) this.pick(part);
  }

  drawBrass() {
    const { g, s, P } = this.dive.paper(this.brass);
    ring(P, Math.round(OUTSIDE / s));
    lay(g, P, s);
  }

  drawSight(t, still) {
    const { dive, sight } = this;
    const [g, w, h] = fit(sight);
    g.clearRect(0, 0, w, h);
    const scale = w / PICTURE;
    const goal = PARTS[this.part].map((v, i) => v * scale + (i < 2 ? -8 : 8));
    this.box = this.box && !still ? this.box.map((v, i) => v + (goal[i] - v) * 0.22) : goal;
    const [x] = within(sight, dive.pointer);
    const lean = clamp(x, -200, w + 200) * 0.06 + (still ? 0 : Math.sin(t / 5200) * 14);
    glare(g, w, PARTS.picture.map((v) => v * scale), lean);
    const wink = !still && Math.sin(t / 260) > 0.2 ? 4 : 0;
    brackets(g, this.box, wink, 4, 'rgb(2 8 15 / .8)');
    brackets(g, this.box, wink, 0, '#ffd23f');
  }
}

/** Two bars of light that slide over the picture, dotted so that it shows through. */
function glare(g, w, [, top, right, bottom], lean) {
  g.fillStyle = '#dff8ff';
  g.globalAlpha = 0.3;
  for (let y = Math.ceil(top / 4) * 4; y < bottom - 4; y += 4) {
    for (const [at, wide, thick] of [[0.74, 26, 0.2], [0.84, 7, 0.16]]) {
      const x = Math.round((w * at - (y - top) * 0.5 + lean) / 4);
      for (let i = x; i < x + wide; i += 1) {
        if (grain(i, y / 4) < thick && i * 4 < right - 4) g.fillRect(i * 4, y, 4, 4);
      }
    }
  }
  g.globalAlpha = 1;
}

/** The four corners of a box, each `apart` from it, and `shift`ed for their shadow. */
function brackets(g, box, apart, shift, colour) {
  const [left, top, right, bottom] = box.map((v) => Math.round(v / 4) * 4);
  const arm = clamp(Math.round(((bottom - top) * 0.3) / 4) * 4, 12, 40);
  g.fillStyle = colour;
  for (const [cornerX, east] of [[left, 1], [right, -1]]) {
    for (const [cornerY, south] of [[top, 1], [bottom, -1]]) {
      const x = cornerX - east * apart + shift;
      const y = cornerY - south * apart + shift;
      g.fillRect(east > 0 ? x : x - arm, south > 0 ? y : y - 4, arm, 4);
      g.fillRect(east > 0 ? x : x - 4, south > 0 ? y : y - arm, 4, arm);
    }
  }
}

const EDGE = ink('#2a1608');
/** How wide the brass is, in dots. */
const BRASS = 9;

/** The ring, with `m` dots of water round it on the canvas, and what has grown on it since. */
function ring(P, m) {
  const { brass } = RAMP;
  const [right, bottom] = [P.w - m, P.h - m];
  // Whether a dot is outside the ring once that has lost `inner` dots all round; its corners are cut
  const beyond = (x, y, inner) => {
    const a = Math.min(x - m, right - 1 - x) - inner;
    const b = Math.min(y - m, bottom - 1 - y) - inner;
    return a < 0 || b < 0 || a + b < 7 - inner;
  };
  for (let y = m; y < bottom; y += 1) {
    for (let x = m; x < right; x += 1) {
      const deep = Math.min(x - m, right - 1 - x, y - m, bottom - 1 - y);
      if (deep > BRASS || beyond(x, y, 0)) continue;
      // Lit from the top left
      const shade = ((x - m) / (right - m) + (y - m) / (bottom - m)) * 1.5;
      const bevel = deep === 1 ? -0.6 : deep === BRASS - 1 ? 2.2 : Math.abs(deep - 3) * 0.42 + 0.2;
      P.dot(x, y, deep === BRASS || beyond(x, y, 1) ? EDGE : pickInk(brass, shade + bevel, x, y));
    }
  }
  bolts(P, m, right, bottom);
  for (const k of [0.24, 0.74]) hinge(P, m - 5, Math.round(m + (bottom - m) * k));
  wheel(P, right - 2, Math.round((m + bottom) / 2));
  P.art(STARFISH, GROWN, m + 15, bottom - 8);
  for (const [x, y] of [[29, 0], [33, 1], [36, -1], [91, 1], [95, 0]]) P.art(BARNACLE, GROWN, m + x, bottom - 5 + y);
}

function bolts(P, m, right, bottom) {
  const { brass } = RAMP;
  const bolt = (x, y) => {
    P.rect(x - 1, y - 1, 4, 4, EDGE);
    P.rect(x - 1, y - 1, 3, 3, brass[2]);
    P.rect(x - 1, y - 1, 2, 1, brass[0]);
    P.dot(x - 1, y, brass[0]);
    P.dot(x + 1, y + 1, brass[4]);
  };
  // One every 21 dots or so, from corner to corner
  const along = (from, to) => {
    const n = Math.round((to - from - 24) / 21);
    return Array.from({ length: Math.max(0, n + 1) }, (_, i) => from + 12 + Math.round(((to - from - 25) * i) / n));
  };
  for (const x of along(m, right)) {
    bolt(x, m + 4);
    bolt(x, bottom - 6);
  }
  for (const y of along(m, bottom).slice(1, -1)) {
    bolt(m + 4, y);
    bolt(right - 6, y);
  }
}

function hinge(P, x, y) {
  P.rect(x, y, 8, 12, EDGE);
  P.rect(x + 1, y + 1, 6, 10, RAMP.brass[3]);
  P.rect(x + 1, y + 1, 6, 2, RAMP.brass[1]);
  P.rect(x + 1, y + 5, 6, 1, EDGE);
}

/** What it is screwed shut with. */
function wheel(P, cx, cy) {
  for (let y = -11; y <= 11; y += 1) {
    for (let x = -7; x <= 7; x += 1) {
      const d = Math.hypot(x / 7, y / 11);
      const spoke = x === 0 || Math.abs(y) < 2;
      if (d > 1.02 || (d <= 0.68 && !spoke)) continue;
      P.dot(cx + x, cy + y, d > 0.94 ? EDGE : pickInk(RAMP.brass, 2 + (x / 7 + y / 11) * 1.4, x + 40, y + 40));
    }
  }
}

const GROWN = { P: ink('#ff6f59'), p: ink('#ffb09c'), S: ink('#e8e2cf'), s: ink('#6d6656') };
const STARFISH = ['...P...', '...P...', '.PPpPP.', 'PPpppPP', '.PpPpP.', '.PP.PP.', 'PP...PP'];
const BARNACLE = ['.SS.', 'SssS', 'SSSS'];
