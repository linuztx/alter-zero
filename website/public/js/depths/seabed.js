// The bottom of the page: everybody the light found, and a plug with a label
// that says "Do not pull". See docs/distribution/website.md *The page*.
import { speech, swell, voice } from '../dressing.js';
import { CAST } from '../mascots.js';
import { kept, lay, say } from '../page.js';
import { FONT, HUE, INK, RAMP } from '../paints.js';
import { Pix, ease, ink, mixInk, pickInk, rnd } from '../pixels.js';

/** Milliseconds from a pull until the sea is all back, and the plug can be pulled again. */
const TIDE = 9000;
/** When somebody has something to say about it, and until when. */
const COMPLAINT = [3300, 6700];
const THANKS = [9300, 11600];

/** How far down the sand begins at `x`, in a picture `H` high. All three in dots. */
export const bed = (x, H) => Math.round(H * 0.74 + Math.sin(x * 0.021 + 1) * 3 + Math.sin(x * 0.06) * 1.4);

/** How much of the sea has gone `age` milliseconds after a pull. */
export function drained(age) {
  if (age < 6900) return ease((age - 900) / 2100);
  return ease((TIDE - age) / 2100);
}

/** What Crest has to say by then. */
export function remark(age) {
  if (age > COMPLAINT[0] && age < COMPLAINT[1]) return 'Put it back.';
  if (age > THANKS[0] && age < THANKS[1]) return 'Thank you.';
  return '';
}

export class Seabed {
  constructor(dive, footer) {
    this.dive = dive;
    this.canvas = footer.querySelector('.seabed');
    this.plug = footer.querySelector('.plug');
    this.heard = footer.querySelector('.heard');
    this.painted = kept();
    /** How long the fish have been swimming, and when that was last looked up. */
    this.swum = 0;
    this.last = undefined;
    this.plug.addEventListener('click', () => this.pull());
    dive.stage.play(this.canvas, 20, (t, still) => this.draw(t, still));
  }

  pull() {
    const { dive } = this;
    if (dive.stage.calm) {
      dive.dry = !dive.dry;
      this.announce(dive.dry);
      dive.stage.changed();
      return;
    }
    if (performance.now() - dive.pulled < TIDE) return;
    dive.pulled = performance.now();
    dive.later('complaint', COMPLAINT[0], () => this.announce(true));
    dive.later('thanks', THANKS[0], () => this.announce(false));
  }

  /** The same for somebody who can't see it. */
  announce(gone) {
    say(this.heard, gone ? 'The sea is gone. "Put it back."' : 'The sea is back. "Thank you."');
  }

  draw(t, still) {
    const { dive, canvas } = this;
    const { g, w, h, s, W, H, P } = dive.paper(canvas);
    const { wet, dry } = this.painted([W, H], () => paint(W, H));
    const age = dive.unplugged;
    const line = Math.round(drained(age) * H);
    const ashore = line > H * 0.7;
    P.d.set(dry.d.subarray(0, line * W));
    P.d.set(wet.d.subarray(line * W), line * W);
    if (line > 0) surf(P, line, t);
    this.drawPlug(P, s, age, ashore, t);
    crowd(P, s < 4 ? FEW : MANY, ashore, t, still);
    lay(g, P, s);

    const said = remark(age);
    if (said) this.speak(g, said, w, W, H, s);
    if (!still && !ashore) this.swum += Math.min(100, t - (this.last ?? t));
    this.last = t;
    fish(g, w, h, (x) => bed(x / s, H) * s, line * s, still ? 0 : this.swum, t, still);
  }

