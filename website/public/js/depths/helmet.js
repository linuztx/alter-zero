// Where the model runs: Crest in a copper helmet, with a hose to the surface or
// a tank of his own. See docs/distribution/website.md *The page*.
import { bubbles } from '../dressing.js';
import { CREST } from '../mascots.js';
import { dial, kept, lay } from '../page.js';
import { FONT, INK, RAMP, TINT } from '../paints.js';
import { Pix, ink, pickInk } from '../pixels.js';

/** How far down the middle of the helmet is, and how far it is from there to the rim, in dots. */
const MIDDLE = 60;
const R = 37;
const EDGE = ink('#1c0d08');

/** Three shades each: a hose with air in it, the same from the tank, and one that hangs there. */
const HOSE = {
  cloud: ['#ffb09c', '#ff6f59', '#c23d31'].map(ink),
  local: ['#d6fff0', '#5fd8c4', '#1f8f8a'].map(ink),
  idle: ['#93abb0', '#657f87', '#435c66'].map(ink),
};

export class Helmet {
  constructor(dive, section) {
    this.dive = dive;
    this.canvas = section.querySelector('.helmet');
    this.painted = kept();
    this.press = dial(section, 'air', (air) => this.pick(air));
    this.pick('hose');
    dive.stage.play(this.canvas, 16, (t, still) => this.draw(t, still));
  }

  pick(air) {
    this.cloud = air === 'hose';
    this.press(air);
    this.dive.stage.changed();
  }

  draw(t, still) {
    const { dive, canvas, cloud } = this;
    const { g, s, W, H, P } = dive.paper(canvas);
    const cx = Math.round(W * 0.47);
    const tank = W - (s < 4 ? 12 : 21);
    P.copy(this.painted([W, H, tank], () => copperwork(W, H, cx, tank)));

    // Both hang from somewhere, and only one of them is plugged in
    const sway = still ? 0 : Math.sin(t / 1500) * 3;
    const top = W * 0.1 + sway;
    const [left, right] = [cx - 33, cx + 33];
    const plug = MIDDLE + 26;
    const pulse = (k) => !still && (((k * 5 - t / 700) % 1) + 1) % 1 < 0.3;
    if (cloud) {
      hose(P, [top, -8, W * 0.06 - sway, 40, -W * 0.02, 78, left, plug], HOSE.cloud, pulse);
      hose(P, [tank - 6, 43, tank - 18, 34, tank - 22, 60, tank - 15, 84], HOSE.idle);
    } else {
      hose(P, [top, -8, W * 0.04 - sway, 30, W * 0.16 + sway * 2, 60, W * 0.1 + sway * 2, 84], HOSE.idle);
      hose(P, [tank - 6, 43, tank - 24, 26, cx + 52, 74, right, plug], HOSE.local, pulse);
    }
    valve(P, cx - 34, plug, -1, cloud);
    valve(P, cx + 34, plug, 1, !cloud);
    // Its needle shivers while it is in use
    const angle = cloud ? -2.3 : -0.9 + (still ? 0 : Math.sin(t / 210) * 0.16 + Math.sin(t / 77) * 0.06);
    P.line(tank, 91, tank + Math.cos(angle) * 5, 91 + Math.sin(angle) * 5, INK.e);
    P.dot(tank, 91, EDGE);

    P.mascot(face(t, still, cloud), cx - 9, MIDDLE - 2, 1, TINT.crest);
    for (const [x, y, w] of [[-13, -3, 2], [-14, -1, 1], [-12, -4, 3]]) P.rect(cx + x, MIDDLE + y, w, 1, SHEEN);
    lay(g, P, s);

    bubbles(g, 9, t, still, 3000, (k, i) =>
      [(cx + 22 + Math.sin(k * 8 + i * 2) * 5 + k * 12) * s, (MIDDLE - 34 - k * 28) * s], 1.6);
    if (!cloud) {
      bubbles(g, 6, t, still, 1500, (k, i) =>
        [(W * 0.1 + sway * 2 + Math.sin(k * 7 + i) * 4) * s, (90 - k * 46) * s]);
    }
    g.font = `700 26px ${FONT.sign}`;
    g.fillStyle = cloud ? IN_USE : NOT_IN_USE;
    g.fillText('CLOUD', (top + 9) * s, 14);
    g.fillStyle = cloud ? NOT_IN_USE : IN_USE;
    g.textAlign = 'center';
    g.fillText('LOCAL', tank * s, 130 * s);
    g.textAlign = 'left';
  }
}

