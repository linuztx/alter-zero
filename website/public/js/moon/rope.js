// How long is his rope: he floats to whatever he is sent for, or as far as his
// permission mode lets him, where he turns round and asks. Without a rope he can
// reach the hole. The app's own screen beside it shows what it would say.
// See docs/distribution/website.md *The page*.
import { Layers, painting } from '../layers.js';
import { CREST } from '../mascots.js';
import { dial, say } from '../page.js';
import { FONT, INK, NIGHT } from '../paints.js';
import { Pix, clamp, ease, grain, lerp, rnd } from '../pixels.js';
import { arm, coil, cord, hand } from './cord.js';
import { DRONE, ERRANDS, YOU, holder, showing } from './errands.js';
import { space } from './ground.js';
import { hole } from './hole.js';
import { caps } from './letters.js';
import { near } from './near.js';
import { speech } from './speech.js';
import { wear } from './suits.js';
import { beam, bird, drone, logbook, rig } from './tether.js';

/** What the page says about a length of rope, its colour in the app, how many loops of it stay in your hand, and what shows how far it goes. */
const ROPES = {
  manual: { name: 'dim', loops: 4, reach: INK.s, note: 'A short one. He asks before he changes a file, and before he runs a command.' },
  edit: { name: 'fn', loops: 3, reach: INK.u, note: 'Long enough to change files on his own. Commands still wait for you.' },
  auto: { name: 'auto', loops: 1, reach: INK.y, note: 'You start with this one. He changes files on his own, and a drone reads his commands first. Tests go through, trouble does not. It is the same model, taking a second look.' },
  master: { name: 'minus', note: 'No rope at all. He never asks. Keep this one for machines you can throw away.' },
};

const NOTES = {
  asks: 'That is where the rope ends. He turns round and asks.',
  reads: 'The drone flies over and reads the command.',
  passes: 'Running tests is ordinary work. The drone waves him through.',
  stops: 'The drone has seen that one before. He is not going near it.',
  read: 'Reading is free, however short the rope. He reads the comments too.',
  change: 'A bit of spanner work, and one line is different.',
  run: 'He may run Python for the rest of the session.',
  unchecked: 'Nobody checked, and this time it was only the tests.',
  no: 'You hold on to the rope. He shrugs and floats back.',
  yes: 'You let out some more rope, just this once.',
  edits: 'You let the rope out for good. That is edit mode.',
  runs: 'You let him run Python for the rest of the session.',
  alone: 'He did not ask. Without a rope, nobody does.',
  allowed: 'You said yes without reading it. Everybody does, once.',
  back: 'You put everything back. A real machine has no such button.',
};

/** What was in his home folder. */
const HOMELY = ['thesis_final_2.txt', 'photos/', '.ssh', 'todo.md', 'novel/', 'tax_2025.pdf', 'recipes/', 'proj/', '.zshrc', 'mum.jpg', 'passwords.txt', 'backup_of_backup/'];

/** How long the drone reads, how long he is at it, and how long the drone keeps its face, in ms. */
const [READS, WORKS, SHOWN] = [1900, 2600, 2300];
/** When whatever is left of the picture has gone into the hole, in ms after he pressed Enter. */
export const ENDED = 3700;

/** How far `now` is into something that begins at `from` and takes `long`. */
const part = (now, from, long) => clamp((now - from) / long, 0, 1);

