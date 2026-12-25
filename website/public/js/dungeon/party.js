// Floor 5: a whole codebase as the map of a dungeon. He walks it alone, or his
// friends split up and share it out. See docs/distribution/website.md *The page*.
import { Layers } from '../layers.js';
import { BLINK, CAST, CREST } from '../mascots.js';
import { dial, say } from '../page.js';
import { FONT, INK, SEAM, TINT } from '../paints.js';
import { clamp, ease, lerp, rnd } from '../pixels.js';
import { flames } from './fire.js';
import { under } from './folk.js';
import { HUE, Room, flicker, kindle, lamp } from './light.js';
import { Board, FINDS, THINGS } from './map.js';
import { STONE, bricks } from './stone.js';
import { Wisp } from './wisp.js';

/** How long a turn takes, and a step of his when the visitor leads him, in ms. */
const TURN = 42;
const STEP = 55;
/** How long a letter is on its way back to him. */
const LETTER = 900;

const SENDS = {
  alone: {
    told: 'He goes alone. It is a big place.',
    done: (turns) => `Eight places in ${turns} turns. His feet hurt.`,
  },
  split: {
    told: 'Four helpers run off in four directions. He stays with you.',
    done: (turns) => `Eight places in ${turns} turns. He never left the room.`,
  },
};

const ARROWS = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };

/** What the map is drawn in, from the dark to the light of a torch. */
const TONES = {
  '-': [150, 142, 178],
  '|': [150, 142, 178],
  '·': [120, 110, 142],
  '#': [146, 112, 84],
  '+': [255, 179, 71],
};
/** How much of a square can be made out before anybody has been there. */
const UNSEEN = { '·': 0, '#': 0.24 };
const BRIGHT = [255, 224, 160];
/** Light comes in steps, so that a square is written again only when somebody would see it. */
const STEPS = 10;

/**
 * How a square looks, as one number: 0 for nothing, then `STEPS` looks in the
 * dark, by how near the wisp is, and one more in the light, by how near a torch.
 */
function look(sign, seen, torch, wisp) {
  if (seen) return STEPS + 1 + Math.round(torch * STEPS);
  return Math.round(Math.max(wisp * 0.75, UNSEEN[sign] ?? 0.42) * STEPS);
}

const colours = new Map();
function colour(sign, looks) {
  const key = looks * 256 + sign.charCodeAt(0);
  if (!colours.has(key)) {
    const lit = Math.max(0, looks - STEPS - 1) / STEPS;
    const [red, green, blue] = TONES[sign].map((tone, i) => Math.round(lerp(tone, BRIGHT[i], lit * (i === 2 ? 0.6 : 0.75))));
    const clear = looks > STEPS ? 0.56 + lit * 0.44 : looks / STEPS;
    colours.set(key, `rgb(${red} ${green} ${blue} / ${clear.toFixed(2)})`);
  }
  return colours.get(key);
}

const STAR = ['...K...', '.KK1KK.', 'K11211K', '.K222K.', 'K11211K', '.KK1KK.', '...K...'];
const TICK = ['.......KK.', '......KGGK', '.KK..KGGK.', 'KGGKKGGK..', '.KGGGGK...', '..KGGK....', '...KK.....'];
const LETTER_ART = ['KKKKKKK', 'KWWWWWK', 'KWvvvWK', 'KWWWWWK', 'KWvvWWK', 'KWWWWWK', 'KKKKKKK'];

export class Party {
  constructor(page, section, run) {
    this.page = page;
    this.run = run;
    this.box = section.querySelector('.scene');
    this.map = section.querySelector('.map');
    this.note = section.querySelector('[data-note]');
    this.counts = [...section.querySelectorAll('[data-turns]')];
    this.places = [...section.querySelectorAll('[data-find]')];
    this.layers = new Layers(page, this.box);
    this.room = new Room([0.1, 0.1, 0.17]);
    this.wisp = new Wisp(page, this.box);
    /** How many turns each way of doing it took, once it has been tried. */
    this.took = {};
    dial(section, 'send', (kind) => this.send(kind));
    this.map.addEventListener('click', (event) => this.point(event));
    this.map.addEventListener('keydown', (event) => this.steer(event));
    page.stage.play(this.box, 16, (t, still) => this.draw(t, still), section);
  }

