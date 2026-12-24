// Stories told in a lit tent, with the app's own screen beside it. The monster on
// the canvas grows until the line that finds it out.
// See docs/distribution/website.md *The page*.
import { FONT, INK, SEAM, TINT, ramp } from '../paints.js';
import { BLINK, CAST, CREST, STARTLED } from '../mascots.js';
import { dial, kept, lay, say } from '../page.js';
import { Pix, clamp, ease, grain, lerp, mixInk, pickInk, rnd } from '../pixels.js';
import { fir, swell, tuft } from './nature.js';
import { lantern, raccoon } from './props.js';
import { GLOW, PUPPETS, SHADOWS, fillLoops } from './shadows.js';

/** What is said each time a twig snaps. */
const TWIGS = ['It is very quiet out here.', 'Only the raccoon. Is that our sandwich?', 'Him again.', 'You are not helping.'];
/** How long the snap hangs in the air, and when the raccoon goes by, in ms after it. */
const SNAP = 1500;
const PASSES = [900, 7600];
const LONG_AGO = 9e9;

export class Tent {
  constructor(camp, section) {
    this.camp = camp;
    this.canvas = section.querySelector('.stage canvas');
    this.tales = [...section.querySelectorAll('.tale')];
    this.note = section.querySelector('.note');
    this.scene = kept();
    this.twigs = 0;
    this.snapped = -LONG_AGO;
    this.press = dial(section, 'tale', (name) => this.tell(name, performance.now()));
    this.tell('one');
    section.querySelector('[data-twig]').addEventListener('click', () => this.snap());
    // As long as any of the section is on screen: on a phone the story is read when the tent has gone by
    camp.stage.play(this.canvas, 22, (t, still) => this.draw(t, still), section);
  }

  /** Starts a story, or lines one up for when its tent is first seen. */
  tell(name, now) {
    this.name = name;
    this.began = now;
    this.snapped = -LONG_AGO;
    this.press(name);
    for (const tale of this.tales) tale.dataset.on = tale.dataset.tale === name;
    this.lines = [...this.tales.find((tale) => tale.dataset.tale === name).querySelectorAll('[data-at]')];
    this.reveal(this.camp.stage.calm ? LONG_AGO : 0);
    this.camp.stage.changed();
  }

  /** Shows as much of the story as has been told in `age` ms. */
  reveal(age) {
    for (const line of this.lines) {
      const said = String(age >= Number(line.dataset.at));
      if (line.dataset.said !== said) line.dataset.said = said;
    }
  }

  snap() {
    this.twigs += 1;
    this.snapped = performance.now();
    say(this.note, TWIGS[Math.min(this.twigs, TWIGS.length - 1)]);
  }

  /** When the agent says what it really was, which is what makes it small. */
  get foundAt() {
    return Number(this.lines.find((line) => line.matches('.said')).dataset.at);
  }

  draw(t, still) {
    const box = this.canvas.getBoundingClientRect();
    if (box.top < innerHeight - box.height / 2) this.began ??= t;
    const age = still ? LONG_AGO : Math.max(0, t - (this.began ?? t));
    const snap = still ? LONG_AGO : Math.max(0, t - this.snapped);
    this.reveal(age);
    if (box.bottom < 0 && !still) return;

    const { g, w, h, s, W, H, P } = this.camp.paper(this.canvas);
    const small = W < 130;
    const base = H - 24;
    const half = Math.round(Math.min(W * 0.43, 74));
    const high = Math.round(Math.min(H - 42, 92));
    const place = { W, H, base, half, high, small, middle: Math.round(W * 0.5), top: base - high, ridge: Math.round(half * 0.76) };
    place.lamp = place.middle - (small ? 2 : 4);
    const empty = this.scene([W, H], () => pitch(place));
    P.copy(empty);

    const found = this.foundAt;
    const story = {
      t, still, snap, age,
      /** How sure of itself the monster is, and how far it has been found out, both from 0 to 1. */
      grown: ease(age / (found * 0.8)),
      gone: ease((age - found) / 520),
      cheering: age >= found + 520 && age - found < 1500,
      /** The snap makes it jump back up for a moment. */
      fright: snap < 2400 ? clamp(1 - (snap - SNAP) / 900, 0, 1) : 0,
    };
    this.shadow(P, empty, place, story);
    this.teller(P, place, story);
    audience(P, place, story);
    if (snap > PASSES[0] && snap < PASSES[1]) {
      const k = (snap - PASSES[0]) / (PASSES[1] - PASSES[0]);
      const step = Math.floor(t / 170) % 2;
      raccoon(P, Math.round(W + 6 - k * (W + 40)), H - 31 + step, { food: true, flipped: true });
    }
    g.clearRect(0, 0, w, h);
    lay(g, P, s);
    if (snap < SNAP) sound(g, w / 2, (place.top + 4) * s, snap, small);
    fireflies(g, w, h, t, still, (x, y) => Math.abs(x / s - place.middle) < half + 4 && y / s > place.top - 4);
  }

