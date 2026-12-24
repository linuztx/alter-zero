// Something large goes by, in letters, as fast as you scroll.
// See docs/distribution/website.md *The page*.
import { FONT } from '../paints.js';
import { clamp, rnd } from '../pixels.js';
import { fit } from '../stage.js';

/** The size of a letter, in pixels. */
const WIDE = 9;
const HIGH = 15;
/** Rows of letters above and below its middle. */
const ROWS = 12;
/** From next to nothing to solid. */
const SHADES = '.,:;=+*#%@';

export class Whale {
  constructor(dive, canvas) {
    this.dive = dive;
    this.canvas = canvas;
    this.x = undefined;
    dive.stage.play(canvas, 12, (t, still) => this.draw(t, still));
  }

  draw(t, still) {
    const { dive, canvas } = this;
    const [g, w, h] = fit(canvas);
    g.clearRect(0, 0, w, h);
    const long = dive.dot < 4 ? 420 : 860;
    const x = this.swim(t, still, w, h);
    const y = h / 2 + (still ? 0 : Math.sin(t / 2600) * 14);
    const beat = still ? 0 : Math.sin(t / 900);
    g.font = `700 14px ${FONT.code}`;
    g.textBaseline = 'top';
    g.textAlign = 'left';
    const first = Math.max(-2, Math.floor((x - long * 0.55) / WIDE));
    const last = Math.min(w / WIDE + 1, (x + long * 0.5) / WIDE);
    for (let row = -ROWS; row < ROWS; row += 1) {
      for (let column = first; column < last; column += 1) {
        const across = column * WIDE - x;
        const light = shine(across, row * HIGH, long, beat, rnd(column - Math.round(x / WIDE), row) - 0.5);
        if (!light) continue;
        g.fillStyle = light === EYE ? '#ffdf6b' : light > 0.74 ? '#7fd6cb' : light > 0.45 ? '#3a9ea0' : '#1f7680';
        g.fillText(light === EYE ? 'o' : SHADES[clamp((light * 10) | 0, 0, 9)], column * WIDE, y + row * HIGH);
      }
    }
  }

  /** It is on its way across while its part of the page is, and drifts when nothing moves. */
  swim(t, still, w, h) {
    const { dive, canvas } = this;
    const passed = still ? 0 : clamp((dive.reading - dive.topOf(canvas) - h / 2) / 620, -1.1, 1.1);
    const goal = w * (0.44 + passed * 0.42) + (still ? 0 : Math.sin(t / 6400) * 46);
    this.x = this.x === undefined || still ? goal : this.x + (goal - this.x) * 0.09;
    return this.x;
  }
}

const EYE = 2;

/** How bright the whale is at a point from its middle, from 0 where there is none of it to 1. `rough` breaks up its hide. */
function shine(across, down, long, beat, rough) {
  // From -0.5 at its tail to 0.5 at its nose
  const u = across / long;
  // The tail goes up and down with every stroke
  const y = down - (Math.max(0, 0.1 - u) / 0.6) ** 2 * 70 * beat;
  if (Math.abs(u - 0.36) < 0.008 && Math.abs(y - 12) < 9) return EYE;

  const flipper = across - long * 0.14;
  const reach = 15 + flipper * 0.06;
  if (flipper < 0 && flipper > -120 && Math.abs(y - 58 + flipper * 0.55 * (1 + beat * 0.35)) < reach) return 0.5;

  const fluke = (-0.45 - u) / 0.17;
  if (fluke > 0 && fluke < 1 && Math.abs(Math.abs(y) - 58 * fluke ** 1.2) < 13 * (1 - fluke * 0.5)) return 0.72;

  if (Math.abs(u) >= 0.5) return 0;
  const end = 1 - Math.abs(u) * 2;
  const nose = u * 2;
  const back = u > 0 ? 74 * Math.sqrt(1 - nose ** 2.6) : 74 * end ** 0.85 + 7;
  const belly = u > 0 ? 84 * (1 - nose ** 3) ** 0.6 : 84 * end ** 1.25 + 7;
  if (y <= -back || y >= belly) return 0;
  const lower = (y + back) / (back + belly);
  // The grooves under its jaw
  if (u > 0.06 && lower > 0.58 && Math.round((lower - 0.58) * 22 + u * 3) % 2 === 0) return 0.62;
  return 0.95 - lower * 0.8 + rough * 0.22;
}
