// Lowest score wins: four strength testers, each puck stopping at its agent's
// true share of the highest. See docs/distribution/website.md *The page*.
import { AGENTS, BENCH } from '../facts.js';
import { figures, figureWidth } from '../figures.js';
import { CREST } from '../mascots.js';
import { dial, lay } from '../page.js';
import { FONT, INK, RAMP, TINT } from '../paints.js';
import { clamp, ink, pickInk } from '../pixels.js';

/** How far up its tower agent `i`'s puck goes: 1 rings the bell. */
export const climb = (metric, i) => BENCH[metric].values[i] / Math.max(...BENCH[metric].values);

/** Where there is room for one word, not two. */
const SHORT = ['Alter Zero', 'Codex', 'Claude', 'OpenCode'];

/** Dots from the top of the canvas to the bell's rim, and from its bottom to the foot of a tower. */
const TOP = 25;
const BASE = 17;

export class Striker {
  constructor(fair, section) {
    this.fair = fair;
    this.canvas = section.querySelector('canvas');
    this.press = dial(section, 'metric', (metric) => this.pick(metric));
    this.pick('memory');
    fair.stage.play(this.canvas, 24, (t, still) => this.draw(t, still));
  }

  pick(metric) {
    this.metric = metric;
    /** When the first mallet came down; it waits until the towers are in view. */
    this.struck = undefined;
    this.press(metric);
    this.fair.stage.changed();
  }

  draw(t, still) {
    const { canvas, metric } = this;
    const { g, w, s, W, H, P } = this.fair.paper(canvas);
    const small = w < 1000;
    const now = performance.now();
    if (this.struck === undefined) {
      const { top, height } = canvas.getBoundingClientRect();
      if (top < innerHeight - height * 0.55) this.struck = now;
    }
    const foot = H - BASE;
    P.rect(0, foot + 6, W, 1, ink('#8a4b9a'));
    P.rect(0, foot + 7, W, 2, ink('#43205c'));
    const testers = AGENTS.map((_, i) => {
      // They swing one after another
      const age = still ? Infinity : this.struck === undefined ? -1 : now - this.struck - 350 - i * 420;
      const k = age < 0 ? 0 : 1 - (1 - clamp(age / 620, 0, 1)) ** 3;
      const share = climb(metric, i) * k;
      return {
        i, age, small, foot, share,
        x: Math.round((W / 4) * i + (small ? 11 : 14)),
        y: Math.round(foot - 4 - share * (foot - TOP - 9)),
        wide: small ? Math.floor(W / 4) - 1 : 40,
        score: BENCH[metric].values[i] * k,
        rung: i === 3 && age > 620 && age < 1700,
      };
    });
    for (const tester of testers) {
      post(P, tester);
      bell(P, tester, t);
      pad(P, tester);
      puck(P, tester);
      if (tester.i === 0) crest(P, tester, t, still);
      else if (!small) mallet(P, tester);
    }
    lay(g, P, s);
    for (const tester of testers) this.label(g, tester, w, W, s);
  }

  label(g, { i, x, y, foot, score, age, rung, small }, w, W, s) {
    const { unit, digits } = BENCH[this.metric];
    const u = small ? clamp(w / 168, 2, 3.6) : 4;
    g.textBaseline = 'middle';
    g.fillStyle = i ? '#fff1d0' : '#ffe27a';
    if (age >= 0) {
      const left = (x + (small ? -10 : 11)) * s;
      const middle = small ? 5 * s : Math.min((foot - 24) * s, y * s + 4);
      const text = score.toFixed(digits);
      figures(g, text, left, middle - 3.5 * u, u);
      const size = small ? clamp(Math.round(u * 5.4), 11, 19) : 19;
      const after = left + figureWidth(text, u) + size * 0.4;
      g.font = `600 ${size}px ${FONT.text}`;
      const room = (x - 10 + W / 4) * s - 8;
      if (!small || !i || after + g.measureText(unit).width < room) g.fillText(unit, after, middle + u * 3.5 - size * 0.37);
    }
    g.font = `${i ? 600 : 700} ${w < 700 ? 14 : 20}px ${FONT.text}`;
    g.fillText((w < 700 ? SHORT : AGENTS)[i], (x - 10) * s, (foot + 13.5) * s);
    if (rung && !small) ding(g, x * s, (age - 620) / 1080);
  }
}