const SHEEN = ink('#dff8ff');
const IN_USE = '#ffd23f';
const NOT_IN_USE = '#7fd6cb';

/** He looks at where his air comes from. */
function face(t, still, cloud) {
  if (still) return CREST.rest;
  if (t % 3300 < 160) return CREST.shut;
  if (t % 9000 > 6200) return CREST.flare;
  return cloud ? CREST.left : CREST.right;
}

/** A hose along a curve with four points. With air in it, `pulse` says where along it that shows. */
function hose(P, [x0, y0, x1, y1, x2, y2, x3, y3], [light, middle, dark], pulse = () => false) {
  const points = Array.from({ length: 91 }, (_, i) => {
    const k = i / 90;
    const [a, b, c, d] = [(1 - k) ** 3, 3 * k * (1 - k) ** 2, 3 * k * k * (1 - k), k ** 3];
    return [Math.round(a * x0 + b * x1 + c * x2 + d * x3), Math.round(a * y0 + b * y1 + c * y2 + d * y3), pulse(k)];
  });
  for (const [x, y] of points) P.rect(x - 3, y - 3, 7, 7, EDGE);
  points.forEach(([x, y, air], i) => {
    P.rect(x - 2, y - 2, 5, 5, air ? AIR : i % 4 < 2 ? middle : dark);
    P.rect(x - 2, y - 2, 2, 2, air ? INK.W : light);
  });
}

const AIR = ink('#fff6c9');

/** Where a hose goes in, or the cork that is there instead. */
function valve(P, x, y, side, used) {
  P.rect(x - 4, y - 4, 9, 9, EDGE);
  P.rect(x - 3, y - 3, 7, 7, RAMP.brass[2]);
  P.rect(x - 3, y - 3, 3, 3, RAMP.brass[0]);
  if (used) return;
  P.rect(x - 2 + side * 3, y - 2, 5, 5, INK.l);
  P.rect(x - 2 + side * 3, y - 2, 5, 1, INK.L);
}

/** Everything that keeps still: the breastplate, the collar, the helmet with its four windows, and the tank. */
function copperwork(W, H, cx, tank) {
  const { copper, brass } = RAMP;
  const P = new Pix(W, H);
  for (let y = 100; y < H; y += 1) {
    const half = Math.round(30 + ((y - 100) / (H - 100)) ** 0.55 * 24);
    band(P, cx, y, half, copper, (u) => 1.1 + (u + 0.35) ** 2 * 2.6 + (y - 100) * 0.035);
  }
  for (let y = 92; y < 103; y += 1) {
    const half = y > 95 ? 35 : 33;
    if (y === 92 || y === 102) P.rect(cx - half, y, half * 2 + 1, 1, EDGE);
    else band(P, cx, y, half, brass, (u) => 0.7 + (u + 0.4) ** 2 * 2.4 + (y - 92) * 0.12);
  }
  for (let i = -3; i <= 3; i += 1) rivet(P, cx + i * 10 - 1, 96, brass[2], brass[0]);
  for (const [x, y] of [[-38, 122], [36, 122], [-26, 130], [24, 130]]) rivet(P, cx + x, y, copper[1], copper[0]);

  for (let y = -R; y <= R; y += 1) {
    for (let x = -R; x <= R; x += 1) {
      const d = Math.hypot(x, y) / R;
      if (d > 1) continue;
      const light = (-x * 0.5 - y * 0.66) / R + Math.sqrt(1 - d * d) * 0.56;
      const seam = (x === 0 && y < -14) || y === 22;
      P.dot(cx + x, MIDDLE + y, d > 0.972 ? EDGE : pickInk(copper, (1 - light) * 2.9 - 0.2 + (seam ? 1 : 0), cx + x, MIDDLE + y));
    }
  }
  pane(P, cx - 30, MIDDLE + 2, 4, 10, true);
  pane(P, cx + 30, MIDDLE + 2, 4, 10, true);
  pane(P, cx, MIDDLE - 27, 11, 4, true);
  pane(P, cx, MIDDLE + 4, 18, 17, false);
  for (let i = 0; i < 8; i += 1) {
    const a = (i / 8) * 2 * Math.PI + 0.39;
    const [x, y] = [Math.round(cx + Math.cos(a) * 20.4), Math.round(MIDDLE + 4 + Math.sin(a) * 19.4)];
    P.rect(x - 1, y - 1, 3, 3, EDGE);
    P.rect(x - 1, y - 1, 2, 2, brass[0]);
  }
  bottle(P, tank);
  return P;
}

