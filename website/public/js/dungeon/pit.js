// Floor 3: three monsters that live in every old codebase, and a fight with each
// that is told on the app's own screen. See docs/distribution/website.md *The page*.
import { Layers } from '../layers.js';
import { CREST } from '../mascots.js';
import { dial, say } from '../page.js';
import { INK, shades } from '../paints.js';
import { clamp, ease, lerp, pickInk, rnd } from '../pixels.js';
import { Creature, GONE, print, scatter } from './code.js';
import { RISE, embers, sconce } from './fire.js';
import { flameOf, friend, guide, under } from './folk.js';
import { HUE, Room, kindle, lamp } from './light.js';
import { GRID, LAIR, MONSTERS, SOLE } from './monsters.js';
import { SPEECH, bubble } from './speech.js';
import { STONE, arch, bricks, moss, paving } from './stone.js';
import { Wisp, scratch } from './wisp.js';

const FOES = {
  one: {
    verb: 'Deciphering', seconds: 21, scratched: '// i <= n ?',
    draft: 'Search says 21 results. It only ever shows 20.',
    met: 'Something with a lot of legs is counting itself.',
    beaten: 'Off-by-One falls apart. Number 21 would like to thank you.', thanks: 'present!',
  },
  two: {
    verb: 'Charting', seconds: 34, scratched: "// can't reproduce",
    draft: 'test_empty passes on its own and fails with the others.',
    met: 'There is nothing here. There was nothing here a second ago either.',
    beaten: 'You pull off the sheet. It was one shared list the whole time.', thanks: 'it was only me',
  },
  three: {
    verb: 'Sprouting', seconds: 27, scratched: '// ours? theirs?',
    draft: 'git merge left a mess in settings.py. We need both sides.',
    met: 'Two heads. They stop arguing for a moment, to look at you.',
    beaten: 'The heads agree. There is only one of them now.', thanks: '5 it is',
  },
};

/** When each line of a fight comes onto the screen, in ms, and when the blow lands. */
export const STEPS = [0, 800, 2100, 3500, 3700, 4900, 5800, 6300];
export const BLOW = 3700;

/** How far a fight is after `ms`, for one that the app says took so many `seconds`. */
export function progress(ms, seconds) {
  return {
    step: STEPS.filter((at) => ms >= at).length,
    took: Math.min(seconds, Math.round((ms / STEPS.at(-1)) * seconds)),
  };
}

/**
 * Where everything is, for a `ring` of this box in dots of `s` pixels in a scene
 * `H` dots high. The lair is in pixels, the rest in dots.
 */
export function plan(ring, small, s, H) {
  const ground = Math.round(ring.y + ring.h) - (small ? 24 : 29);
  const top = Math.round(ring.y);
  const middle = Math.round(ring.x + ring.w / 2);
  const k = Math.min((ring.w * s) / LAIR.w, (ring.h * s - (small ? 72 : 226)) / LAIR.h, 1.1);
  const gap = clamp(Math.floor((ring.w - 26) / 3.2), 24, 33);
  const half = Math.min(12, (gap - 8) >> 1);
  return {
    small, ground, middle,
    lair: { x: (ring.x + ring.w / 2) * s - (LAIR.w / 2) * k, y: ground * s - SOLE * k + 6, k },
    crest: { x: Math.round(ring.x) + (small ? 17 : 19), y: Math.min(H - 3, ground + (small ? 21 : 26)) },
    door: { half: Math.min(58, Math.round(ring.w / 2) - 7), tall: Math.min(small ? 96 : 138, ground - top - (small ? 8 : 34)) },
    // Four arches for four friends
    balcony: small ? undefined : { y: top + 25, gap, arch: half, half: Math.floor(gap * 1.5) + half + 7 },
    scratched: { x: ring.x * s + (ring.w * s) / 2 - 70, y: (small ? ring.y + 5 : top + 39) * s },
  };
}

