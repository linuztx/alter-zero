// The benchmark as a campground. Four campers, and whatever a tab asks about is
// drawn to the same scale on all four sites: how fast they pitch, what they
// carry, how they sleep and what they burn.
// See docs/distribution/website.md *The page*.
import { AGENTS, BENCH } from '../facts.js';
import { FONT, INK, SEAM, TINT, ramp } from '../paints.js';
import { CREST } from '../mascots.js';
import { dial, kept, lay, say } from '../page.js';
import { Pix, clamp, grain, ink, mixInk, pickInk, rnd } from '../pixels.js';
import { bundlesOf } from './mules.js';
import { FIR, fir, swell, tuft } from './nature.js';
import { CLOTH, bundle, flames, hankie, logs, mule, tent } from './props.js';
import { snore } from './trail.js';

/** How many times slower than life the race is run, unless somebody asks for the real thing. */
const SLOW = 10;
/** From the whistle to the start, in ms. */
const READY = 200;
/** Whose tent is whose, in the order of `AGENTS`. */
const CLOTHS = [CLOTH.orange, CLOTH.blue, CLOTH.plum, CLOTH.olive];
/** How high the terrace is under a camper's feet, in dots, and how much room is left over their heads for the lights. */
const GROUND = 28;

/** An agent's result, as it stands on its sign. */
export const figure = (metric, agent, value = BENCH[metric].values[agent]) => {
  const { unit, digits } = BENCH[metric];
  return value.toFixed(digits) + (unit === '%' ? unit : ` ${unit}`);
};

/** How big an agent's result is drawn when the greatest of them gets `room`. */
export const toScale = (metric, agent, room) => (BENCH[metric].values[agent] / Math.max(...BENCH[metric].values)) * room;

const listed = (picture, joint = ' ') => (metric) => `${picture}: ${AGENTS.map((name, i) => name + joint + figure(metric, i)).join(', ')}.`;

/** What each tab's picture shows, for somebody who can't see it, and what is said about it. The race has more to say as it goes. */
export const TABS = {
  startup: { seen: listed('Four tents going up, to scale', ' in ') },
  memory: {
    seen: listed('Four tents and what each camper carries, to scale'),
    note: 'What each one carries while it waits for you. A bundle is 12.3 MiB, same as on the hill.',
  },
  idle: {
    seen: listed('Four tents at night and how loudly each camper snores, to scale'),
    note: 'Quiet hours. Every Z is work done while nobody asked for any. Site 1 sleeps in silence.',
  },
  editing: {
    seen: listed('Four tents and how high each camper\'s fire burns, to scale'),
    note: 'The fire each one needs while you type, paste and delete a message. Ours is a match.',
  },
};

/** How far up a slow tent is when `share` of its time has gone: it sags, gets halfway, slips and starts again. */
export function pitched(share) {
  if (share >= 1) return 1;
  if (share < 0.2) return 0.1 + share * 0.3;
  if (share < 0.62) return 0.16 + (share - 0.2) * 1.45;
  if (share < 0.7) return 0.77 - (share - 0.62) * 6.6;
  return 0.24 + (share - 0.7) * 2.3;
}

/** The Zs over a tent that snores `loud` dots high, each bigger than the one below it. */
export function snores(loud) {
  const zs = [];
  for (let up = 0, size = 3; up < loud; up += size + 3, size = Math.min(size + 1, 8)) {
    if (up + size <= loud + 3) zs.push({ up, size, thick: size > 5 ? 2 : 1 });
  }
  return zs;
}

export class Pitches {
  constructor(camp, section) {
    this.camp = camp;
    this.section = section;
    this.canvas = section.querySelector('.pitches');
    this.note = section.querySelector('.note');
    this.ground = kept();
    this.slow = SLOW;
    this.press = dial(section, 'metric', (metric) => this.show(metric));
    for (const button of section.querySelectorAll('[data-whistle]')) {
      button.addEventListener('click', () => this.blow(button.dataset.whistle === 'real' ? 1 : SLOW));
    }
    this.show('startup');
    camp.stage.play(this.canvas, 22, (t, still) => this.draw(t, still));
  }

  show(metric) {
    this.metric = metric;
    this.shown = performance.now();
    /** When the race starts; not yet, until it has been scrolled to. */
    this.off = undefined;
    this.press(metric);
    this.section.dataset.night = metric === 'idle';
    this.canvas.setAttribute('aria-label', TABS[metric].seen(metric));
    if (TABS[metric].note) say(this.note, TABS[metric].note);
    this.camp.stage.changed();
  }

