// How hot: the fire behind him burns as high as the visitor allows, and at the
// usual heat the cat has a sniff at whatever goes past. The television beside it
// shows what the app would say. See docs/distribution/website.md *The page*.
import { Layers, show } from '../layers.js';
import { CREST } from '../mascots.js';
import { dial, kept, say } from '../page.js';
import { INK, shades } from '../paints.js';
import { clamp, ease, ink, lerp, pickInk } from '../pixels.js';
import { CAT, DISHES, YOU, holder, showing } from './dishes.js';
import { cat, cook } from './folk.js';
import { HEATS, blaze, glass, hearth, helmet, ruins } from './hearth.js';
import { caps, capsWide } from './letters.js';
import { balloon } from './speech.js';

const NAMES = Object.keys(DISHES);
/** The lacquer below the counter. */
const FRONT = shades('#4a1024', '#380b1c', '#2a0815');
const SMOKE = ink('#6d6674');

const MODES = {
  manual: { ink: 'dim', note: 'Mild. He asks before he changes a file, and before he runs a command.' },
  edit: { ink: 'fn', note: 'Medium. The files are his, the commands are yours.' },
  auto: { ink: 'auto', note: 'The usual. The cat is the same model, taking a second look.' },
  master: { ink: 'minus', note: 'He never asks. The cat has put on a helmet.' },
};
/** What it says under a dish, for each of those who may let it past. */
const HELD = ['he may', 'cat checks', 'asks you'];
const ALONE = {
  read: 'Looking is always free. He even reads the comments.',
  change: 'One price is different now.',
  run: 'Both tests go past you, green.',
};

/** How long the cat needs, how long he is glad, how long he winces, and how long a dish takes to where it goes, in ms. */
const [SNIFFS, GLAD, WINCES, SLIDES] = [1700, 900, 1100, 260];
/** How long one that was pushed takes to the edge. */
const PUSHED = 620;

/** Where everything is in a picture of `W` by `H` dots. Each dish is over the button that asks for it. */
export function plan(W, H) {
  const mid = Math.round(W * 0.39);
  const dishes = NAMES.map((_, i) => Math.round((W * (2 * i + 1)) / 8));
  // He stops where the cat's shelf begins
  const stand = (x) => clamp(x - 28, 1, W - 92);
  return { counter: H - 42, mid, dishes, shelf: W - 37, home: stand(mid), behind: (i) => stand(dishes[i]) };
}

export class Heat {
  constructor(page, section, bill) {
    this.page = page;
    this.bill = bill;
    this.range = section.querySelector('.range');
    this.note = section.querySelector('[data-note]');
    this.name = section.querySelector('[data-mode-name]');
    this.restore = section.querySelector('[data-restore]');
    this.parts = section.querySelectorAll('[data-show]');
    this.buttons = [...section.querySelectorAll('[data-dish]')];
    this.layers = new Layers(page, section.querySelector('.scene'));
    this.back = kept();
    this.toldAt = -Infinity;
    /** Where things have got to on their way: him, the cat, and the top of the fire. */
    this.on = {};
    for (const canvas of section.querySelectorAll('canvas[data-heat]')) show(canvas, glass(canvas.dataset.heat), 4);
    this.choose = dial(section, 'mode', (mode) => this.change(mode));
    this.press = dial(section, 'dish', (dish) => this.try(dish));
    for (const button of section.querySelectorAll('[data-say]')) button.addEventListener('click', () => this.say(button.dataset.say));
    this.restore.addEventListener('click', () => this.putBack());
    // It opens on the cat's best moment
    this.set({ mode: 'auto', rule: false, dish: 'rm', answer: 'no', verdict: 'no' }, 'Off the counter it goes. The cat has smelled that one before.');
    page.stage.play(this.layers.box, 16, (t, still) => this.draw(t, still), section);
  }

  /** Takes on `state`, and puts the page right. */
  set(state, note) {
    this.page.forget('cat');
    Object.assign(this, state);
    const { mode, dish, answer } = this;
    this.choose(mode);
    this.press(dish);
    for (const button of this.buttons) {
      const who = holder(button.dataset.dish, this);
      const place = button.querySelector('[data-held]');
      place.dataset.held = String(who);
      say(place, HELD[who]);
    }
    const on = showing(this);
    for (const part of this.parts) part.dataset.on = String(on.has(part.dataset.show));
    const gone = answer === 'gone';
    this.range.dataset.gone = String(gone);
    this.restore.hidden = !gone;
    say(this.note, note);
    say(this.name, `⏵⏵ ${mode}`);
    this.name.className = MODES[mode].ink;
    if (this.bill.mode !== mode) this.bill.heat(mode);
    this.page.stage.changed();
  }