/** How long a monster can do without being printed again: there is a lot of it. */
const REPRINT = 120;
/** When something small has got out from under the pieces, how long it walks, and how long it talks. */
const OUT = 1300;
const STROLL = 2200;
const THANKS = 9000;
/** How long he is glad after a blow. */
const JOY = 3200;

export class Pit {
  constructor(page, section, run) {
    this.page = page;
    this.run = run;
    this.box = section.querySelector('.scene');
    this.ring = section.querySelector('.ring');
    this.screen = section.querySelector('.screen');
    this.button = section.querySelector('[data-fight]');
    this.shown = [...section.querySelectorAll('[data-beast]'), ...section.querySelectorAll('[data-tale]'), ...section.querySelectorAll('[data-entry]')];
    this.layers = new Layers(page, this.box);
    this.room = new Room([0.15, 0.15, 0.28]);
    this.wisp = new Wisp(page, this.box);
    this.monster = new Creature(GRID.cols, GRID.rows, GRID.x, GRID.y);
    /** Where the Heisenbug floats, and how hard it is being looked at. */
    this.haunt = { x: 380, seen: 0 };
    this.foe = 'one';
    this.foughtAt = undefined;
    this.press = dial(section, 'foe', (foe) => this.meet(foe));
    this.button.addEventListener('click', () => this.fight());
    page.stage.play(this.box, 15, (t, still) => this.draw(t, still), section);
  }

  meet(foe) {
    this.page.forget('fight');
    this.foe = foe;
    this.foughtAt = undefined;
    this.printed = undefined;
    this.haunt = { x: 380, seen: 0 };
    this.run.say(FOES[foe].met);
    this.tell({ step: 0, took: 0 });
    this.page.stage.changed();
  }

  fight() {
    const { page, foe, run } = this;
    const { seconds, beaten } = FOES[foe];
    this.foughtAt = performance.now();
    this.won = false;
    run.say('He goes in. You stay up here and read.');
    const go = () => {
      const ms = page.stage.calm ? Infinity : performance.now() - this.foughtAt;
      if (ms > BLOW && !this.won) {
        this.won = true;
        run.beat(foe);
        run.say(beaten);
      }
      const now = progress(Math.min(ms, STEPS.at(-1)), seconds);
      this.tell(now);
      if (now.step < STEPS.length) page.later('fight', 90, go);
    };
    go();
    page.stage.changed();
  }

  /** Puts the screen, the bestiary and the button right. */
  tell({ step, took }) {
    const { foe, screen } = this;
    const { verb, draft } = FOES[foe];
    const fought = this.foughtAt !== undefined;
    const busy = fought && step < STEPS.length;
    this.press(foe);
    for (const one of this.shown) one.dataset.on = String([one.dataset.beast, one.dataset.tale, one.dataset.entry].includes(foe));
    screen.dataset.step = String(step);
    screen.querySelector('.leaf').dataset.on = String(!fought);
    screen.querySelector('.busy').dataset.on = String(busy);
    say(screen.querySelector('[data-verb]'), `${verb}…`);
    say(screen.querySelector('[data-took]'), `${took}s`);
    say(screen.querySelector('[data-draft]'), fought ? '' : draft);
    say(this.button, fought ? 'Fight it again' : 'Send him in');
  }

