// Sixteen stations: a dial and a key for each. He holds the aerial and nobody is
// to move, unless it is one from inside the house. Three of them down on the
// ground dance to it. See docs/distribution/website.md *The page*.
import { Layers, painting } from '../layers.js';
import { CAST, CREST, DOZE } from '../mascots.js';
import { dial, say } from '../page.js';
import { FONT } from '../paints.js';
import { Pix, clamp, lerp, rnd } from '../pixels.js';
import { dust, hills, shadow, skyline, space } from './ground.js';
import { Needle } from './needle.js';
import { aerial, receiver, wheel } from './receiver.js';
import { speech } from './speech.js';
import { STATIONS, sign } from './stations.js';
import { wear } from './suits.js';

const NOTES = {
  start: 'Somebody has to hold the antenna.',
  looks: 'He is looking for it.',
  near: 'This one comes from inside the house. He can let go of the antenna.',
  shaky: 'It comes and goes, this one. Read the small print before you tune in.',
  clear: 'There it is, clear as anything. Now nobody move.',
};
const NOBODY = { name: 'Static', pay: 'Nobody you know. That is the rest of the universe.' };
/** What he says when he has somebody. */
const SAYS = ['Nobody move.', 'Got it.', 'Shh.'];

/** Half as wide as the slider's thumb, in pixels: the first and the last station are that far from its ends. */
const THUMB = 8;
/** How far from a station the needle still hears it, and how near it is as good as there. */
const [REACH, THERE] = [0.34, 0.02];
/** How many keys further each key on the slider goes. */
const STEPS = { ArrowLeft: -1, ArrowDown: -1, PageDown: -1, ArrowRight: 1, ArrowUp: 1, PageUp: 1 };
const LAST = STATIONS.length - 1;

/** What the letters in the window are made of when it is nobody. */
const NOISE = '.:-=+*#%&$?/|~^x';
const EMBERS = ['rgba(255, 170, 80, .3)', 'rgba(255, 190, 100, .62)'];
const NOTHING = { x: 0, y: 0, w: 0, h: 0 };

/** The three on the ground, how far along they stand and how much nearer to us. */
const DANCERS = [['bloom', 0.2, 7], ['skiter', 0.52, 0], ['gem', 0.84, 7]];

export class Radio {
  constructor(page, section, mission) {
    [this.page, this.mission] = [page, mission];
    const find = (selector) => section.querySelector(selector);
    [this.set, this.window, this.slider] = [find('.set'), find('.window'), find('.dial input')];
    [this.note, this.who, this.pay, this.small] = [find('[data-note]'), find('.aloud'), find('[data-pay]'), find('.rds')];
    this.layers = new Layers(page, find('.scene.tuner'));
    this.needle = new Needle();
    this.station = 0;
    /** Whether anybody has touched it, and when it last came to a station. */
    this.touched = false;
    this.tunedAt = -Infinity;

    this.press = dial(section, 'station', (i) => this.tune(Number(i)));
    for (const button of section.querySelectorAll('[data-nudge]')) {
      button.addEventListener('click', () => this.tune((this.station + Number(button.dataset.nudge) + STATIONS.length) % STATIONS.length));
    }
    this.slider.addEventListener('input', () => this.hold());
    this.slider.addEventListener('change', () => this.tune(Math.round(this.slider.value)));
    this.slider.addEventListener('keydown', (event) => this.key(event));
    this.slider.value = 0;
    this.on(STATIONS[0], NOTES.start);

    const words = [...section.querySelectorAll('h2, .intro, .note')];
    painting(page, find('.ground canvas'), (W, H, s) => this.ground(new Pix(W, H), s, words, section), Math.ceil);
    page.stage.play(this.layers.box, 20, (t, still) => this.draw(t, still));
  }

  /** Sets the page to a station, or to nobody. */
  on({ name, pay }, note) {
    this.press(name === NOBODY.name ? '' : String(this.station));
    say(this.who, `${name}: `);
    say(this.pay, pay);
    say(this.note, note);
    this.slider.setAttribute('aria-valuetext', name);
    this.page.stage.changed();
  }

