// Now showing: a real session on an outdoor screen, light spilling off the
// cloth, and a front row with opinions. See docs/distribution/website.md *The page*.
import { bubble } from '../dressing.js';
import { dial, kept, lay, say } from '../page.js';
import { INK, RAMP } from '../paints.js';
import { Pix, clamp, grain, ink, pickInk, rnd } from '../pixels.js';
import { within } from '../stage.js';

/** What is said over each reel. */
const REELS = {
  picture: 'Image generation comes with a ChatGPT sign-in, and the picture is drawn right in the conversation.',
  plan: 'It keeps a checklist while it works: what is done, what is next, and what is waiting on what.',
  dials: 'How full the context is, how long it has been on the goal, and how much it may do without asking.',
  wide: 'Esc stops it. Ctrl+O opens the whole transcript. Ctrl+D shows exactly what the model was sent.',
};

const ROW = ['twin', 'skiter', 'bloom', 'sprout', 'gem'];
/** The mascots as the row behind sees them. */
const BACKS = {
  bloom: [' ▄█████▄', '▀███████▀', ' ▝▝   ▘▘'],
  sprout: ['    █', '▗▟█████▙▖', ' ▝▛▛▀▜▜▘'],
  twin: [' ██▄▄▄██', '▝▜█████▛▘', '  ▘▘ ▝▝'],
  skiter: ['▗▟█████▙▖', '▝▜█████▛▘', ' ▘▘▝ ▘▝▝'],
  gem: ['  ▄▟█▙▄', '▝▀█████▀▘', '   ▝▀▘'],
};
/** Who complains, by seat, about somebody standing in the light. */
const HECKLES = [
  [1, 'Down in front!'],
  [3, 'We can see your cursor.'],
  [4, 'Sit down, please.'],
  [0, 'It is about to get good.'],
];

export class Show {
  constructor(fair, section) {
    this.fair = fair;
    this.house = section.querySelector('.house');
    this.cloth = section.querySelector('.cloth');
    this.film = section.querySelector('.film');
    this.line = section.querySelector('.line');
    this.shade = section.querySelector('.shade');
    this.crowd = section.querySelector('.crowd');
    /** When the pointer last moved in front of the projector, if it is still there. */
    this.standing = -Infinity;
    /** When they last complained, and whose turn it was. */
    this.heckled = -Infinity;
    this.heckle = -1;
    this.wall = kept();

    const figure = section.querySelector('figure');
    figure.addEventListener('pointermove', (event) => this.stand(event));
    figure.addEventListener('pointerleave', () => { this.standing = -Infinity; });
    this.press = dial(section, 'reel', (reel) => this.roll(reel));
    this.relight = fair.stage.play(this.house, 0, () => this.drawHouse());
    fair.stage.play(this.shade, 24, () => this.drawShade());
    fair.stage.play(this.crowd, 14, (t, still) => this.drawCrowd(t, still));
    this.roll('picture');
  }

  roll(reel) {
    this.reel = reel;
    this.film.dataset.reel = reel;
    say(this.line, REELS[reel]);
    this.press(reel);
    this.relight();
    this.fair.stage.changed();
  }

  /** A finger drags the page along rather than getting in the way. */
  stand({ pointerType, clientX: x, clientY: y }) {
    const { left, right, top, bottom } = this.cloth.getBoundingClientRect();
    const inFront = pointerType !== 'touch' && x > left && x < right && y > top && y < bottom;
    this.standing = inFront ? performance.now() : -Infinity;
  }

  drawHouse() {
    const { cloth, reel } = this;
    const { g, s, W, H } = this.fair.paper(this.house);
    const screen = {
      x0: Math.round(cloth.offsetLeft / s),
      y0: Math.round(cloth.offsetTop / s),
      x1: Math.round((cloth.offsetLeft + cloth.offsetWidth) / s),
      y1: Math.round((cloth.offsetTop + cloth.offsetHeight) / s),
    };
    lay(g, this.wall([W, H, screen.x0, screen.y1, reel], () => wall(W, H, screen, reel)), s);
  }

  /** Whoever stands in the light throws a shadow, and here that is the pointer. */
  drawShade() {
    const { g, w, h, P } = this.fair.paper(this.shade, 4);
    if (performance.now() - this.standing > 5000) return;
    const [x, y] = within(this.shade, this.fair.pointer);
    if (x < -40 || y < -40 || x > w + 40 || y > h + 40) return;
    const [left, top] = [Math.round(x / 4) - 2, Math.round(y / 4) - 2];
    ARROW.forEach((row, j) => {
      for (let i = 0; i < row.length * 2; i += 1) {
        for (let k = 0; k < 2 && row[i >> 1] === '#'; k += 1) {
          const [X, Y] = [left + i, top + j * 2 + k];
          if ((X + Y) % 2 === 0 || grain(X, Y) > 0.72) P.dot(X, Y, SHADOW);
        }
      }
    });
    lay(g, P, 4);
  }