/** Where everything is in a picture of `W` by `H` dots. It all hangs over the four buttons, whose boxes are `aims`. */
export function plan(W, H, aims) {
  const things = aims.map(({ x, w }) => Math.round(x + w / 2));
  const apart = things[1] - things[0];
  const small = W < 190 || apart < 60;
  const floor = Math.round(aims[0].y) - 5;
  let hx = Math.max(38, Math.round(things[0] - apart * 0.62));
  if (small) hx = W < 190 ? 15 : Math.max(18, Math.round(things[0] - apart * 0.8));
  const hy = small ? 25 : Math.round(floor * 0.5);
  const between = (i) => (things[i] + things[i + 1]) / 2 + (small ? 4 : 16);
  const last = things.at(-1);
  return {
    small, floor, things,
    /** Things near the visitor are twice as big. */
    u: small ? 1 : 2,
    /** Your end of the rope, and how far to the right the other one goes. */
    hand: [hx, hy],
    ends: { manual: between(0), edit: between(1), auto: between(2), master: 0 },
    home: small ? [hx + 32, hy + 4] : [hx + 44, Math.round(floor * 0.56)],
    hole: small ? [last, floor - 14, 8] : [last + 5, floor - 33, 17],
    /** Where he is while he is busy with the `i`th thing. */
    by: (i) => (small
      ? [clamp(things[i] - (i === 3 ? 6 : 0), 30, W - 16), floor - (i === 3 ? 38 : 32)]
      : [things[i] - [0, 24, 14, 62][i], floor - [31, 18, 35, 14][i]]),
  };
}

export class Rope {
  constructor(page, section, mission) {
    [this.page, this.mission] = [page, mission];
    const find = (selector) => section.querySelector(selector);
    [this.reach, this.screen, this.restore] = [find('.reach'), find('.screen'), find('[data-restore]')];
    [this.note, this.name] = [find('[data-note]'), find('[data-mode-name]')];
    this.parts = [...section.querySelectorAll('[data-show]')];
    this.aims = [...section.querySelectorAll('[data-errand]')];
    this.layers = new Layers(page, find('.reach .scene'));
    this.forgetHim();

    this.choose = dial(section, 'mode', (mode) => this.change(mode));
    this.press = dial(section, 'errand', (errand) => this.send(errand));
    for (const button of section.querySelectorAll('[data-say]')) button.addEventListener('click', () => this.answered(button.dataset.say));
    this.restore.addEventListener('click', () => this.putBack());

    const words = [...section.querySelectorAll('h2, .intro, .tabs, .note, .screen')];
    painting(page, find('.ground canvas'), (W, H, s) => {
      const P = new Pix(W, H);
      const clear = words.map((element) => page.boxOf(element, section)).map(({ x, y, w, h }) => [x / s - 3, y / s - 2, w / s + 6, h / s + 4]);
      space(P, 0, H, { seed: 61, flat: true, dense: 0.0046, clear });
      return P;
    }, Math.ceil);
    this.set({ mode: 'auto', rule: false, errand: 'read', answer: 'yes', by: '', mended: false, passed: false }, ROPES.auto.note);
    page.stage.play(this.screen, 0, () => this.fit());
    page.stage.play(this.layers.box, 20, (t, still) => this.draw(t, still));
  }

  /** Has him begin where he stands when nothing is asked of him. */
  forgetHim() {
    [this.him, this.probe, this.long] = [undefined, undefined, undefined];
    [this.toldAt, this.askedAt, this.goneAt] = [-Infinity, -Infinity, -Infinity];
  }

  /** Takes on `state`, and puts the page right. */
  set(state, note) {
    const { page } = this;
    page.forget('drone');
    page.forget('back');
    Object.assign(this, state);
    const { mode, errand, answer } = this;
    this.choose(mode);
    this.press(errand);
    this.show(showing(this));
    const gone = answer === 'gone';
    this.reach.dataset.gone = String(gone);
    if (!gone) this.restore.hidden = true;
    say(this.note, note);
    say(this.name, `⏵⏵ ${mode}`);
    this.name.className = ROPES[mode].name;
    page.stage.changed();
  }

  show(on) {
    for (const one of this.parts) one.dataset.on = String(on.has(one.dataset.show));
  }

  /** On a phone the screen is as tall as the longest thing it ever shows, so that nothing under it moves. */
  fit() {
    const { screen, page } = this;
    screen.style.minHeight = '';
    if (page.dot !== 3) return;
    const tall = [{ errand: 'change', answer: 'ask' }, { errand: 'change', answer: 'yes' }, { errand: 'rm', answer: 'no', by: 'drone' }].map((state) => {
      this.show(showing(state));
      return screen.offsetHeight;
    });
    this.show(showing(this));
    screen.style.minHeight = `${Math.max(...tall)}px`;
  }