  /** Has the needle go to the `i`th station. */
  tune(i) {
    this.needle.held = false;
    this.touched = true;
    this.station = i;
    if (this.needle.at === i) this.tunedAt = performance.now();
    this.mission.tune();
    const { near, shaky } = STATIONS[i];
    this.on(STATIONS[i], NOTES[near ? 'near' : shaky ? 'shaky' : 'clear']);
  }

  /** The visitor's own hand is on the needle. */
  hold() {
    const at = Number(this.slider.value);
    const i = Math.round(at);
    const between = Math.abs(at - i) > 0.3;
    if (!between && (i !== this.station || this.between)) this.tune(i);
    this.needle.at = at;
    this.needle.held = true;
    this.touched = true;
    if (between && !this.between) this.on(NOBODY, NOTES.looks);
    this.between = between;
  }

  key(event) {
    let to = this.station + (STEPS[event.key] ?? NaN);
    if (event.key === 'Home') to = 0;
    if (event.key === 'End') to = LAST;
    if (Number.isNaN(to)) return;
    // A step of the slider itself is far too small
    event.preventDefault();
    this.tune(clamp(to, 0, LAST));
  }

  /** Where something is in the picture, in dots. */
  spot(element, s, from = this.layers.box) {
    const { x, y, w, h } = this.page.boxOf(element, from);
    return { x: x / s, y: y / s, w: w / s, h: h / s };
  }

  /** What it stands on, and all of it that doesn't move. */
  ground(P, s, words, section) {
    const { w: W, h: H } = P;
    const spot = (element) => this.spot(element, s, section);
    const [set, scale] = [spot(this.set), spot(this.slider)];
    const boxes = words.map(spot);
    const low = Math.max(...boxes.map(({ y, h }) => y + h));
    // Beside the words the horizon runs under them, with a hill on it, and otherwise behind the set
    const beside = set.x > W * 0.25;
    const top = Math.round(beside ? Math.max(low + 22, H * 0.74) : set.y + set.h * 0.55);
    space(P, 0, Math.min(H, top + 10), { seed: 88, flat: true, dense: 0.0046, clear: boxes.map(({ x, y, w, h }) => [x - 3, y - 2, w + 6, h + 4]) });
    const horizon = skyline(W, [[0, top + 1], [0.2, top - 2], [0.5, top + 2], [0.8, top - 1], [1, top + 2]], 1.1, 41);
    hills(P, horizon, skyline(W, [[0, 7], [0.1, 13], [0.22, 5], [0.42, 3], [0.6, 10], [0.86, 5], [0.95, 12], [1, 8]], 3, 43));
    dust(P, { top: horizon, seed: 57, craters: 60, high: 120, zoom: 150, eye: W * 0.4, tone: 1.5 });
    receiver(P, {
      set, window: spot(this.window), dial: scale, bank: spot(this.set.querySelector('.last')),
      r: s === 3 ? 7 : 9, ends: THUMB / s, shade: beside ? 34 : 14,
    });
    return P;
  }

  draw(t, still) {
    const { layers, needle, slider } = this;
    const { w, s, H, sheets: [P] } = layers.begin();
    const now = performance.now();
    if (!needle.held) {
      if (needle.run(this.station, t, still)) this.tunedAt = now;
      if (Number(slider.value) !== needle.at) slider.value = needle.at;
    }
    const i = clamp(Math.round(needle.at), 0, LAST);
    const off = Math.abs(needle.at - i);
    const [on, station] = [off < THERE, STATIONS[i]];
    const view = {
      P, t, still, w, s, H, i, on, station,
      small: s === 3,
      set: this.spot(this.set, s),
      /** How well it comes in, from nothing at 0 to 1. */
      clear: clamp((REACH - off) / 0.2, 0, 1),
      near: on && Boolean(station.near),
      shaky: on && Boolean(station.shaky),
      age: still ? Infinity : now - this.tunedAt,
    };
    this.lights(view);
    const [tip, mouth] = this.holds(view);
    this.dances(view);
    const { x, w: wide } = view.set;
    const { y, h } = this.spot(this.slider, s);
    wheel(P, Math.round(x + wide) - 1, Math.round(y) - 3, Math.round(h) + 6, needle.at, view.small ? 3 : 6);
    layers.show();
    this.sky(view, tip);
    const speaks = !still && this.touched && on && view.age > 380 && view.age < 2300;
    let says = SAYS[i % SAYS.length];
    if (view.near) says = 'Look, no hands.';
    else if (view.shaky) says = 'Hold on. No. Yes!';
    speech(layers, 2, speaks ? says : '', mouth, view.small ? 0.3 : 0.8);
  }

