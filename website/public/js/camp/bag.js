// His things, laid out on a blanket. One that is picked up has its label read;
// packing sends them all into a bag that weighs what he weighs.
// See docs/distribution/website.md *The page*.
import { CREST } from '../mascots.js';
import { dial, lay, say } from '../page.js';
import { FONT, INK, SEAM, TINT, ramp } from '../paints.js';
import { Pix, clamp, ease, ink, lerp, pickInk, rnd } from '../pixels.js';
import { within } from '../stage.js';
import { tuft } from './nature.js';
import { THING, THINGS, rucksack } from './things.js';

const NAMES = Object.keys(THINGS);
/** From one thing setting off to the next, and how long each is in the air, in ms. */
const NEXT = 95;
const FLIGHT = 460;
/** By when the last of them has landed. */
const ALL_IN = NAMES.length * NEXT + FLIGHT;

/** How far into the bag a thing is, from 0 to 1, `age` ms after somebody said so and with `turn` others before it. */
export function packedBy(age, turn, into) {
  const flown = clamp((age - turn * NEXT) / FLIGHT, 0, 1);
  return into ? flown : 1 - flown;
}

/** How far the bag is pushed down by something that set off `age` ms ago. */
export const squashedBy = (age) => (age > 420 && age < 640 ? 2.4 * (1 - (age - 420) / 220) : 0);

export class Bag {
  constructor(camp, section) {
    this.camp = camp;
    this.spread = section.querySelector('.spread');
    this.canvas = this.spread.querySelector('canvas');
    this.cards = section.querySelectorAll('[data-card]');
    this.note = section.querySelector('.cloth');
    this.packers = section.querySelectorAll('[data-pack]');
    this.bag = this.spread.querySelector('[data-pack]');
    this.things = NAMES.map((name) => ({ name, button: this.spread.querySelector(`[data-gear=${name}]`), up: 0, ...painted(name) }));
    this.packed = false;
    this.since = -Infinity;
    this.press = dial(section, 'gear', (name) => this.pickUp(name));
    this.pickUp('map');
    for (const button of this.packers) button.addEventListener('click', () => this.pack(!this.packed));
    camp.stage.play(section.querySelector('.scene'), 0, () => this.drawBlanket(section.querySelector('.scene')));
    camp.stage.play(this.canvas, 24, (t, still) => this.draw(t, still));
  }

  pickUp(name) {
    if (this.packed) this.pack(false);
    this.held = name;
    this.press(name);
    for (const card of this.cards) card.dataset.on = card.dataset.card === name;
    this.camp.stage.changed();
  }

  pack(into) {
    this.packed = into;
    this.since = performance.now();
    const label = into ? 'Tip it out' : 'Pack it all';
    for (const button of this.packers) {
      if (button === this.bag) button.setAttribute('aria-label', label);
      else say(button, label);
    }
    say(this.note, into ? 'All of it, and still 12.30 MiB at idle. He is in there too.' : 'Go on. See what it weighs.');
    this.camp.stage.changed();
  }

  drawBlanket(canvas) {
    const { g, s, W, H } = this.camp.paper(canvas);
    lay(g, blanket(W, H), s);
  }

  draw(t, still) {
    const { canvas, bag, things } = this;
    const { g, s, P } = this.camp.paper(canvas);
    const [mouseX, mouseY] = within(canvas, this.camp.pointer);
    const fine = s < 4;
    /** Where a button's thing lies, in dots. */
    const at = (button) => [(button.offsetLeft + button.offsetWidth / 2) / s - 17, button.offsetTop / s + (fine ? 3 : 4)];
    const [bagX] = at(bag);
    const bagY = Math.round((bag.offsetTop + bag.offsetHeight) / s) - (fine ? 37 : 39);
    const age = still ? Infinity : t - this.since;

    const flying = [];
    let squash = 0;
    let inside = 0;
    things.forEach((thing, i) => {
      const { name, button, picture, shadow, dent } = thing;
      const [x, y] = at(button);
      const held = this.held === name;
      const over = mouseX >= button.offsetLeft && mouseX < button.offsetLeft + button.offsetWidth
        && mouseY >= button.offsetTop && mouseY < button.offsetTop + button.offsetHeight;
      let up = over ? 0.55 : 0;
      if (held) up = 1;
      thing.up = still ? up : thing.up + (up - thing.up) * 0.25;

      const turn = this.packed ? i : things.length - 1 - i;
      const gone = packedBy(age, turn, this.packed);
      if (this.packed) squash = Math.max(squash, squashedBy(age - turn * NEXT));
      if (gone > 0.1) P.paste(dent, Math.round(x), Math.round(y));
      if (gone === 1) {
        inside += 1;
      } else if (gone > 0) {
        flying.push([picture, lerp(x, bagX, ease(gone)), lerp(y, bagY - 6, ease(gone)) - Math.sin(gone * Math.PI) * 34]);
      } else {
        const lift = Math.round(thing.up * 5 + (held && !still ? Math.sin(t / 420) * 0.9 : 0));
        const wobble = over && !held && !still ? Math.round(Math.sin(t / 70)) : 0;
        if (shadow) P.paste(shadow, x + 2 + lift * 0.7, y + 2 + Math.min(1, lift));
        P.paste(picture, x + wobble, shadow ? y - lift : y);
      }
    });

    // The scale under the bag, which never has much to say
    const X = Math.round(bagX);
    P.box(X - 3, bagY + 37, 41, 8, SCALE, INK.K);
    P.rect(X + 4, bagY + 38, 27, 6, INK.K);
    P.rect(X, bagY + 36, 34, 1, INK.K);
    for (const [picture, x, y] of flying) P.paste(picture, x, y);
    if (this.packed && inside === things.length) stowaway(P, X + 8, bagY + 6, age - ALL_IN - 60, t);
    rucksack(P, X + 1, bagY - 1, squash);
    lay(g, P, s);

    g.fillStyle = '#9ff0b4';
    g.font = `700 ${fine ? 12 : 16}px ${FONT.code}`;
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    g.fillText('12.30 MiB', (X + 17.5) * s, (bagY + 41.3) * s);
    g.textAlign = 'left';
  }
}