  /** The map for a page this wide. A new one begins in the dark. */
  open() {
    const name = this.map.offsetWidth < 900 ? 'tall' : 'wide';
    if (this.board?.name !== name) {
      this.page.forget('party');
      this.board = new Board(name);
      this.sent = '';
      this.busy = false;
      this.letters = [];
      this.tell();
    }
    return this.board;
  }

  /** Puts the numbers, the list and the note right. */
  tell(turn = 0) {
    const { board, took, sent, busy } = this;
    for (const count of this.counts) {
      const { turns: kind } = count.dataset;
      say(count, String(busy && kind === sent ? turn : took[kind] ?? '–'));
    }
    for (const place of this.places) place.dataset.on = String(board.found.has(place.dataset.find));
    if (took.alone && took.split) say(this.note, `Same map, same eight places. Alone it takes ${took.alone} turns, together ${took.split}.`);
    this.run.explore(board.percent);
  }

  send(kind) {
    const { page, run } = this;
    const board = this.open();
    const since = performance.now();
    board.send(kind);
    Object.assign(this, { sent: kind, busy: true, letters: [] });
    run.say(SENDS[kind].told);
    const go = () => {
      const now = performance.now();
      const turn = page.stage.calm ? board.turns : Math.min(board.turns, Math.floor((now - since) / TURN));
      for (const from of board.advance(turn)) this.letters.push({ from, at: now });
      if (turn === board.turns) {
        this.busy = false;
        this.took[kind] = turn;
        run.say(SENDS[kind].done(turn));
      } else {
        page.later('party', 60, go);
      }
      this.tell(turn);
    };
    go();
    page.stage.changed();
  }

  /** The visitor takes over: whoever was out looking has come home. */
  lead() {
    this.page.forget('party');
    this.sent = '';
    this.board.crew = [];
  }

  /** Walks him to where the visitor pressed. */
  point({ clientX, clientY }) {
    const { page } = this;
    const board = this.open();
    if (this.busy) return;
    const { left, top, width, height } = this.map.getBoundingClientRect();
    const column = clamp(Math.floor(((clientX - left) / width) * board.columns), 0, board.columns - 1);
    const row = clamp(Math.floor(((clientY - top) / height) * board.rows), 0, board.rows - 1);
    const to = board.nearest(board.square(column, row));
    if (to < 0) return;
    this.lead();
    const way = board.way(board.me, to);
    const go = () => {
      if (!way.length) return;
      this.step(way.shift());
      if (page.stage.calm) go();
      else page.later('party', STEP, go);
    };
    go();
  }

  /** The arrow keys walk him a step. A page scrolls with them too, but not from here. */
  steer(event) {
    const to = ARROWS[event.key];
    if (!to || event.ctrlKey || event.metaKey || event.altKey) return;
    event.preventDefault();
    const board = this.open();
    if (this.busy) return;
    this.lead();
    const next = board.me + to[0] + to[1] * board.columns;
    if (board.beside(board.me).includes(next)) this.step(next);
  }

  step(q) {
    const { board, run } = this;
    this.left = q % board.columns < board.me % board.columns;
    const fresh = board.step(q);
    const thing = board.things.get(q);
    const find = board.finds.get(q);
    if (thing) run.say(THINGS[thing][1]);
    if (find) run.say(fresh && board.found.size === board.finds.size ? 'That is all eight, and you did it on foot.' : `${FINDS[find]} parses a date here. By hand.`);
    this.tell();
    this.page.stage.changed();
  }