  /** What the lantern throws on the canvas: the monster, or in the end just the thing on its stick. */
  shadow(P, empty, { middle, half, high, base, top, ridge, lamp, small }, { t, still, grown, gone, fright }) {
    const inside = (x, y) => {
      const down = (y - top) / high;
      return down > 0.02 && y < base && Math.abs(x - middle) < lerp(ridge, half, down) - 2;
    };
    const wobble = still ? 0 : Math.sin(t / 420) * 1.6 + Math.sin(t / 38) * 2.4 * fright;
    const x0 = lamp + (small ? 0 : -4) + wobble;
    if (gone === 1 && !fright) {
      PUPPETS[this.name].forEach((row, j) => [...row].forEach((letter, i) => {
        if (letter === '.') return;
        for (const [a, b] of [[0, 0], [1, 0], [0, 1], [1, 1]]) {
          const x = Math.round(x0 - 10 + i * 1.7 + a);
          const y = Math.round(base - 30 + j * 1.7 + b);
          if (inside(x, y)) P.dot(x, y, mixInk(empty.at(x, y), INK.M, 0.7));
        }
      }));
      return;
    }
    const size = (Math.max(lerp(0.16 + grown * 0.6, 0.16, gone), fright * 0.8) * high) / 88;
    const lift = still ? 0 : Math.sin(t / 300) * 0.02;
    const at = (by) => ([x, y]) => [x0 + x * size * by * 0.98, base + 1 - y * size * (by + lift) * 0.98];
    const dim = (k) => (x, y) => (inside(x, y) ? mixInk(P.at(x, y) || INK.R, INK.M, k) : P.at(x, y));
    const [outline, ...holes] = SHADOWS[this.name];
    const eyes = holes.map((hole) => hole.map(at(1)));
    fillLoops(P, [outline.map(at(1.06)), ...eyes], dim(0.28));
    fillLoops(P, [outline.map(at(1)), ...eyes], dim(0.74));
  }

  /** Crest, with the thing on a stick beside the lantern. */
  teller(P, { W, middle, half, base, lamp }, { t, still, snap, gone, cheering }) {
    const x = Math.min(W - 40, middle + Math.round(half * 0.42));
    const y = base - 12;
    let up = cheering ? Math.round(Math.abs(Math.sin(t / 130)) * 4) : 0;
    if (snap < 700) up = Math.round(Math.abs(Math.sin(snap / 110)) * 9);
    const handX = lamp - 7;
    const handY = base - 9 + Math.round(still ? 0 : Math.sin(t / 260) * (gone > 0.9 ? 1.4 : 0.6));
    P.disc(lamp - 1, base + 11, 15, (a, b) => ((1 - Math.hypot(a - lamp + 1, b - base - 11) / 15) * 0.9 > grain(a, b) ? INK.Y : P.at(a, b)));
    P.line(handX + 11, handY + 11, x + 3, y + 10 - up, INK.K);
    P.line(handX + 11, handY + 10, x + 3, y + 9 - up, INK.L);
    P.art(PUPPETS[this.name], INK, handX, handY);
    lantern(P, lamp - 5, base + 8, true, t);
    let art = still || Math.floor(t / 330) % 11 ? CREST.left : CREST.shut;
    if (cheering) art = CREST.arms;
    if (snap < SNAP) art = CREST.wide;
    P.mascot(art, x, y - up, 2, TINT.crest, SEAM);
  }
}

/** Those who asked for it. */
function audience(P, { middle, half, base, small }, { t, still, snap, grown, gone, cheering }) {
  const seats = small ? [['sprout', 3, 0]] : [['sprout', middle - half - 9, 0], ['bloom', middle - half + 12, 3], ['twin', middle - half + 33, 1]];
  seats.forEach(([who, x, y], i) => {
    let fear = gone > 0 || still ? 0 : grown;
    if (snap < 1700) fear = 1;
    let hop = cheering ? Math.round(Math.abs(Math.sin(t / 120 + i)) * 4) : 0;
    if (snap < 760) hop = Math.round(Math.abs(Math.sin((snap - i * 60) / 120)) * (11 - i * 2));
    const shiver = fear > 0.7 && Math.floor(t / 60 + i) % 2 ? 1 : 0;
    let art = fear > 0.6 ? STARTLED[who] : CAST[who];
    if (!still && Math.floor(t / 340 + i * 4) % 12 === 0) art = BLINK[who];
    // Bloom can't look
    if (who === 'bloom' && snap > 240 && snap < 1700) art = BLINK[who];
    P.mascot(art, x + shiver, base + 6 + y - hop, 1, TINT[who], SEAM);
  });
}

function sound(g, x, y, age, small) {
  g.font = `700 ${small ? 34 : 54}px ${FONT.code}`;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  [...'*snap*'].forEach((letter, i) => {
    const since = age - i * 34;
    if (since < 0) return;
    const X = x + (i - 2.5) * (small ? 24 : 38);
    const Y = y - 40 * ease(since / 160) + Math.sin(age / 40 + i * 2) * 3;
    g.globalAlpha = clamp((SNAP - age) / 400, 0, 1);
    g.fillStyle = '#0b1a22';
    for (const [a, b] of [[-3, 0], [3, 0], [0, -3], [0, 3]]) g.fillText(letter, X + a, Y + b);
    g.fillStyle = '#ffeb9c';
    g.fillText(letter, X, Y);
  });
  g.globalAlpha = 1;
  g.textAlign = 'left';
}

