// "Houston, we have a problem": three of them, sent up to him, with a recording
// of the real app on the big screen. See docs/distribution/website.md *The page*.
import { Layers, painting } from '../layers.js';
import { dial, say } from '../page.js';
import { Pix } from '../pixels.js';
import { control } from './control.js';
import { crew, visit } from './crew.js';
import { leftWall, rightWall } from './monitors.js';
import { gravity, tidy } from './screen.js';

/** When each line of a story comes onto the screen, in ms, and how many seconds the app says it took. `lost` is from which line to which the signal is gone. */
export const TALES = {
  planet: { verb: 'Skittering', lines: [0, 800, 2100, 3500, 3700, 4900, 5800, 6300], seconds: 19 },
  day: { verb: 'Cogitating', lines: [0, 800, 2100, 3500, 3700, 4900, 5800, 6300], seconds: 26 },
  signal: { verb: 'Ripening', lines: [0, 650, 1250, 2700, 5900, 6500, 7200, 7900], seconds: 11, lost: [4, 5] },
};
const ALL = 8;

const NOTES = {
  planet: ['It has worked on exactly one machine since launch. Dave says that is one more than zero.', 'It runs everywhere now. Dave is taking it well.'],
  day: ['In Tokyo it is Tuesday, and the report says Monday. Nobody wants a Monday twice.', 'Tuesday is Tuesday again, and nobody had to move a time zone.'],
  signal: [
    'The internet is about to go, in the middle of a job. Nobody will press anything.',
    'He picked up where the signal left him. You could have been making tea.',
    'Nobody can reach him now. He tries again every few seconds, and he does not lose his place.',
  ],
};

/** How often the screen is looked after while a story runs, and how long he waits between two tries, in ms. */
const [BEAT, TRY] = [90, 540];

/** How far a story is `ms` after it was sent up: how many lines are on the screen, how many seconds the app has counted, and how many of those the signal has been gone. */
export function progress({ lines, seconds, lost }, ms) {
  const step = lines.filter((at) => ms >= at).length;
  const away = lost && step >= lost[0] && step <= lost[1];
  return {
    step,
    took: Math.min(seconds, Math.round((ms / lines.at(-1)) * seconds)),
    away: away ? Math.min(6, 1 + Math.floor((ms - lines[lost[0] - 1]) / TRY)) : 0,
  };
}

function tries(away) {
  if (away > 3) return '3 attempts';
  return away > 1 ? '2 attempts' : '1 attempt';
}

export class Houston {
  constructor(page, section, mission) {
    [this.page, this.section, this.mission] = [page, section, mission];
    const find = (selector) => section.querySelector(selector);
    [this.screen, this.button, this.note] = [find('.screen'), find('[data-send]'), find('[data-note]')];
    this.told = [...section.querySelectorAll('[data-told]')];
    this.states = [...section.querySelectorAll('[data-is]')];
    this.balls = [...section.querySelectorAll('.ball')];
    /** Whether anybody has chosen anything yet, or watched the first story. */
    this.begun = false;
    this.dave = false;
    this.opened = performance.now();

    this.press = dial(section, 'tale', (tale) => this.choose(tale));
    this.button.addEventListener('click', () => this.send());
    painting(page, find('.ground canvas'), (W, H, s) => this.ground(W, H, s), Math.ceil);
    const play = (selector, fps, paint) => {
      const layers = new Layers(page, find(selector));
      page.stage.play(layers.box, fps, (t, still) => {
        const { sheets: [P] } = layers.begin();
        paint(P, this.view(t, still));
        layers.show();
      });
    };
    play('.wall.left', 12, leftWall);
    play('.wall.right', 12, rightWall);
    play('.crew', 16, crew);
    page.stage.play(this.screen, 20, (t) => this.look(t));
    page.stage.play(this.screen, 0, () => this.fit());

    this.pick('planet');
    if (page.stage.calm) this.send(true);
  }