  draw(t, still) {
    const { page, layers, wisp } = this;
    const board = this.open();
    const { w, h, s, W, H, sheets: [back, front] } = layers.begin();
    const box = page.boxOf(this.map, this.box);
    const wide = box.w / board.columns;
    const high = box.h / board.rows;
    const at = (q) => [box.x + ((q % board.columns) + 0.5) * wide, box.y + (Math.floor(q / board.columns) + 0.5) * high];
    const crew = this.sent === 'split' ? board.crew : [];
    const small = board.name === 'tall';
    const burns = (n) => (still ? 1 : flicker(t, n));
    wisp.fly(w, h, t, still);

    this.room.show(back, t, [], (P) => wall(P, W, H), []);
    const { day } = this.room;
    const [x, y] = at(board.me);
    kindle(back, day, wisp.light(s, 34, 0.75));
    kindle(back, day, lamp(x / s, y / s - 6, (small ? 38 : 50) * burns(0), 1));
    crew.forEach((one, i) => {
      const [a, b] = at(one.at);
      kindle(back, day, lamp(a / s, b / s - 4, (small ? 22 : 30) * burns(i + 1), 0.85, HUE.fire));
    });

    this.write(box, at, crew, { wide, high });
    [...board.finds].forEach(([q, letter], i) => {
      if (!board.seen[q]) return;
      const [a, b] = at(q).map((v) => Math.round(v / s));
      if (board.found.has(letter)) front.art(TICK, INK, a - 4, b - 3);
      else front.art(STAR, { ...INK, ...STARS[still ? 0 : Math.floor(t / 260 + i * 1.7) % STARS.length] }, a - 3, b - 3);
    });
    if (this.sent === 'split') this.post(front, at, s, still);
    this.stand(front, at, crew, s, t, still);
    wisp.draw(front, s, t);
    layers.show();
  }

  /** The map in its own signs. What has been seen stays, and what is in the light burns. */
  write(box, at, crew, { wide, high }) {
    const { board, layers, wisp, page } = this;
    const { g, fresh, wipe } = layers.open(0, box);
    if (fresh || this.written?.board !== board || this.written.lettered !== page.stage.lettered) {
      this.written = { board, lettered: page.stage.lettered, looks: new Map(), ...this.plan(g, box, { wide, high }) };
      wipe();
    }
    const { looks, names, covered } = this.written;
    const near = [[...at(board.me), 210, 1], ...crew.map((one) => [...at(one.at), 130, 0.8])];
    const glow = (x, y) => near.reduce((most, [a, b, reach, strength]) => Math.max(most, strength * (1 - Math.hypot(x - a, (y - b) * 1.15) / reach)), 0);
    const seenBy = (x, y) => clamp(1 - Math.hypot(x - wisp.x, y - wisp.y) / 150, 0, 1);
    const size = Math.round(high * 1.32);
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    g.font = `400 ${size}px ${FONT.log}`;
    const signs = [];
    board.signs.forEach((sign, q) => {
      if (sign === ' ' || covered.has(q)) return;
      const [x, y] = at(q);
      const seen = board.seen[q];
      const thing = seen ? board.things.get(q) : undefined;
      let now = look(sign, seen, seen ? glow(x, y) : 0, seen ? 0 : seenBy(x, y));
      // A find is a star, on the canvas in front
      if (seen && board.finds.has(q)) now = 0;
      if (thing) now = thing;
      if ((looks.get(q) ?? 0) === now) return;
      looks.set(q, now);
      wipe({ x: x - wide / 2, y: y - high / 2, w: wide, h: high });
      if (thing) {
        signs.push([thing, x, y]);
      } else if (now) {
        g.fillStyle = colour(sign, now);
        g.fillText(sign, x, y);
      }
    });
    g.font = `700 ${Math.round(size * 1.06)}px ${FONT.log}`;
    for (const [sign, x, y] of signs) {
      [g.fillStyle] = THINGS[sign];
      g.fillText(sign, x, y + (sign === '^' ? 5 : 0));
    }
    g.font = `600 ${Math.round(high * 0.74)}px ${FONT.code}`;
    for (const { text, q, x, y, w } of names) {
      const now = Math.round((board.seen[q] ? 1 : Math.max(seenBy(x, y), 0.68)) * STEPS);
      if (looks.get(text) === now) continue;
      looks.set(text, now);
      wipe({ x: x - w / 2, y: y - high / 2, w, h: high });
      g.globalAlpha = now / STEPS;
      g.fillStyle = '#0b0a12';
      g.fillRect(x - w / 2, y - high / 2, w, high);
      g.fillStyle = text === './' ? '#9be0f2' : '#ffd98a';
      g.fillText(text, x, y);
      g.globalAlpha = 1;
    }
  }

