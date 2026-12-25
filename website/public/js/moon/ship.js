// The whole ship, cut in half: what alter-zero does, a room at a time, with
// Crest to show people round. See docs/distribution/website.md *The page*.
import { Layers, painting } from '../layers.js';
import { CREST } from '../mascots.js';
import { dial, say } from '../page.js';
import { INK } from '../paints.js';
import { Pix, rnd } from '../pixels.js';
import { boulder, dust, hills, shadow, skyline, space } from './ground.js';
import { hull } from './hull.js';
import { ALL } from './mission.js';
import { ROOMS, room } from './rooms.js';
import { wear } from './suits.js';

const NOTES = {
  one: 'You have been in one of them.',
  some: (n) => `You have been in ${n} of them.`,
  all: 'That was all fourteen. There is no basement.',
};

/** How many of the rooms they have been in, in words. */
export function visited(n) {
  if (n >= ALL.rooms) return NOTES.all;
  return n === 1 ? NOTES.one : NOTES.some(n);
}

/** How long he hops when somebody goes into another room, in ms. */
const HOP = 900;
/** Craters of [how far across, how far away, how wide], as `dust` takes them. */
const CRATERS = [[-3.4, 7, 0.54], [6, 13, 1.02], [-12, 20, 1.8], [15, 24, 2.4]];
const RIDGE = [[0, 9], [0.2, 4], [0.42, 8], [0.6, 3], [0.8, 9], [1, 5]];

export class Ship {
  constructor(page, section, mission) {
    [this.page, this.section, this.mission] = [page, section, mission];
    this.cards = [...section.querySelectorAll('[data-card]')];
    this.doors = [...section.querySelectorAll('.room')];
    this.count = section.querySelector('[data-visited]');
    this.layers = new Layers(page, section.querySelector('.hold .scene'));
    this.guide = new Layers(page, section.querySelector('.guide'));
    this.press = dial(section, 'room', (key) => this.enter(key));
    // Pointing is enough. A finger can't, so it has to press
    for (const door of this.doors) {
      const look = () => this.enter(door.dataset.room);
      door.addEventListener('pointerenter', ({ pointerType }) => { if (pointerType === 'mouse') look(); });
      door.addEventListener('focus', look);
    }
    painting(page, section.querySelector('.ground canvas'), (W, H, s) => this.ground(W, H, s), Math.ceil);
    this.enter(ROOMS[0]);
    page.stage.play(this.layers.box, 12, (t, still) => this.draw(t, still));
    page.stage.play(this.guide.box, 14, (t, still) => this.show(t, still));
  }

  enter(key) {
    if (key === this.room) return;
    [this.room, this.since] = [key, performance.now()];
    this.mission.enter(key);
    this.press(key);
    for (const card of this.cards) card.hidden = card.dataset.card !== key;
    say(this.count, visited(this.mission.rooms.size));
    this.page.stage.changed();
  }

  /** The boxes of some elements in dots, from the corner of `from`. */
  boxesOf(elements, from, s) {
    return elements.map((element) => {
      const box = this.page.boxOf(element, from);
      return Object.fromEntries(Object.entries(box).map(([side, v]) => [side, Math.round(v / s)]));
    });
  }

  ground(W, H, s) {
    const P = new Pix(W, H);
    const find = (selector) => this.boxesOf([...this.section.querySelectorAll(selector)].filter((element) => element.offsetWidth), this.section, s);
    const [rooms, words, [slate], [hold]] = [find('.room'), find('.ink'), find('.slate'), find('.hold')];
    const [left, right] = [Math.min(...rooms.map(({ x }) => x)), Math.max(...rooms.map(({ x, w }) => x + w))];
    const horizon = s === 3 ? 12 : 16;
    const foot = hold.y + hold.h - 3;
    space(P, 0, horizon + 14, { seed: 14, tall: 60 });
    const top = Float32Array.from({ length: W }, (_, x) => horizon + ((x - W / 2) / (W / 2)) ** 2 * 5);
    hills(P, top, skyline(W, RIDGE, 1.5, 17));

    const taken = words.map(({ x, y, w, h }) => [x - 6, y - 5, w + 12, h + 10]);
    taken.push([left - 8, rooms[0].y, right - left + 16, foot - rooms[0].y]);
    if (slate) taken.push([slate.x - 3, slate.y - 3, slate.w + 6, slate.h + 6]);
    // Dark words want ground without a speck on it
    const [x0, y0] = ['x', 'y'].map((side) => Math.min(...words.map((box) => box[side])));
    const [x1, y1] = [Math.max(...words.map(({ x, w }) => x + w)), Math.max(...words.map(({ y, h }) => y + h))];
    dust(P, {
      top, high: 320, back: 5, seed: 33, craters: 150, fall: 0.008, big: CRATERS,
      clear: taken, swept: [[x0 - 26, y0 - 17, x1 - x0 + 52, y1 - y0 + 40]], feather: 22,
    });
    for (let i = 0; i < W / 9; i += 1) {
      const [x, y] = [rnd(i, 90) * W, horizon + 20 + rnd(i, 91) * (H - horizon - 26)];
      const near = 0.7 + (y - horizon) / 130;
      if (taken.some(([a, b, w, h]) => x > a - 12 && x < a + w + 2 && y > b - 2 && y < b + h + 8)) continue;
      boulder(P, x, y, (3 + rnd(i, 92) * 5) * near, (2 + rnd(i, 93) * 3) * near);
    }
    // Over the ship it stays in sight while they scroll, and a shadow couldn't
    if (slate && slate.x + slate.w < left) shadow(P, slate.x + slate.w - 8, slate.y + slate.h - 1, 38, 2);
    shadow(P, left + 20, foot - 1, Math.min(150, W - left - 20), 5);
    hull(P, rooms, foot, s === 3);
    return P;
  }

  /** The rooms, with the light on wherever somebody has been. */
  draw(t, still) {
    const { s, sheets: [P] } = this.layers.begin();
    const places = this.boxesOf(this.doors, this.layers.box, s);
    const age = performance.now() - this.since;
    ROOMS.forEach((key, i) => {
      room(P, key, places[i].x, places[i].y, { t, still, age, now: key === this.room, lit: this.mission.rooms.has(key) });
    });
    this.layers.show();
  }

  /** Crest shows people round. */
  show(t, still) {
    const { H, sheets: [P] } = this.guide.begin();
    const age = performance.now() - this.since;
    const hop = still || age > HOP ? 0 : Math.sin((age / HOP) * Math.PI) * 13;
    const [x, y] = [30, H - 6];
    shadow(P, x + 2, y - 1, 58 - hop, 3);
    let face = hop > 3 ? CREST.arms : CREST.right;
    if (!still && Math.floor(t / 310) % 13 === 0) face = CREST.asleep;
    wear(P, 'crest', face, x, y - hop, 2);
    // His stick
    const way = still ? 0.5 : 0.5 + Math.sin(t / 900) * 0.04;
    const at = (i) => [x + 23 + i * Math.cos(way), y - 20 - hop - i * Math.sin(way)];
    for (let i = 0; i < 40; i += 1) P.rect(at(i)[0], at(i)[1] - 1, 1, 3, INK.K);
    for (let i = 0; i < 40; i += 1) P.dot(...at(i), i > 34 ? INK.t : INK.W);
    this.guide.show();
  }
}