  blow(slow) {
    if (this.metric !== 'startup') this.show('startup');
    this.slow = slow;
    this.off = performance.now() + READY;
    this.camp.stage.changed();
  }

  /** The race as it stands: how long it has been on, in its own milliseconds and in the visitor's. */
  race(t, still) {
    if (this.metric !== 'startup') return {};
    if (this.off === undefined && !still) {
      const { top, bottom, height } = this.canvas.getBoundingClientRect();
      if (top < innerHeight - height * 0.75 && bottom > 0) this.blow(this.slow);
    }
    const since = this.off === undefined ? -1 : t - this.off;
    const clock = still ? Infinity : since / this.slow;
    say(this.note, this.commentary(clock, still));
    return { clock, since: still ? Infinity : since };
  }

  commentary(clock, still) {
    const launch = 'From launch to your first typed letter on the screen';
    if (this.slow !== 1) return `${launch}${still ? '' : ', ten times slower than life'}.`;
    if (still) return 'At real speed the last one is up in half a second. He takes 19 ms.';
    const last = Math.max(...BENCH.startup.values);
    return clock > last + 30 ? 'That was all four at real speed: half a second for the last one, 19 ms for him.' : `${launch}.`;
  }

  draw(t, still) {
    const { metric } = this;
    const race = this.race(t, still);
    const { g, w, s, W, H, P } = this.camp.paper(this.canvas);
    // He has to be found at night too, so he is on a sheet that isn't dimmed
    const lit = this.camp.sheet('in the lamplight', W, H);
    const night = metric === 'idle';
    const columns = w < 700 ? 2 : 4;
    const rows = 4 / columns;
    const [wide, high] = [W / columns, H / rows];
    P.copy(this.ground([W, H, night], () => terraces(W, H, rows, night)));
    for (let row = 0; row < rows; row += 1) lights(P, Math.round(row * high) + 7, night, t);

    const signs = AGENTS.map((_, agent) => {
      const left = Math.round((agent % columns) * wide);
      const site = {
        agent, left, wide, high, small: wide < 70,
        floor: Math.round(high * (Math.floor(agent / columns) + 1)) - GROUND,
        middle: Math.round(left + wide / 2),
        age: still ? Infinity : t - this.shown,
      };
      this.camper(P, lit, site, race, t, still);
      return sign(P, site);
    });
    if (night) P.dim(DARKNESS, 0.3);
    P.paste(lit, 0, 0);
    lay(g, P, s);
    signs.forEach((box, agent) => {
      const value = BENCH[metric].values[agent];
      const soFar = metric === 'startup' && race.clock < value ? Math.max(0, Math.round(race.clock)) : value;
      write(g, box, s, agent, figure(metric, agent, soFar), metric === 'memory');
    });
  }

  /** One site: the tent, whoever sleeps in it, and what the tab asks about. */
  camper(P, lit, site, race, t, still) {
    const { metric } = this;
    const { agent, left, wide, high, floor, middle, small, age } = site;
    const night = metric === 'idle';
    let size = { half: 18, deep: 24, high: 29 };
    if (!agent) size = { half: 15, deep: 18, high: 25 };
    if (small) size = { half: 13, deep: 14, high: 21 };
    let x = middle - (agent ? 16 : 22);
    if (small) x = middle - 10;
    const home = { x, base: floor, cloth: CLOTHS[agent], ...size };

    if (metric === 'startup') {
      pitching(P, home, agent, race.clock, t);
    } else {
      // Whoever is busy at night breathes hard
      const breath = night && agent && !still ? Math.sin(t / 700 + agent) * Math.min(0.09, BENCH.idle.values[agent] * 0.04) : 0;
      tent(P, { ...home, up: 1 + breath, lit: !night });
    }
    if (!agent) {
      this.host(lit, middle + (small ? 13 : 17), floor, small ? 1 : 2, race, t);
    } else if (!small || metric !== 'memory') {
      const blink = night || Math.floor(t / 300 + agent * 5) % 14 === 0;
      mule(P, middle + (small ? 2 : 14), floor + 5, undefined, { t, seed: agent, blink, ear: Math.floor(t / 280 + agent * 3) % 19 === 0 });
    }

    if (metric === 'memory') {
      if (agent) stack(P, agent, middle - (small ? 20 : 22), floor, t, age);
      else hankie(P, middle - (small ? 6 : 7), floor);
    }
    if (metric === 'editing' && agent) {
      const tall = Math.max(2, toScale('editing', agent, high - 46)) * clamp(age / 700, 0.1, 1);
      const fire = middle - (small ? 16 : 26);
      logs(P, fire, floor + 4, 7);
      flames(P, fire, floor + 2, Math.round(4 + tall * 0.1), tall, t, agent);
    }
    if (night) {
      if (agent) snoring(lit, home.x + 2, floor - 32, snores(toScale('idle', agent, high - 64)), t, still);
      if (Math.floor(t / 300 + agent) % 6 === 0) {
        const now = Math.floor(t / 1800);
        P.dot(left + 8 + rnd(now, agent) * wide * 0.8, floor - 20 - rnd(agent, now) * 30, INK.Y);
      }
    }
  }