  draw(t, still) {
    const { page, layers, wisp, foe } = this;
    const { w, h, s, W, H, sheets: [back, front] } = layers.begin();
    const ring = page.boxOf(this.ring, this.box);
    const at = plan({ x: ring.x / s, y: ring.y / s, w: ring.w / s, h: ring.h / s }, w < 760, s, H);
    const { small, ground, middle, crest, door, balcony } = at;
    const age = this.foughtAt === undefined ? -Infinity : still ? Infinity : performance.now() - this.foughtAt;
    const fall = age - BLOW;
    wisp.fly(w, h, t, still);
    const torch = flameOf(crest.x, crest.y);
    const left = fall > OUT ? this.remains(at, fall - OUT, t, still) : undefined;
    if (foe === 'two' && fall <= 0) this.look(at, still);

    const lamps = [lamp(torch.x, torch.y, small ? 80 : 118, 1.12, HUE.fire, 0)];
    if (balcony) {
      for (const side of [-1, 1]) {
        lamps.push(lamp(middle + side * balcony.gap * 1.5, balcony.y - 8, 40, 0.75));
        lamps.push(lamp(middle + side * (door.half + 10), ground - 76, 58, 0.85, HUE.fire, side + 2));
      }
      lamps.push(lamp(middle, balcony.y - 8, 30, 0.5));
    }
    this.room.show(back, t, [ground, middle, balcony?.y], (P) => pit(P, W, H, at), lamps);
    const { day } = this.room;
    kindle(back, day, wisp.light(s, small ? 28 : 44));
    if (foe === 'two' && fall <= 0) kindle(back, day, lamp((at.lair.x + this.haunt.x * at.lair.k) / s, (at.lair.y + 330 * at.lair.k) / s, 74 * (1 - this.haunt.seen), 0.8, HUE.wisp));
    if (left) kindle(back, day, lamp(left.x, left.y - 8, 40, 0.95, HUE.wisp));
    if (balcony) for (const side of [-1, 1]) sconce(back, middle + side * (door.half + 7), ground - 72, true, t);

    const parts = this.drawMonster(at, torch, fall, t, still);
    this.write(at, ring, torch, parts, left, t, still);
    this.stand(front, at, age, left, t, still);
    wisp.draw(front, s, t);
    layers.show();
  }

  /** The Heisenbug knows when somebody's light is on it, and goes elsewhere. */
  look({ lair }, still) {
    const { haunt, wisp } = this;
    const [x, y] = [(wisp.x - lair.x) / lair.k, (wisp.y - lair.y) / lair.k];
    const near = !still && this.foughtAt === undefined && Math.hypot(x - haunt.x, (y - 330) * 0.8) < 215;
    haunt.seen += (Number(near) - haunt.seen) * (near ? 0.34 : 0.07);
    if (near && haunt.seen > 0.97) haunt.x = haunt.x > 320 ? 222 : 404;
    // It keeps to the middle once somebody has come for it
    if (still || this.foughtAt !== undefined) haunt.x += (320 - haunt.x) * (still ? 1 : 0.2);
    if (still || haunt.seen < 0.01) haunt.seen = Number(near);
  }

  /** The monster, or its pieces, on the canvas behind the words. Returns where its parts are, while it has any. */
  drawMonster({ lair }, torch, fall, t, still) {
    const { layers, monster, foe, wisp, haunt } = this;
    const { w, h, s } = layers.frame;
    const { shape, face, hit, pose } = MONSTERS[foe];
    if (fall >= GONE) {
      if (this.printed) layers.type(0, { x: 0, y: 0, w: 0, h: 0 });
      this.printed = undefined;
      return undefined;
    }
    const to = ({ x, y }) => [(x - lair.x) / lair.k, (y - lair.y) / lair.k];
    const light = to({ x: torch.x * s, y: torch.y * s - 20 * lair.k });
    const place = (part) => {
      const g = layers.type(0, part);
      g.translate(lair.x, lair.y);
      g.scale(lair.k, lair.k);
      return g;
    };
    if (fall > 60) {
      if (!this.pieces) {
        shape(monster, t, light, { x: haunt.x, seen: 0 });
        this.pieces = monster.pieces();
      }
      scatter(place({ x: 0, y: lair.y, w, h: h - lair.y }), this.pieces, fall, { hit, floor: SOLE + 8 });
      this.printed = 'in pieces';
      return undefined;
    }
    this.pieces = undefined;
    const struck = fall > 0;
    const seen = Math.round(haunt.seen * 8) / 8;
    const printed = [foe, w, h, lair.x, lair.y, struck, Math.floor(t / REPRINT), foe === 'two' && [seen, Math.round(haunt.x)]].join();
    if (printed === this.printed) return this.parts;
    this.printed = printed;
    const now = still ? pose : t;
    this.parts = shape(monster, now, light, { x: haunt.x, seen });
    // Its feelers and its heads reach a little outside its lair
    const g = place({ x: lair.x - 60, y: lair.y - 40, w: LAIR.w * lair.k + 120, h: LAIR.h * lair.k + 60 });
    print(g, monster, { flash: struck });
    if (!struck) face(g, this.parts, { dot: s / lair.k, torch: light, wisp: to(wisp), seen, t, awake: still || this.foughtAt !== undefined });
    return this.parts;
  }

