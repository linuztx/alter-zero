// You must trust it this much to ride: a height chart with a ride for each
// permission mode. See docs/distribution/website.md *The page*.
import { bubble } from '../dressing.js';
import { dial, lay } from '../page.js';
import { FONT, INK, RAMP } from '../paints.js';
import { grain, ink, pickInk } from '../pixels.js';
import { bumper } from './rides/bumper.js';
import { cannon } from './rides/cannon.js';
import { coaster } from './rides/coaster.js';
import { rocket } from './rides/rocket.js';

/** From the top of the chart to the bottom: the more it may do on its own, the higher. */
const RIDES = { master: cannon, auto: coaster, edit: bumper, manual: rocket };

export class Rides {
  constructor(fair, section) {
    this.fair = fair;
    this.canvas = section.querySelector('.ride');
    this.levels = [...section.querySelectorAll('[data-mode]')];
    /** How high up the chart its board is, on the way to the mode that was picked. */
    this.board = undefined;
    this.press = dial(section, 'mode', (mode) => this.pick(mode));
    this.pick('auto');
    fair.stage.play(this.canvas, 24, (t, still) => this.draw(t, still));
  }

  pick(mode) {
    this.mode = mode;
    this.since = performance.now();
    this.press(mode);
    this.fair.stage.changed();
  }

  draw(t, still) {
    const { fair, canvas, mode } = this;
    // On a phone there is only room for the ride, and the chart is off the side
    const bare = canvas.clientWidth < 560;
    const { g, s, W, H, P } = fair.paper(canvas, bare ? 3 : 4);
    const floor = H - 10;
    const chart = bare ? W + 60 : W - 17;
    for (let x = 0; x < Math.min(W, chart - 6); x += 1) {
      P.dot(x, floor, ink('#8a4b9a'));
      for (let j = 1; j < 9; j += 1) {
        if ((9 - j) / 9 > grain(x, floor + j)) P.dot(x, floor + j, j < 3 ? ink('#43205c') : ink('#2c1248'));
      }
    }
    const says = [];
    const puffs = [];
    RIDES[mode]({
      P, t, still, floor,
      /** Milliseconds since the ride was picked. */
      a: still ? 2600 : performance.now() - this.since,
      /** The first column the chart's board needs. */
      edge: bare ? W : W - 8,
      say: (text, x, y, side) => says.push([text, x * s, y * s, side]),
      puff: (c, x, y, strength, hue) => puffs.push([c, x * s, y * s, strength, hue]),
    });
    this.chart(P, chart, floor, still, s);
    lay(g, P, s);

    g.font = `700 22px ${FONT.code}`;
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    for (const [c, x, y, strength, hue] of puffs) {
      g.globalAlpha = strength;
      g.fillStyle = hue;
      g.fillText(c, x, y);
    }
    g.globalAlpha = 1;
    for (const said of says) bubble(g, ...said);
  }

  /** A measuring post, its board sliding to the mode that was picked. */
  chart(P, left, floor, still, s) {
    // Beside the list each mark lines up with its mode; above it they are only spread out
    const beside = this.fair.width >= 1240;
    const marks = this.levels.map((level, i) => (beside ? (level.offsetTop + 24) / s : 12 + (i * (P.h - 34)) / 3));
    const at = this.levels.findIndex((level) => level.dataset.mode === this.mode);
    if (this.board === undefined || still) this.board = marks[at];
    this.board += (marks[at] - this.board) * 0.22;

    P.rect(left, 0, 14, floor + 2, INK.K);
    for (let y = 1; y < floor + 1; y += 1) {
      for (let j = 1; j < 13; j += 1) P.dot(left + j, y, pickInk(RAMP.cream, 0.3 + j / 9, left + j, y));
    }
    for (let y = floor - 3, k = 0; y > 3; y -= 4, k += 1) {
      P.rect(left + 1, y, k % 5 ? 4 : 8, 1, k % 5 ? INK.v : INK.r);
    }
    marks.forEach((mark, i) => P.rect(left + 9, Math.round(mark), 4, 2, i === at ? INK.R : INK.v));
    const y = Math.round(this.board);
    P.rect(left - 22, y - 3, 38, 9, INK.K);
    for (let x = 0; x < 36; x += 1) {
      for (let j = 0; j < 7; j += 1) P.dot(left - 21 + x, y - 2 + j, pickInk(RAMP.gold, 0.5 + j / 5, x, j));
    }
    P.rect(left - 24, y - 1, 2, 5, INK.K);
    P.rect(left - 23, y, 2, 3, INK.y);
  }
}