  /** The front row sits between you and the screen. */
  drawCrowd(t, still) {
    const { g, w, s, W, H, P } = this.fair.paper(this.crowd);
    const now = performance.now();
    const blocked = now - this.standing < 400;
    if (blocked && now - this.heckled > 7000) {
      this.heckled = now;
      this.heckle = (this.heckle + 1) % HECKLES.length;
    }
    const small = w < 700;
    const u = small ? 1 : 2;
    const seat = small ? 24 : 46;
    const base = H - (small ? 9 : 5);
    const rim = this.reel === 'picture' ? ink('#d9a6ff') : ink('#b9b4f0');
    const heads = ROW.map((who, i) => {
      const x = Math.round(W / 2 + (i - 2) * seat - 9 * u);
      const fidget = Math.sin(t / 900 + i * 1.7) > 0.93 ? 1 : 0;
      const cross = blocked && now - this.heckled < 2200 && (Math.floor(t / 130) + i) % 2 ? 2 : 0;
      const y = base - 11 * u - (still ? 0 : fidget || cross);
      P.mascot(BACKS[who], x, y - 1, u, rim);
      P.mascot(BACKS[who], x - 1, y, u, ink('#6a4a9c'));
      P.mascot(BACKS[who], x + 1, y, u, ink('#6a4a9c'));
      P.mascot(BACKS[who], x, y, u, ink('#321a52'));
      return [(x + 9 * u) * s, y * s];
    });
    if (!still) popcorn(P, t, W / 2 - seat + 9 * u, base - 12 * u);
    bench(P, (W / 2 - 2.7 * seat - 8) | 0, W / 2 + 2.7 * seat + 8);
    lay(g, P, s);
    if (!still && now - this.heckled < 2300) {
      const [who, text] = HECKLES[this.heckle];
      bubble(g, text, clamp(heads[who][0], 120, w - 130), heads[who][1] - 54, 0);
    }
  }
}

/** Mostly missing the mouth. */
function popcorn(P, t, x, y) {
  for (let i = 0; i < 5; i += 1) {
    const at = t / 2600 + i * 0.37;
    const k = (at % 1) / 0.35;
    if (k < 1) P.rect(x + (rnd(i, Math.floor(at)) - 0.5) * 26 * k, y - Math.sin(k * Math.PI) * 7, 2, 2, INK.W);
  }
}

function bench(P, from, to) {
  for (let x = from; x < to; x += 1) {
    P.dot(x, P.h - 14, ink('#7a56ad'));
    for (let j = 1; j < 14; j += 1) {
      P.dot(x, P.h - 14 + j, (x + 7) % 23 === 0 ? INK.K : j < 5 ? ink('#2f1646') : ink('#1d0d2c'));
    }
  }
}

/** The light round the cloth is the colour of what is on it. */
const LIGHT = {
  picture: ['#3b1b6b', '#5b2f9c', '#8a4fd0', '#c58bf0'].map(ink),
  other: ['#2a1a55', '#3b2a78', '#5a4aa6', '#8f86d8'].map(ink),
};

/** A cloth lashed to two poles, and the light that gets past it. */
function wall(W, H, { x0, y0, x1, y1 }, reel) {
  const P = new Pix(W, H);
  const light = LIGHT[reel] || LIGHT.other;
  for (let y = 0; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) {
      const v = 1 - Math.hypot(Math.max(x0 - x, x - x1, 0), Math.max(y0 - y, y - y1, 0)) / 26;
      if (v > 0 && v * v * 1.1 > grain(x, y)) P.dot(x, y, pickInk(light, v * 3 - 0.6, x + 1, y + 2));
    }
  }
  for (const left of [x0 - 12, x1 + 8]) {
    P.rect(left, 2, 5, H - 14, INK.K);
    for (let y = 3; y < H - 13; y += 1) {
      for (let j = 1; j < 4; j += 1) {
        P.dot(left + j, y, pickInk(RAMP.wood, (j - 1) * 0.8 + (y % 23 === 0 ? 1 : 0), x0 + j, y));
      }
    }
    P.rect(left - 1, 0, 7, 4, INK.K);
    P.rect(left, 1, 5, 2, INK.y);
  }
  P.rect(x0 - 3, y0 - 3, x1 - x0 + 6, y1 - y0 + 6, INK.K);
  P.rect(x0 - 2, y0 - 2, x1 - x0 + 4, y1 - y0 + 4, INK.W);
  for (let y = y0; y < y1; y += 13) {
    P.line(x0 - 8, y + 2, x0 - 3, y, INK.w);
    P.line(x1 + 8, y + 2, x1 + 2, y, INK.w);
    P.rect(x0 - 3, y - 1, 2, 2, INK.y);
    P.rect(x1 + 1, y - 1, 2, 2, INK.y);
  }
  return P;
}

const SHADOW = ink('#0b0713');
const ARROW = [
  '#', '##', '###', '####', '#####', '######', '#######', '########', '#########',
  '######', '###.##', '##..##', '#....##', '.....##',
];
