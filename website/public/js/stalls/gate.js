// The gate: a sign with bulbs round it, and a zero that is a big wheel with its
// rim set in type. See docs/distribution/website.md *The page*.
import { bubble } from '../dressing.js';
import { CAST } from '../mascots.js';
import { kept, lay } from '../page.js';
import { FONT, INK, RAMP, TINT } from '../paints.js';
import { clamp, grain, ink, pickInk, rnd } from '../pixels.js';
import { fit } from '../stage.js';

const CARS = [
  ['bloom', 'teal'], ['', 'red'], ['sprout', 'blue'], ['', 'gold'], ['twin', 'red'],
  ['', 'teal'], ['skiter', 'gold'], ['', 'blue'], ['gem', 'pink'], ['', 'red'],
];

/** What the passengers make of being spun faster. */
const SHOUTS = [
  ['twin', 'Faster.'],
  ['bloom', 'FASTER.'],
  ['gem', 'I am a rock. I am fine.'],
  ['sprout', 'I regret the candy floss.'],
  ['skiter', 'Hold on with all ten legs!'],
  ['twin', 'Who is driving this?'],
];

const RIM = '0{1}<0>(1);0[1]/0*1+0=1!';
const GLOW = ['#fff8dc', '#ffe27a', '#ffb62e', '#e8638c', '#a64a8f'];

export class Gate {
  constructor(fair, hero) {
    this.fair = fair;
    this.sign = hero.querySelector('.sign');
    this.board = this.sign.querySelector('canvas');
    this.wheel = hero.querySelector('.wheel');
    /** How far the wheel has gone round, in turns, and how hard it is being pushed. */
    this.turn = 0;
    this.push = 0;
    this.pushes = 0;
    this.shout = null;
    this.sparks = [];
    this.cheered = -Infinity;
    this.spacing = kept();
    this.rim = kept();
    hero.querySelector('.spin').addEventListener('click', () => this.faster());
    fair.stage.play(this.board, 8, (t, still) => this.drawSign(t, still));
    fair.stage.play(this.wheel, 20, (t, still) => this.drawWheel(t, still));
  }

  faster() {
    const [who, text] = SHOUTS[this.pushes % SHOUTS.length];
    this.pushes += 1;
    this.shout = { who, text, t: performance.now() };
    this.push = Math.min(5, this.push + 1.6);
    if (this.fair.stage.calm) this.turn += 0.06;
    this.fair.stage.changed();
  }

  /** Somebody took a ticket: the bulbs flash, and there are fireworks over the wheel. */
  cheer() {
    this.cheered = performance.now();
    if (this.fair.stage.calm || !this.hub) return;
    const [x, y] = this.hub;
    [[0, 0, '#ffe27a'], [-120, -190, '#ff7aa2'], [110, -150, '#8ff3e4']].forEach(([dx, dy, hue], i) => {
      this.fair.later(`firework ${i}`, i * 260, () => this.burst(x + dx, y + dy, hue));
    });
  }

  drawSign(t, still) {
    const { g, W, H, P } = this.fair.paper(this.board, 4);
    P.rect(1, 0, W - 2, H, INK.K);
    P.rect(0, 1, W, H - 2, INK.K);
    P.rect(1, 1, W - 2, H - 2, INK.R);
    P.rect(1, 1, W - 2, 1, ink('#ff8a6b'));
    P.rect(1, H - 3, W - 2, 1, INK.r);
    P.rect(1, H - 2, W - 2, 1, INK.q);
    P.rect(7, 7, W - 14, H - 14, INK.K);
    const board = [ink('#3c1440'), ink('#2d1030'), ink('#230b28')];
    for (let y = 8; y < H - 8; y += 1) {
      for (let x = 8; x < W - 8; x += 1) P.dot(x, y, pickInk(board, (y / H) * 2, x, y));
    }
    const step = Math.floor(t / 260);
    const cheering = !still && performance.now() - this.cheered < 2600;
    rim(W, H).forEach(([x, y], n) => {
      const on = cheering ? (n + step * 2) % 2 === 0 : (n - step) % 4 !== 0;
      P.rect(x - 1, y - 1, 3, 3, INK.q);
      P.rect(x - 1, y - 1, 2, 2, on ? INK.Y : INK.o);
      P.dot(x - 1, y - 1, on ? ink('#fffbe6') : INK.y);
    });
    lay(g, P, 4);
    this.sign.classList.add('painted');
  }

