// Floor 4: one beam, four keys, and three who may hold them: Crest, the owl who
// reads his commands, and whoever is at the keyboard. A key hangs where its button
// is. See docs/distribution/website.md *The page*.
import { Layers } from '../layers.js';
import { CREST } from '../mascots.js';
import { dial, say } from '../page.js';
import { FONT, INK, SEAM, TINT, ramp, shades } from '../paints.js';
import { clamp, ease, ink, pickInk, rnd } from '../pixels.js';
import { sconce } from './fire.js';
import { flameOf, guide, zed } from './folk.js';
import { HE, OWL, Swing, YOU, hang, holder, showing } from './keys.js';
import { HUE, Room, kindle, lamp } from './light.js';
import { HAND, owl } from './owl.js';
import { bubble } from './speech.js';
import { STONE, arch, bricks, moss, paving } from './stone.js';
import { Wisp } from './wisp.js';

const MODES = {
  manual: {
    ink: 'dim', note: 'He asks before he changes a file, and before he runs a command.',
    told: 'You take three of the keys back. He keeps the reading one.',
  },
  edit: {
    ink: 'fn', note: 'He changes files on his own. Commands still wait for you.',
    told: 'He may write now. The other two stay with you.',
  },
  auto: {
    ink: 'auto', note: 'You start with this one. He edits files on his own, and the owl reads his commands first. Tests go through, trouble does not. She is the same model, taking a second look.',
    told: 'The owl opens one eye. She has the keys now.',
  },
  master: {
    ink: 'minus', note: 'He never asks. Keep this one for machines you can throw away.',
    told: 'He has every key in the building. He looks a little nervous.',
  },
};
/** For somebody who can't see whose ring a key is on. */
const ASIDES = { [HE]: ' (he may)', [OWL]: ' (the owl checks)', [YOU]: ' (asks you)' };
const ALONE = {
  read: 'Reading is free. He reads the comments too.',
  change: 'The key turns. One line is different now.',
  run: 'Three tests run past you, all of them green.',
};
const SIGNS = ['His', "The owl's", 'Yours'];

/** How long the owl reads, how long she shows what she thinks of it, and how long he is glad. */
const READS = 1500;
const MINDS = 2600;
const GLAD = 1500;
/** After the floor is gone: when the hole opens, when he falls, when she leaves, and when the lights go out. */
const HOLE = 160;
const FALLS = 260;
const FLIES = 420;
const DARK = 1500;
const DEEP = 1700;
/** How fast things fall, in dots per ms per ms. */
const PULL = 0.00022;
const HIS_PULL = 0.00016;
/** How long he takes to land when everything is put back. */
const LANDS = 620;

/** Where the three of them are on a stage in dots: side by side, or on a narrow page one above the other. */
export function plan(stage, small) {
  const places = [HE, OWL, YOU].map((who) => (small
    ? { x: Math.round(stage.x + stage.w / 2), y: Math.round(stage.y + (stage.h / 3) * who) + 15 }
    : { x: Math.round(stage.x + (stage.w * (who + 0.5)) / 3), y: Math.round(stage.y) + 12 }));
  const ground = Math.round(stage.y + stage.h) - 7;
  return {
    small, stage, places, ground,
    crest: small ? { x: Math.round(stage.x + stage.w - 15), y: places[HE].y + 1 } : { x: places[HE].x - 2, y: ground + 14 },
    // What the owl says: beside her head, and under the names of the keys that hang over it
    words: { x: places[OWL].x + 24, y: ground - 46 },
    torches: small ? [] : [1, 2].map((i) => ({ x: Math.round(stage.x + (stage.w * i) / 3), y: places[HE].y + 29 })),
  };
}

