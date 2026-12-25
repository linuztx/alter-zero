// The benchmark: four rockets and one button. Each leaves when the agent on
// board is ready for a letter, and the other three figures are shown with the
// same rockets. See docs/distribution/website.md *The page*.
import { AGENTS, BENCH } from '../facts.js';
import { Layers, painting } from '../layers.js';
import { CREST } from '../mascots.js';
import { dial, kept, say } from '../page.js';
import { INK } from '../paints.js';
import { Pix, clamp, ease, ink, lerp, rnd } from '../pixels.js';
import { plain } from './plain.js';
import { jet, lens, rocket, stand, tin } from './rockets.js';
import { wear } from './suits.js';

const NOTES = {
  startup: 'From pressing Enter to your first letter on the screen, ten times slower than life. At real speed you would miss him.',
  slow: 'He was up and back down before the second one moved.',
  real: 'That was real speed. He was up before the button was.',
  memory: 'The more memory an agent holds while it waits for you, the taller its rocket. All four are to scale, so his comes with a magnifying glass.',
  idle: 'What each engine burns on its stand while nobody asks for anything, seen through a zoom lens. His is off.',
  editing: 'The flame each engine burns while you type. Try it. When you stop, they fall back to idle.',
};

/** What is written on a pad, as the README writes it. */
export function figure(metric, agent) {
  const { unit, digits, values } = BENCH[metric];
  return `${values[agent].toFixed(digits)}${unit === '%' ? '' : ' '}${unit}`;
}

/** What the note under the buttons says. `ran` is how the last launch went, `slow` or `real`, once they have all left. */
export const noteFor = ({ metric, ran }) => NOTES[metric === 'startup' && ran ? ran : metric];

/** How many times slower than life each button shows it. */
const SPEEDS = { slow: 10, real: 1 };
const LAST = Math.max(...BENCH.startup.values);

/** When a rocket leaves its pad and when it is back over it, in ms after the button. His doesn't wait for the others. */
export function times(agent, slow) {
  const leaves = BENCH.startup.values[agent] * slow;
  return { leaves, back: agent ? LAST * slow + 1400 + agent * 170 : leaves + 1750 };
}

/** How long the way out of sight and the way down take, and when all of them are home, in ms. */
const [UP, DOWN] = [1150, 1900];
export const HOME = times(AGENTS.length - 1, SPEEDS.slow).back + DOWN;

/** How far above its pad a rocket is, and how hard it burns, `at` ms after the button. It is out of sight `far` up. */
export function flight(at, { leaves, back }, far) {
  if (at <= leaves || at >= back + DOWN) return { up: 0, burns: 0 };
  if (at < back) return { up: Math.min(far + 60, far * ((at - leaves) / UP) ** 2), burns: 1 };
  const down = (at - back) / DOWN;
  return { up: (far + 40) * (1 - down) ** 2.2, burns: 0.45 + 0.2 * (1 - down) };
}

/** The moment that is shown where nothing may move: his is about to land, and the next one has only just left. */
const FROZEN = 3480;

/** What the page types by itself, in ms to a letter, and how long it leaves that before it begins again. */
const [TYPED, LETTER, AGAIN] = ['why does this test only fail on Fridays?', 118, 8200];
/** How long the page waits after a visitor has typed, in ms. */
const PATIENCE = 9000;

const SMOKE = ['#fffaf0', '#d9cfd4', '#b9afc0'].map(ink);
const [TINY, SPARK, ROPE, SNORE] = ['#ffd04a', '#fff6e8', '#e0b070', '#d6f4ff'].map(ink);

