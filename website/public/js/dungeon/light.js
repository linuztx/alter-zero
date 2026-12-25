// Light. A room is painted as if by day, and its lamps decide how much of that
// can be seen. A lamp's light falls off in steps that are woven into each other,
// so its edge is made of dots like everything else.
// See docs/distribution/website.md *How it is drawn*.
import { Pix, grain } from '../pixels.js';

/** How much red, green and blue there is in each kind of light. */
export const HUE = {
  fire: [1.32, 0.94, 0.5],
  wisp: [0.72, 0.98, 1.18],
  lava: [1.5, 0.62, 0.2],
  dawn: [1.3, 1.02, 0.78],
};

/** What there is without a lamp. */
const NIGHT = [0.13, 0.16, 0.29];
/** However many lamps there are, nothing gets brighter than this many times its own colour. */
const CAP = [1.45, 1.3, 1.35];
/** Steps from full light to none. */
const STEPS = 8;
/** Light falls a little shorter up and down than it does to the sides. */
const SQUAT = 1.12;

/**
 * A lamp at `x`, `y`, in dots, whose light reaches `reach` dots. One that burns
 * has a `flame`, a number that sets it apart from the others so that they don't
 * flicker together.
 */
export const lamp = (x, y, reach, strength, hue = HUE.fire, flame = undefined) => ({ x, y, reach, strength, hue, flame });

export const flicker = (t, flame = 0) => 1 + Math.sin(t / 83 + flame) * 0.025 + Math.sin(t / 51 + flame * 2) * 0.02;

/** Calls `light(i, share)` for each dot of the sheet, by its number, that gets a share of the lamp's light. */
function spread({ w, h }, { x: lampX, y: lampY, reach, strength }, light) {
  if (!(reach > 0 && strength > 0)) return;
  const left = Math.max(0, Math.floor(lampX - reach));
  const right = Math.min(w - 1, Math.ceil(lampX + reach));
  const bottom = Math.min(h - 1, Math.ceil(lampY + reach));
  const most = reach * reach;
  for (let y = Math.max(0, Math.floor(lampY - reach)); y <= bottom; y += 1) {
    const down = ((y - lampY) * SQUAT) ** 2;
    for (let x = left; x <= right; x += 1) {
      const far = (x - lampX) ** 2 + down;
      if (far >= most) continue;
      const near = 1 - Math.sqrt(far) / reach;
      const steps = strength * near * Math.sqrt(near) * STEPS;
      const whole = steps | 0;
      const share = (steps - whole > grain(x, y) ? whole + 1 : whole) / STEPS;
      if (share) light(y * w + x, share);
    }
  }
}

let sums = new Float32Array(0);

/** Turns a sheet painted by day into what these lamps show of it. */
export function shine(sheet, lamps, dark = NIGHT) {
  const dots = sheet.d;
  if (sums.length < dots.length * 3) sums = new Float32Array(dots.length * 3);
  const sum = sums;
  for (let i = 0, j = 0; i < dots.length; i += 1) {
    sum[j++] = dark[0];
    sum[j++] = dark[1];
    sum[j++] = dark[2];
  }
  for (const one of lamps) {
    const [red, green, blue] = one.hue;
    spread(sheet, one, (i, share) => {
      sum[i * 3] += share * red;
      sum[i * 3 + 1] += share * green;
      sum[i * 3 + 2] += share * blue;
    });
  }
  for (let i = 0, j = 0; i < dots.length; i += 1, j += 3) {
    const dot = dots[i];
    if (!dot) continue;
    const red = Math.min(255, (dot & 255) * Math.min(CAP[0], sum[j]));
    const green = Math.min(255, ((dot >> 8) & 255) * Math.min(CAP[1], sum[j + 1]));
    const blue = Math.min(255, ((dot >> 16) & 255) * Math.min(CAP[2], sum[j + 2]));
    dots[i] = ((255 << 24) | (blue << 16) | (green << 8) | red) >>> 0;
  }
}

/**
 * Adds one lamp to a sheet that is lit already, touching nothing outside its
 * reach. `day` is the same sheet by day, from which it takes the colours.
 */
export function kindle(sheet, day, one) {
  const dots = sheet.d;
  const [red, green, blue] = one.hue;
  spread(sheet, one, (i, share) => {
    const own = day.d[i];
    const lit = dots[i];
    if (!own || !lit) return;
    const r = own & 255;
    const g = (own >> 8) & 255;
    const b = (own >> 16) & 255;
    dots[i] = ((255 << 24)
      | (Math.min(255, b * CAP[2], ((lit >> 16) & 255) + b * share * blue) << 16)
      | (Math.min(255, g * CAP[1], ((lit >> 8) & 255) + g * share * green) << 8)
      | Math.min(255, r * CAP[0], (lit & 255) + r * share * red)) >>> 0;
  });
}

/** How many looks of a room its flames go through, and for how many ms each stays. */
const LOOKS = 4;
const LOOK = 70;

/**
 * A room by the lamps that stay where they are. Lighting all of it is the most
 * work there is in a frame, so it is done once for each of a few looks of its
 * flames, and a frame begins as a copy of one of them. What moves is added to
 * that by `kindle`.
 */
export class Room {
  constructor(dark = NIGHT) {
    this.dark = dark;
    /** The room by day. */
    this.day = null;
    this.looks = [];
  }

  /**
   * Puts the room on `sheet` as it is at `t`. `paint` paints it by day, and is
   * asked again only when one of `things` changes, or the size.
   */
  show(sheet, t, things, paint, lamps) {
    const size = [sheet.w, sheet.h, ...things].join();
    if (size !== this.size) {
      this.size = size;
      this.day = new Pix(sheet.w, sheet.h);
      paint(this.day);
      this.looks = [];
    }
    const light = lamps.map(({ x, y, reach, strength, hue }) => [x, y, reach, strength, ...hue].map((v) => v.toFixed(2)).join()).join(';');
    if (light !== this.light) {
      this.light = light;
      this.looks = [];
    }
    const n = lamps.some(({ flame }) => flame !== undefined) ? Math.floor(t / LOOK) : 0;
    // Out of order, so that the eye doesn't catch it going round
    sheet.copy((this.looks[(n * 3 + (n >> 2)) % LOOKS] ||= this.look(n, lamps)));
  }

  look(n, lamps) {
    const sheet = new Pix(this.day.w, this.day.h);
    sheet.copy(this.day);
    shine(sheet, lamps.map((one) => (one.flame === undefined ? one : { ...one, reach: one.reach * flicker(n * LOOK, one.flame) })), this.dark);
    return sheet;
  }
}