/** One row of something round, `half` a width to each side. `shade` goes from -1 at its left to 1. */
function band(P, cx, y, half, inks, shade) {
  for (let x = -half; x <= half; x += 1) {
    P.dot(cx + x, y, Math.abs(x) >= half - 1 ? EDGE : pickInk(inks, shade(x / half), cx + x, y));
  }
}

function rivet(P, x, y, c, light) {
  P.rect(x, y, 4, 4, EDGE);
  P.rect(x, y, 3, 3, c);
  P.dot(x, y, light);
}

const BEHIND_GLASS = ['#0a4452', '#062b36'].map(ink);

/** A window in a brass frame, with bars in front of the small ones. */
function pane(P, cx, cy, rx, ry, barred) {
  const { brass } = RAMP;
  for (let y = -ry - 5; y <= ry + 5; y += 1) {
    for (let x = -rx - 5; x <= rx + 5; x += 1) {
      const outer = Math.hypot(x / (rx + 4.4), y / (ry + 4.4));
      const inner = Math.hypot(x / rx, y / ry);
      if (outer > 1) continue;
      let c = pickInk(BEHIND_GLASS, (y / ry + 1) * 0.6, cx + x, cy + y);
      if (barred && (x % 4 === 0 || y % 5 === 0)) [, , , c] = brass;
      if (inner > 1) c = pickInk(brass, 1.7 + (x / rx + y / ry) * 1.1, cx + x, cy + y);
      if (outer > 0.94 || (inner > 1 && inner < 1.07)) c = EDGE;
      P.dot(cx + x, cy + y, c);
    }
  }
}

/** The tank: straps round it, a tap on top, and a gauge on its front. */
function bottle(P, cx) {
  const { brass, tank } = RAMP;
  for (let y = 48; y < 124; y += 1) {
    const half = y < 54 ? Math.round(9 * Math.sqrt(1 - ((54 - y) / 7) ** 2)) : 9;
    for (let x = -half; x <= half; x += 1) {
      const rim = Math.abs(x) >= half || y === 123;
      P.dot(cx + x, y, rim ? EDGE : pickInk(tank, 0.4 + (x / 9 + 0.5) ** 2 * 2.1, cx + x, y));
    }
  }
  P.rect(cx - 9, 70, 19, 2, EDGE);
  P.rect(cx - 9, 112, 19, 2, EDGE);
  P.rect(cx - 3, 40, 7, 7, EDGE);
  P.rect(cx - 2, 41, 5, 6, brass[2]);
  P.rect(cx - 6, 42, 3, 3, brass[3]);
  for (let y = -7; y <= 7; y += 1) {
    for (let x = -7; x <= 7; x += 1) {
      const d = Math.hypot(x, y);
      if (d < 7.4) P.dot(cx + x, 91 + y, d > 6 ? EDGE : INK.C);
    }
  }
}