export class Pads {
  constructor(page, section, mission) {
    [this.page, this.section, this.mission] = [page, section, mission];
    const find = (selector) => section.querySelector(selector);
    [this.stage, this.note, this.field, this.card] = [find('.stage'), find('[data-note]'), find('.field'), find('.plan')];
    this.pads = [...section.querySelectorAll('.pad')];
    this.controls = [...section.querySelectorAll('[data-for]')];
    this.buttons = [...section.querySelectorAll('[data-launch]')];
    this.layers = new Layers(page, find('.air .scene'));
    this.frame = kept();
    this.slow = SPEEDS.slow;
    /** When a letter was last typed by anybody, and by the visitor. */
    [this.tapped, this.typed] = [-Infinity, -Infinity];

    this.press = dial(section, 'metric', (metric) => this.compare(metric));
    for (const button of this.buttons) button.addEventListener('click', () => this.launch(button.dataset.launch));
    this.field.addEventListener('input', () => { [this.tapped, this.typed] = [performance.now(), performance.now()]; });
    painting(page, find('.ground canvas'), (W, H, s) => this.ground(W, H, s), Math.ceil);
    this.compare('startup');
    page.stage.play(this.layers.box, 24, (t, still) => this.draw(t, still));
  }

  compare(metric) {
    [this.metric, this.shown, this.fired, this.ran] = [metric, performance.now(), undefined, undefined];
    this.press(metric);
    for (const control of this.controls) control.hidden = control.dataset.for !== metric;
    say(this.note, noteFor(this));
    this.page.stage.changed();
  }

  launch(speed) {
    [this.speed, this.slow, this.fired, this.ran] = [speed, SPEEDS[speed], performance.now(), undefined];
    this.mission.launch();
    say(this.buttons.find((button) => button.dataset.launch === 'slow'), 'Launch again');
    say(this.note, noteFor(this));
    this.page.stage.changed();
  }

  /** An element's box in dots, from the corner of `from`. */
  boxOf(element, from, s) {
    const { x, y, w, h } = this.page.boxOf(element, from);
    return { x: Math.round(x / s), y: Math.round(y / s), w: Math.round(w / s), h: Math.round(h / s), mid: Math.round((x + w / 2) / s) };
  }

  ground(W, H, s) {
    const P = new Pix(W, H);
    const from = (element) => this.boxOf(element, this.section, s);
    const words = [...this.section.querySelectorAll('h2, .intro, .tabs, .ctl, .note')].filter((element) => element.offsetWidth);
    plain(P, { pads: this.pads.map(from), card: this.card && from(this.card), words: words.map(from).map(({ x, y, w, h }) => [x, y, w, h]) });
    return P;
  }

  draw(t, still) {
    const { s, sheets: [P] } = this.layers.begin();
    const { box } = this.layers;
    const now = performance.now();
    const scene = {
      P, t, still, now, small: s === 3, pads: this.pads.map((pad) => this.boxOf(pad, box, s)), top: this.boxOf(this.stage, box, s).y,
      grown: still ? 1 : ease((now - this.shown) / 900),
      // A blink now and then
      face: !still && Math.floor(now / 310) % 12 === 0 ? CREST.asleep : undefined,
      says: AGENTS.map((_, i) => figure(this.metric, i)),
    };
    if (this.metric === 'startup') this.lift(scene);
    else if (this.metric === 'memory') this.stack(scene);
    else this.burn(scene);
    this.layers.show();
    this.pads.forEach((pad, i) => say(pad.querySelector('.figure'), scene.says[i]));
  }

  lift({ P, pads, top, still, now, small, face, says }) {
    let at = -1;
    if (this.fired !== undefined) at = still ? FROZEN : now - this.fired;
    const { slow } = this;
    const far = top + 118;
    const slim = pads[0].w < 60;
    let k = slim ? 0.75 : 1;
    if (small) k = 0.5;
    const his = tin(k);
    pads.forEach((pad, i) => {
      const ship = i ? rocket(i, small ? 62 : 74, small ? 4 : 9) : his;
      const trip = times(i, slow);
      const { up, burns } = flight(at, trip, far);
      // His stands a little to the left, so that there is room beside it
      const x = pad.mid - (i || slim ? 0 : 10);
      const foot = pad.y - 3;
      const shakes = !still && at >= 0 && at <= trip.leaves && at > trip.leaves - 26 * slow ? Math.floor(now / 50) % 2 : 0;
      if (burns && up < far + 30) {
        const size = small ? { half: i ? 5 : 2.6, long: i ? 26 : 13 } : { half: i ? 7 : 4, long: i ? 38 : 22 };
        jet(P, x, foot - 2 - Math.round(up), size.half, Math.round(size.long * burns + (still ? 0 : Math.sin(now / 40 + i) * 3)), still ? 900 : now, i);
      }
      if (up < far + 50) P.paste(ship.P, x - ship.mid + shakes, foot - ship.foot - up);
      if (at < 0) return;
      smoke(P, x, pad.y - 4, at - trip.leaves, 26, small ? 26 : 54, i + 1);
      smoke(P, x, pad.y - 4, at - trip.back - 1650, 18, small ? 20 : 38, i + 5);
      if (at < trip.leaves) says[i] = `${Math.floor(at / slow)} ms`;
    });
    this.watch({ P, pad: pads[0], at, still, slim, his, face });
    if (at >= 0 && !this.ran && (still || at > LAST * slow + 60)) {
      this.ran = this.speed;
      say(this.note, noteFor(this));
    }
  }