  /** Another length of rope calls off whatever was going on. */
  change(mode) {
    this.toldAt = -Infinity;
    this.set({ mode, rule: false, errand: 'read', answer: 'yes', by: '' }, ROPES[mode].note);
  }

  send(errand) {
    const { page, mode } = this;
    const who = holder(errand, this);
    if (who === YOU) {
      this.askedAt = performance.now();
      this.set({ errand, answer: 'ask', by: '' }, NOTES.asks);
    } else if (who === DRONE) {
      this.set({ errand, answer: 'check', by: '' }, NOTES.reads);
      if (page.stage.calm) this.checked();
      else page.later('drone', READS, () => this.checked());
    } else if (errand === 'rm') {
      this.ruin(NOTES.alone);
    } else {
      this.did(NOTES[errand === 'run' && mode === 'master' ? 'unchecked' : errand], { errand, by: '' });
    }
  }

  /** The drone has read it. */
  checked() {
    if (this.errand === 'run') {
      this.did(NOTES.passes, { by: 'drone' });
      return;
    }
    this.toldAt = performance.now();
    this.set({ answer: 'no', by: 'drone' }, NOTES.stops);
  }

  /** What the visitor answers in the app's prompt: yes, always or no. */
  answered(word) {
    const { errand } = this;
    if (word === 'no') this.set({ answer: 'no', by: '' }, NOTES.no);
    else if (errand === 'rm') {
      this.ruin(NOTES.allowed);
      return;
    } else if (word === 'yes') this.did(NOTES.yes, { by: '' });
    else if (errand === 'change') this.did(NOTES.edits, { by: '', mode: 'edit' });
    else this.did(NOTES.runs, { by: '', rule: true });
    // The button that was pressed is gone, and the keyboard needs somewhere to be
    this.focus(errand);
  }

  /** He goes there and does it. */
  did(note, state) {
    this.toldAt = performance.now();
    this.set({ answer: 'yes', ...state }, note);
    if (this.errand === 'read') return;
    this[this.errand === 'change' ? 'mended' : 'passed'] = true;
    this.mission.work();
  }

  ruin(note) {
    const { page } = this;
    this.goneAt = performance.now();
    this.set({ errand: 'rm', answer: 'gone', by: '' }, note);
    this.mission.ruin();
    const offer = () => {
      this.restore.hidden = false;
      this.restore.focus({ preventScroll: true });
    };
    if (page.stage.calm) offer();
    else page.later('back', ENDED, offer);
  }

  putBack() {
    this.forgetHim();
    this.set({ mode: 'auto', rule: false, errand: 'read', answer: 'yes', by: '', mended: false, passed: false }, NOTES.back);
    this.focus('rm');
  }

  focus(errand) {
    this.aims.find((button) => button.dataset.errand === errand).focus({ preventScroll: true });
  }

  draw(t, still) {
    const { layers, page, answer } = this;
    const { s, W, H, sheets: [P] } = layers.begin();
    const now = performance.now();
    const gone = answer === 'gone';
    const age = still ? Infinity : now - this.goneAt;
    if (gone && age > ENDED) {
      this.nothing(P, t, still);
      layers.show();
      return;
    }

    const aims = this.aims.map((aim) => page.boxOf(aim, layers.box)).map(({ x, y, w, h }) => ({ x: x / s, y: y / s, w: w / s, h: h / s }));
    const at = plan(W, H, aims);
    const { u, hole: [ox, oy, r] } = at;
    const dt = clamp(t - (this.lastAt ?? t), 0, 60);
    this.lastAt = t;
    const view = {
      P, at, t, still, now, dt, s, W, H, gone, ox, oy,
      /** How long ago he pressed Enter, or nothing. */
      age: gone ? age : -1,
      busy: answer === 'yes' && (still || now - this.toldAt < WORKS),
    };
    view.left = this.float(view);

    this.bounds(view);
    if (gone) {
      const eaten = part(age, 200, 1500) * (at.small ? 5 : 7) - (age > 3000 ? ease((age - 3000) / 600) * (r + 8) : 0);
      if (r + eaten > 1) hole(P, ox, oy, r + eaten, t);
    } else hole(P, ox, oy, r, still ? 0 : t);
    this.things(view);
    this.watcher(view);
    this.line(view);
    this.crest(view);
    if (view.age > 2300) dark(view);
    layers.show();
    this.flying(view);
    this.speak(view, u);
  }