  /** The same, where something has just been decided. */
  tell(state, note) {
    this.toldAt = performance.now();
    this.set(state, note);
  }

  change(mode) {
    this.set({ mode, rule: false, dish: '', answer: '', verdict: '' }, MODES[mode].note);
  }

  try(dish) {
    const who = holder(dish, this);
    if (who === YOU) {
      this.tell({ dish, answer: 'ask', verdict: '' }, 'He holds it up. This one is yours to decide.');
    } else if (who === CAT) {
      this.tell({ dish, answer: 'check', verdict: '' }, 'Nothing leaves the kitchen before the cat has been.');
      if (this.page.stage.calm) this.sniffed();
      else this.page.later('cat', SNIFFS, () => this.sniffed());
    } else if (dish === 'rm') {
      this.burn('He did not ask. At this heat, nobody does.');
    } else {
      this.tell({ dish, answer: 'yes', verdict: '' }, ALONE[dish]);
    }
  }

  sniffed() {
    if (this.dish === 'run') this.tell({ answer: 'yes', verdict: 'yes' }, 'Ordinary work. The cat lets it through.');
    else this.tell({ answer: 'no', verdict: 'no' }, 'Off the counter it goes. The cat has smelled that one before.');
  }

  /** What the visitor answers in the app's prompt: yes, always or no. */
  say(word) {
    const { dish } = this;
    if (word !== 'no' && dish === 'rm') {
      this.burn('You said yes without reading it. Everybody does, once.');
      return;
    }
    if (word === 'no') {
      this.tell({ answer: 'no', verdict: '' }, 'Then not. He puts it back.');
    } else if (word === 'always') {
      this.tell({ answer: 'yes', verdict: '', ...(dish === 'change' ? { mode: 'edit' } : { rule: true }) }, 'He will not ask about that one again.');
    } else {
      this.tell({ answer: 'yes', verdict: '' }, 'Coming up, just this once.');
    }
    // The button that was pressed is gone, and the keyboard needs somewhere to be
    this.focus(dish);
  }

  burn(note) {
    this.tell({ dish: 'rm', answer: 'gone', verdict: '' }, note);
    this.bill.burn();
    this.restore.focus({ preventScroll: true });
  }

  putBack() {
    this.set({ mode: 'auto', rule: false, dish: '', answer: '', verdict: '' }, 'All back where it was. A real computer has no such button.');
    this.focus('rm');
  }

  focus(dish) {
    this.buttons.find((button) => button.dataset.dish === dish).focus({ preventScroll: true });
  }

  /** Moves `name` a little nearer to where it should be, and says where it is now. */
  near(name, to, pace, dt) {
    const { [name]: from = to } = this.on;
    this.on[name] = dt === undefined ? to : lerp(from, to, 1 - Math.exp(-dt / pace));
    return this.on[name];
  }

  draw(t, still) {
    const { layers, mode, answer } = this;
    const { s, W, H, sheets: [P] } = layers.begin();
    const at = plan(W, H);
    const gone = answer === 'gone';
    const heat = HEATS[mode];
    P.copy(this.back([W, H, s, gone || mode], () => hearth(W, H, at, gone ? undefined : heat)));
    const now = { t, still, since: still ? Infinity : performance.now() - this.toldAt, dt: still ? undefined : Math.min(90, t - (this.lastAt ?? t)) };
    this.lastAt = t;
    if (gone) {
      ruins(P, at, t, still);
      ashes(P, at, t, still);
    } else {
      blaze(P, at, heat, this.near('fire', heat.tall, 170, now.dt), t, still);
      const x = this.cook(P, at, now);
      this.counter(P, at);
      this.cat(P, at, now);
      this.serve(P, at, x, now);
      if (answer === 'ask') balloon(P, Math.min(x + 60, W - 57), at.counter - 52, '?');
    }
    layers.show();
  }

  /** Him, behind whichever dish it is about. Returns where that is. */
  cook(P, at, { t, still, since, dt }) {
    const { dish, answer, mode } = this;
    const want = dish ? at.behind(NAMES.indexOf(dish)) : at.home;
    const x = this.near('crest', want, 120, dt);
    const blinks = !still && Math.floor(t / 270) % 17 === 6;
    let art = blinks ? CREST.asleep : CREST.rest;
    if (answer === 'ask') art = CREST.flare;
    else if (answer === 'yes' && dish !== 'read') art = CREST.arms;
    else if (answer === 'no' && since < WINCES) art = CREST.asleep;
    else if (answer === 'check') art = CREST.right;
    else if (mode === 'master' && answer !== 'yes') art = CREST.wide;
    let hop = 0;
    if (Math.abs(x - want) > 2) hop = Math.floor(t / 90) % 2;
    else if (answer === 'yes' && since < GLAD) hop = Math.round(Math.abs(Math.sin(since / 150)) * 3);
    const y = at.counter - 33 - hop;
    cook(P, x, y, 3, art);
    for (let k = 0; !still && k < HEATS[mode].sweat; k += 1) {
      const q = (t / 1100 + k * 0.37) % 1;
      P.rect(x + 28 + (k % 2 ? 1 : -1) * (24 + q * 9), y + 8 - Math.sin(q * 2.6) * 7 + q * 14, 2, 2, INK.U);
    }
    return x;
  }