  /** Once he is home he gets out and watches the rest, from beside his ship or, on a small pad, from the roof of it. */
  watch({ P, pad, at, still, slim, his, face }) {
    const { slow } = this;
    const out = at - times(0, slow).leaves - 3700;
    if (at >= 0 && out <= 0) return;
    const step = at < 0 ? 1 : ease(out / 700);
    const roof = his.foot - his.roof + 1;
    const x = slim ? pad.mid : lerp(pad.mid - 8, pad.x + pad.w - 12, step);
    let up = at < 0 ? 0 : Math.abs(Math.sin(step * Math.PI)) * 9;
    if (slim) up += Math.round(lerp(roof - 14, roof, step));
    const cheers = !still && at > LAST * slow && at < LAST * slow + 1200;
    wear(P, 'crest', cheers ? CREST.arms : face ?? CREST.right, Math.round(x), Math.round(pad.y + 1 - up), 1);
  }

  /** Rockets as tall as what the agents hold in memory. His needs a magnifying glass. */
  stack({ P, pads, top, still, now, small, grown, face }) {
    const { values } = BENCH.memory;
    const tall = Math.min(small ? 104 : 88, pads[0].y - top - 6);
    const share = (i) => (values[i] / Math.max(...values)) * tall;
    pads.forEach((pad, i) => {
      if (!i) return;
      // In steps, or a new rocket would be painted for every frame
      const ship = rocket(i, Math.max(16, Math.round((share(i) * Math.round(grown * 12)) / 12)), small ? 4 : 9);
      P.paste(ship.P, pad.mid - ship.mid, pad.y - 3 - ship.foot);
    });
    const [pad] = pads;
    const tiny = Math.max(2, Math.round(share(0)));
    const [x, y] = [pad.mid + (small ? 2 : 5), pad.y - 3 - tiny];
    P.rect(x - 1, y - 1, 4, tiny + 1, INK.K);
    P.rect(x, y, 2, tiny, TINY);
    P.dot(x, y, SPARK);
    const glass = lens(small ? 12 : 17);
    P.paste(glass.P, x + 1 - glass.x, pad.y - 8 - glass.y - (small ? 12 : 17) + (still ? 0 : Math.round(Math.sin(now / 900))));
    for (let i = 0; i < 4; i += 1) for (const way of [-1, 1]) P.dot(Math.round(x + way * (2 + i * 1.6)), y - 2 - i, TINY);
    if (pad.w >= 60) wear(P, 'crest', face ?? CREST.right, pad.x + 7, pad.y + 1, 1);
  }