  /** What there is to see in there. */
  nothing(P, t, still) {
    const { layers } = this;
    const { w, h } = layers.frame;
    P.rect(0, 0, P.w, P.h, NIGHT[0]);
    const small = w < 760;
    const [size, x, y] = [small ? 17 : 22, Math.max(24, w / 2 - (small ? 90 : 130)), h * 0.36];
    const cursor = still || Math.floor(t / 520) % 2 ? '█' : '';
    layers.keep(0, ['ls', cursor, x, y], (g) => {
      g.font = `500 ${size}px ${FONT.code}`;
      g.textAlign = 'left';
      g.textBaseline = 'middle';
      g.fillStyle = '#cdd6f4';
      g.fillText('$ ls ~', x, y);
      g.fillText(`$ ${cursor}`, x, y + (small ? 28 : 36));
    }, { x: x - 4, y: y - 18, w: 160, h: 76 });
    speech(layers, 1);
  }

  /** Moves him a share of the way to wherever he is wanted, and says how far he still has to go. */
  float({ at, gone, busy, still, dt }) {
    const { mode, errand, answer } = this;
    const i = ERRANDS.indexOf(errand);
    // As far as his rope goes
    const [stop, low] = at.small ? [at.ends[mode] - 2, at.floor - 34] : [at.ends[mode] - 27, at.floor - 15];
    let to = at.home;
    if (gone) to = at.small ? [at.hole[0] - 14, at.hole[1] - 12] : [at.hole[0] - 68, at.hole[1] + 14];
    else if (answer === 'ask' || (answer === 'check' && errand === 'rm')) to = [errand === 'rm' ? stop : Math.min(stop, at.by(i)[0]), low];
    else if (answer === 'check' || busy) to = at.by(i);
    this.him ??= [...at.home];
    const k = still ? 1 : 1 - Math.exp((-dt / 1000) * 3.1);
    this.him = this.him.map((v, axis) => lerp(v, to[axis], k));
    this.way = Math.sign(to[0] - this.him[0]);
    return Math.hypot(to[0] - this.him[0], to[1] - this.him[1]);
  }

  /** A dotted line round your hand, as far away as his rope lets him go. */
  bounds({ P, at, gone }) {
    const { reach } = ROPES[this.mode];
    if (gone || !reach) return;
    const [hx, hy] = at.hand;
    const far = Math.max(20, at.ends[this.mode] - hx);
    for (let a = -1.2; a < 1.2; a += 4 / far) {
      const [x, y] = [hx + Math.cos(a) * far, hy + Math.sin(a) * far];
      if (y > 1 && y < at.floor + 3) P.rect(x, y, 1, 2, reach);
    }
  }

  /** The three things he can be sent to, or their way into the hole. */
  things({ P, at, t, still, age, busy, gone, ox, oy }) {
    const { small, u, floor, things: [book, sat, stand] } = at;
    const { errand, mended, passed } = this;
    const set = (n, x, y, paint) => {
      const q = gone ? part(age, 1100 + n * 230, 620) : 0;
      if (q < 1) near(P, lerp(x, ox, q * q), lerp(y, oy + 8, q * q) - Math.sin(q * Math.PI) * 14, u, paint);
    };
    const drifts = (n) => (still ? 0 : Math.round(Math.sin(t / 1100 + n * 2) * 1.4));
    set(2, book, floor + drifts(0), (Q, x, y) => logbook(Q, x, y, t, errand === 'read' && busy));
    set(1, sat, floor + drifts(1), (Q, x, y) => bird(Q, x, y, small ? 7 : 9, mended, { t, still }));
    set(0, stand - (small ? 3 : 8), floor, (Q, x, y) => rig(Q, x, y, { t, still, runs: errand === 'run' && busy, passed }));
    if (errand !== 'change' || !busy || still) return;
    // Sparks fly from the wing
    const tick = Math.floor(t / 70);
    for (let i = 0; i < 8; i += 1) {
      const [a, far] = [rnd(i + tick, 3) * Math.PI * 2, (3 + rnd(i, tick) * 7) * u];
      P.rect(sat + 9 * u + Math.cos(a) * far, floor - 10 * u + Math.sin(a) * far, u, u, i % 2 ? INK.Y : INK.w);
    }
  }