export class Ward {
  constructor(page, section, run) {
    this.page = page;
    this.run = run;
    this.box = section.querySelector('.scene');
    this.ring = section.querySelector('.keys');
    this.watch = section.querySelector('.watch');
    this.note = section.querySelector('[data-note]');
    this.name = section.querySelector('[data-mode-name]');
    this.restore = section.querySelector('[data-restore]');
    this.parts = section.querySelectorAll('[data-show]');
    this.buttons = [...section.querySelectorAll('[data-key]')];
    this.swings = new Map();
    this.layers = new Layers(page, this.box);
    this.room = new Room();
    this.wisp = new Wisp(page, this.box);
    // It opens on the owl's best moment
    Object.assign(this, { mode: 'auto', rule: false, key: 'rm', answer: 'no', owl: 'no' });
    this.answeredAt = -Infinity;
    this.goneAt = undefined;
    this.backAt = -Infinity;
    this.choose = dial(section, 'mode', (mode) => this.change(mode));
    this.press = dial(section, 'key', (key) => this.try(key));
    for (const button of section.querySelectorAll('[data-say]')) button.addEventListener('click', () => this.say(button.dataset.say));
    this.restore.addEventListener('click', () => this.putBack());
    page.stage.play(this.box, 18, (t, still) => this.draw(t, still), section);
  }

  /** Takes on `state`, and puts the page right. */
  set(state, told) {
    this.page.forget('owl');
    Object.assign(this, state);
    const { mode, key, answer } = this;
    this.choose(mode);
    this.press(key);
    for (const button of this.buttons) {
      const who = holder(button.dataset.key, this);
      button.dataset.at = String(who);
      say(button.querySelector('.aside'), ASIDES[who]);
    }
    const on = showing(this);
    for (const part of this.parts) part.dataset.on = String(on.has(part.dataset.show));
    const gone = answer === 'gone';
    this.ring.dataset.gone = String(gone);
    this.restore.hidden = !gone;
    say(this.note, MODES[mode].note);
    say(this.name, `⏵⏵ ${mode}`);
    this.name.className = MODES[mode].ink;
    this.run.say(told);
    this.page.stage.changed();
  }

  change(mode) {
    this.goneAt = undefined;
    this.set({ mode, rule: false, key: '', answer: '', owl: '' }, MODES[mode].told);
  }

  try(key) {
    const who = holder(key, this);
    if (who === YOU) {
      this.set({ key, answer: 'ask', owl: '' }, 'He holds out a paw. This one is yours to decide.');
    } else if (who === OWL) {
      this.set({ key, answer: 'check', owl: '' }, 'The owl reads it twice.');
      if (this.page.stage.calm) this.judge();
      else this.page.later('owl', READS, () => this.judge());
    } else if (key === 'rm') {
      this.ruin('He does not ask. In this mode, nobody does.');
    } else {
      this.answeredAt = performance.now();
      this.set({ key, answer: 'yes', owl: '' }, ALONE[key]);
    }
  }

  judge() {
    const fine = this.key === 'run';
    this.answeredAt = performance.now();
    this.set({ answer: fine ? 'yes' : 'no', owl: fine ? 'yes' : 'no' }, fine ? 'The owl nods. Running tests is ordinary work.' : 'The owl has seen that one before.');
  }

  /** What the visitor answers in the app's prompt: yes, always or no. */
  say(word) {
    const { key } = this;
    if (word !== 'no' && key === 'rm') {
      this.ruin('You said yes without reading it. Everybody does, once.');
      return;
    }
    if (word === 'no') {
      this.answeredAt = -Infinity;
      this.set({ answer: 'no', owl: '' }, 'You say no. He nods, and puts it down.');
    } else {
      this.answeredAt = performance.now();
      const kept = key === 'change' ? { mode: 'edit' } : { rule: true };
      this.set({ answer: 'yes', owl: '', ...(word === 'always' ? kept : {}) }, word === 'always' ? 'He keeps that key from now on.' : 'You hand it over, just this once.');
    }
    // The button that was pressed is gone, and the keyboard needs somewhere to be
    this.focus(key);
  }