  /** The engines on their stand: each flame hangs down as far as its share of a processor core. */
  burn({ P, pads, top, still, now, t, small, grown, face }) {
    const beam = top + 4;
    const bell = small ? 13 : 16;
    const down = pads[0].y - beam;
    const [{ values: idle }, { values: busy }] = [BENCH.idle, BENCH.editing];
    P.paste(this.frame([small, down, pads.map(({ x }) => x)], () => {
      const own = new Pix(pads[3].x + pads[3].w + 6, down + 4);
      stand(own, pads, down, small);
      return own;
    }), 0, beam);
    const typing = this.metric === 'editing';
    const hot = typing ? this.heat(now, still) : 0;
    const most = Math.max(...BENCH[this.metric].values);
    pads.forEach((pad, i) => {
      const long = (lerp(idle[i], busy[i], hot) / most) * (small ? 74 : down - bell - 14) * grown;
      if (long <= 0.4) return;
      const flicker = still ? 1 : 0.96 + Math.sin(t / 47 + i * 2) * 0.04;
      jet(P, pad.mid, beam + bell, clamp(1.2 + long * 0.12, 1, small ? 5 : 8), Math.round(Math.max(1, long * flicker)), still ? 900 : t, i);
    });
    const [pad] = pads;
    const one = small || pad.w < 60;
    if (typing) {
      const jump = still ? 0 : Math.max(0, 1 - (now - this.tapped) / 170) * 3;
      wear(P, 'crest', jump > 1 ? CREST.arms : face ?? CREST.rest, pad.mid, Math.round(pad.y - 4 - jump), one ? 1 : 2);
    } else {
      hammock(P, pad, { t, still, one, up: small ? 18 : 24 });
    }
  }

  /** How hard somebody is typing, from 0 to 1. Until a visitor does, the page types a sentence of its own. */
  heat(now, still) {
    if (still) return 1;
    if (now - this.typed > PATIENCE && !this.field.value) {
      const since = (now - this.shown) % AGAIN;
      const n = Math.min(TYPED.length, Math.floor(since / LETTER));
      let text = TYPED.slice(0, n) + (n < TYPED.length ? '|' : '');
      if (since > AGAIN - 800 || !n) text = 'Type anything';
      if (this.field.getAttribute('placeholder') !== text) {
        this.field.setAttribute('placeholder', text);
        if (n && n < TYPED.length) this.tapped = now;
      }
    }
    const age = now - this.tapped;
    return age < 240 ? 1 : Math.max(0, 1 - (age - 240) / 700);
  }
}

/** What a rocket blows aside, `age` ms after it did. */
function smoke(P, x, y, age, grains, far, seed) {
  if (age < 0 || age > 900) return;
  const k = age / 900;
  for (let i = 0; i < grains; i += 1) {
    const reach = (0.3 + rnd(i, seed + 1) * 0.7) * far;
    const X = Math.round(x + (rnd(i, seed) < 0.5 ? -1 : 1) * reach * k);
    P.rect(X, Math.round(y - reach * 0.5 * k * (1 - k) * 4 * rnd(i, seed + 2)), i % 4 ? 1 : 2, 1, SMOKE[i % 3]);
  }
}

/** With his engine off there is a hammock under it. `one` is for a small pad, where it hangs `up` dots over that. */
function hammock(P, pad, { t, still, one, up }) {
  const [x, y, wide] = [pad.x + 4, pad.y - (one ? up : 30), pad.w - 8];
  const sag = one ? 6 : 10;
  for (let i = 0; i <= wide; i += 1) {
    const row = y + Math.round(Math.sin((i / wide) * Math.PI) * sag);
    if (Math.abs(i / wide - 0.5) < (one ? 0.4 : 0.34)) {
      P.rect(x + i, row, 1, 3, (i >> 2) % 2 ? INK.o : SPARK);
      P.dot(x + i, row + 3, INK.K);
    } else {
      P.dot(x + i, row, ROPE);
    }
  }
  wear(P, 'crest', CREST.asleep, pad.mid + (still ? 0 : Math.round(Math.sin(t / 1100) * 1.2)), y + sag, one ? 1 : 2);
  const snores = still ? 0 : (t / 1100) % 4;
  for (let i = 0; i < 3 && snores > i; i += 1) {
    const u = i > 1 ? 2 : 1;
    const [left, top] = [pad.mid + (one ? 9 : 17) + i * (one ? 3 : 5), y - (one ? 9 : 16) - i * 6];
    for (const [a, b, w] of [[0, 0, 3], [1, 1, 1], [0, 2, 3]]) P.rect(left + a * u, top + b * u, w * u, u, SNORE);
  }
}
