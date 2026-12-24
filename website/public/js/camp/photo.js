// The end of the page. Everybody lines up for a picture, and whoever takes the
// command is in it. See docs/distribution/website.md *The page*.
import { kept, lay, say } from '../page.js';
import { FONT, INK, ramp } from '../paints.js';
import { Pix, clamp, ease, grain, ink, lerp, pickInk, rnd } from '../pixels.js';
import { LINE, gap, lineUp } from './crew.js';
import { CLEAR, FIR, PEAKS, fir, flower, mountains, sun, swell, tuft } from './nature.js';
import { LUNCH, MULE, RACCOON, large } from './props.js';
import { Sparks } from './sparks.js';

/** What every picture says of itself, and what it caught: a pose for `lineUp`, and who came too `close`. After the last it starts again. */
export const TAKES = [
  { note: 'Bloom blinked. And who invited him?', shut: 'bloom', close: 'raccoon' },
  { note: 'A lovely picture of a nostril.', look: true, close: 'mule' },
  { note: 'All asleep. It was a long night.', shut: 'all' },
  { note: 'Somebody had too much coffee.', blur: true },
  { note: 'That one goes on the fridge.', cheer: true },
];

/** The camera counts to three, flashes, and hands the picture over: when each is done, in ms. */
const [COUNT, FLASHED, OUT] = [1500, 1900, 1750];
/** A print shows this many rows of dots, with two pixels to a dot, inside a white border. */
const SEEN = 82;
const BORDER = 10;
const FOOT = 46;

export class Photo {
  constructor(camp, section) {
    this.camp = camp;
    this.canvas = section.querySelector('.scene');
    this.words = section.querySelector('.lede');
    this.line = section.querySelector('.lineup');
    this.note = section.querySelector('.note');
    this.meadow = kept();
    this.sparks = new Sparks();
    this.came = undefined;
    this.shot = -Infinity;
    this.busy = false;
    this.takes = 0;
    section.querySelector('[data-shoot]').addEventListener('click', () => this.shoot());
    camp.stage.play(this.canvas, 20, (t, still) => this.draw(t, still));
  }

  /** Somebody took the command, so they are in the picture. */
  join() {
    if (this.came === undefined) {
      this.came = performance.now();
      say(this.note, 'There you are. Now everybody hold still.');
    }
    if (!this.camp.stage.calm && this.place) this.sparks.throw(...this.place, 60);
    this.camp.stage.changed();
  }

  /** With less motion there is no countdown and no flash. */
  shoot() {
    if (this.busy) return;
    if (this.camp.stage.calm) {
      this.develop();
      return;
    }
    this.busy = true;
    this.shot = performance.now();
    this.camp.later('shutter', COUNT, () => this.develop());
  }

  develop() {
    this.busy = false;
    const take = TAKES[this.takes % TAKES.length];
    this.takes += 1;
    this.print = this.printed(take);
    /** Nobody hangs a picture quite straight. */
    this.tilt = (rnd(this.takes, 3) - 0.5) * 0.14;
    say(this.note, `Take ${this.takes}. ${take.note}`);
    this.camp.stage.changed();
  }

  /** Where the line-up stands, in dots: its box on the page, and its sheet's corner and size. */
  stand(s) {
    const box = this.camp.boxOf(this.line, this.canvas);
    const small = s < 4;
    const wide = small ? LINE.narrow : LINE.wide;
    const ground = Math.round(box.y / s) + Math.round(box.h / s) - 6;
    const left = Math.round(box.x / s);
    return {
      small, wide, ground, left,
      top: Math.round(box.y / s),
      x: Math.round(left + (Math.round(box.w / s) - wide) / 2),
      y: ground + 14 - LINE.high,
    };
  }