  /** What is left of it, on its way over to him. */
  remains({ small, middle, ground, crest }, age, t, still) {
    const walk = clamp(age / STROLL, 0, 1);
    const k = ease(walk);
    const hop = walk < 1 ? 4 : 2;
    return {
      art: MONSTERS[this.foe].remains,
      x: Math.round(lerp(middle, crest.x + (small ? 42 : 54), k)),
      y: Math.round(lerp(ground + 4, crest.y - 2, k)),
      up: still ? 0 : Math.floor(Math.abs(Math.sin(t / (walk < 1 ? 110 : 260))) * hop),
      talks: walk === 1 && (still || age < THANKS),
    };
  }

  /** What is scratched into the wall, what they say, and the sparks off the torch. */
  write({ small, scratched, lair, crest }, ring, torch, parts, left, t, still) {
    const { layers, wisp, foe } = this;
    const { w, s } = layers.frame;
    const [x, y] = [torch.x * s, torch.y * s];
    const top = Math.max(0, Math.min(ring.y - 24, y - 26 - RISE));
    const g = layers.type(1, { x: 0, y: top, w: Math.min(w, ring.x + ring.w + 60), h: crest.y * s - top });
    scratch(g, FOES[foe].scratched, scratched.x, scratched.y, [
      { x: wisp.x, y: wisp.y, reach: 170, strength: 0.9 },
      { x, y, reach: 150, strength: 0.4 },
    ], { tilt: -0.03 });
    if (parts) {
      const told = this.says(parts, t);
      if (told) bubble(g, told.text, lair.x + told.x * lair.k, lair.y + told.y * lair.k, { room: w, ...told });
    }
    embers(g, x, y - 26, t, small ? 8 : 16);
    if (left?.talks) bubble(g, FOES[foe].thanks, left.x * s + 40, (left.y - left.art.length) * s - SPEECH.h - 16, { room: w, lean: -0.8, colour: '#b5dc6a' });
  }

  /** What the monster says for itself: where, in its own space, and on what colour of paper. */
  says({ rows, x, heads }, t) {
    const n = Math.floor(t / 1900);
    const fought = this.foughtAt !== undefined;
    if (this.foe === 'two') {
      if (fought) return { text: 'no fair', x: 320, y: 20 };
      return this.haunt.seen > 0.5
        ? { text: 'test_empty ok', x, y: 300, colour: '#b5dc6a' }
        : { text: 'test_empty FAIL', x, y: 22, colour: '#ffb3a6' };
    }
    if (fought) return undefined;
    if (this.foe === 'three') {
      const q = n % 2;
      const [headX, headY] = heads[q];
      return { text: `RETRIES = ${q ? 3 : 5}`, x: headX + (q ? 14 : -14), y: headY - 150, colour: q ? '#ffc391' : '#b8d4ff' };
    }
    if (n % 3 === 2) return { text: 'wait', x: rows.at(-1)[0] + 6, y: -36, colour: '#ffd98a' };
    return { text: n % 3 ? 'all here!' : '18, 19, 20,', x: rows[0][0] + 96, y: 424, lean: -1.7 };
  }

