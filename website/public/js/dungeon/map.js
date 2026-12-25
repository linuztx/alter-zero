// A codebase as the map of a dungeon: a room is a folder, and eight places in them
// parse a date. This is what is where and who has seen it; `party.js` draws it.
// See docs/distribution/website.md *The page*.

/** The places that parse a date. The page lists them under the same letters. */
export const FINDS = {
  a: 'src/invoice.py:41',
  b: 'src/report.py:118',
  c: 'lib/when.py:9',
  e: 'scripts/backup.sh:22',
  f: 'tests/test_dates.py:7',
  g: 'api/events.py:88',
  h: 'web/format.js:12',
  i: 'legacy/dates_old.py:1984',
};

/** What else lies around, by its sign: its colour, and what whoever steps on it is told. */
export const THINGS = {
  '<': ['#fff6d8', 'The stairs up. You only just got here.'],
  d: ['#d8a56c', 'A debug print. It follows you for a while.'],
  $: ['#ffd24a', 'Technical debt. You owe somebody 40 gold.'],
  '?': ['#fff6d8', 'A scroll called README. It describes a different dungeon.'],
  '&': ['#ec4b3c', 'A daemon. It is listening on port 8080.'],
  '%': ['#cf9760', 'A cookie. It expired in 1970.'],
  '^': ['#f39ab8', 'It is a trap! No, it is a regex. Same thing.'],
  '!': ['#9be0f2', 'A potion of coffee. The label says: works on my machine.'],
  _: ['#b5dc6a', 'An altar to the god of green builds.'],
  D: ['#cdb3f0', 'Dave! He says hello, and that he is sorry about 2009.'],
};

/** The four who run when the party splits up. */
export const HELPERS = ['twin', 'gem', 'bloom', 'sprout'];

/** A folder: the square of its corner, its size in squares, and each thing in it by its place from that corner. */
const folder = (name, x, y, w, h, holds) => ({ name, x, y, w, h, holds });

/**
 * The maps, in squares. `at` is where he stands, and a way is the corners of a
 * passage, column and row in turn. `alone` and `split` are the shortest rounds
 * past every find, for one and for four; the tests work out that they are.
 */
export const MAPS = {
  wide: {
    columns: 92,
    rows: 22,
    at: [46, 11],
    rooms: [
      folder('./', 39, 8, 14, 7, { '<': [3, 2] }),
      folder('src/', 14, 0, 20, 9, { a: [3, 2], b: [15, 6], d: [12, 2], $: [5, 6] }),
      folder('docs/', 39, 0, 14, 5, { '?': [9, 2] }),
      folder('lib/', 1, 12, 13, 8, { c: [4, 5], _: [8, 2] }),
      folder('scripts/', 19, 13, 16, 8, { e: [4, 5], '^': [10, 2] }),
      folder('tests/', 39, 17, 16, 5, { f: [12, 2], '!': [3, 3] }),
      folder('api/', 58, 0, 18, 8, { g: [13, 5], '&': [5, 3] }),
      folder('web/', 59, 12, 16, 9, { h: [5, 6], '%': [11, 2] }),
      folder('legacy/', 79, 5, 12, 9, { i: [8, 6], D: [4, 3] }),
    ],
    ways: [
      [39, 11, 36, 11, 36, 4, 33, 4],
      [36, 11, 36, 17, 34, 17],
      [19, 16, 16, 16, 16, 15, 13, 15],
      [18, 8, 18, 10, 8, 10, 8, 12],
      [46, 8, 46, 4],
      [52, 11, 55, 11, 55, 4, 58, 4],
      [55, 11, 55, 16, 59, 16],
      [46, 14, 46, 17],
      [75, 3, 84, 3, 84, 5],
      [74, 17, 84, 17, 84, 13],
    ],
    alone: ['fecabhig'],
    split: ['ba', 'ec', 'fg', 'hi'],
  },
  tall: {
    columns: 30,
    rows: 37,
    at: [15, 18],
    rooms: [
      folder('./', 9, 15, 12, 7, { '<': [2, 5] }),
      folder('src/', 0, 0, 16, 7, { a: [2, 3], b: [12, 4], d: [8, 2], $: [4, 5] }),
      folder('api/', 19, 1, 11, 7, { g: [7, 2], '&': [3, 4] }),
      folder('lib/', 0, 9, 8, 7, { c: [3, 3], _: [5, 4] }),
      folder('web/', 22, 11, 8, 7, { h: [4, 2], '%': [2, 4] }),
      folder('scripts/', 0, 23, 12, 6, { e: [3, 3], '^': [8, 2] }),
      folder('tests/', 17, 23, 13, 6, { f: [9, 3], '!': [3, 2] }),
      folder('legacy/', 8, 31, 15, 6, { i: [11, 3], D: [5, 2] }),
    ],
    ways: [
      [12, 6, 12, 8, 15, 8, 15, 15],
      [15, 8, 17, 8, 17, 5, 19, 5],
      [9, 18, 4, 18, 4, 15],
      [20, 19, 26, 19, 26, 17],
      [12, 21, 12, 22, 6, 22, 6, 23],
      [18, 21, 18, 22, 23, 22, 23, 23],
      [6, 28, 6, 30, 12, 30, 12, 31],
      [23, 28, 23, 30, 18, 30, 18, 31],
    ],
    alone: ['hfiecgba'],
    split: ['ga', 'bc', 'he', 'fi'],
  },
};