const SCALE = ramp('sDx');

/** Crest comes up out of the bag he has just packed, `age` ms after the last thing went in. */
function stowaway(P, x, y, age, t) {
  if (age < 0) return;
  const out = clamp(age / 360, 0, 1);
  let art = age < 1900 ? CREST.arms : CREST.rest;
  if (Math.floor(t / 360) % 9 === 0) art = CREST.shut;
  P.mascot(art, x, y - Math.round(ease(out) * 20 + Math.sin(out * Math.PI) * 5), 1, TINT.crest, SEAM);
}

const SHADE = ink('#b59c66');
const DENT = [ink('#dcc791'), ink('#c4ab74')];

/** A thing's picture, its shadow on the wool, and the dent it leaves there. Somebody has eaten the sandwich, so it has neither. */
function painted(name) {
  const [w, h] = THING;
  const picture = new Pix(w, h);
  THINGS[name](picture);
  const dent = new Pix(w, h);
  if (name === 'sandwich') return { picture, dent };
  const shadow = new Pix(w, h);
  for (let y = 0; y < h; y += 1) {
    for (let x = 0; x < w; x += 1) {
      if (!picture.at(x, y)) continue;
      const edge = [[1, 0], [-1, 0], [0, 1], [0, -1]].some(([a, b]) => !picture.at(x + a, y + b));
      shadow.dot(x, y, SHADE);
      dent.dot(x, y, DENT[edge ? 1 : 0]);
    }
  }
  return { picture, shadow, dent };
}

const LAWN = ramp('hii');
const WOOL = ['#f6e9c4', '#ecdcb2', '#dfcb98', '#cdb67f'].map(ink);
/** The stripes at both ends: how far in each begins, how wide it is, and its wool. */
const STRIPES = [[4, 8, ramp('gh')], [13, 2, ramp('yz')], [16, 7, ramp('tT')], [24, 2, ramp('yz')], [27, 6, ramp('cV')], [35, 1, ramp('nN')]];

/** A wool camp blanket spread on the grass: its weave, its folds, its stripes and its fringe. */
function blanket(W, H) {
  const P = new Pix(W, H);
  for (let y = 0; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) P.dot(x, y, pickInk(LAWN, 0.6 + (rnd(x >> 1, y >> 1) - 0.5) * 1.1, x, y));
  }
  for (let i = 0; i < W / 4; i += 1) {
    tuft(P, rnd(i, 3) * W, i % 2 ? rnd(i, 4) * 9 : H - 7 + rnd(i, 5) * 8, INK.g, i % 3 === 0);
  }
  for (let x = 0; x < W; x += 1) {
    const top = 9 + Math.round(Math.sin(x * 0.021) * 1.6 + Math.sin(x * 0.007 + 2) * 1.4);
    const end = H - 10 + Math.round(Math.sin(x * 0.018 + 1) * 1.6 + Math.sin(x * 0.009) * 1.4);
    const gap = x % 3 === 2;
    for (let j = 1; j < 5 && !gap; j += 1) {
      P.dot(x, top - j, j === 4 ? INK.v : INK.w);
      P.dot(x, end + j, j === 4 ? INK.e : INK.w);
    }
    P.dot(x, end + (gap ? 1 : 5), INK.j);
    for (let y = top; y <= end; y += 1) {
      const fold = Math.sin(x * 0.031 + y * 0.012) * Math.sin(y * 0.043 - x * 0.008) * 0.75 + Math.sin((x + y * 2.4) * 0.017) * 0.4;
      const weave = ((x + (y & 1)) & 1) * 0.16 + (y % 4 === 0 ? 0.22 : 0);
      const edge = Math.min(y - top, end - y);
      const stripe = STRIPES.find(([from, wide]) => edge >= from && edge < from + wide);
      let c = pickInk(WOOL, 1 + fold * 0.8 + weave, x, y);
      if (stripe) c = pickInk(stripe[2], 0.45 + fold * 0.55 + weave, x, y);
      if (!edge) c = INK.v;
      P.dot(x, y, c);
    }
  }
  return P;
}
