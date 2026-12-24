// Light things float: four agents on ropes, each hanging as deep as its figure
// says. See docs/distribution/website.md *The page*.
import { bubbles, strand } from '../dressing.js';
import { AGENTS, BENCH } from '../facts.js';
import { figures, figureWidth } from '../figures.js';
import { dial, lay } from '../page.js';
import { FONT, INK, RAMP } from '../paints.js';
import { Pix, ink, pickInk } from '../pixels.js';

/** How far down agent `i` hangs: 1 is the one that hangs deepest. */
export const droop = (metric, i) => BENCH[metric].values[i] / Math.max(...BENCH[metric].values);

/** From one mark to the next. */
const STEP = { memory: 100, startup: 100, idle: 0.5, editing: 4 };
/** Where the ropes come off their pulleys, in dots. */
const TOP = 13;

/**
 * How a figure is written, by how much room there is: pixels to the dot, where
 * it starts from its rope and from the load, and the sizes of its unit and its
 * agent's name with how far down each is.
 */
const LABELS = {
  phone: { u: 2, left: 38, down: 5, unit: [11, 11], name: [12, 27] },
  tablet: { u: 3, left: 48, down: 6, unit: [15, 17], name: [15, 38] },
  wide: { u: 4, left: 48, down: 6, unit: [18, 23], name: [17, 47] },
};

export class Ropes {
  constructor(dive, section) {
    this.dive = dive;
    this.canvas = section.querySelector('.ropes');
    const iron = weight();
    /** Pixels of rope let out, and how fast it is going. */
    this.ropes = AGENTS.map((_, i) => ({ load: i ? iron : lifebuoy(), out: 0, speed: 0 }));
    this.press = dial(section, 'metric', (metric) => this.pick(metric));
    this.pick('memory');
    dive.stage.play(this.canvas, 20, (t, still) => this.draw(t, still));
  }

  pick(metric) {
    this.metric = metric;
    this.press(metric);
    this.dive.stage.changed();
  }

  draw(t, still) {
    const { dive, canvas, metric, ropes } = this;
    const { g, w, h, s, W, P } = dive.paper(canvas);
    const { narrow } = dive;
    // What the deepest label takes is not for rope
    const room = h - (narrow ? 220 : 268);
    const column = W / 4;
    gantry(P);
    const marks = this.marks(P, narrow ? 0 : column, narrow ? W : W - 16, room / s);

    const hung = ropes.map((rope, i) => {
      const goal = droop(metric, i) * room;
      rope.speed = still ? 0 : (rope.speed + (goal - rope.out) * 0.035) * 0.84;
      rope.out = still ? goal : rope.out + rope.speed;
      const x = Math.round(column * i + (narrow ? column / 2 : i ? 27 : 16));
      const sway = still ? 0 : Math.round(Math.sin(t / 1300 + i * 1.8) * Math.min(2, rope.out / 150));
      return { ...rope, x, sway, end: TOP + rope.out / s };
    });
    for (const rope of hung) hang(P, rope);
    lay(g, P, s);

    if (!narrow) {
      g.font = `500 14px ${FONT.code}`;
      g.textBaseline = 'top';
      g.textAlign = 'right';
      g.fillStyle = '#c4f0e8';
      for (const [value, y] of marks) g.fillText(value, w, y * s - 7);
    }
    hung.forEach(({ x, end, load, speed }, i) => {
      this.label(g, i, x * s, (end + load.h) * s + 12, w, narrow);
      if (Math.abs(speed) > 0.6) {
        bubbles(g, 5, t, still, 700, (k, n) => [x * s + Math.sin(n * 4 + k * 7) * 22, end * s - k * 90], 3);
      }
    });
  }

  /** Dotted lines across the water, and what each one stands for. */
  marks(P, from, to, room) {
    const { unit, values } = BENCH[this.metric];
    const step = STEP[this.metric];
    const deepest = Math.max(...values);
    return Array.from({ length: Math.floor(deepest / step) }, (_, i) => {
      const value = step * (i + 1);
      const y = TOP + (value / deepest) * room;
      for (let x = from | 0; x < to; x += 4) P.rect(x, y, 2, 1, INK.M);
      return [unit === '%' ? `${value}%` : `${value} ${unit}`, y];
    });
  }