/** One of the maps, who is where on it, and what has been seen of it. A square is a number, row by row. */
export class Board {
  constructor(name) {
    Object.assign(this, MAPS[name], { name });
    const count = this.columns * this.rows;
    this.start = this.square(...this.at);
    /** What is drawn on each square, the number of the folder it is in, and whether there is floor to stand on. */
    this.signs = Array(count).fill(' ');
    this.room = new Int8Array(count).fill(-1);
    this.floor = new Uint8Array(count);
    this.finds = new Map();
    this.things = new Map();
    this.rooms.forEach((one, i) => this.build(one, i));
    this.ways.forEach((corners) => this.dig(corners));
    this.size = this.signs.filter((sign) => sign !== ' ').length;
    this.clear();
  }

  square(column, row) {
    return row * this.columns + column;
  }

  build({ x, y, w, h, holds }, room) {
    for (let j = 0; j < h; j += 1) {
      for (let i = 0; i < w; i += 1) {
        const q = this.square(x + i, y + j);
        const level = j === 0 || j === h - 1;
        const upright = i === 0 || i === w - 1;
        this.room[q] = room;
        this.floor[q] = Number(!level && !upright);
        this.signs[q] = level ? '-' : upright ? '|' : '·';
      }
    }
    for (const [sign, [i, j]] of Object.entries(holds)) (sign in FINDS ? this.finds : this.things).set(this.square(x + i, y + j), sign);
  }

  /** Digs a passage from corner to corner, with a door wherever it goes through a wall. */
  dig(corners) {
    for (let k = 0; k + 3 < corners.length; k += 2) {
      const [x, y, toX, toY] = corners.slice(k, k + 4);
      const far = Math.max(Math.abs(toX - x), Math.abs(toY - y));
      for (let i = 0; i <= far; i += 1) {
        const q = this.square(x + Math.sign(toX - x) * i, y + Math.sign(toY - y) * i);
        this.floor[q] = 1;
        if (this.room[q] < 0) this.signs[q] = '#';
        else if (this.signs[q] !== '·') this.signs[q] = '+';
      }
    }
  }

  /** Where somebody on `q` can step to. */
  beside(q) {
    const x = q % this.columns;
    const next = [x > 0 ? q - 1 : -1, x < this.columns - 1 ? q + 1 : -1, q - this.columns, q + this.columns];
    return next.filter((one) => this.floor[one]);
  }

  /** Every square of the shortest way between two, without the first. */
  way(from, to) {
    const far = new Map([[to, 0]]);
    for (const q of far.keys()) for (const next of this.beside(q)) if (!far.has(next)) far.set(next, far.get(q) + 1);
    const steps = [];
    for (let q = from; q !== to && far.has(q);) {
      q = this.beside(q).find((next) => far.get(next) === far.get(q) - 1);
      steps.push(q);
    }
    return steps;
  }

  /** The floor closest to `q`, which may be a wall, or -1 if there is none nearby. A square is taller than it is wide. */
  nearest(q) {
    let [best, least] = [-1, 9];
    this.floor.forEach((open, one) => {
      const across = (one % this.columns) - (q % this.columns);
      const down = Math.floor(one / this.columns) - Math.floor(q / this.columns);
      const far = Math.hypot(across, down * 1.6);
      if (open && far < least) [best, least] = [one, far];
    });
    return best;
  }

  /** Puts him back where he came in, with everything else in the dark. */
  clear() {
    this.seen = new Uint8Array(this.signs.length);
    this.found = new Set();
    this.crew = [];
    this.turns = 0;
    this.step(this.start);
  }

  /** He goes to `q`, which is next to him. */
  step(q) {
    this.me = q;
    this.look(q);
    return this.take(q);
  }

  /** Whether there is a place at `q` that nobody has come by yet. From now on somebody has. */
  take(q) {
    const letter = this.finds.get(q);
    if (!letter || this.found.has(letter)) return false;
    this.found.add(letter);
    return true;
  }

  /** What somebody on `q` sees: the folder they stand in, or a step around them in a passage. */
  look(q) {
    const room = this.room[q];
    if (room >= 0) this.room.forEach((one, i) => { if (one === room) this.seen[i] = 1; });
    const x = q % this.columns;
    for (const down of [-1, 0, 1]) {
      for (const across of [-1, 0, 1]) {
        const one = q + down * this.columns + across;
        if (x + across >= 0 && x + across < this.columns && (this.signs[one] ?? ' ') !== ' ') this.seen[one] = 1;
      }
    }
  }

  /** How much of it has been seen, in whole percent. */
  get percent() {
    return Math.round((this.seen.reduce((sum, one) => sum + one, 0) / this.size) * 100);
  }

  /** Somebody goes to look for the finds: he does, `alone`, or his four friends do when they `split` up. */
  send(kind) {
    this.clear();
    const places = new Map([...this.finds].map(([q, letter]) => [letter, q]));
    this.crew = this[kind].map((letters, i) => {
      const path = [];
      for (const letter of letters) path.push(...this.way(path.at(-1) ?? this.start, places.get(letter)));
      return { who: kind === 'alone' ? 'crest' : HELPERS[i], path, gone: 0, at: this.start };
    });
    this.turns = Math.max(...this.crew.map(({ path }) => path.length));
  }

  /** Moves everybody on to that turn, and returns the finds they came by. */
  advance(turn) {
    const fresh = [];
    for (const one of this.crew) {
      while (one.gone < Math.min(turn, one.path.length)) {
        one.at = one.path[one.gone];
        one.gone += 1;
        if (one.who === 'crest') this.me = one.at;
        this.look(one.at);
        if (this.take(one.at)) fresh.push(one.at);
      }
    }
    return fresh;
  }
}
