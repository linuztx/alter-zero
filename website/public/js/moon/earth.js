// Home, made of a thousand letters. It turns by itself, and a visitor can give it
// a push. See docs/distribution/website.md *How it is drawn*.
import { FONT } from '../paints.js';
import { clamp, rnd, smooth } from '../pixels.js';

/** For every ten degrees of latitude, the stretches of longitude that are land. */
const LAND = {
  80: [[-120, -70], [-60, -20], [95, 105]],
  70: [[-165, -140], [-125, -72], [-55, -22], [20, 30], [45, 60], [66, 180]],
  60: [[-165, -95], [-78, -64], [-48, -43], [5, 12], [16, 165]],
  50: [[-127, -57], [-6, 1], [3, 140], [155, 158]],
  40: [[-124, -74], [-9, 0], [13, 18], [20, 46], [50, 125], [139, 142]],
  30: [[-115, -82], [-10, 34], [35, 48], [50, 121], [130, 132]],
  20: [[-105, -97], [-90, -87], [-78, -74], [-17, 38], [42, 58], [73, 87], [93, 109], [120, 122]],
  10: [[-85, -83], [-75, -61], [-15, 50], [76, 79], [99, 100], [104, 108], [122, 126]],
  0: [[-80, -50], [9, 43], [99, 104], [109, 118], [120, 123], [131, 139]],
  '-10': [[-78, -36], [13, 40], [119, 125], [138, 147]],
  '-20': [[-70, -40], [13, 35], [44, 49], [114, 148]],
  '-30': [[-71, -50], [17, 31], [115, 153]],
  '-40': [[-74, -62], [144, 148], [172, 177]],
  '-50': [[-75, -68]],
  '-70': [[-75, -60], [-10, 170]],
  '-80': [[-180, 180]],
  '-90': [[-180, 180]],
};

const [SEA, GREEN, SAND, ICE, CLOUD] = [0, 1, 2, 3, 4];
/** Each of those in full sun, as red, green and blue. */
const COLOURS = [[54, 140, 246], [116, 214, 112], [240, 200, 120], [240, 248, 255], [255, 255, 255]];
const [WAVES, GROUND, CLOUDS] = ['~-=:', '#%&$', '@8&%'];
/** By night there are cities, and otherwise next to nothing. */
const [CITY, HILL, DARK] = ['*', '+', '.'];
const [LIGHTS, GLOOM] = ['#ffcf5a', 'rgba(80,120,190,.42)'];

/** Every letter it is made of. */
export const LETTERS = [...WAVES, ...GROUND, ...CLOUDS, CITY, HILL, DARK];

/** The map has a place for every three degrees. */
const [AROUND, DOWN] = [120, 61];

let map;

/** The whole Earth laid flat: what is at every place, and where there are clouds. */
export function globe() {
  if (map) return map;
  const land = new Uint8Array(AROUND * DOWN);
  const cloud = new Uint8Array(AROUND * DOWN);
  for (let j = 0; j < DOWN; j += 1) {
    for (let i = 0; i < AROUND; i += 1) {
      const [lon, lat] = [i * 3 - 180, j * 3 - 90];
      // The table is made of straight lines, and no coast is
      const a = lon + (smooth(lon / 7 + 40, lat / 7 + 40, 3) - 0.5) * 9;
      const b = lat + (smooth(lon / 9 + 80, lat / 9 + 40, 9) - 0.5) * 9;
      const stretches = LAND[clamp(Math.round(b / 10) * 10, -90, 90)] ?? [];
      if (stretches.some(([from, to]) => a >= from && a <= to)) {
        const desert = Math.abs(lat) < 31 && Math.abs(lat) > 13 && lon > -20 && lon < 60;
        land[j * AROUND + i] = Math.abs(lat) > 72 ? ICE : desert ? SAND : GREEN;
      }
      // Towards the date line they thin out, so that both ends of the map meet
      const inland = Math.min(1, (180 - Math.abs(lon)) / 24);
      const puffs = smooth(lon / 16 + 40, lat / 7 + 40, 21) * 0.62 + smooth(lon / 6 + 90, lat / 4 + 90, 33) * 0.38;
      cloud[j * AROUND + i] = (puffs - 0.5) * inland + 0.5 > 0.67 ? 1 : 0;
    }
  }
  map = { land, cloud };
  return map;
}

const SUN = [-0.62, -0.38, 0.69];
const LEAN = 0.22;
const SMALL = 120;
const balls = new Map();

/** Every letter's place on a ball of `R` pixels, and the colours it can have there. */
export function ball(R) {
  if (balls.has(R)) return balls.get(R);
  const small = R < SMALL;
  const [across, down] = small ? [7, 10] : [8.6, 12.2];
  const cells = [];
  for (let y = -R + down * 0.4; y <= R; y += down) {
    for (let x = -R; x <= R; x += across) {
      const [u, v] = [x / R, y / R];
      const off = u * u + v * v;
      if (off > 0.985) continue;
      const z = Math.sqrt(1 - off);
      const up = -v * Math.cos(LEAN) + z * Math.sin(LEAN);
      const near = z * Math.cos(LEAN) + v * Math.sin(LEAN);
      const lat = (Math.asin(clamp(up, -1, 1)) * 180) / Math.PI;
      const light = clamp(u * SUN[0] + v * SUN[1] + z * SUN[2] + 0.12, 0, 1);
      // Towards its edge the air is thicker, and blue
      const air = off ** 5;
      const lit = (own, i) => Math.round(Math.min(255, own * (0.22 + light * 0.95) + air * [40, 90, 150][i] * light));
      cells.push({
        x, y,
        row: clamp(Math.round((lat + 90) / 3), 0, DOWN - 1),
        lon: (Math.atan2(u, near) * 180) / Math.PI,
        night: light < 0.06,
        inks: COLOURS.map((colour) => `rgb(${colour.map(lit)})`),
      });
    }
  }
  const made = { cells, font: `700 ${small ? 10.4 : 12.6}px ${FONT.code}` };
  balls.set(R, made);
  return made;
}

