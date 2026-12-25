// Three orders: taking a slip off the rail has him cook it behind the pass, while
// the television shows the app's own screen. See docs/distribution/website.md *The
// page*.
import { Layers } from '../layers.js';
import { dial, kept, say } from '../page.js';
import { clock } from './bill.js';
import { cookery, plan } from './cookery.js';
import { steam } from './rain.js';
import { tidy } from './screen.js';

/** When each line of a tale comes onto the screen, in ms, and how many seconds the app says it took. */
export const COURSES = {
  cent: { verb: 'Noodling', lines: [0, 700, 1900, 3300, 3450, 4700, 5500, 6300], seconds: 21 },
  tour: { verb: 'Simmering', lines: [0, 800, 2000, 2700, 3700, 4500], seconds: 9 },
  // It stops after three lines, to ask something
  tip: { verb: 'Cooking', lines: [0, 700, 1700], ends: 2100, seconds: 6, asks: true },
  tipped: { verb: 'Cooking', lines: [0, 1100, 1250, 2300, 3000], after: 3, from: 6, seconds: 17 },
};

/** How far a course is after `ms`: how many lines are on the screen, and how many seconds have gone by as the app counts them. */
export function progress({ lines, ends = lines.at(-1), after = 0, from = 0, seconds }, ms) {
  return {
    done: ms >= ends,
    step: after + lines.filter((at) => ms >= at).length,
    took: Math.min(seconds, from + Math.round((ms / ends) * (seconds - from))),
  };
}

/** How long a question of the app's waits for its answer. */
const PATIENCE = 600000;
/** What is left of that, `ms` after it was asked. */
export const countdown = (ms) => clock(Math.max(0, PATIENCE - Math.floor(ms / 1000) * 1000));

/** How often the screen is looked after while something is cooking, and while a question waits, in ms. */
const [BEAT, TICK] = [90, 500];

export class Orders {
  constructor(page, section, bill) {
    this.page = page;
    this.bill = bill;
    this.screen = section.querySelector('.screen');
    this.tales = [...section.querySelectorAll('[data-tale]')];
    this.answers = [...section.querySelectorAll('[data-answer]')];
    // The first of them was ordered before anybody came
    Object.assign(this, { order: 'cent', course: COURSES.cent, tip: undefined, done: true, step: COURSES.cent.lines.length });
    this.orderedAt = this.startedAt = this.lineAt = this.wonAt = -Infinity;
    this.press = dial(section, 'slip', (order) => this.take(order));
    this.asker = section.querySelector('[data-slip="tip"]');
    for (const button of section.querySelectorAll('[data-tip]')) button.addEventListener('click', () => this.answer(button.dataset.tip));

    const box = section.querySelector('.scene');
    this.layers = new Layers(page, box);
    this.parts = [kept(), kept()];
    page.stage.play(box, 16, (t, still) => this.draw(t, still));
    page.stage.play(this.screen, 0, () => tidy(this.screen));
    this.tell({ step: this.step, took: COURSES.cent.seconds });
  }

  get asking() { return this.done && Boolean(this.course.asks); }
  get cooking() { return !this.done; }

  take(order) {
    this.order = order;
    this.tip = undefined;
    this.orderedAt = performance.now();
    this.bill.cook();
    this.start(COURSES[order]);
  }

  answer(tip) {
    this.tip = tip;
    this.start(COURSES.tipped);
    // The answer that was pressed is gone, and the keyboard needs somewhere to be
    this.asker.focus({ preventScroll: true });
  }

  start(course) {
    this.course = course;
    this.done = false;
    this.step = 0;
    this.startedAt = performance.now();
    this.go();
  }

  go() {
    const { page, course } = this;
    const now = progress(course, page.stage.calm ? Infinity : performance.now() - this.startedAt);
    if (now.step !== this.step) this.lineAt = performance.now();
    this.step = now.step;
    if (now.done) {
      this.done = true;
      this.wonAt = performance.now();
      if (course.asks) this.wait();
    } else {
      page.later('cook', BEAT, () => this.go());
    }
    this.tell(now);
  }

  /** The clock beside the question. */
  wait() {
    say(this.screen.querySelector('[data-left]'), `Timeout: ${countdown(performance.now() - this.wonAt)}`);
    if (!this.page.stage.calm) this.page.later('cook', TICK, () => this.wait());
  }

  tell({ step, took }) {
    const { screen, order, cooking, asking, course } = this;
    this.press(order);
    screen.dataset.step = String(step);
    for (const tale of this.tales) tale.dataset.on = String(tale.dataset.tale === order);
    for (const answer of this.answers) answer.dataset.on = String(answer.dataset.answer === (this.tip ?? 'whole'));
    screen.querySelector('.busy').dataset.on = String(cooking);
    screen.querySelector('.ask').dataset.on = String(asking);
    screen.querySelector('.rest').dataset.on = String(!asking);
    say(screen.querySelector('[data-verb]'), `${course.verb}…`);
    say(screen.querySelector('[data-took]'), `${took}s`);
    tidy(screen);
    this.page.stage.changed();
  }

  draw(t, still) {
    const { s, W, H, sheets: [P] } = this.layers.begin();
    const { order, step, cooking, asking, tip } = this;
    const ago = (at) => (still ? Infinity : performance.now() - at);
    cookery(P, s, {
      order, step, cooking, asking, tip, t: still ? 0 : t, still,
      age: ago(this.orderedAt), line: ago(this.lineAt), won: ago(this.wonAt),
      keep: (part, paint) => this.parts[part]([W, H, s], paint),
    });
    this.layers.show();

    const { wok } = plan(W, H, s);
    const g = this.layers.type(0, { x: wok.x * s - 60, y: (wok.foot - 40) * s, w: 120, h: 30 * s });
    if (cooking && !still) steam(g, wok.x * s - 6, (wok.foot - 18) * s, { puffs: 13, wide: 20, tall: 40 * s, size: s * 5 }, t);
  }
}
