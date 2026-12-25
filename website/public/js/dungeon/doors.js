// Floor 1: the four agents side by side. How long a gate takes to go up is
// startup, how deep a bridge sags is memory, and how high a fire burns is CPU.
// See docs/distribution/website.md *The page*.
import { AGENTS, BENCH } from '../facts.js';
import { Layers } from '../layers.js';
import { dial, say } from '../page.js';
import { FONT, INK, ramp } from '../paints.js';
import { clamp, ease } from '../pixels.js';
import { chasm, drawBridges, lightBridges, marks } from './bridges.js';
import { alcove, drawFires, furnish, lightFires, typing } from './fires.js';
import { LAST, SLOW, doorway, drawGates, lightGates, raised } from './gates.js';
import { Room, kindle } from './light.js';
import { arch, bricks, paving, pillar } from './stone.js';
import { Wisp } from './wisp.js';

/** What each measurement looks like, and what is said about it. */
const SHOWS = {
  startup: {
    dark: [0.15, 0.16, 0.27], behind: doorway, light: lightGates, draw: drawGates,
    note: 'From launch to your first typed letter on the screen, ten times slower than life.',
    told: 'Four doors. Nobody has touched the lever yet.',
  },
  memory: {
    dark: [0.2, 0.16, 0.24], light: lightBridges, draw: drawBridges,
    note: 'A bridge sags by what the agent on it holds in memory while it waits for you. His has not noticed him.',
    told: 'The floor is gone. It was mostly lava anyway.',
  },
  idle: {
    dark: [0.07, 0.09, 0.19], behind: alcove, light: lightFires, draw: drawFires,
    note: 'The fire each one keeps going while nobody asks for anything. He put his out, and sleeps by what comes through the grate.',
    told: 'You blow out the torches. Somebody is snoring.',
  },
  editing: {
    dark: [0.15, 0.16, 0.27], behind: alcove, light: lightFires, draw: drawFires,
    note: 'The fire each one needs while you type, paste and delete a message. His is a match.',
    told: 'Every letter you type goes into the fire.',
  },
};
const REAL = 'That was all four at real speed: 19 ms for him, half a second for the last.';

/** How much floor there is in front of each door, for whoever comes out and for the sign, in dots. */
const FRONT = 35;

/** Where the four doors are on a stage, in dots: in one row, or on a phone in two. */
export function bays(stage, small) {
  const cols = small ? 2 : 4;
  const across = stage.w / cols;
  const down = stage.h / (AGENTS.length / cols);
  return AGENTS.map((_, agent) => {
    const row = Math.floor(agent / cols);
    return {
      agent,
      mid: Math.round(stage.x + across * ((agent % cols) + 0.5)),
      top: Math.round(stage.y + down * row),
      floor: Math.round(stage.y + down * (row + 1)) - FRONT,
      half: Math.min(21, Math.round(across * 0.34)),
      tall: Math.min(66, Math.round(down - 48)),
    };
  });
}

/** From a press on the lever until something moves. */
const SWING = 150;
/** How long a new measurement takes to come to its full size. */
const GROW = 900;

export class Doors {
  constructor(page, section, run) {
    this.page = page;
    this.run = run;
    this.box = section.querySelector('.scene');
    this.stage = section.querySelector('.stage');
    this.note = section.querySelector('[data-note]');
    this.layers = new Layers(page, this.box);
    this.room = new Room();
    this.wisp = new Wisp(page, this.box);
    this.metric = 'startup';
    this.shownAt = -Infinity;
    /** When the lever was pulled, if it was. */
    this.pulledAt = undefined;
    this.real = false;
    this.running = false;
    this.press = dial(section, 'tab', (metric) => {
      this.pulledAt = undefined;
      this.running = false;
      this.measure(metric);
      this.run.say(SHOWS[metric].told);
    });
    for (const lever of section.querySelectorAll('[data-pull]')) lever.addEventListener('click', () => this.pull(lever.dataset.pull === 'real'));
    page.stage.play(this.box, 18, (t, still) => this.draw(t, still), section);
  }

  measure(metric) {
    this.metric = metric;
    this.shownAt = performance.now();
    this.press(metric);
    say(this.note, SHOWS[metric].note);
    this.page.stage.changed();
  }

  pull(real) {
    this.real = real;
    this.running = true;
    this.pulledAt = performance.now() + SWING;
    this.measure('startup');
    this.run.say('You pull the lever. Something heavy moves in the wall.');
    // Without motion they are all up at once
    if (this.page.stage.calm) this.over();
  }

  over() {
    this.running = false;
    if (this.real) say(this.note, REAL);
    this.run.say(this.real ? 'All four doors, at real speed. Did you blink?' : 'The last door is up. He has had time to read the plaque.');
  }

  /** How far the race is, in the agents' own milliseconds; less than nothing until somebody pulls the lever. */
  ran(still) {
    if (still) return Infinity;
    if (this.pulledAt === undefined) return -1;
    return (performance.now() - this.pulledAt) / (this.real ? 1 : SLOW);
  }