  /** Under its button, on the chain that hangs from that. */
  drawPlug(P, s, age, ashore, t) {
    const { plug } = this;
    const { steel } = RAMP;
    const x = Math.round((plug.offsetLeft + plug.offsetWidth / 2) / s);
    const sand = bed(x, P.h);
    const lift = age < 8800 ? Math.min(16, age / 26) : 0;
    P.rect(x - 12, sand, 25, 5, DEEP);
    P.rect(x - 10, sand + 1, 21, 3, steel[2]);
    P.rect(x - 7, sand + 1, 15, 3, lift ? DEEP : steel[4]);
    P.rect(x - 7, sand - 4 - lift, 15, 6, DEEP);
    P.rect(x - 6, sand - 3 - lift, 13, 4, INK.e);
    P.rect(x - 6, sand - 3 - lift, 13, 1, INK.E);
    P.rect(x - 1, sand - 6 - lift, 3, 3, steel[0]);
    for (let y = Math.round((plug.offsetTop + plug.offsetHeight) / s); y < sand - 6 - lift; y += 1) {
      if (y % 4 === 3) continue;
      const open = y % 4 === 1 ? 1 : 0;
      P.dot(x - open, y, steel[0]);
      P.dot(x + open, y, steel[1]);
    }
    if (!lift || ashore) return;
    for (let i = 0; i < 26; i += 1) {
      const k = (t / 700 + i / 26) % 1;
      const a = i * 2.4 + k * 9;
      P.dot(x + Math.cos(a) * (1 - k) * 22, sand - 4 + Math.sin(a) * (1 - k) * 9, FOAM);
    }
  }

  /** Crest, out of the bell that stands at the right. */
  speak(g, text, w, W, H, s) {
    const { narrow } = this.dive;
    const wide = voice(g, text, 27);
    const x = Math.round((w * (narrow ? 0.84 : 0.915) - (narrow ? 60 : 96) - wide) / 4) * 4;
    const y = (bed(W * 0.9, H) - 38) * s;
    speech(g, text, x, y, wide, 38);
    g.fillStyle = '#f3fff9';
    g.fillRect(x + wide, y + 14, 8, 8);
    g.fillRect(x + wide + 8, y + 18, 4, 4);
  }
}

const DEEP = ink('#02080f');
const FOAM = ink('#d8fff2');

/** What is left of the light down here. Where there is none, the page's own water shows. */
const GLOW = [0, ...['#04202b', '#0a4150', '#12606a'].map(ink)];
/** The sky, once there is no sea in front of it. */
const DUSK = ['#02080f', '#1a1030', '#4a1f4f', '#9c3a56', '#e8734f', '#ffb257', '#ffd98a'].map(ink);

const WET = {
  sand: ['#4d7f7c', '#315f65', '#1e454f', '#122f3a', '#0a1d28'].map(ink),
  zero: ['#ffd95a', '#c79a3c', '#7d6a3c', '#3f4a40', '#1b2f36'].map(ink),
  weed: ['#4f8f86', '#2c625f', '#1a4148'].map(ink),
};
const DRY = {
  sand: ['#ffe9b0', '#f3c878', '#cf9a5b', '#9a6a49', '#64443c'].map(ink),
  zero: ['#fff6c9', '#ffdd55', '#f2b233', '#b5712a', '#6e3f22'].map(ink),
  weed: ['#8fe39a', '#3f9a6a', '#23684f'].map(ink),
};

/** The same place twice, with the sea and without. */
function paint(W, H) {
  const wet = new Pix(W, H);
  const dry = new Pix(W, H);
  for (let y = 0; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) {
      const sand = bed(x, H);
      const light = Math.max(0, 1 - Math.hypot((x - W * 0.5) / (W * 0.55), (y - H * 0.74) / (H * 0.62)));
      if (y < sand) {
        wet.dot(x, y, pickInk(GLOW, light * light * 3.2, x, y));
        dry.dot(x, y, pickInk(DUSK, (y / sand) ** 1.25 * 5.6, x, y));
        continue;
      }
      const ripple = Math.sin((x + y * 2.4) * 0.2) > 0.8 ? 0.8 : 0;
      const shade = (y - sand) * 0.17 + (rnd(x >> 1, y >> 1) - 0.5) * 0.9 + ripple;
      wet.dot(x, y, pickInk(WET.sand, shade + (1 - light) * 1.4, x, y));
      dry.dot(x, y, pickInk(DRY.sand, shade, x, y));
    }
  }
  for (const [P, inks] of [[wet, WET], [dry, DRY]]) {
    lostZero(P, inks.zero);
    [[0.05, 9], [0.3, 7], [0.66, 8], [0.97, 10]].forEach(([across, size], i) => weed(P, across * W, size * 3, i, inks.weed));
  }
  return { wet, dry };
}