  /** Crest, his friends, and whoever has changed sides. */
  stand(P, { small, middle, crest, balcony }, age, left, t, still) {
    const fall = age - BLOW;
    const joy = fall > 0 && fall < JOY;
    // He takes a run at it
    const charge = fall <= 0 ? clamp((fall + 500) / 420, 0, 1) : 0;
    let art = CREST.right;
    if (joy) art = CREST.arms;
    else if (!still && Math.floor(t / 310) % 13 === 0) art = CREST.shut;
    const up = joy ? Math.abs(Math.sin(fall / 120)) * 5 : Math.sin(charge * Math.PI) * 12;
    guide(P, crest.x + Math.round(charge * 12), crest.y, t, { art, up: Math.floor(up) });
    if (left) {
      const half = left.art[0].length >> 1;
      under(P, left.x, left.y, half);
      P.art(left.art, INK, left.x - half, left.y - left.art.length + 1 - left.up);
    }
    if (small) return;
    ['twin', 'gem', 'bloom', 'sprout'].forEach((who, i) => {
      friend(P, who, Math.floor(middle - balcony.gap * 1.5 - 8.5) + i * balcony.gap, balcony.y + 1, t, i, { still, joy });
    });
  }
}

const DOORWAY = shades('#241f38', '#171424', '#0d0b16');
const ARCH = shades('#6b5a80', '#463b5c', '#2b243d');
const BONE = ['KK...KK', 'KwKKKwK', '.KwwwK.', 'KwKKKwK', 'KK...KK'];
const PEBBLE = ['.KK.', 'KwvK', '.KK.'];

/** The pit by day: a way in for something big, a balcony to watch from, and what the last visitors left. */
function pit(P, W, H, { small, ground, middle, door, balcony }) {
  const stone = STONE.pit;
  bricks(P, 0, 0, W, H, 'pit', { wide: 22, high: 10, seed: 6 });
  moss(P, 0, 10, W, ground - 20, (W * ground) / 1400, 6);
  paving(P, ground, H - ground, 'pit');
  arch(P, middle, ground, door.half, door.tall, 'pit', (x, y) => pickInk(DOORWAY, Math.abs(x - middle) / 26 + (ground - y) / 70, x, y), 7);
  if (balcony) {
    const { y: ledge, gap, arch: half, half: wide } = balcony;
    for (let i = 0; i < 4; i += 1) arch(P, Math.round(middle - gap * 1.5) + i * gap, ledge, half, half + 13, 'pit', (x, y) => pickInk(ARCH, (ledge - y) / 11, x, y), 3);
    P.rect(middle - wide, ledge, wide * 2 + 1, 9, INK.K);
    for (let x = 1 - wide; x < wide; x += 1) {
      const block = Math.floor((x + wide - 1) / 11);
      const seam = (x + wide - 1) % 11 < 1 ? 2.4 : 0;
      for (let y = 0; y < 7; y += 1) P.dot(middle + x, ledge + 1 + y, y < 2 ? stone[0] : pickInk(stone, 1 + y * 0.3 + seam + rnd(block, 4), x, y));
    }
  }
  for (const [x, long] of small ? [[8, 40]] : [[W - 14, 60], [W - 24, 34]]) chain(P, x, long, stone);
  for (let i = 0; i < W / 26; i += 1) P.art(i % 3 ? PEBBLE : BONE, INK, Math.floor(rnd(i, 71) * W), ground + 5 + Math.floor(rnd(i, 72) * (H - ground - 8)));
}

function chain(P, x, long, stone) {
  for (let y = 0; y < long; y += 5) {
    P.rect(x - 1, y, 3, 4, INK.K);
    P.dot(x, y + 1, stone[1]);
    P.dot(x, y + 2, stone[3]);
  }
  P.disc(x, long + 2, 4, INK.K);
  P.disc(x, long + 2, 3, stone[2]);
  P.disc(x, long + 2, 1, INK.K);
}