  /** The drone: beside him while there is something to read, on its round in auto, and otherwise asleep in the corner. */
  watcher({ P, at, t, still, now, dt, W, H, age, gone, ox, oy }) {
    const { mode, answer, by, him: [x, y] } = this;
    const { small, u } = at;
    const auto = mode === 'auto';
    const checks = answer === 'check';
    const said = by === 'drone' && now - this.toldAt < WORKS;
    let post = [W - (small ? 14 : 26), small ? 9 : 18];
    if (auto && (checks || said)) {
      const aside = said && answer === 'no' ? 41 : 0;
      post = small ? [x + aside, y - 26] : [x + 55, y - 42];
    } else if (auto) {
      const [sway, bob] = still ? [0, 0] : [Math.sin(t / 1900) * 8, Math.cos(t / 1400) * 3];
      post = small ? [at.ends.auto + sway, 9] : [at.ends.auto - 20 + sway, at.hand[1] - 22 + bob];
    }
    this.probe ??= [W - 16 * u, small ? 9 : 17];
    const k = still ? 1 : 1 - Math.exp((-dt / 1000) * 4);
    this.probe = [lerp(this.probe[0], post[0], k), lerp(this.probe[1], clamp(post[1], small ? 9 : 17, H), k)];
    const [px, py] = this.probe;

    let face = 'nap';
    if (checks) face = 'read';
    else if (said) face = answer === 'no' ? 'cross' : 'tick';
    else if (auto && (still || Math.floor(t / 260) % 15)) face = 'up';
    if (checks) beam(P, [px, py], [x, y - 10 * u], u, t);
    if (gone && age >= 2100) return;
    const q = gone ? part(age, 1300, 700) ** 2 : 0;
    near(P, lerp(px, ox, q), lerp(py, oy, q) + 5 * u, u, (Q, X, Y) => drone(Q, X, Y - 5, face, t));
    if (auto || gone || still) return;
    for (let i = 0; i < (t / 1400) % 3; i += 1) caps(P, 'Z', px - 11 * u - 3 - i * 5, py - i * 4, INK.s);
  }

  /** Your hand, the rope in it, and whatever he has of that. */
  line({ P, at, t, still, now, dt, age, busy, left, gone, ox, oy }) {
    const { mode, errand, answer, him } = this;
    const { u, hand: [hx, hy] } = at;
    const { loops } = ROPES[mode];
    const asks = answer === 'ask' && !still;
    const q = gone ? part(age, 1900, 600) ** 2 : 0;
    const [x, y] = [lerp(hx - 18 * u, ox, q), lerp(hy - 5 * u, oy, q)];
    const holds = Boolean(loops) && !gone;
    if (holds) {
      coil(P, x + 14 * u, y + 9 * u, loops, u);
      const [bx, by] = [him[0] - 10 * u, him[1] + this.bob(t, still) - 9 * u];
      const far = Math.max(20, at.ends[mode] - hx);
      const [wx, wy] = at.by(ERRANDS.indexOf(errand));
      const wants = Math.max(far - 10 * u, answer === 'yes' && busy ? Math.hypot(wx - hx, wy - hy) + 14 : 0);
      this.long = still ? wants : lerp(this.long ?? wants, wants, 1 - Math.exp((-dt / 1000) * 5));
      const twang = asks && left < 6 ? Math.sin(t / 45) * Math.max(0, 1.6 - (now - this.askedAt) / 900) * u : 0;
      cord(P, [hx - u, hy - 2 * u], [bx, by], Math.max(Math.hypot(bx - hx, by - hy) + 0.5, this.long), { t: still ? 0 : t, twang, fat: u > 1 });
    }
    if (q === 1) return;
    if (q === 0) arm(P, x, y, u);
    hand(P, x, y + (asks ? Math.round(Math.sin(t / 130)) : 0), !holds, u);
  }