  /** The window: noise, until it is somebody. */
  lights({ t, still, w, i, on, station, small, clear, shaky, age }) {
    const { layers, page } = this;
    const window = page.boxOf(this.window, layers.box);
    const foot = page.boxOf(this.small, layers.box).y - window.y - 4;
    const [size, wide, high] = small ? [9.5, 7, 10.6] : [12.5, 9.6, 14.6];
    const cols = Math.floor((window.w - 16) / wide);
    const rows = Math.floor(window.h / high);
    const beat = Math.floor(t / 90);
    const settled = clamp(age / 520, 0, 1);
    let noise = Math.max(1 - clear, on ? (1 - settled) * 0.8 : 0.5, shaky ? 0.13 + Math.sin(t / 700) * 0.07 : 0.012);
    if (still) noise = 0.02;
    const look = [beat, Math.round(clear * 9), i, w, window.w, foot, on && settled < 1 ? Math.round(settled * 12) : 0];
    layers.keep(0, look, (g) => {
      g.textAlign = 'center';
      g.textBaseline = 'middle';
      g.font = `600 ${size}px ${FONT.code}`;
      for (const [k, ember] of EMBERS.entries()) {
        g.fillStyle = ember;
        for (let r = 0; r < rows && (r + 1) * high <= foot; r += 1) {
          for (let c = 0; c < cols; c += 1) {
            const z = rnd(c * 3 + beat * 7, r * 5 + beat * 3);
            if (z > noise * 0.8 || Math.floor(z * 97) % 2 !== k) continue;
            g.fillText(NOISE[Math.floor(z * 7919) % NOISE.length], window.x + 8 + (c + 0.5) * wide, window.y + 6 + (r + 0.5) * high);
          }
        }
      }
      if (clear <= 0.05) return;
      const { cells, wide: across } = sign(station.name, cols);
      // A long word on the smallest phone has smaller letters
      const cell = Math.min(wide, (window.w - 8) / across);
      const [cx, cy] = [window.x + window.w / 2, window.y + (foot + 5) / 2];
      const seen = clear * (on ? 0.55 + settled * 0.5 : 0.5);
      const fades = shaky && !still && Math.floor(t / 110) % 9 === 0;
      g.font = `700 ${(small ? 10 : 13.5) * (cell / wide)}px ${FONT.code}`;
      for (const { x, y, letter, when } of cells) {
        if (when > seen) continue;
        const [a, b] = [cx + x * cell, cy + y * high];
        g.fillStyle = fades ? '#5a2f10' : '#8a4a16';
        g.fillRect(a - cell / 2, b - high / 2, cell + 0.4, high + 0.4);
        g.fillStyle = '#ffdf9a';
        if (fades) g.fillStyle = '#d99a50';
        else if (when < 0.12 && Math.floor(t / 160 + when * 400) % 7 === 0) g.fillStyle = '#ffffff';
        g.fillText(letter, a, b + 0.5);
      }
    }, { x: window.x, y: window.y, w: window.w, h: foot + 10 });
  }

  /** Him with the aerial, for as long as it needs him. Returns where its tip is and where he says things, in pixels. */
  holds({ P, t, still, s, i, on, small, set, near, shaky, age }) {
    const u = small ? 1 : 2;
    const top = Math.round(set.y);
    const x = Math.round(set.x + set.w * (small ? 0.3 : 0.34));
    const looks = !on;
    let lean = (((i * 37) % 11) - 5) * 0.085 + (shaky && !still ? Math.sin(t / 60) * 0.05 : 0);
    if (near) lean = 1.32;
    else if (looks) lean = still ? 0 : Math.sin(t / 210) * 0.5 + Math.sin(t / 470) * 0.3;
    this.lean = still ? lean : lerp(this.lean ?? lean, lean, looks ? 0.5 : 0.32);
    const step = looks && !still ? Math.round(Math.sin(t / 260) * 3) * u : 0;

    let art = CREST.arms;
    if (near) {
      const nods = (age > 5200 || Math.floor(t / 300) % 14 === 0) && !still;
      art = nods ? CREST.asleep : CREST.right;
    } else if (looks) art = Math.floor(t / 330) % 2 ? CREST.left : CREST.right;
    wear(P, 'crest', art, x + step, top + 1, u);
    const foot = near ? Math.round(set.x + set.w * (small ? 0.5 : 0.47)) : x + 13 * u;
    const tip = aerial(P, foot, top, this.lean, small ? 27 : 36);
    return [tip.map((v) => v * s), [(x - (small ? 6 : 25)) * s, (top - (small ? 15 : 19)) * s]];
  }