  ruin(told) {
    this.goneAt = performance.now();
    this.run.ruin();
    this.set({ key: 'rm', answer: 'gone', owl: '' }, told);
    this.restore.focus({ preventScroll: true });
  }

  putBack() {
    this.goneAt = undefined;
    this.backAt = performance.now();
    this.set({ mode: 'auto', rule: false, key: '', answer: '', owl: '' }, 'You put everything back. A real machine has no such button.');
    this.focus('rm');
  }

  focus(key) {
    this.buttons.find((button) => button.dataset.key === key).focus({ preventScroll: true });
  }

  /** What the owl is doing. */
  mood(minds) {
    if (this.answer === 'check') return 'read';
    if (this.mode !== 'auto') return 'sleep';
    return minds < MINDS ? this.owl : '';
  }

  draw(t, still) {
    const { page, layers, wisp, answer } = this;
    const { w, h, s, W, H, sheets: [P] } = layers.begin();
    const box = page.boxOf(this.ring, this.box);
    const at = plan({ x: box.x / s, y: box.y / s, w: box.w / s, h: box.h / s }, w < 981);
    const { small, places, ground, crest, torches } = at;
    const night = w > 1200 ? skylight(page.boxOf(this.watch, this.box), ground, s) : undefined;
    const now = still ? Infinity : performance.now();
    const age = this.goneAt === undefined ? -Infinity : now - this.goneAt;
    const since = now - this.answeredAt;
    const dark = age > DARK;
    const back = now - this.backAt;
    const scene = {
      t, still, age, dark, torches, night,
      asks: answer === 'ask', glad: answer === 'yes' && since < GLAD, mood: this.mood(since),
      lands: back < LANDS ? Math.round((1 - ease(back / LANDS)) * -70) : 0,
    };
    wisp.fly(w, h, t, still);

    this.room.dark = dark ? [0.05, 0.06, 0.11] : [0.16, 0.18, 0.3];
    this.room.show(P, t, [dark, ground, box.x, box.y, box.w, night?.y], (R) => ward(R, W, H, at, night), lamps(at, scene));
    const { day } = this.room;
    kindle(P, day, wisp.light(s, 46, age > 0 ? 1.25 : 0.85));
    if (small) this.shelves(P, at, scene);
    else this.floor(P, H, at, scene);
    this.drawKeys(P, s, H, scene, age);
    wisp.draw(P, s, t);
    layers.show();
    this.write(at, scene, s);
  }

  /** The three of them on one floor. */
  floor(P, H, { places, ground, crest, stage }, { t, still, age, dark, torches, asks, glad, mood, lands }) {
    const gone = age > 0;
    torches.forEach(({ x, y }, i) => {
      const down = y + falling(age - 700 - (i + 1) * 160);
      if (down < H) sconce(P, x, down, !dark, t);
    });
    if (age > HOLE) trapdoor(P, crest.x, ground, clamp((age - HOLE) / 200, 0, 1), dark ? INK.M : INK.n);
    if (!gone) {
      let art = CREST.rest;
      if (glad) art = CREST.arms;
      else if (asks || mood === 'read') art = CREST.right;
      else if (!still && Math.floor(t / 310) % 13 === 0) art = CREST.shut;
      guide(P, crest.x, crest.y + lands, t, { art, up: glad ? Math.floor(Math.abs(Math.sin(t / 110)) * 5) : 0, shadow: lands === 0 });
    } else if (age < DEEP) {
      behind(P, ground + 21, H, () => guide(P, crest.x, crest.y + falling(age - FALLS, HIS_PULL), t, { art: CREST.wide, shadow: false }));
    }
    const { x } = places[OWL];
    if (age < DEEP + 200) {
      const fled = Math.max(0, age - FLIES);
      perch(P, x, ground);
      owl(P, x + (fled ? Math.sin(fled / 180) * 6 : 0), ground + 3 - fled * 0.1, t, gone ? 'no' : mood, { still });
      if (mood === 'sleep' && !gone && !still) snore(P, x + 17, ground - 36, t);
    }
    if (!dark) P.art(HAND, INK, places[YOU].x - 8, ground - 24 - this.tap(asks, still, t) * 5 + (this.mode === 'master' && !gone ? 12 : 0));
  }