  /** Where the wheel stands: beside the sign where there is room, and under it where there isn't. */
  place(w, h) {
    const { fair, sign } = this;
    const { mast } = fair;
    if (!mast || w < 1240) {
      const right = mast ? mast.x * 4 - 88 : w;
      return { cx: right / 2, cy: h - 366, rx: 112, ry: 176 };
    }
    const left = fair.leftOf(sign) + sign.clientWidth;
    const right = mast.x * 4 - 88;
    return { cx: (left + right) / 2, cy: 424, rx: clamp((right - left) / 2 - 66, 60, 146), ry: 246 };
  }

  drawWheel(t, still) {
    const { fair } = this;
    const [g, w, h] = fit(this.wheel);
    const s = fair.dot;
    const now = performance.now();
    const dt = Math.min(80, now - (this.t ?? now));
    this.t = now;
    this.push *= Math.exp(-dt / 2400);
    if (!still) this.turn += (0.000016 + this.push * 0.00011) * dt;

    const { cx, cy, rx, ry } = this.place(w, h);
    const at = this.spacing([rx, ry], () => evenly(rx, ry));
    // The sheets are only as wide as the wheel; the rest of the hero belongs to the sky
    const x0 = Math.floor((cx - rx - 72) / s);
    const W = Math.ceil((rx * 2 + 144) / s);
    const H = Math.ceil(h / s);
    const wheel = { ox: Math.round(cx / s - x0), oy: Math.round(cy / s), RX: rx / s, RY: ry / s, at, turn: this.turn };

    const P = fair.sheet('wheel', W, H);
    frame(P, wheel, t);
    const dots = this.rim([s, wheel.RX, wheel.RY, wheel.ox, wheel.oy, W], () => band(wheel, 17 / s));
    for (let i = 0; i < dots.length; i += 3) P.dot(dots[i], dots[i + 1], dots[i + 2]);
    hub(P, wheel);
    g.clearRect(0, 0, w, h);
    lay(g, P, s, x0 * s);
    this.letters(g, t, { cx, cy, rx, ry, at });

    // The cars go on a sheet of their own, over the type
    const Q = fair.sheet('cars', W, H);
    const seats = {};
    CARS.forEach(([who, hue], i) => {
      const a = at(i / CARS.length + this.turn);
      const x = Math.round(wheel.ox + Math.cos(a) * wheel.RX);
      const y = Math.round(wheel.oy + Math.sin(a) * wheel.RY);
      const swing = Math.sin(t / 700 + i * 2) * (1 + Math.min(3, this.push));
      const drag = Math.min(4, this.push * 1.2) * Math.sign(Math.sin(a));
      car(Q, x, y, hue, who, still ? 0 : clamp(swing - drag, -4, 4));
      if (who) seats[who] = [(x0 + x) * s, y * s];
    });
    lay(g, Q, s, x0 * s);

    this.hub = [cx, cy];
    if (this.shout && now - this.shout.t < 1900) {
      const [x, y] = seats[this.shout.who];
      bubble(g, this.shout.text, x + (x > cx ? -10 : 10), y - 50, x > cx ? -1 : 1);
    }
    this.fly(g, now);
  }

  letters(g, t, { cx, cy, rx, ry, at }) {
    const big = Boolean(this.fair.mast);
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    g.font = `700 ${big ? 15 : 13}px ${FONT.code}`;
    const around = Math.PI * (3 * (rx + ry) - Math.sqrt((3 * rx + ry) * (rx + 3 * ry)));
    const n = Math.floor(around / (big ? 12.5 : 11));
    for (let ring = -1; ring <= 1; ring += 1) {
      const out = ring * (big ? 10 : 9);
      for (let i = 0; i < n; i += 1) {
        const a = at((i + (ring & 1) * 0.5) / n + this.turn);
        const run = (((i * 2 - Math.floor(t / 90) + ring * 3) % 24) + 24) % 24;
        g.fillStyle = GLOW[run < 3 ? 0 : run < 7 ? 1 : run < 12 ? 2 : run < 17 ? 3 : 4];
        g.fillText(RIM[(i + ring * 7 + 48) % 24], cx + Math.cos(a) * (rx + out), cy + Math.sin(a) * (ry + out));
      }
    }
  }