  /** Beside a wide set there is ground for three of them. */
  dances({ P, t, still, H, on, small, set, age }) {
    if (set.x <= P.w * 0.25) return;
    const low = H - (small ? 3 : 9);
    const goes = on && !still && age > 300;
    DANCERS.forEach(([who, along, back], n) => {
      const a = t / 190 + n * 1.3;
      const x = 18 + (set.x - 30) * along + (goes ? Math.sin(a / 2) * 3 : 0);
      shadow(P, x + 3, low - back, 17, 1);
      wear(P, who, goes && Math.sin(a) > 0.9 ? DOZE[who] : CAST[who], x, low - back - (goes ? Math.abs(Math.sin(a)) * 5 : 0), 1);
    });
  }

  /** What the aerial catches: a name, letter by letter all the way out of the sky, or crackling. */
  sky(view, [gx, gy]) {
    const { t, still, w, s, i, on, station, small, clear, near, shaky, age, set } = view;
    const { layers } = this;
    const font = `600 ${small ? 12 : 15}px ${FONT.code}`;
    if (!near && clear > 0.3) {
      const own = station.name.replaceAll(' ', '');
      const [fx, fy] = [w + 14, gy + (small ? -12 + ((i * 7) % 20) : ((i * 37) % 60) - 14)];
      const edge = small ? 17 : 26;
      const top = Math.min(gy, fy) - edge;
      const g = layers.type(1, { x: gx + 2, y: top, w: w - gx, h: Math.max(gy, fy) + edge - top });
      g.font = font;
      g.textAlign = 'center';
      g.textBaseline = 'middle';
      const [long, gap] = [Math.hypot(fx - gx, fy - gy), small ? 13 : 17];
      const flow = still ? 0 : t / 30;
      for (let k = 0; k * gap < long - 14; k += 1) {
        const far = k * gap + gap - (flow % gap);
        const e = far / long;
        const n = Math.floor(flow / gap) + k;
        if (shaky && rnd(n, 3) < 0.35) continue;
        const bend = Math.sin(e * 3.14 * (1 + (i % 3))) * (small ? 7 : 15);
        g.globalAlpha = Math.min(1, e * 5) * clear * (still ? 1 : clamp(age / 400, 0.15, 1));
        g.fillStyle = n % own.length === 0 ? '#fff6e8' : '#ffb765';
        g.fillText(own[n % own.length], lerp(gx, fx, e), lerp(gy, fy, e) + bend);
      }
      g.globalAlpha = 1;
      return;
    }
    const [rx, ry] = !on && !still ? (small ? [72, 48] : [142, 90]) : [0, 0];
    const g = layers.type(1, rx ? { x: gx - rx, y: gy - ry, w: rx * 2, h: ry * 2 } : NOTHING);
    if (!rx) return;
    const beat = Math.floor(t / 90);
    g.font = font;
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    g.fillStyle = 'rgba(255, 183, 101, .75)';
    for (let k = 0; k < (small ? 8 : 16); k += 1) {
      const z = beat + k * 31;
      const [a, d] = [rnd(z, 1) * Math.PI * 2, 14 + rnd(z, 2) * (small ? 50 : 120)];
      const y = gy + Math.sin(a) * d * 0.6;
      if (y < set.y * s - 6) g.fillText('?.:x*~'[Math.floor(rnd(z, 3) * 6)], gx + Math.cos(a) * d, y);
    }
  }
}