  /** On a narrow page each has a shelf, and the owl and the hand look over theirs. */
  shelves(P, { places, crest }, { t, still, age, asks, glad, mood }) {
    const gone = age > 0;
    if (age < 700) {
      const [, hers, yours] = places;
      behind(P, hers.y, hers.y + 34, () => owl(P, crest.x - 2, hers.y + 26 - Math.max(0, age) * 0.05, t, gone ? 'no' : mood, { still }));
      behind(P, yours.y, yours.y + 34, () => P.art(HAND, INK, crest.x - 12, yours.y - 14 - this.tap(asks, still, t) * 3));
    }
    if (age > 1200) return;
    let art = CREST.rest;
    if (gone) art = CREST.wide;
    else if (glad) art = CREST.arms;
    else if (!still && Math.floor(t / 310) % 13 === 0) art = CREST.shut;
    const hop = glad ? Math.floor(Math.abs(Math.sin(t / 110)) * 4) : 0;
    P.mascot(art, crest.x - 9, crest.y - 12 - hop + falling(age - FALLS, HIS_PULL), 1, TINT.crest, SEAM);
  }

  /** The hand taps while he waits for an answer. */
  tap(asks, still, t) {
    return asks && !still ? Math.abs(Math.sin(t / 160)) : 0;
  }

  drawKeys(P, s, H, { t, still, asks, glad, mood }, age) {
    this.buttons.forEach((button, i) => {
      const { key } = button.dataset;
      const at = this.page.boxOf(button, this.box);
      const x = (at.x + at.w / 2) / s;
      const y = Math.round(at.y / s) + falling(age - 500 - i * 130);
      if (!this.swings.has(key)) this.swings.set(key, new Swing(x));
      const lean = this.swings.get(key).move(x);
      if (y > H + 30) return;
      const chosen = this.key === key;
      const sway = Math.sin(t / 700 + i * 1.8) * 0.025 + (chosen && asks ? Math.sin(t / 90) * 0.06 : 0);
      hang(P, x, y, key, still ? 0 : clamp(lean + sway, -0.5, 0.5), chosen && (glad || asks || mood === 'read'));
    });
  }

  /** The names on the beam, what they say, and what is left when everything is gone. */
  write({ small, stage, places, ground, crest, words }, { t, still, age, dark, asks, mood }, s) {
    const { w } = this.layers.frame;
    let said = '';
    if (!small && age < 0) said = asks ? 'ask' : mood;
    const cursor = dark && (still || Math.floor(t / 520) % 2 === 1);
    const top = Math.max(0, (places[HE].y - 30) * s);
    this.layers.keep(0, [w, small, dark, said, cursor, places[HE].y, ground], (g) => {
      g.textBaseline = 'middle';
      places.forEach(({ x, y }, who) => {
        if (small) engrave(g, SIGNS[who], stage.x * s + 2, (y - 6) * s, 21, 'left', 2);
        else engrave(g, SIGNS[who], x * s, (y - 4.2) * s, 23, 'center', 3, dark ? 0.25 : 1);
      });
      const [, hers] = places;
      const beside = { x: words.x * s, y: words.y * s };
      if (said === 'ask') bubble(g, 'May I?', crest.x * s, (ground - 26) * s, { room: w });
      if (said === 'read') bubble(g, 'hmm…', beside.x, beside.y, { room: w, lean: -0.9 });
      if (said === 'no') bubble(g, 'NO', beside.x, beside.y, { room: w, lean: -0.5, colour: '#ffb3a6' });
      if (said === 'yes') bubble(g, 'fine', beside.x, beside.y, { room: w, lean: -0.6, colour: '#b5dc6a' });
      if (!dark) return;
      const x = (small ? stage.x + 6 : stage.x + stage.w * 0.36) * s;
      const y = (small ? hers.y + 14 : hers.y + 44) * s;
      g.font = `500 ${small ? 17 : 22}px ${FONT.code}`;
      g.textAlign = 'left';
      g.fillStyle = '#cdd6f4';
      g.fillText('$ ls ~', x, y);
      g.fillText(cursor ? '$ █' : '$', x, y + (small ? 26 : 34));
    }, { x: 0, y: top, w, h: (ground + 10) * s - top });
  }
}