  /** Fireworks are made of type, like the rim. */
  burst(x, y, hue) {
    const now = performance.now();
    for (let i = 0; i < 46; i += 1) {
      const a = (i / 46) * 2 * Math.PI + rnd(i, now) * 0.3;
      const v = 0.1 + rnd(i, 2 + now) * 0.2;
      const life = 900 + rnd(i, 5) * 900;
      this.sparks.push({ x, y, vx: Math.cos(a) * v, vy: Math.sin(a) * v, t: now, life, hue: i % 3 === 1 ? '#fff8dc' : hue, c: '*+o0.*'[i % 6] });
    }
    this.sparks = this.sparks.slice(-420);
  }

  fly(g, now) {
    g.font = `700 20px ${FONT.code}`;
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    this.sparks = this.sparks.filter((spark) => now - spark.t < spark.life);
    for (const { x, y, vx, vy, t, life, hue, c } of this.sparks) {
      const age = now - t;
      const k = age / life;
      const out = 840 * (1 - Math.exp(-age / 420));
      g.globalAlpha = 1 - k * k;
      g.fillStyle = hue;
      g.fillText(k > 0.7 ? '.' : c, x + vx * out, y + vy * out + age * age * 0.00006);
    }
    g.globalAlpha = 1;
    g.textAlign = 'left';
  }
}

/** The bulbs' places round a sign, in the order the light runs. */
function rim(W, H) {
  const across = Math.round((W - 8) / 7);
  const down = Math.round((H - 8) / 7);
  const x = (i) => Math.round(4 + ((W - 8) * i) / across);
  const y = (i) => Math.round(4 + ((H - 8) * i) / down);
  const bulbs = [];
  for (let i = 0; i < across; i += 1) bulbs.push([x(i), 4]);
  for (let i = 0; i < down; i += 1) bulbs.push([W - 4, y(i)]);
  for (let i = across; i > 0; i -= 1) bulbs.push([x(i), H - 4]);
  for (let i = down; i > 0; i -= 1) bulbs.push([4, y(i)]);
  return bulbs;
}

/** Turns a share of the way round an ellipse into its angle, in equal steps along the rim, so that the cars never bunch up. */
function evenly(rx, ry) {
  const N = 720;
  const along = [0];
  for (let i = 1; i <= N; i += 1) {
    const [a, b] = [((i - 1) / N) * 2 * Math.PI, (i / N) * 2 * Math.PI];
    along.push(along[i - 1] + Math.hypot(rx * (Math.cos(b) - Math.cos(a)), ry * (Math.sin(b) - Math.sin(a))));
  }
  return (share) => {
    const goal = (share - Math.floor(share)) * along[N];
    let low = 0;
    let high = N;
    while (high - low > 1) {
      const middle = (low + high) >> 1;
      if (along[middle] <= goal) low = middle;
      else high = middle;
    }
    return ((low + (goal - along[low]) / (along[high] - along[low])) / N) * 2 * Math.PI;
  };
}

const LEG = [INK.K, ink('#7a3b86'), ink('#5a2371'), ink('#3f1c62'), INK.K];

/** The legs, and the spokes with their lamps. */
function frame(P, { ox, oy, RX, RY, at, turn }, t) {
  const foot = P.h + 2;
  const spread = Math.round(RX * 0.92);
  for (const [x, side] of [[ox - 3, -1], [ox - 1, 1]]) {
    LEG.forEach((c, j) => P.line(x + j, oy, x + side * spread + j, foot, c));
  }
  for (const part of [0.52, 0.8]) {
    const y = Math.round(oy + (foot - oy) * part);
    const half = Math.round(spread * part);
    P.rect(ox - half, y, half * 2, 3, INK.K);
    P.rect(ox - half, y + 1, half * 2, 1, LEG[1]);
  }
  for (let i = 0; i < CARS.length; i += 1) {
    const a = at(i / CARS.length + turn);
    const x = Math.cos(a) * RX;
    const y = Math.sin(a) * RY;
    P.line(ox, oy, Math.round(ox + x), Math.round(oy + y), INK.K);
    P.line(ox + 1, oy, Math.round(ox + x) + 1, Math.round(oy + y), ink('#6b2f7d'));
    for (let k = 2; k < 9; k += 1) {
      if ((k + i + Math.floor(t / 240)) % 3 === 0) {
        P.rect(Math.round(ox + (x * k) / 9), Math.round(oy + (y * k) / 9), 2, 2, INK.Y);
      }
    }
  }
}