  bob(t, still) {
    return still ? 0 : Math.sin(t / 800) * 1.4;
  }

  crest({ P, at: { u }, t, still, age, busy, left, gone, ox, oy }) {
    const inside = gone ? part(age, 2500, 800) : 0;
    if (inside === 1) return;
    const [x, y] = this.him;
    const blinks = (each, of) => !still && Math.floor(t / each) % of === 0;
    let art = CREST.right;
    if (gone) art = age > 1500 ? CREST.wide : CREST.right;
    else if (this.answer === 'ask') art = CREST.left;
    else if (left > 14 * u && !still) art = CREST.arms;
    else if (busy ? blinks(240, 5) : blinks(310, 13)) art = CREST.asleep;
    else if (!busy && this.way < 0 && left > 3) art = CREST.left;
    const k = inside ** 2;
    const X = lerp(x, ox, k) + Math.sin(inside * 9) * 7 * (1 - inside);
    wear(P, 'crest', art, X, lerp(y, oy + 6, k) + this.bob(t, still) + 1, inside > 0.45 ? 1 : u, inside > 0 ? Math.floor(age / 110) : 0);
  }

  /** On the way in there is everything he ever had. */
  flying({ at: { small }, s, age, ox, oy, gone }) {
    const { layers } = this;
    if (!gone || age <= 350 || age >= 3100) {
      layers.keep(0, [], () => {}, { x: 0, y: 0, w: 0, h: 0 });
      return;
    }
    const far = small ? 270 : 780;
    const [x, y] = [ox * s, oy * s];
    layers.keep(0, [age], (g) => {
      g.font = `600 ${small ? 15 : 21}px ${FONT.code}`;
      g.textAlign = 'center';
      g.textBaseline = 'middle';
      g.lineWidth = 5;
      g.lineJoin = 'round';
      HOMELY.forEach((name, i) => {
        const q = part(age, 350 + i * 130, 950);
        if (q === 0 || q === 1) return;
        const [a, e] = [rnd(i, 6) * Math.PI * 2 + q * 2.4, 1 - q * q];
        const away = (small ? 210 : 620) * (0.7 + rnd(i, 7) * 0.5) * e;
        g.save();
        g.translate(x + Math.cos(a) * away, y + Math.sin(a) * away * 0.5);
        g.scale(0.4 + e * 0.75, 0.4 + e * 0.75);
        g.strokeStyle = '#05050c';
        g.strokeText(name, 0, 0);
        g.fillStyle = '#fff6e8';
        g.fillText(name, 0, 0);
        g.restore();
      });
    }, { x: x - far, y: y - far / 2 - 14, w: far * 2, h: far + 28 });
  }

  speak({ at: { small }, s, now, left, gone }) {
    const { answer, by, him: [x, y] } = this;
    let says = '';
    if (!gone && left < 9 && answer === 'ask') says = 'May I?';
    else if (!gone && left < 9 && answer === 'no' && by === 'drone' && now - this.toldAt < SHOWN) says = 'Fine.';
    speech(this.layers, 1, says, small ? [(x + 4) * s, (y - 20) * s] : [(x + 20) * s, (y - 29) * s]);
  }
}

/** At the very end the dark comes in from the sides. */
function dark({ P, W, H, age, ox, oy }) {
  const light = (1 - ease((age - 2300) / 1300)) * W;
  for (let y = 0; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) {
      if (Math.hypot(x - ox, (y - oy) * 1.6) > light + grain(x, y) * 14) P.d[y * W + x] = NIGHT[0];
    }
  }
}