  /** Where the names of the folders go: over whole squares of the wall, which then aren't drawn. */
  plan(g, box, { wide, high }) {
    const { board } = this;
    const covered = new Set();
    g.font = `600 ${Math.round(high * 0.74)}px ${FONT.code}`;
    const names = board.rooms.map(({ name, x, y, w }) => {
      const count = Math.min(w - 2, Math.ceil((g.measureText(name).width + 8) / wide));
      const first = x + Math.round((w - count) / 2);
      for (let i = 0; i < count; i += 1) covered.add(board.square(first + i, y));
      return { text: name, q: board.square(first, y), x: box.x + (first + count / 2) * wide, y: box.y + (y + 0.5) * high, w: count * wide };
    });
    return { names, covered };
  }

  /** What the four find comes back to him by itself. */
  post(P, at, s, still) {
    const now = still ? Infinity : performance.now();
    const [toX, toY] = at(this.board.me);
    this.letters = this.letters.filter((one) => now - one.at < LETTER);
    for (const one of this.letters) {
      const k = ease((now - one.at) / LETTER);
      const [x, y] = at(one.from);
      P.art(LETTER_ART, INK, Math.round(lerp(x, toX, k) / s) - 3, Math.round((lerp(y, toY, k) - Math.sin(k * Math.PI) * 40) / s) - 3);
    }
  }

  /** Everybody on the map, each on their square. */
  stand(P, at, crew, s, t, still) {
    const { board, busy, sent } = this;
    const glad = !busy && sent !== '' && !still;
    const put = (who, q, i, hop) => {
      const [x, y] = at(q).map((v) => Math.round(v / s) - 9);
      const blinks = !still && Math.floor(t / 300 + i * 5) % 14 === 0;
      under(P, x + 9, y + 12, 9);
      let art = blinks ? BLINK[who] : CAST[who];
      if (who === 'crest') {
        art = blinks ? CREST.shut : this.left ? CREST.left : CREST.right;
        if (hop > 2) art = CREST.arms;
      }
      P.mascot(art, x, y - hop, 1, TINT[who], SEAM);
    };
    crew.forEach((one, i) => {
      let hop = 0;
      if (busy && one.gone < one.path.length && !still) hop = Math.floor(t / 90 + i) % 2;
      else if (glad) hop = Math.floor(Math.abs(Math.sin(t / 150 + i)) * 3);
      put(one.who, one.at, i, hop);
    });
    let hop = 0;
    if (glad) hop = Math.floor(Math.abs(Math.sin(t / 140)) * 5);
    else if (busy && sent === 'alone' && !still) hop = Math.floor(t / 90) % 2;
    put('crest', board.me, 9, hop);
    const [x, y] = at(board.me).map((v) => Math.round(v / s));
    P.rect(x + 10, y - 7, 3, 9, INK.K);
    P.rect(x + 11, y - 7, 1, 8, INK.b);
    flames(P, x + 11, y - 8, 2, 8, t, 3);
  }
}

/** The colours a star goes through: its rays, and its middle. */
const STARS = [[INK.y, INK.Y], [INK.z, INK.y], [INK.y, INK.Y], [INK.Y, INK.W]].map(([rays, middle]) => ({ 1: rays, 2: middle }));

/** Rough old stone, with crumbs of it knocked out. */
function wall(P, W, H) {
  bricks(P, 0, 0, W, H, 'cellar', { wide: 17, high: 13, seed: 31 });
  for (let i = 0; i < (W * H) / 420; i += 1) {
    P.rect(Math.floor(rnd(i, 91) * W), Math.floor(rnd(i, 92) * H), Math.floor(2 + rnd(i, 93) * 3), Math.floor(1 + rnd(i, 94) * 2), STONE.cellar[4]);
  }
}