/** Another zero, a small one, that somebody must have dropped. */
function lostZero(P, inks) {
  const cx = P.w * 0.435;
  const cy = P.h * 0.72;
  for (let y = -26; y < 24; y += 1) {
    for (let x = -20; x < 20; x += 1) {
      const X = x * 0.9 + y * 0.42;
      const Y = y * 0.9 - x * 0.42;
      const outer = Math.hypot(X / 17, Y / 23);
      const inner = Math.hypot(X / 9.5, Y / 14.5);
      const row = Math.round(cy + y);
      // It has sunk in a little
      if (outer >= 1 || inner <= 1 || row >= bed(cx + x, P.h) + 3) continue;
      P.dot(cx + x, row, outer > 0.93 || inner < 1.1 ? DEEP : pickInk(inks, 1.4 + (X / 17 + Y / 23) * 1.5, x + 40, y + 40));
    }
  }
}

function weed(P, x, size, bunch, inks) {
  for (let i = 0; i < 4; i += 1) {
    const root = x + (i - 1.5) * 5;
    const long = size + rnd(bunch, i) * 14;
    for (let y = 0; y < long; y += 1) {
      P.rect(root + Math.sin(y * 0.22 + i * 2) * 2.2, bed(root, P.h) + 2 - y, y > long - 4 ? 1 : 3, 1, inks[(y + i) % 3]);
    }
  }
}

const EDGE_OF_IT = ink('#8fe6d6');

/** The surface on its way down past everybody, or back up. */
function surf(P, line, t) {
  for (let x = 0; x < P.w; x += 1) {
    const y = line + Math.round(swell(x, t));
    if (y >= bed(x, P.h)) continue;
    P.dot(x, y, INK.W);
    P.dot(x, y + 1, EDGE_OF_IT);
  }
}

/** Who stands where, across the picture. */
const MANY = [['twin', 0.285], ['skiter', 0.36], ['bloom', 0.525], ['sprout', 0.6], ['gem', 0.7]];
const FEW = [['twin', 0.12], ['skiter', 0.36], ['gem', 0.6]];
const ALARM = ['W', 'W', 'W', '.', 'W'];

function crowd(P, who, ashore, t, still) {
  who.forEach(([name, across], i) => {
    const x = Math.round(P.w * across);
    let hop = ashore ? Math.abs(Math.sin(t / 170 + i)) * 5 : Math.max(0, Math.sin(t / 640 + i * 1.3)) * 3;
    if (still) hop = 0;
    const y = Math.round(bed(x, P.h) - 11 - hop);
    const c = ink(HUE[name]);
    P.mascot(CAST[name], x - 9, y, 1, ashore ? c : mixInk(c, GLOW[1], 0.1));
    if (ashore) P.art(ALARM, INK, x, y - 9);
  });
}

/** They swim, until the water has gone past them. */
function fish(g, w, h, sand, line, swum, t, still) {
  g.font = `700 15px ${FONT.code}`;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  for (let i = 0; i < 12; i += 1) {
    const way = i % 2 ? 1 : -1;
    const x = (((rnd(i, 3) * w + swum * 0.03 * way * (0.6 + rnd(i, 4))) % w) + w) % w;
    const swims = h * (0.12 + rnd(i, 5) * 0.5);
    const floor = sand(x);
    const y = line > swims ? Math.min(floor - 6, swims + (line - swims) * 1.2) : swims;
    const flops = y > floor - 12;
    g.save();
    g.translate(x, y - (flops && !still ? Math.abs(Math.sin(t / 120 + i)) * 12 : 0));
    if (flops) g.rotate(Math.sin(t / 90 + i) * 0.7);
    g.fillStyle = flops ? '#5c1f3a' : i % 3 ? '#4fb0aa' : '#a8f0de';
    g.fillText(way > 0 ? '><>' : '<><', 0, 0);
    g.restore();
  }
  g.textAlign = 'left';
}