/** What is written in one place on the ball, when it has turned by `spin` degrees and its clouds have drifted for `t` ms. */
export function letterAt({ lon, row, night, inks }, spin, t) {
  const { land, cloud } = globe();
  const east = (((lon + spin + 180) % 360) + 360) % 360;
  const i = Math.floor(east / 3) % AROUND;
  const ground = land[row * AROUND + i];
  if (night) {
    if (ground && ground !== ICE && rnd(i, row + 7) > 0.62) return { letter: CITY, ink: LIGHTS };
    return { letter: ground ? HILL : DARK, ink: GLOOM };
  }
  const n = Math.floor(rnd(i, row) * 4);
  if (cloud[row * AROUND + (Math.floor(east / 3 + t / 4200) % AROUND)]) return { letter: CLOUDS[n], ink: inks[CLOUD] };
  return { letter: (ground === SEA ? WAVES : GROUND)[n], ink: inks[ground] };
}

/** The Earth, `R` pixels round its middle at `cx`, `cy`. */
export function earth(g, cx, cy, R, spin, t) {
  const { cells, font } = ball(R);
  g.font = font;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  g.fillStyle = '#071226';
  g.beginPath();
  g.arc(cx, cy, R, 0, 7);
  g.fill();
  let last;
  for (const cell of cells) {
    const { letter, ink } = letterAt(cell, spin, t);
    if (ink !== last) g.fillStyle = ink;
    last = ink;
    g.fillText(letter, cx + cell.x, cy + cell.y);
  }
  const rim = g.createLinearGradient(cx - R, cy - R, cx + R * 0.7, cy + R * 0.6);
  rim.addColorStop(0, 'rgba(150,215,255,.95)');
  rim.addColorStop(0.6, 'rgba(90,170,255,.4)');
  rim.addColorStop(1, 'rgba(60,120,255,0)');
  g.lineWidth = 3;
  g.strokeStyle = rim;
  g.beginPath();
  g.arc(cx, cy, R + 1, 0, 7);
  g.stroke();
}

/** How fast a push can make it turn, in degrees a ms, and how slow is as good as none. */
const [FASTEST, SLOWEST] = [0.5, 0.004];

/** Which side of it is up. */
export class Spin {
  constructor(at) {
    this.at = at;
    this.speed = 0;
    this.held = false;
    this.t = undefined;
  }

  get busy() { return this.held || this.speed !== 0; }
  get facing() { return ((Math.round(this.at) % 360) + 360) % 360; }

  /** Time goes on, to `t`: it turns by itself, and runs out of whatever push it was given. */
  turn(t) {
    const ms = Math.min(200, t - (this.t ?? t));
    this.t = t;
    if (this.held) return;
    this.at += this.speed * ms - ms / 160;
    this.speed *= 0.96 ** (ms / 16);
    if (Math.abs(this.speed) < SLOWEST) this.speed = 0;
  }

  hold() {
    this.held = true;
    this.speed = 0;
  }

  /** A hand moved it so many degrees to the right, in so many ms. */
  drag(degrees, ms) {
    this.at -= degrees;
    this.speed = clamp(-degrees / ms, -FASTEST, FASTEST);
  }

  letGo() {
    this.held = false;
  }
}

/** How often it is written again, in ms: while somebody turns it, and while nobody does. */
const [BUSY, IDLE] = [60, 170];

/** What the arrow keys do, in degrees. */
const KEYS = { ArrowLeft: 12, ArrowRight: -12, ArrowDown: 12, ArrowUp: -12 };

/** How much of a turn it is to drag it all the way across, in degrees. */
const ACROSS = 130;

/** The Earth over the page, which `slider` lets a visitor turn. */
export class Home {
  constructor(page, slider) {
    this.page = page;
    this.slider = slider;
    this.spin = new Spin(18);
    this.writtenAt = -Infinity;
    let last;
    slider.addEventListener('pointerdown', (event) => {
      this.spin.hold();
      last = { x: event.clientX, at: performance.now() };
      slider.setPointerCapture?.(event.pointerId);
    });
    slider.addEventListener('pointermove', (event) => {
      if (!this.spin.held) return;
      const now = performance.now();
      this.spin.drag(((event.clientX - last.x) * ACROSS) / slider.offsetWidth, Math.max(8, now - last.at));
      last = { x: event.clientX, at: now };
      this.turned();
    });
    for (const end of ['pointerup', 'pointercancel']) slider.addEventListener(end, () => this.spin.letGo());
    slider.addEventListener('keydown', (event) => {
      if (!KEYS[event.key]) return;
      event.preventDefault();
      this.spin.at += KEYS[event.key];
      this.turned();
    });
  }

  turned() {
    this.writtenAt = -Infinity;
    this.slider.setAttribute('aria-valuenow', this.spin.facing);
    this.page.stage.changed();
  }

  /** Writes it on a canvas of its own, the `n`th of the scene's, where the slider is. */
  draw(layers, n, { x, y, w }, t, still) {
    const { g, fresh, wipe } = layers.open(n, { x, y, w, h: w });
    if (!still) this.spin.turn(t);
    if (!fresh && !still && t - this.writtenAt < (this.spin.busy ? BUSY : IDLE)) return;
    this.writtenAt = t;
    if (!fresh) wipe();
    const R = Math.round(w / 2) - 5;
    earth(g, x + R + 5, y + R + 5, R, this.spin.at, t);
  }
}