/** Lights in the dark round the tent, never in front of it. */
function fireflies(g, w, h, t, still, behind) {
  g.font = `700 20px ${FONT.code}`;
  g.fillStyle = '#ffeb9c';
  for (let i = 0; i < 9; i += 1) {
    const a = still ? i : t / 1900 + i * 7;
    const x = (rnd(i, 1) * 0.96 + 0.02) * w + Math.sin(a) * 26;
    const y = (0.08 + rnd(i, 2) * 0.5) * h + Math.cos(a * 1.3) * 18;
    const lit = still ? i % 2 : Math.sin(a * 2.2 + i);
    if (lit <= 0.1 || behind(x, y)) continue;
    g.globalAlpha = Math.min(1, lit * 1.3);
    g.fillText(lit > 0.75 ? '*' : '.', x, y);
  }
  g.globalAlpha = 1;
}

const WOODS = ramp('iijJJqq');
const MOUND = ramp('GghijJq');
const SEAMS = ramp('zpPrR');

/** The tent and the clearing it stands in, with nobody there. */
function pitch({ W, H, base, half, high, middle, top, ridge, lamp }) {
  const P = new Pix(W, H);
  for (let y = 0; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) {
      const off = Math.hypot((x - middle) / (half * 1.25), (y - (top + base) / 2) / (high * 0.95));
      if (off < 1.12 && (1.12 - off) * 0.5 > grain(x, y)) P.dot(x, y, off < 0.9 ? INK.j : INK.J);
    }
  }
  for (let i = 0, x = 2; x < W; i += 1) {
    const near = 1.5 - Math.abs(x / W - 0.5) * 1.7;
    fir(P, Math.round(x), base + 3, Math.round((34 + rnd(i, 3) * 34) * clamp(near, 0.3, 1)), WOODS, i + 9);
    x += 6 + rnd(i, 5) * 8;
  }
  // A low mound that sinks away at both ends
  const ground = (x) => base - 2 + Math.round(Math.abs((x - W / 2) / (W / 2)) ** 3 * 25 + swell(x, 0.07, 0.8, 4));
  for (let x = 0; x < W; x += 1) {
    for (let y = ground(x); y < H; y += 1) {
      const lit = 1 - clamp(Math.hypot((x - lamp) / (half * 1.05), (y - base - 6) / 26), 0, 1);
      const v = 5.6 - lit * 5.2 + (y - ground(x)) * 0.05 + (rnd(x >> 1, y) - 0.5) * 0.9;
      P.dot(x, y, y === ground(x) && lit > 0.25 ? INK.G : pickInk(MOUND, v, x, y));
    }
  }
  for (let i = 0; i < W / 5; i += 1) {
    const x = rnd(i, 21) * W;
    tuft(P, x, ground(Math.floor(x)) + 2 + rnd(i, 22) * 18, Math.abs(x - lamp) < half * 0.8 ? INK.g : INK.j, i % 3 === 0);
  }
  for (let x = 0; x < W; x += 1) {
    for (let y = H - 9; y < H; y += 1) if ((y - H + 9.5) / 9 > grain(x, y)) P.dot(x, y, 0);
  }
  for (const side of [-1, 1]) {
    P.line(middle + side * ridge, top + 1, middle + side * (half + 11), base + 6, INK.v);
    P.rect(middle + side * (half + 11) - 1, base + 3, 2, 6, INK.K);
  }
  for (let y = top; y <= base; y += 1) {
    const down = (y - top) / high;
    const wide = lerp(ridge, half, down);
    for (let x = middle - half - 1; x <= middle + half + 1; x += 1) {
      const out = Math.abs(x - middle) / (wide - Math.sin(down * Math.PI) * 1.5);
      if (out > 1) continue;
      const across = (x - middle) / wide;
      const seam = [-0.62, 0, 0.62].some((at) => Math.abs(across - at) * half < 0.55);
      const off = Math.hypot((x - lamp) / (half * 0.95), (y - base + 16) / (high * 0.95));
      const sag = Math.sin((across + 1) * 7.6) * 0.25;
      let c = pickInk(GLOW, 0.5 + off * 5.4 + sag + (y - top < 5 ? 1.2 : 0), x, y);
      if (seam) c = pickInk(SEAMS, off * 3.2, x, y);
      if (y - top < 2) c = INK.R;
      if (out > 0.975 || y === base) c = INK.K;
      P.dot(x, y, c);
    }
  }
  P.rect(middle - ridge - 3, top - 1, ridge * 2 + 7, 2, INK.K);
  for (const side of [-1, 1]) {
    P.rect(middle + side * ridge - 1, top - 6, 3, 6, INK.K);
    P.rect(middle + side * ridge, top - 5, 1, 5, INK.L);
  }
  return P;
}