  draw(t, still) {
    const { page, layers, wisp, metric } = this;
    const { w, h, s, W, sheets: [P] } = layers.begin();
    const show = SHOWS[metric];
    const small = w < 760;
    const box = page.boxOf(this.stage, this.box);
    const stage = { x: box.x / s, y: box.y / s, w: box.w / s, h: box.h / s };
    const { values } = BENCH[metric];
    const all = bays(stage, small).map((bay) => ({ ...bay, value: values[bay.agent] }));
    const cols = small ? 2 : 4;
    const age = performance.now() - this.shownAt;
    const at = {
      all, stage, small, cols, across: stage.w / cols, metric, t, still, age,
      run: this.ran(still), real: this.real, grow: still ? 1 : ease(clamp(age / GROW, 0, 1)),
    };
    wisp.fly(w, h, t, still);

    // What moves is lit by itself, on top of a hall that rests
    const lamps = show.light(at);
    this.room.dark = show.dark;
    this.room.show(P, t, [metric, stage.x, stage.y, stage.w, stage.h], (R) => hall(R, W, at, show.behind), lamps.filter(({ rests }) => rests));
    for (const one of lamps) if (!one.rests) kindle(P, this.room.day, one);
    kindle(P, this.room.day, wisp.light(s, 44));

    show.draw(P, at);
    const signs = all.map((bay) => sign(P, bay, at));
    wisp.draw(P, s, t);
    layers.show();
    this.write(signs, at, s);
    if (this.running && at.run > LAST) this.over();
  }

  /** What is written on the signs, and what else is in type. */
  write(signs, at, s) {
    const { metric, t, still, stage } = at;
    const letters = metric === 'editing' && !still;
    const part = { x: 0, y: stage.y * s, w: this.box.clientWidth, h: stage.h * s };
    this.layers.keep(0, [metric, letters && t, ...signs.map(({ value }) => value), stage.y], (g) => {
      for (const one of signs) engrave(g, one, metric, s);
      if (metric === 'memory') for (const { text, x, y } of marks(at)) chalk(g, text, x * s + 6, y * s, at.small ? 12 : 14);
      if (letters) typing(g, at, s);
    }, part);
  }
}

/** The hall by day. */
function hall(P, W, at, behind) {
  const { all, stage, cols, across, small, metric } = at;
  bricks(P, 0, 0, W, P.h, 'hall', { wide: 30, high: 13, seed: 4 });
  if (behind) for (const bay of all) arch(P, bay.mid, bay.floor, bay.half, bay.tall, 'hall', behind(bay), 7);
  else chasm(P, at);
  for (let i = 0; i < all.length; i += cols) {
    const { top, floor } = all[i];
    paving(P, floor, FRONT, 'hall');
    if (behind && !small) for (let k = 0; k <= cols; k += 1) pillar(P, Math.round(stage.x + across * k), top - 10, floor + 3, 'hall', 6);
  }
  if (metric === 'idle' || metric === 'editing') furnish(P, at);
}

const GOLD = ramp('YzZ');
const IRON = ramp('sDx');

/** The sign in front of a door. Returns where it is, in dots, and what it says. */
function sign(P, { agent, mid, floor, value }, { across, metric, run }) {
  const w = Math.min(Math.round(across - 8), 70);
  const x = Math.round(mid - w / 2);
  const y = floor + 14;
  P.rect(x - 1, y + 17, w + 2, 3, INK.k);
  P.box(x, y, w, 18, agent ? IRON : GOLD, INK.K);
  for (const [i, j] of [[2, 2], [w - 4, 2], [2, 14], [w - 4, 14]]) {
    P.rect(x + i, y + j, 2, 2, INK.K);
    P.dot(x + i, y + j, INK.W);
  }
  // It counts along until its door is up
  const counting = metric === 'startup' && run >= 0 && raised(run, value) < 1;
  return { agent, x, y, w, value: counting ? Math.round(run) : value };
}

function engrave(g, { agent, x, y, w, value }, metric, s) {
  const { unit, digits } = BENCH[metric];
  const figure = value.toFixed(digits) + (unit === '%' ? '%' : ` ${unit}`);
  g.textBaseline = 'middle';
  g.fillStyle = agent ? '#fff6d8' : '#22130a';
  if (w * s > 230) {
    g.font = `700 18px ${FONT.text}`;
    g.textAlign = 'left';
    g.fillText(AGENTS[agent], x * s + 20, (y + 9.4) * s);
    g.font = `800 ${metric === 'memory' ? 22 : 25}px ${FONT.text}`;
    g.textAlign = 'right';
    g.fillText(figure, (x + w) * s - 18, (y + 9.4) * s);
    return;
  }
  g.textAlign = 'center';
  g.font = `700 15px ${FONT.text}`;
  g.fillText(AGENTS[agent], (x + w / 2) * s, (y + 5) * s);
  g.font = `800 19px ${FONT.text}`;
  g.fillText(figure, (x + w / 2) * s, (y + 12.4) * s);
}

function chalk(g, text, x, y, size) {
  g.font = `600 ${size}px ${FONT.code}`;
  g.textAlign = 'left';
  g.textBaseline = 'middle';
  g.fillStyle = '#07070d';
  g.fillText(text, x, y + 2);
  g.fillStyle = '#ffd98a';
  g.fillText(text, x, y);
}