  counter(P, { counter }) {
    const { w: W, h: H } = P;
    P.rect(0, counter, W, H - counter, INK.K);
    P.rect(1, counter + 1, W - 2, 2, ink('#e0584e'));
    P.rect(1, counter + 3, W - 2, 2, INK.T);
    for (let y = counter + 6; y < H - 1; y += 1) {
      for (let x = 2; x < W - 2; x += 1) P.dot(x, y, y === counter + 9 || y === H - 5 ? INK.z : pickInk(FRONT, (y - counter) / 24, x, y));
    }
  }

  /** On its shelf, or down on the counter with its nose over a dish. */
  cat(P, at, { t, still, dt }) {
    const { dish, mode } = this;
    const down = this.answer === 'check';
    const i = NAMES.indexOf(dish);
    // It comes from the side where there is room for all of it
    const flipped = down && i === NAMES.length - 1;
    const x = this.near('catX', down ? clamp(at.dishes[i] + (flipped ? -44 : 11), 2, P.w - 34) : P.w - 34, 110, dt);
    const y = this.near('catY', at.counter - (down ? 18 : 48), 130, dt);
    const sniffs = down && Math.abs(y - at.counter + 18) < 3;
    const dozes = mode === 'manual' || mode === 'edit';
    const nose = y + (sniffs ? Math.floor(t / 110) % 2 : 0);
    cat(P, x, nose, { u: 2, asleep: dozes, flipped });
    if (mode === 'master') helmet(P, x, nose, flipped);
    if (sniffs) label(P, 'SNIFF', clamp(x + (flipped ? 8 : -2), 2, P.w - 30), at.counter - 32);
    if (dozes && !still) {
      const q = (t / 1700) % 1;
      caps(P, 'Z', P.w - 30 + Math.sin(q * 6) * 2, at.counter - 50 - q * 5, q < 0.85 ? INK.W : INK.v);
    }
  }

  /** The four dishes, and what became of the one that was asked for. */
  serve(P, at, crest, { since }) {
    const { dish, answer } = this;
    NAMES.forEach((name, i) => {
      let [x, y] = [at.dishes[i], at.counter + 3];
      if (name === dish && answer === 'yes') {
        const q = ease(Math.min(1, since / SLIDES));
        x = Math.round(lerp(x, name === 'read' ? x + 9 : crest + 28, q));
        y -= Math.round(q * (name === 'read' ? 2 : 5));
      } else if (name === dish && answer === 'ask') {
        y -= 6;
      } else if (name === dish && answer === 'no' && this.verdict === 'no') {
        const q = since / PUSHED;
        if (q > 2.4) return;
        x += Math.round(Math.min(1, q) * (P.w - x + 6));
        y += Math.round(Math.max(0, q - 0.8) ** 2 * 90);
      }
      DISHES[name](P, x, y);
    });
  }
}

/** A word on a label, over whoever makes that noise. */
function label(P, text, x, y) {
  const wide = capsWide(text) + 6;
  const left = Math.round(x);
  P.rect(left, y, wide, 11, INK.K);
  P.rect(left + 1, y + 1, wide - 2, 9, INK.W);
  P.rect(left + (wide >> 1) - 1, y + 10, 3, 2, INK.K);
  P.rect(left + (wide >> 1), y + 9, 1, 2, INK.W);
  caps(P, text, left + 3, y + 3, INK.q);
}

/** The two of them, when there is no stall any more. His ears smoke. */
function ashes(P, { counter, mid }, t, still) {
  const beat = still ? 2 : Math.floor(t / 1300);
  cook(P, mid - 28, counter - 33, 3, beat % 4 === 0 ? CREST.asleep : [CREST.left, CREST.right, CREST.rest][beat % 3]);
  for (const [ear, late] of still ? [] : [[4, 0], [46, 0.4]]) {
    const q = (t / 1200 + late) % 1;
    P.disc(mid - 28 + ear + Math.sin(q * 6) * 2, counter - 37 - q * 14, 1 + q * 2.4, SMOKE);
  }
  cat(P, P.w - 34, counter - 48, { u: 2 });
  helmet(P, P.w - 34, counter - 48);
}