  draw(t, still) {
    const { camp, canvas } = this;
    const { g, w, h, s, W, H } = camp.paper(canvas);
    const at = this.stand(s);
    const { small, wide, x, y } = at;
    const words = camp.boxOf(this.words, canvas);
    const mist = { x: Math.round(words.x / s), y: Math.round(words.y / s), w: words.w / s, h: words.h / s };
    this.behind = this.meadow([W, H, at.ground, at.left, ...Object.values(mist)], () => morning(W, H, at, mist));
    lay(g, this.behind, s);

    const age = still ? Infinity : Math.max(0, t - this.shot);
    let came;
    if (this.came !== undefined) came = still ? Infinity : Math.max(0, t - this.came);
    const P = camp.sheet('line-up', wide, LINE.high);
    lineUp(P, { small, came, t, still, posing: age < COUNT });
    lay(g, P, s, x * s, y * s);
    const middle = [(x + gap(small)) * s, (y + LINE.high - 28) * s];
    this.place = [middle[0], middle[1] - 40];
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    if (this.came === undefined) {
      g.font = `800 ${small ? 20 : 26}px ${FONT.text}`;
      g.fillStyle = '#12211f';
      g.fillText('you', ...middle);
    }
    if (age < COUNT) countdown(g, age, (x + wide * (small ? 0.5 : 0.3)) * s, (y - (small ? 14 : 8)) * s, small ? 90 : 130);
    else if (this.print) this.hang(g, w, s, at, age);
    if (age >= COUNT && age < FLASHED) {
      g.fillStyle = `rgba(255, 253, 240, ${1 - (age - COUNT) / (FLASHED - COUNT)})`;
      g.fillRect(0, 0, w, h);
    }
    g.textAlign = 'left';
    if (!still) this.sparks.draw(g, t);
  }

  /** Pins the last print up at the right, where it swings in from above. */
  hang(g, w, s, { small, wide, top, x }, age) {
    const { print, tilt } = this;
    const [pw, ph] = [print.width / 2, print.height / 2];
    const down = ease((age - OUT) / 520);
    g.save();
    if (small) g.translate(w - pw * 0.31 - 22, lerp(-ph, top * s + 106, down));
    else g.translate((x + wide) * s - pw / 2 - 6, lerp(-ph, top * s + ph / 2 - 8, down));
    g.rotate(tilt * (1 + (1 - down) * 4));
    if (small) g.scale(0.62, 0.62);
    g.fillStyle = 'rgba(18, 33, 31, 0.35)';
    g.fillRect(-pw / 2 + 7, -ph / 2 + 9, pw, ph);
    g.drawImage(print, -pw / 2, -ph / 2, pw, ph);
    for (const [colour, from, size] of [['#12211f', -9, 18], ['#e8432f', -6, 12], ['#ffb36b', -6, 5]]) {
      g.fillStyle = colour;
      g.fillRect(from, -ph / 2 + from, size, size);
    }
    g.restore();
  }

  /** The line-up as the shutter caught it, on paper. */
  printed(take) {
    const { behind } = this;
    const { small, wide, ground, x: left } = this.stand(this.camp.dot);
    const P = new Pix(wide, SEEN);
    for (let y = 0; y < SEEN; y += 1) {
      for (let x = 0; x < wide; x += 1) {
        P.dot(x, y, (behind && behind.at(clamp(left + x, 0, behind.w - 1), ground - SEEN + 13 + y)) || INK.g);
      }
    }
    const line = new Pix(wide + 8, LINE.high);
    lineUp(line, { small, came: this.came === undefined ? undefined : Infinity, still: true, pose: take });
    P.paste(line, 0, SEEN - LINE.high);
    if (take.close === 'raccoon') {
      large(P, RACCOON, wide - 44, SEEN - 33, 2);
      large(P, LUNCH, wide - 40, SEEN - 12, 2);
    }
    if (take.close === 'mule') large(P, MULE.slice(0, 12).map((row) => row.slice(13)), small ? -8 : -6, 2, 7);

    const print = document.createElement('canvas');
    const [w, h] = [(wide + BORDER) * 2, SEEN * 2 + BORDER + FOOT];
    print.width = w * 2;
    print.height = h * 2;
    const g = print.getContext('2d');
    g.scale(2, 2);
    g.fillStyle = '#12211f';
    g.fillRect(0, 0, w, h);
    g.fillStyle = '#fffaea';
    g.fillRect(3, 3, w - 6, h - 6);
    lay(g, P, 2, BORDER, BORDER);
    g.fillStyle = '#5a3420';
    g.font = `700 22px ${FONT.text}`;
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    g.fillText(`Take ${this.takes}`, w / 2, SEEN * 2 + BORDER + 22);
    return print;
  }
}