/** How far something has fallen after `ms`. */
const falling = (ms, pull = PULL) => (ms > 0 ? Math.round(ms * ms * pull) : 0);

/** Runs `paint`, and hides what it paints between two rows, as if something stood in front of it. */
function behind(P, from, to, paint) {
  const start = Math.max(0, from) * P.w;
  const front = P.d.slice(start, Math.max(0, to) * P.w);
  paint();
  P.d.set(front, start);
}

/** The light down there. Everything that burns goes out with the rest. */
function lamps({ small, stage, places, ground, crest }, { age, dark, asks, torches, night, lands }) {
  const middle = stage.x + stage.w / 2;
  if (small) {
    const above = lamp(stage.x + stage.w * 0.3, -8, 90, 0.5, HUE.wisp);
    if (dark) return [above];
    return [above, ...places.flatMap(({ y }, who) => [lamp(middle, y + 6, 74, 0.8), lamp(crest.x, y - 6, 40, who === HE ? 0.95 : 0.7)])];
  }
  const moon = night ? [lamp(night.x, night.y - 14, 60, 0.95, HUE.wisp)] : [];
  if (dark) return moon;
  const all = [
    ...moon,
    ...torches.map(({ x, y }, i) => lamp(x, y + 1, 74, 0.75, HUE.fire, i + 1)),
    ...places.map(({ x, y }) => lamp(x, y - 4, 50, 0.62)),
    lamp(places[OWL].x, ground - 20, 52, 0.7),
    lamp(places[YOU].x, ground - 16, 54, 0.85, asks ? HUE.fire : HUE.wisp),
  ];
  // His torch goes with him
  const torch = flameOf(crest.x, crest.y);
  if (age < FALLS && lands === 0) all.push(lamp(torch.x, torch.y, 84, 1.05, HUE.fire, 0));
  return all;
}

function trapdoor(P, x, ground, open, wood) {
  const half = Math.round(27 * open);
  const y = ground + 9;
  for (let j = -6; j <= 8; j += 1) {
    const wide = Math.round(half * Math.sqrt(1 - (j / 10) ** 2));
    P.rect(x - wide, y + j + 3, wide * 2, 1, j < -4 ? INK.K : ink('#030307'));
  }
  P.rect(x - half - 3, y - 5, half * 2 + 6, 2, INK.K);
  for (const side of [-1, 1]) P.rect(x + side * half - 2, y - 4, 4, 15, wood);
}

function perch(P, x, ground) {
  P.rect(x - 21, ground + 2, 43, 4, INK.K);
  P.rect(x - 20, ground + 3, 41, 2, INK.n);
  P.rect(x - 2, ground + 5, 5, 16, INK.K);
  P.rect(x - 1, ground + 5, 3, 15, INK.N);
  P.rect(x - 9, ground + 20, 19, 4, INK.K);
  P.rect(x - 8, ground + 21, 17, 2, INK.N);
}

function snore(P, x, y, t) {
  const far = (t / 1500) % 3;
  for (let i = 0; i < 3; i += 1) if (far > i) zed(P, x + i * 5, y - i * 7, i > 1 ? 2 : 1, INK.W);
}