/** The rim: a dark band, `e` dots either way, for the letters to glow on. Flat, as x, y and ink. */
function band({ ox, oy, RX, RY }, e) {
  const dots = [];
  for (let y = (-RY - e - 1) | 0; y <= RY + e + 1; y += 1) {
    for (let x = (-RX - e - 1) | 0; x <= RX + e + 1; x += 1) {
      const outer = Math.hypot(x / (RX + e), y / (RY + e));
      const inner = Math.hypot(x / (RX - e), y / (RY - e));
      if (outer > 1 || inner < 1) continue;
      const edge = outer > 1 - 1.1 / (RX + e) || inner < 1 + 1.1 / (RX - e);
      const lit = grain(x + 200, y + 200) > 0.5 + (y / RY) * 0.3;
      dots.push(ox + x, oy + y, edge ? INK.K : lit ? ink('#4d1a4f') : ink('#3a1240'));
    }
  }
  return dots;
}

const ZERO = ['.WWWW.', 'WW..WW', 'WW..WW', 'WW..WW', 'WW..WW', '.WWWW.'];

function hub(P, { ox, oy }) {
  for (let y = -9; y <= 9; y += 1) {
    for (let x = -9; x <= 9; x += 1) {
      const d = Math.hypot(x, y);
      if (d >= 9.4) continue;
      const c = d > 8 ? INK.K
        : d > 6.4 ? pickInk(RAMP.gold, 0.6 + (x + y) / 10, x + 40, y + 40)
          : pickInk(RAMP.red, 0.8 + (x + y) / 9, x + 40, y + 40);
      P.dot(ox + x, oy + y, c);
    }
  }
  P.art(ZERO, INK, ox - 3, oy - 3);
}

const DARK = [ink('#5a2359'), ink('#3a1240')];

/** A car hung from `x`, `y`: a striped roof, whoever is inside, and a tub that swings by `sway` dots. */
function car(P, x, y, hue, who, sway) {
  const ramp = RAMP[hue];
  const q = Math.round(sway);
  const lean = q >> 1;
  P.rect(x, y - 2, 1, 4, INK.K);
  P.dot(x - 1, y - 1, INK.y);
  P.dot(x + 1, y - 1, INK.y);
  for (let i = -10; i <= 10; i += 1) {
    const top = Math.abs(i) > 8 ? 2 : Math.abs(i) > 5 ? 1 : 0;
    for (let j = top; j < 5; j += 1) {
      const edge = j === top || Math.abs(i) === 10;
      P.dot(x + i, y + 1 + j, edge ? INK.K : pickInk((i + 30) % 6 < 3 ? ramp : RAMP.cream, 0.3 + i / 14, i + 40, j));
    }
    if (Math.abs(i) < 10) P.dot(x + i, y + 6, INK.K);
  }
  for (let j = 0; j < 9; j += 1) {
    for (let i = -8; i <= 8; i += 1) P.dot(x + i + lean, y + 7 + j, pickInk(DARK, j / 9 + 0.2, i + 40, j));
  }
  P.rect(x - 9 + lean, y + 7, 1, 9, INK.K);
  P.rect(x + 9 + lean, y + 7, 1, 9, INK.K);
  if (who) P.mascot(CAST[who], x - 9 + q, y + 8, 1, TINT[who]);
  for (let j = 0; j < 8; j += 1) {
    const half = 10 - Math.max(0, j - 5);
    for (let i = -half; i <= half; i += 1) {
      const edge = j === 0 || j === 7 || Math.abs(i) === half;
      const c = j < 3 ? pickInk(RAMP.cream, 0.3 + (i + 6) / 12, i + 40, j) : pickInk(ramp, 0.4 + (i + 6) / 9, i + 40, j);
      P.dot(x + i + q, y + 15 + j, edge ? INK.K : c);
    }
  }
  P.rect(x - 1 + q, y + 18, 2, 2, INK.Y);
}