function countdown(g, age, x, y, size) {
  const beat = COUNT / 3;
  g.font = `800 ${size * (1.25 - ((age % beat) / beat) * 0.35)}px ${FONT.text}`;
  g.lineWidth = 14;
  g.lineJoin = 'round';
  g.strokeStyle = '#12211f';
  g.fillStyle = '#ffcf3f';
  const left = String(3 - Math.floor(age / beat));
  g.strokeText(left, x, y);
  g.fillText(left, x, y);
}

const FOG = ink('#e9f5df');
const LAWN = ramp('Gghiij');
const SOIL = ramp('LlBbnNNNmmmmM');

/** A clear morning. The meadow ends at `ground`, where they stand, and below it is the earth that the last words are on. */
function morning(W, H, { ground, left, small }, words) {
  const P = new Pix(W, H);
  const horizon = ground - 24;
  /** On a phone the line-up is under the words, and the sun beside them. */
  const stacked = left < W * 0.3;
  for (let y = 0; y < horizon + 12; y += 1) {
    for (let x = 0; x < W; x += 1) P.dot(x, y, pickInk(CLEAR, (y / horizon) * 6, x, y));
  }
  sun(P, stacked ? W * 0.83 : left - 4, stacked ? 32 : horizon * 0.34, small ? 13 : 20, 6);
  // It starts in the colour that the slope above it ends in
  for (let y = 0; y < 5; y += 1) for (let x = 0; x < W; x += 1) if ((5.5 - y) / 5 > grain(x, y)) P.dot(x, y, CLEAR[0]);
  const tall = Math.min(horizon * 0.8, 104);
  const rise = (points) => points.map(([k, share]) => [k, tall * share]);
  const far = rise([[0, 0.7], [0.13, 0.95], [0.3, 0.5], [0.46, 0.8], [0.6, 0.48], [0.78, 1], [0.9, 0.6], [1, 0.85]]);
  const near = rise([[0, 0.3], [0.2, 0.5], [0.42, 0.24], [0.64, 0.44], [0.84, 0.26], [1, 0.5]]);
  P.paste(mountains(W, H, horizon, far, 5, 13, PEAKS.far, tall * 0.62), 0, 0);
  P.paste(mountains(W, H, horizon, near, 4, 18, PEAKS.near), 0, 0);
  for (let i = 0, x = 0; x < W + 8; i += 1) {
    fir(P, Math.round(x), horizon + 5, Math.round(12 + rnd(i, 6) * 25), FIR.day, i + 71);
    x += 8 + rnd(i, 5) * 13;
  }

  for (let x = 0; x < W; x += 1) {
    const top = Math.round(horizon + swell(x, 0.03, 2, 1));
    const edge = ground + 13 + Math.round(swell(x, 0.05, 0.9, 2));
    for (let y = top; y < H; y += 1) {
      const fold = Math.sin(y * 0.2 + x * 0.02) * 0.3 + (rnd(x >> 2, y >> 1) - 0.5) * 0.5;
      let c = pickInk(LAWN, 0.5 + (y - top) / 11 + fold, x, y);
      if (y > edge) c = pickInk(SOIL, (y - edge) * 0.45 + (rnd(x >> 1, y) - 0.5) * 0.9, x, y);
      if (y === top) c = INK.G;
      P.dot(x, y, c);
    }
  }
  for (let i = 0; i < W / 2; i += 1) {
    const x = rnd(i, 41) * W;
    const y = horizon + 5 + rnd(i, 42) * 30;
    if (i % 6 === 0) flower(P, x, y, INK.W);
    else tuft(P, x, y, i % 2 ? INK.G : INK.g, i % 3 === 0);
  }
  mist(P, words);
  return P;
}

/** Morning mist behind the words, thinner towards its edges. */
function mist(P, { x: left, y: top, w, h }) {
  const right = left + w;
  const foot = top + h;
  for (let y = Math.max(0, top - 16); y < foot + 12; y += 1) {
    let thin = 0;
    if (y < top - 2) thin = (top - 2 - y) / 13;
    if (y > foot) thin = (y - foot) / 10;
    for (let x = 0; x < P.w; x += 1) {
      const beside = Math.max(0, x - right, left - x - 8) / 34;
      if (1.3 - beside - thin + swell(x, 0.07, 0.13, y * 0.4) > grain(x, y)) P.dot(x, y, FOG);
    }
  }
}
