// The campfire, made of letters. Heat rises through a grid of them and cools on
// the way, which is how early machines drew a fire.
// See docs/distribution/website.md *How it is drawn*.
import { FONT, ramp } from '../paints.js';
import { clamp, pickInk, rnd } from '../pixels.js';

/** The grid, in letters, and what one of them takes in CSS pixels. */
const [ACROSS, UP] = [46, 38];
const [WIDE, HIGH] = [12, 15];
/** What has to be copied for a letter: some are higher than their place. */
const [BOX, TALL] = [12, 20];
/** How long a flicker lasts, in ms. */
const FLICKER = 55;
/** Steps to a fire that is seen for the first time, or only once. */
const SETTLED = 60;
/** Letters by how hot they are, from an ember to white, three to a heat. */
const LETTERS = [".':;+x*%#&@$@$", '.`,;=+oX%#@&$@', '.,:;<>*x#%$@&@'];
const HEATS = LETTERS[0].length;
const GLOW = ramp('RTtpoyYW');
const EMBER = 2600;

export class Blaze {
  constructor() {
    this.heat = new Float32Array(ACROSS * (UP + 1));
    this.embers = [];
  }

  /** One flicker of a fire `wide` CSS pixels to either side and `tall` high. */
  step(t, wide, tall) {
    const { heat } = this;
    if (tall < HIGH - 1) {
      heat.fill(0);
      return;
    }
    const beat = Math.floor(t / FLICKER);
    const source = wide / WIDE;
    const cool = 1 / Math.max(1.6, tall / HIGH);
    const off = (x) => Math.abs(x - ACROSS / 2 + 0.5);
    for (let x = 0; x < ACROSS; x += 1) {
      const out = off(x) / Math.max(0.6, source);
      heat[UP * ACROSS + x] = out < 1 ? 0.72 + 0.28 * rnd(x, beat) - out * out * 0.3 : 0;
    }
    for (let y = 0; y < UP; y += 1) {
      const below = (x) => heat[(y + 1) * ACROSS + clamp(x, 0, ACROSS - 1)];
      for (let x = 0; x < ACROSS; x += 1) {
        // Most of it comes from below, and some from the side the draught is on
        const r = rnd(x * 3 + y, beat + y * 7);
        let draught = 0;
        if (r < 0.3) draught = -1;
        if (r > 0.7) draught = 1;
        const rising = (below(x + draught) * 2 + below(x + (draught > 0 ? -1 : 1)) + heat[Math.min(UP, y + 2) * ACROSS + x]) / 4;
        const edge = off(x) / Math.max(1, source);
        heat[y * ACROSS + x] = Math.max(0, rising - cool * (0.3 + r * 0.9) * (0.5 + edge * edge * 1.5));
      }
    }
  }

  /** How many rows of letters it reaches. */
  get height() {
    const top = this.heat.findIndex((v) => v >= 0.05);
    return top < 0 ? 0 : UP + 1 - Math.floor(top / ACROSS);
  }

  /** Draws it standing at `x`, `y`, in CSS pixels. */
  draw(g, x, y, wide, tall, t, still) {
    if (still) for (let k = 0; k < SETTLED; k += 1) this.step(k * FLICKER, wide, tall);
    else this.step(t, wide, tall);
    const now = still ? 0 : t;
    const { sheet, scale } = typeset();
    for (let row = 0; row < UP; row += 1) {
      const up = UP - row;
      const sway = Math.sin(now / 310 + up * 0.24) * up * 0.62;
      for (let i = 0; i < ACROSS; i += 1) {
        const hot = this.heat[(row + 1) * ACROSS + i];
        if (hot < 0.05) continue;
        const from = Math.min(HEATS - 1, Math.floor(hot * 1.12 * HEATS));
        const which = Math.floor(rnd(i, row + Math.floor(now / 110)) * LETTERS.length);
        g.drawImage(
          sheet, BOX * from * scale, TALL * which * scale, BOX * scale, TALL * scale,
          x + (i - ACROSS / 2 + 0.5 + (row & 1) * 0.5) * WIDE - BOX / 2 + sway, y - (up - 1.4) * HIGH - TALL / 2, BOX, TALL,
        );
      }
    }
    if (!still) this.throwEmbers(g, x, y, wide, tall, t);
  }

  throwEmbers(g, x, y, wide, tall, t) {
    if (rnd(t, 1) < tall / 900) {
      this.embers.push({
        t, x: x + (rnd(t, 2) - 0.5) * wide * 1.4, y: y - tall * 0.5, speed: 0.05 + rnd(t, 3) * 0.09, swing: rnd(t, 4) * 6,
      });
    }
    this.embers = this.embers.filter((ember) => t - ember.t < EMBER);
    g.font = `700 18px ${FONT.code}`;
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    for (const ember of this.embers) {
      const age = t - ember.t;
      g.globalAlpha = 1 - age / EMBER;
      g.fillStyle = age < 700 ? '#ffcf3f' : '#ff8a3d';
      g.fillText(age < 1200 ? '*' : '.', ember.x + Math.sin(age / 260 + ember.swing) * 16, ember.y - age * ember.speed);
    }
    g.globalAlpha = 1;
    g.textAlign = 'left';
  }
}

let type;

/** Every letter in every heat, once: a fire needs a thousand of them a frame. */
function typeset() {
  const scale = Math.min(devicePixelRatio || 1, 2);
  if (type?.scale === scale) return type;
  const sheet = document.createElement('canvas');
  sheet.width = BOX * HEATS * scale;
  sheet.height = TALL * LETTERS.length * scale;
  const g = sheet.getContext('2d');
  g.scale(scale, scale);
  g.font = `700 17px ${FONT.code}`;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  for (let i = 0; i < HEATS; i += 1) {
    const c = pickInk(GLOW, (i / HEATS) * 7.6, 1, 1);
    g.fillStyle = `rgb(${c & 255}, ${(c >> 8) & 255}, ${(c >> 16) & 255})`;
    LETTERS.forEach((letters, v) => g.fillText(letters[i], BOX * (i + 0.5), TALL * (v + 0.5)));
  }
  type = { sheet, scale };
  return type;
}