  /** Crest, at site 1, `u` dots to one of his. */
  host(P, x, floor, u, { clock, since }, t) {
    const { metric } = this;
    const won = clock >= BENCH.startup.values[0] && since < 1000;
    // With his tent up in no time he can have a nap while the others are at it
    const napping = since > 2600 && since < 6200 && this.slow !== 1;
    let art = metric === 'memory' ? CREST.left : CREST.right;
    if (Math.floor(t / 360) % 10 === 0) art = CREST.shut;
    if (won) art = CREST.arms;
    if (napping) art = CREST.asleep;
    if (metric === 'idle') art = CREST.squashed;
    const hop = won ? Math.round(Math.abs(Math.sin(t / 90)) * 6) : 0;
    const big = u > 1 ? 1 : 0;
    const y = floor + 5 - 12 * u + big;
    P.mascot(art, x - 5 * u + big, y - hop + (metric === 'idle' ? u : 0), u, TINT.crest, SEAM);
    if (metric === 'editing') {
      const [handX, handY] = [x + 13 * u, y + 5 * u];
      for (let i = 0; i < 3; i += 1) P.line(handX, handY + i, handX + 6, handY - 8 + i, i === 1 ? INK.L : INK.K);
      P.disc(handX + 6, handY - 9, 1, INK.T);
      flames(P, handX + 6, handY - 10, 1, 5 + Math.sin(t / 120), t, 2);
    }
    if (napping) {
      snore(P, x + 14 * u - 2, y - 3, 1);
      if (since > 3600) snore(P, x + 14 * u + 4, y - 10, 2);
    }
  }
}

/** A tent on its way up at `clock` ms, with somebody still inside it. */
function pitching(P, { x, base, half, ...home }, agent, clock, t) {
  const time = BENCH.startup.values[agent];
  const share = clamp(clock / time, 0, 1);
  const done = share === 1;
  let up = agent || done ? pitched(share) : 0.08;
  // It springs a little when it is tight
  if (done && clock - time < 26) up += Math.sin(((clock - time) / 26) * Math.PI) * 0.2;
  const struggling = agent && !done;
  const sway = struggling ? Math.sin(t / 90 + agent * 2) * (2 + share * 3) : 0;
  tent(P, { x, base, half, ...home, up: clamp(up, 0.08, 1.25), sway, lit: done });
  if (!struggling) return;
  const lump = x + Math.round(Math.sin(t / 260 + agent) * half * 0.5);
  if (share < 0.24) {
    P.disc(lump, base - 4, 3, INK.K);
    P.disc(lump, base - 4, 2, home.cloth[1]);
  }
  if (Math.floor(t / 120 + agent) % 3 === 0) P.dot(lump + 6, base - 12, INK.W);
}

/** Every bundle an agent carries, dropped one after the other when the tab is opened. */
function stack(P, agent, x, floor, t, age) {
  for (let i = 0; i < bundlesOf(agent); i += 1) {
    const row = Math.floor(i / 4);
    const drop = clamp((age - 120 - i * 26) / 260, 0, 1);
    const sag = Math.round(Math.sin(t / 600 + agent) * row * 0.16);
    bundle(P, x + (i % 4) * 6 + sag + (row % 2), Math.round(floor - 3 - row * 5 - (1 - drop) ** 2 * 60), i + agent * 7);
  }
}

function snoring(P, x, y, zs, t, still) {
  zs.forEach(({ up, size, thick }, i) => {
    const X = x + Math.round(Math.sin(i * 1.1 + t / 700) * (1 + i * 0.7));
    const Y = Math.round(y - up - (still ? 0 : Math.sin(t / 420 + i) * 0.8));
    P.rect(X, Y - size, size, thick, INK.W);
    for (let e = 0; e < thick; e += 1) P.line(X + size - 1 - e, Y - size + thick, X + thick - 1 - e, Y - thick, INK.W);
    P.rect(X, Y - thick + 1, size, thick, INK.W);
  });
}

const PAINTED = ramp('bNm');