function post(P, { i, x, foot, share }) {
  const run = foot - TOP - 9;
  P.rect(x - 8, TOP - 3, 17, foot - TOP + 4, INK.K);
  for (let y = TOP - 2; y < foot; y += 1) {
    for (let d = -7; d <= 7; d += 1) {
      const c = Math.abs(d) > 5 ? pickInk(i ? RAMP.red : RAMP.teal, 0.7 + d / 12, d + 40, y)
        : pickInk(RAMP.cream, 0.5 + (d + 5) / 9, d + 40, y);
      P.dot(x + d, y, c);
    }
  }
  for (let j = 0; j <= 8; j += 1) P.rect(x - 5, Math.round(foot - 4 - (run * j) / 8), j % 4 ? 3 : 5, 1, INK.v);
  P.rect(x - 1, TOP - 2, 3, foot - TOP + 2, INK.K);
  // Lamps up both sides, lit as far as the puck has climbed
  for (let j = 0; j < 12; j += 1) {
    const y = Math.round(foot - 4 - (run * j) / 11.5);
    const c = share > 0 && foot - 4 - y <= share * run + 0.5 ? INK.Y : INK.q;
    P.rect(x - 7, y - 1, 2, 2, c);
    P.rect(x + 6, y - 1, 2, 2, c);
  }
}

const BELL = [2, 4, 5, 6, 6, 7, 7, 8, 8];

function bell(P, { x, rung }, t) {
  const at = x + (rung ? (Math.floor(t / 50) % 2 ? 1 : -1) : 0);
  BELL.forEach((half, j) => {
    for (let d = -half; d <= half; d += 1) {
      const edge = Math.abs(d) === half || j === 0 || j === 8;
      P.dot(at + d, TOP - 13 + j, edge ? INK.K : pickInk(RAMP.gold, 0.3 + (d + half) / 7, d + 40, j));
    }
  });
  P.rect(at - 1, TOP - 4, 3, 2, INK.K);
}

function pad(P, { x, foot, wide, age, small }) {
  P.rect(x - 11, foot, wide, 7, INK.K);
  for (let d = -10; d < wide - 12; d += 1) {
    for (let j = 1; j < 6; j += 1) P.dot(x + d, foot + j, pickInk(RAMP.wood, 0.5 + (d + 10) / 26 + j * 0.1, d + 40, j));
  }
  if (small) return;
  const down = age > -40 && age < 160 ? 1 : 0;
  P.rect(x + 14, foot - 4 + down, 12, 4 - down, INK.K);
  P.rect(x + 15, foot - 3 + down, 10, 2, INK.R);
}

function puck(P, { i, x, y }) {
  P.rect(x - 5, y - 2, 11, 6, INK.K);
  for (let d = -4; d <= 4; d += 1) {
    for (let j = 0; j < 4; j += 1) {
      P.dot(x + d, y - 1 + j, pickInk(i ? RAMP.red : RAMP.gold, 0.5 + (d + 4) / 7 + j * 0.2, d + 40, j));
    }
  }
}

/** From 0, held up, to 1, down on the pad, and slowly back. */
const swinging = (age) => (age < -260 || age > 700 ? 0 : age < 0 ? (age + 260) / 260 : 1 - age / 700);

/** Alter Zero's own tester gets a tap from Crest; on a small screen he rides the puck instead. */
function crest(P, { x, y, foot, age, small }, t, still) {
  const swing = swinging(age);
  const cheering = age > 200 && age < 1500;
  const calm = !still && t % 3900 < 170 ? CREST.shut : CREST.rest;
  if (small) {
    P.mascot(cheering ? CREST.arms : calm, x - 9, y - 14, 1, TINT.crest, INK.K);
    return;
  }
  const left = x + 31;
  const hop = swing > 0 && swing < 1 ? 1 : 0;
  P.mascot(cheering ? CREST.arms : swing ? CREST.left : calm, left, foot - 11 - hop, 1, TINT.crest, INK.K);
  const head = swing > 0.55 ? foot - 7 : foot - 13;
  P.rect(left - 6, head + 2, 8, 1, INK.L);
  P.rect(left - 9, head, 4, 5, INK.K);
  P.rect(left - 8, head + 1, 2, 3, INK.y);
}

/** The others need the big one. */
function mallet(P, { x, foot, age }) {
  const a = -3.15 + swinging(age) * 2.02;
  const [cos, sin] = [Math.cos(a), Math.sin(a)];
  const [px, py] = [x + 34, foot - 4];
  const [hx, hy] = [px + cos * 17, py + sin * 17];
  P.line(px, py, hx, hy, INK.l);
  P.line(px + 1, py, hx + 1, hy, INK.m);
  for (let j = -6; j <= 6; j += 1) {
    for (let e = -3; e <= 3; e += 1) {
      const c = Math.abs(j) > 5 || Math.abs(e) > 2 ? INK.K : Math.abs(j) > 3 ? INK.y : INK.L;
      P.dot(Math.round(hx - sin * j + cos * e), Math.round(hy + cos * j + sin * e), c);
    }
  }
}

function ding(g, x, k) {
  g.font = `600 40px ${FONT.sign}`;
  g.fillStyle = '#ffe27a';
  g.globalAlpha = 1 - k;
  [...'DING'].forEach((c, n) => {
    const a = -2.7 + n * 0.55;
    g.fillText(c, x - 8 + Math.cos(a) * (62 + k * 40), 64 + Math.sin(a) * (34 + k * 16));
  });
  g.globalAlpha = 1;
}