  ground(W, H, s) {
    const P = new Pix(W, H);
    control(P, s === 3);
    return P;
  }

  choose(tale) {
    this.begun = true;
    this.pick(tale);
  }

  pick(tale) {
    [this.tale, this.step, this.sentAt, this.fixedAt, this.wonAt] = [tale, 0, undefined, undefined, -Infinity];
    this.page.forget('story');
    this.press(tale);
    this.tell({ step: 0, took: 0, away: 0 });
    this.fit();
  }

  /** Plays the story. What plays by itself is not something the visitor has done. */
  send(alone = false) {
    this.begun = true;
    [this.step, this.sentAt, this.fixedAt, this.wonAt, this.alone] = [0, performance.now(), undefined, -Infinity, alone];
    this.go();
  }

  go() {
    const { page, tale } = this;
    const now = progress(TALES[tale], page.stage.calm ? Infinity : performance.now() - this.sentAt);
    if (now.step > 5) this.fixedAt ??= performance.now();
    if (now.step === ALL) {
      this.wonAt = performance.now();
      this.dave ||= tale === 'planet';
      if (!this.alone) this.mission.mend(tale);
    } else page.later('story', BEAT, () => this.go());
    this.tell(now);
  }

  get lost() {
    const { lost } = TALES[this.tale];
    return Boolean(lost) && this.step >= lost[0] && this.step <= lost[1];
  }

  tell({ step, took, away }) {
    const { screen, section, tale } = this;
    this.step = step;
    const { lost } = this;
    const [before, after, during = before] = NOTES[tale];
    say(this.note, step === ALL ? after : step > 3 ? during : before);
    say(this.button, step === ALL ? 'Send it again' : 'Send it up');
    screen.dataset.step = String(step);
    for (const story of this.told) story.dataset.on = String(story.dataset.told === tale);
    const is = { busy: step > 0 && step < ALL && !lost, lost, testing: step < 6, tested: step > 5 };
    for (const part of this.states) part.dataset.on = String(is[part.dataset.is]);
    // Until it is sent up it waits in the prompt
    const asks = this.told.find((story) => story.dataset.told === tale).querySelector('.ln').textContent;
    say(screen.querySelector('[data-draft]'), step ? '' : asks);
    say(screen.querySelector('[data-verb]'), `${TALES[tale].verb}…`);
    for (const clock of section.querySelectorAll('[data-took]')) say(clock, `${took}s`);
    say(section.querySelector('[data-away]'), `${away}s`);
    say(section.querySelector('[data-tries]'), tries(away));
    tidy(screen);
    this.page.stage.changed();
  }

  /** On a phone the screen grows with its story, so it is as tall as all of it before that starts, and nothing below it moves. */
  fit() {
    const { screen, page } = this;
    screen.style.minHeight = '';
    if (page.dot !== 3) {
      tidy(screen);
      return;
    }
    const { step } = screen.dataset;
    screen.dataset.step = String(ALL);
    const tall = screen.offsetHeight;
    screen.dataset.step = step;
    screen.style.minHeight = `${tall}px`;
  }

  /** The spinner turns, and the first story starts by itself as soon as half of the screen is in view. */
  look(t) {
    for (const ball of this.balls) gravity(ball, t);
    if (this.begun) return;
    const { top, bottom, height } = this.screen.getBoundingClientRect();
    if (Math.min(bottom, innerHeight) - Math.max(top, 0) >= height / 2) this.send(true);
  }

  /** What there is to see on the walls and at the desks. */
  view(t, still) {
    const now = performance.now();
    const since = (at) => (at === undefined ? undefined : now - at);
    const { tale, step, lost, dave, sentAt, fixedAt, wonAt, opened } = this;
    return { t, still, tale, step, lost, dave, sent: since(sentAt), fixed: since(fixedAt), won: now - wonAt, visiting: visit(now - opened, still), date: new Date() };
  }
}