/** The board at the front of a site. Returns where to write on it, in dots. */
function sign(P, { middle, floor, wide }) {
  const w = Math.min(Math.round(wide - 6), 68);
  const x = Math.round(middle - w / 2);
  const y = floor + 8;
  P.box(x, y, w, 18, PAINTED, INK.K);
  for (const post of [x + 3, x + w - 6]) P.rect(post, y + 18, 3, 5, INK.K);
  P.rect(x + 2, y + 8, w - 4, 1, INK.m);
  return { x, y, w };
}

function write(g, { x, y, w }, s, agent, value, long) {
  g.textBaseline = 'middle';
  g.fillStyle = agent ? '#fff6d8' : '#ffcf3f';
  if (w * s > 190) {
    g.font = `700 ${long ? 17 : 18}px ${FONT.text}`;
    g.textAlign = 'left';
    g.fillText(AGENTS[agent], x * s + 14, (y + 9.3) * s);
    g.font = `800 ${long ? 22 : 25}px ${FONT.text}`;
    g.textAlign = 'right';
    g.fillText(value, (x + w) * s - 14, (y + 9.3) * s);
  } else {
    g.textAlign = 'center';
    g.font = `700 15px ${FONT.text}`;
    g.fillText(AGENTS[agent], (x + w / 2) * s, (y + 5) * s);
    g.font = `800 19px ${FONT.text}`;
    g.fillText(value, (x + w / 2) * s, (y + 12.6) * s);
  }
  g.textAlign = 'left';
}

const BULBS = ramp('yoFUG');
const HALO = [[-2, 1], [4, 1], [1, -1], [1, 5], [-1, 3], [3, 3]];

/** Coloured lights on a wire across the whole campground. They are out at night. */
function lights(P, top, night, t) {
  const span = P.w / Math.max(2, Math.round(P.w / 82));
  const wire = (x) => top + 12 * (1 - ((((x / span) % 1) - 0.5) * 2) ** 2);
  for (let x = 0; x < P.w; x += 1) P.dot(x, wire(x), INK.q);
  for (let i = 0; i < Math.round(P.w / 9); i += 1) {
    const x = Math.round((i + 0.5) * 9);
    const y = Math.round(wire(x)) + 1;
    const on = !night && Math.floor(t / 900 + rnd(i, 3) * 9) % 7 !== 0;
    const colour = BULBS[i % BULBS.length];
    let glass = on ? colour : mixInk(colour, INK.q, 0.5);
    if (night) glass = INK.x;
    if (on) for (const [a, b] of HALO) if (grain(x + a, y + b) > 0.3) P.dot(x + a, y + b, mixInk(colour, INK.J, 0.62));
    P.rect(x, y, 3, 1, INK.K);
    P.rect(x, y + 1, 3, 3, glass);
    if (on) P.dot(x + 1, y + 1, INK.W);
  }
}

const DARKNESS = ink('#08162c');
const TURF = { day: ramp('hhiijJ'), night: ramp('ijJqq') };

/** The empty campground: a terrace to a row, in front of its trees, fading out at both sides. */
function terraces(W, H, rows, night) {
  const P = new Pix(W, H);
  const high = H / rows;
  for (let row = 0; row < rows; row += 1) {
    const edge = Math.round(high * (row + 1)) - 31;
    for (let i = 0, x = -3; x < W + 8; i += 1) {
      fir(P, Math.round(x), edge + 2, Math.round(high * (0.3 + rnd(i, row + 7) * 0.32)), night ? FIR.night : FIR.dusk, i + row * 70);
      x += 6 + rnd(i, 9) * 9;
    }
    for (let x = 0; x < W; x += 1) {
      const top = edge - 1 + Math.round(swell(x, 0.06, 0.9, row));
      P.dot(x, top, night ? INK.i : INK.g);
      for (let y = top + 1; y < edge + 31; y += 1) {
        P.dot(x, y, pickInk(night ? TURF.night : TURF.day, (y - top) * 0.15 + (rnd(x >> 1, y) - 0.5) * 0.8, x, y));
      }
    }
    for (let i = 0; i < W / 5; i += 1) {
      tuft(P, rnd(i, row + 1) * W, edge + 3 + rnd(i, row + 2) * 22, night ? INK.i : INK.g, i % 3 === 0);
    }
  }
  for (let y = 0; y < H; y += 1) {
    for (let x = 0; x < 13; x += 1) {
      if (grain(x, y) <= (x + 0.5) / 13) continue;
      P.dot(x, y, 0);
      P.dot(W - 1 - x, y, 0);
    }
  }
  return P;
}
