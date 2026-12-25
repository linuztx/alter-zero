// The side of the Moon that nobody looks at: plain dark craters, until a light
// goes over them. Then the ground turns out to be code. See
// docs/distribution/website.md *How it is drawn*.
import { DUST, FONT } from '../paints.js';
import { Pix, clamp, lerp, pickInk, rnd } from '../pixels.js';

/** What the ground is made of: a project with a good many ideas of what a date is. A gap in it is a dot in the middle of the line. */
const SOURCE = [
  'from datetime import datetime, timezone',
  'def due(invoice): raw = invoice["date"]; return datetime.strptime(raw, "%d/%m/%Y")',
  'if when.month > 12: when = swap(when)  # do not ask',
  'for row in rows: total += row.price * row.count',
  'class Report: def __init__(self, day): self.day = day or today()',
  'const [d, m, y] = text.split("."); return new Date(+y, m - 1, d)',
  'assert parse("03/04") == parse("04/03")  # TODO: one of these is wrong',
  'while not done: try: step() except Exception: pass',
  'LAST=$(date -d "$1" +%s); [ $LAST -gt $NOW ] && exit 1',
  'def is_leap(y): return y % 4 == 0  # works until 2100',
  'export function shortDate(s) { return s.slice(5, 10).replace("-", "/"); }',
  'return cache.get(key) or cache.setdefault(key, slow(key))',
  'event["at"] = datetime.fromisoformat(event["at"].replace("Z", ""))',
  'SELECT id, paid_on FROM bills WHERE paid_on < now() ORDER BY paid_on',
  'def tidy(name): return name.strip().lower().replace(" ", "_")',
  '# nobody knows why this sleeps for two seconds, please leave it in',
].join('  ').replaceAll(' ', '·');

/** Every pit in it: which way it faces, how wide it is, how far its rim reaches and how deep it goes. */
const PITS = Array.from({ length: 92 }, (_, i) => {
  const [r, a] = [Math.sqrt(rnd(i, 71)) * 0.97, rnd(i, 72) * 6.283];
  const wide = 0.035 + rnd(i, 73) ** 3.4 * 0.3;
  return { x: Math.cos(a) * r, y: Math.sin(a) * r, z: Math.sqrt(1 - r * r), wide, rim: Math.cos(Math.min(1.5, wide * 1.75)), deep: 0.7 + rnd(i, 74) * 0.5 };
});

/** The ground at `u`, `v` of the way from the middle of the ball to its edge: how much of it faces us, and which way it tips there. */
function ground(u, v) {
  const z = Math.sqrt(Math.max(0, 1 - u * u - v * v));
  let tip = 0;
  for (const pit of PITS) {
    const near = u * pit.x + v * pit.y + z * pit.z;
    if (near < pit.rim) continue;
    const e = Math.acos(Math.min(1, near)) / pit.wide;
    const [dx, dy] = [u - pit.x, v - pit.y];
    const slope = e < 1 ? e * e * 1.5 : ((e - 1.75) / 0.75) * 1.1;
    tip += (slope * pit.deep * (dx + dy * 0.45)) / (Math.hypot(dx, dy) || 1);
  }
  return [z, tip];
}

/** Whether there is any Moon `x` and `y` dots from the middle of one that is `R` dots to its edge. */
export const onBall = (R, x, y) => x * x + y * y <= R * R;

/** How many dots there are across a sheet with a ball on it, one more on every side than the ball has. */
export const across = (R) => R * 2 + 3;

/** The ball in the dark. The sun is behind it, and only just comes round its left edge. */
export function darkSide(R) {
  const P = new Pix(across(R), across(R));
  for (let y = -R; y <= R; y += 1) {
    for (let x = -R; x <= R; x += 1) {
      if (!onBall(R, x, y)) continue;
      const [u, v] = [x / R, y / R];
      const [z, tip] = ground(u, v);
      const sun = clamp((-u * 0.98 - v * 0.2 - 0.8) * 6.4 + (rnd(x >> 1, y) - 0.5) * 0.5, 0, 1);
      const night = clamp(6.75 - tip * 0.62 + (1 - z) * 0.8, 5.4, 7.9);
      P.dot(x + R + 1, y + R + 1, pickInk(DUST, lerp(night, clamp(1.9 - tip * 1.5, 0, 6), sun), x, y));
    }
  }
  return P;
}

/** From the bottom of a pit to its rim, as red, green and blue. */
const SHADES = [[90, 80, 124], [150, 138, 176], [208, 198, 214], [255, 250, 240]];

/** The same ball in the light: a canvas as big as the dark one is at `s` pixels to the dot, with a letter for every bit of ground. */
export function code(R, s) {
  const canvas = document.createElement('canvas');
  const scale = Math.min(devicePixelRatio || 1, 2);
  const side = across(R) * s;
  const [middle, edge] = [side / 2, R * s];
  canvas.width = Math.round(side * scale);
  canvas.height = canvas.width;
  const g = canvas.getContext('2d');
  g.scale(scale, scale);
  g.fillStyle = '#17142a';
  g.beginPath();
  g.arc(middle, middle, edge, 0, Math.PI * 2);
  g.fill();

  const [size, wide, high] = edge < 260 ? [10.2, 6.6, 10] : [13, 8.4, 12.4];
  g.font = `700 ${size}px ${FONT.code}`;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  let n = 0;
  for (let y = -edge + high / 2; y < edge; y += high) {
    const half = Math.sqrt(edge * edge - y * y);
    for (let x = -Math.floor(half / wide) * wide; x <= half; x += wide) {
      const [u, v] = [x / edge, y / edge];
      if (u * u + v * v > 0.985) continue;
      const [z, tip] = ground(u, v);
      const light = clamp(0.5 + tip * 0.34 - u * 0.24 - v * 0.14 + (z - 0.8) * 0.3, 0, 0.999) * (SHADES.length - 1);
      const i = Math.floor(light);
      const letter = SOURCE[n % SOURCE.length];
      n += 1;
      g.fillStyle = `rgb(${SHADES[i].map((from, c) => Math.round(lerp(from, SHADES[i + 1][c], light - i)))})`;
      g.globalAlpha = letter === '·' ? 0.5 : 1;
      g.fillText(letter, middle + x, middle + y);
    }
  }
  return canvas;
}