  label(g, i, x, y, w, narrow) {
    const { unit, digits, values } = BENCH[this.metric];
    const like = LABELS[this.dive.dot < 4 ? 'phone' : narrow ? 'tablet' : 'wide'];
    const text = values[i].toFixed(digits);
    g.textBaseline = 'top';
    g.textAlign = 'left';
    g.fillStyle = i ? '#f3fff9' : '#ffdf6b';
    g.font = `700 ${like.unit[0]}px ${FONT.text}`;
    const wide = figureWidth(text, like.u) + like.u * 2;
    // The last one would run off the page
    const left = Math.round(Math.min(x - like.left, w - wide - g.measureText(unit).width));
    figures(g, text, left, Math.round(y) + like.down, like.u);
    g.fillText(unit, left + wide, y + like.unit[1]);
    g.font = `${i ? 400 : 700} ${like.name[0]}px ${FONT.text}`;
    g.fillText(AGENTS[i], left, y + like.name[1]);
  }
}

function gantry(P) {
  const { steel } = RAMP;
  for (let x = 0; x < P.w; x += 1) {
    for (let y = 0; y < 7; y += 1) {
      const strut = (x + y * 2) % 22 < 2;
      P.dot(x, 5 + y, y === 0 ? steel[1] : y === 6 ? INK.K : strut ? steel[3] : pickInk(steel, 1.8 + y * 0.3, x, y));
    }
  }
  for (let x = 3; x < P.w; x += 11) P.dot(x, 8, steel[1]);
}

/** One pulley, its rope, and what is on the end of it. */
function hang(P, { x, sway, end, load }) {
  P.rect(x - 4, 3, 9, 11, INK.K);
  P.rect(x - 3, 4, 7, 9, RAMP.steel[2]);
  P.rect(x - 1, 7, 3, 3, INK.K);
  for (let y = TOP; y < end; y += 1) strand(P, x + Math.round((sway * (y - TOP)) / Math.max(1, end - TOP)), y);
  P.paste(load, x + sway - (load.w >> 1), Math.round(end));
}

/** Iron, with a ring to hang it by. */
function weight() {
  const { iron } = RAMP;
  const P = new Pix(25, 25);
  for (let y = 0; y < 8; y += 1) {
    for (let x = -7; x <= 7; x += 1) {
      const d = Math.hypot(x / 7, (y - 7) / 7);
      if (d <= 1.02 && d > 0.52) P.dot(12 + x, y, d > 0.9 ? INK.K : pickInk(iron, 1 + (x + 7) / 5, x + 40, y));
    }
  }
  for (let y = 7; y < 25; y += 1) {
    const half = Math.round(12 * Math.sqrt(Math.max(0, 1 - ((y - 16) / 10.5) ** 2)));
    for (let x = -half; x <= half; x += 1) {
      const shade = Math.abs((x / 12 + 1) / 2 - 0.26) * 4.6 + (y - 7) * 0.07;
      P.dot(12 + x, y, Math.abs(x) === half || y === 24 ? INK.K : pickInk(iron, shade, x + 40, y));
    }
  }
  P.rect(7, 12, 3, 2, ink('#e9f3f2'));
  return P;
}

/** Alter Zero doesn't need one. It has a zero to float in. */
function lifebuoy() {
  const P = new Pix(27, 21);
  for (let y = 0; y < P.h; y += 1) {
    for (let x = 0; x < P.w; x += 1) {
      const across = (x - 13) / 13.2;
      const up = (y - 10) / 10.4;
      const d = Math.hypot(across, up);
      if (d > 1 || d < 0.46) continue;
      const shade = (d - 0.73) * 3 + (across + up) * 0.9 + 1.4;
      const band = Math.abs(Math.cos(Math.atan2(up, across) * 2)) < 0.38;
      const c = band ? pickInk(RAMP.red, shade * 0.8, x, y) : pickInk(RAMP.gold, shade * 1.3, x, y);
      P.dot(x, y, d > 0.93 || d < 0.53 ? INK.k : c);
    }
  }
  return P;
}