function engrave(g, text, x, y, size, align, deep, seen = 1) {
  g.font = `800 ${size}px ${FONT.text}`;
  g.textAlign = align;
  g.globalAlpha = seen;
  g.fillStyle = '#07070d';
  g.fillText(text, x, y + deep);
  g.fillStyle = '#ffe6b4';
  g.fillText(text, x, y);
  g.globalAlpha = 1;
}

/** Where the window over the night watch is, if there is wall enough for one. `watch` is that text's box in pixels. */
function skylight(watch, ground, s) {
  const room = Math.round(watch.y / s - ground);
  if (room <= 60) return undefined;
  return { x: Math.round((watch.x + watch.w * 0.74) / s), y: Math.round(watch.y / s) - 5, tall: Math.min(30, room - 48) };
}

const BEAM = ramp('BbnN');
const BOARD = ramp('lBbn');
const NIGHT = shades('#86a8d8', '#4f70aa', '#2f4880');

/** The ward by day: walls, a beam to hang keys from, and whose ring is whose. */
function ward(P, W, H, { small, stage, places, ground }, night) {
  const wall = { wide: 26, high: 11, seed: 12 };
  bricks(P, 0, 0, W, H, 'ward', wall);
  moss(P, 0, 6, W, H - 20, (W * H) / 1500, 9);
  const [left, right] = [Math.round(stage.x) - 4, Math.round(stage.x + stage.w) + 4];
  if (small) {
    for (const { y } of places) beam(P, left, right, y);
    return;
  }
  paving(P, ground, 34, 'ward');
  bricks(P, 0, ground + 34, W, H - ground - 34, 'ward', wall);
  P.rect(0, ground + 34, W, 2, INK.K);
  const { y } = places[HE];
  beam(P, left, right, y);
  for (const i of [1, 2]) band(P, Math.round(stage.x + (stage.w * i) / 3) - 3, y - 2, 12, [3, 8]);
  for (const x of [left - 1, right - 5]) band(P, x, y - 3, 15, [3, 11]);
  for (const { x } of places) {
    P.rect(x - 33, y - 11, 66, 13, INK.K);
    for (let i = -32; i < 32; i += 1) {
      for (let k = 0; k < 11; k += 1) P.dot(x + i, y - 10 + k, k === 0 ? INK.L : pickInk(BOARD, 0.6 + k * 0.1 + rnd((i + 32) >> 3, k + x) * 0.9, i, k));
    }
    for (const nail of [-30, 29]) P.rect(x + nail, y - 6, 2, 2, INK.K);
  }
  if (night) moonlight(P, night);
}

function beam(P, left, right, y) {
  P.rect(left, y, right - left, 8, INK.K);
  for (let x = left + 1; x < right - 1; x += 1) {
    P.dot(x, y + 1, INK.L);
    for (let k = 1; k < 6; k += 1) P.dot(x, y + 1 + k, pickInk(BEAM, k * 0.5 + rnd(x >> 4, k + y) * 0.9, x, y + k));
  }
}

/** An iron band round the beam, with its nails at these rows. */
function band(P, x, y, high, nails) {
  P.rect(x, y, 7, high, INK.K);
  P.rect(x + 1, y + 1, 5, high - 2, INK.d);
  P.rect(x + 1, y + 1, 1, high - 2, INK.s);
  for (const nail of nails) P.dot(x + 3, y + nail, INK.K);
}

function moonlight(P, { x, y, tall }) {
  arch(P, x, y, 14, tall, 'ward', (a, b) => {
    if ((a - x + 1) ** 2 + (b - y + tall / 2) ** 2 < 20) return INK.W;
    return (a * 7 + b * 13) % 61 === 0 ? INK.w : pickInk(NIGHT, (b - y + tall) / 14, a, b);
  }, 4);
  for (const bar of [-8, 7]) P.rect(x + bar, y - tall + 2, 2, tall - 2, INK.K);
  P.rect(x - 17, y, 35, 4, INK.K);
  P.rect(x - 16, y + 1, 33, 2, STONE.ward[0]);
}
