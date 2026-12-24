// Whack a bug: hit one and two come up, until Alter Zero goes down and finds
// the cause. See docs/distribution/website.md *The page*.
import { bubble } from '../dressing.js';
import { CREST } from '../mascots.js';
import { kept, lay, say } from '../page.js';
import { FONT, INK, RAMP, TINT } from '../paints.js';
import { Pix, clamp, ease, grain, ink, pickInk, rnd } from '../pixels.js';
import { within } from '../stage.js';

const HOLES = 9;

/** The pit's rules, away from the drawing. A hole holds a bug, or nothing. */
export class Pit {
  constructor() {
    this.clear();
    this.kinds = 0;
  }

  clear() { this.holes = Array(HOLES).fill(null); }

  /** Two to begin with, the second a moment behind the first. */
  release(now) {
    this.clear();
    this.kinds = 0;
    this.put(1, now);
    this.put(5, now + 300);
  }

  put(i, now) {
    this.holes[i] = { up: now, kind: this.kinds % TAGS.length, hit: null };
    this.kinds += 1;
  }

  /** How many are up and have not been hit. */
  get count() { return this.holes.filter((bug) => bug && bug.hit === null).length; }

  /** Whether there was a bug in hole `i` to hit. */
  hit(i, now) {
    const bug = this.holes[i];
    if (!bug || bug.hit !== null) return false;
    bug.hit = now;
    return true;
  }

  /** The one that was hit in hole `i` goes, and two more come up elsewhere, for as long as there is room. Returns how many that makes. */
  spread(i, now) {
    this.holes[i] = null;
    for (let n = 0; n < 2; n += 1) {
      const empty = this.holes.flatMap((bug, k) => (bug ? [] : [k]));
      const elsewhere = empty.filter((k) => k !== i);
      const free = elsewhere.length ? elsewhere : empty;
      if (free.length) this.put(free[Math.floor(rnd(now, n + 3) * free.length)], now + n * 90);
    }
    return this.count;
  }
}

/** What each kind of bug turns out to have been. */
const TAGS = ['off by one', 'NaN', 'null', 'a race', 'time zones', 'the cache', 'Unicode', ';'];
const SKINS = [[INK.y, INK.o], [INK.V, ink('#7d63c9')], [INK.P, INK.p], [INK.B, INK.D]];

/** What was behind all of them. */
const CAUSES = ['It was a missing lock.', 'It was a stale cache.', 'It was a time zone.', 'It was DNS. It is always DNS.'];

/** Milliseconds it takes to find the cause. */
const SEARCH = 1500;

export class Bugs {
  constructor(fair, section) {
    this.fair = fair;
    this.canvas = section.querySelector('canvas');
    this.button = section.querySelector('.fix');
    this.note = section.querySelector('.note');
    this.pit = new Pit();
    this.pit.release(performance.now() + 500);
    /** When Alter Zero was sent down, while the pit stays fixed. */
    this.sent = null;
    this.cause = -1;
    this.swung = -Infinity;
    this.ground = kept();
    section.querySelectorAll('.hole').forEach((hole, i) => hole.addEventListener('click', () => this.whack(i)));
    this.button.addEventListener('click', () => (this.sent === null ? this.fix() : this.reopen()));
    fair.stage.play(this.canvas, 26, (t, still) => this.draw(t, still));
  }

  whack(i) {
    const now = performance.now();
    this.swung = now;
    if (this.sent !== null) {
      say(this.note, 'Nothing in there. It really is fixed.');
      return;
    }
    if (!this.pit.hit(i, now)) {
      say(this.note, 'Missed.');
      return;
    }
    this.soon(`hole ${i}`, 260, () => {
      if (this.sent !== null) return;
      const count = this.pit.spread(i, performance.now());
      say(this.note, count === HOLES ? 'That is every hole. Nicely done.' : `Got one. That makes ${count}.`);
    });
  }

  fix() {
    this.sent = performance.now();
    this.cause = (this.cause + 1) % CAUSES.length;
    say(this.button, 'Let the bugs back in');
    say(this.note, 'Looking for where they come from…');
    this.soon('fix', SEARCH, () => {
      this.pit.clear();
      say(this.note, 'One cause, one fix, no bugs.');
    });
  }

  reopen() {
    this.sent = null;
    say(this.button, 'Send Alter Zero down there');
    say(this.note, 'You asked for this.');
    this.soon('fix', 0, () => this.pit.release(performance.now()));
  }

  /** Runs `run` after a moment to watch, or at once for a visitor who asked for less motion. */
  soon(name, ms, run) {
    const { stage } = this.fair;
    this.fair.later(name, stage.calm ? 0 : ms, () => {
      run();
      stage.changed();
    });
  }

  draw(t, still) {
    const { canvas, pit, fair } = this;
    const { g, w, h, s, W, H, P } = fair.paper(canvas, canvas.clientWidth < 480 ? 3 : 4);
    const now = performance.now();
    const down = this.sent === null ? -1 : now - this.sent;
    P.copy(this.ground([W, H], () => ground(W, H)));

    const words = [];
    const shake = down > 0 && down < 1300 && !still ? Math.round(Math.sin(t / 22)) : 0;
    pit.holes.forEach((bug, i) => {
      const [x, y] = place(i, W, H);
      const age = bug ? now - bug.up : -1;
      if (bug && (age > 0 || still)) {
        let up = still || bug.hit !== null ? 1 : Math.min(1, age / 170);
        if (up === 1 && !still && bug.hit === null) up -= Math.max(0, Math.sin(t / 600 + i * 2)) * 0.14;
        if (bug.hit !== null) {
          const k = (now - bug.hit) / 200;
          up = Math.max(0, 1 - k * 1.2);
          words.push([x, y - 26, `${TAGS[bug.kind]}!`, k]);
        }
        if (down > 900) up = Math.max(0, 1 - (down - 900) / 200);
        rise(P, x, y, bug, Math.round(up * 20), shake);
        lip(P, x, y, W);
      }
    });
    const found = this.sent !== null && (still || down > 1250);
    if (found) surface(P, place(4, W, H), still ? 10 : Math.round(ease((down - 1250) / 260) * 10), pose(down, t, still));
    if (!still && this.sent === null) this.mallet(P, w, h, s, now);
    lay(g, P, s);

    const fine = s < 4;
    const count = found || down > 900 ? 0 : pit.count;
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    g.font = `500 ${fine ? 26 : 36}px ${FONT.sign}`;
    g.fillStyle = '#ffe27a';
    g.fillText(`${count} ${count === 1 ? 'bug' : 'bugs'}`, w / 2, ((H * 0.17) / 2) * s + 2);
    g.font = `500 ${fine ? 22 : 30}px ${FONT.sign}`;
    g.lineWidth = 8;
    g.lineJoin = 'round';
    g.strokeStyle = '#1a0b1f';
    g.fillStyle = '#fff1d0';
    for (const [x, y, text, k] of words) {
      const at = [clamp(x * s, 90, w - 90), y * s - k * 20];
      g.strokeText(text, ...at);
      g.fillText(text, ...at);
    }
    g.textAlign = 'left';
    if (found && (still || (down > 1500 && down < 6500))) {
      bubble(g, CAUSES[this.cause], (W / 2) * s, (H * ROWS[1] - 12) * s - 62, 0);
    }
  }

  /** It follows the pointer; the real cursor stays where it is. */
  mallet(P, w, h, s, now) {
    const { pointer } = this.fair;
    const [x, y] = within(this.canvas, pointer);
    if (x <= 0 || y <= 0 || x >= w || y >= h || now - pointer.t > 6000) return;
    const k = clamp((now - this.swung) / 170, 0, 1);
    const a = -2.9 + (k < 1 ? Math.sin(k * Math.PI) * 1.7 : 0);
    const [cos, sin] = [Math.cos(a), Math.sin(a)];
    const [hx, hy] = [x / s + 14, y / s + 5];
    const [ax, ay] = [hx + cos * 20, hy + sin * 20];
    P.line(hx, hy, ax, ay, INK.L);
    P.line(hx + 1, hy, ax + 1, ay, INK.m);
    for (let j = -7; j <= 7; j += 1) {
      for (let e = -4; e <= 4; e += 1) {
        const c = Math.abs(j) > 6 || Math.abs(e) > 3 ? INK.K : Math.abs(j) > 4 ? INK.Y : INK.R;
        P.dot(Math.round(ax - sin * j + cos * e), Math.round(ay + cos * j + sin * e), c);
      }
    }
  }
}

const COLUMNS = [0.21, 0.5, 0.79];
const ROWS = [0.385, 0.595, 0.805];
/** The middle of hole `i`, a little below its rim. */
const place = (i, W, H) => [Math.round(W * COLUMNS[i % 3]), Math.round(H * ROWS[Math.floor(i / 3)]) + 2];
/** Half the width of a hole. */
const reach = (W) => Math.min(19, Math.floor(W * 0.145) - 1);

const BUG = [
  '....KK..........KK....',
  '.....KK........KK.....',
  '......K........K......',
  '....KKKKKKKKKKKKKK....',
  '..KKBBBBBBBBBBBBBBKK..',
  '.KBBKKBBBBBBBBBBKKBBK.',
  '.KBBBKKKBBBBBBKKKBBBK.',
  'KBWWWWWKKBBBBKKWWWWWBK',
  'KBWWWKKWWBBBBWWKKWWWBK',
  'KBWWWKKWWBBBBWWKKWWWBK',
  'KBWWWWWWWBBBBWWWWWWWBK',
  'KBBWWWWWBBBBBBWWWWWBBK',
  'KBBBBBBBBBBBBBBBBBBBBK',
  'KBBKKKKKKKKKKKKKKKKBBK',
  'KBBKWWKWWKWWKWWKWWKBBK',
  'KBBKKWKKWKKKKWKKWKKBBK',
  'KBBBKKKKKKKKKKKKKKBBBK',
  'KbbbbbbbbbbbbbbbbbbbbK',
  'KBBBBBBBBBBBBBBBBBBBBK',
  'KbbbbbbbbbbbbbbbbbbbbK',
  'KBBBBBBBBBBBBBBBBBBBBK',
  'KbbbbbbbbbbbbbbbbbbbbK',
];

/** A bug, `lift` dots out of its hole. */
function rise(P, x, y, { kind }, lift, shake) {
  const [B, b] = SKINS[kind % SKINS.length];
  P.art(BUG.slice(0, lift + 2), { ...INK, B, b }, x - 11 + shake, y - lift);
}

const GRASS = ink('#8fe0a0');

/** The near side of the rim, over whatever is in the hole. */
function lip(P, x, y, W) {
  const half = reach(W);
  for (let e = -half; e <= half; e += 1) {
    for (let j = 0; j <= 5; j += 1) {
      const d = Math.hypot(e / half, (j + 2) / 6.2);
      if (d > 0.84 && d <= 1) P.dot(x + e, y + j, GRASS);
    }
  }
}

const pose = (down, t, still) => (down < 3600 || still ? CREST.arms : t % 3900 < 170 ? CREST.shut : CREST.rest);

/** Crest comes up out of the middle hole, `lift` dots so far. */
function surface(P, [x, y], lift, art) {
  const him = new Pix(20, lift + 1);
  him.mascot(art, 1, 1, 1, TINT.crest, INK.K);
  P.paste(him, x - 10, y - lift - 1);
}

const TURF = ['#58c06e', '#379a5b', '#21744f', '#17594a'].map(ink);

/** The stall itself: a striped fascia over the turf, the holes, and a shelf in front. */
function ground(W, H) {
  const P = new Pix(W, H);
  const top = Math.round(H * 0.17);
  const low = Math.round(H * 0.885);
  P.rect(2, 0, W - 4, H, INK.K);
  for (let y = 1; y < H - 1; y += 1) {
    for (let x = 3; x < W - 3; x += 1) {
      let c;
      if (y < top) {
        const cream = Math.floor((x - 3) / ((W - 6) / 15)) % 2;
        c = cream ? pickInk(RAMP.cream, 0.3 + (y / top) * 1.7, x, y) : pickInk(RAMP.pink, 0.7 + (y / top) * 1.4, x, y);
      } else if (y > low) c = pickInk(RAMP.pink, 1.2 + ((y - low) / (H - low)) * 1.6, x, y);
      else if (x < 9 || x > W - 10) c = pickInk(RAMP.wood, x < 9 ? 0.4 : 1.8, x, y);
      else {
        const mown = Math.floor((y - top) / 9) % 2 ? 0.35 : 0;
        c = pickInk(TURF, 0.3 + (1 - (y - top) / (low - top)) * 1.5 + mown, x, y);
      }
      P.dot(x, y, c);
    }
  }
  P.rect(2, top, W - 4, 1, INK.K);
  P.rect(2, low, W - 4, 1, INK.K);
  P.rect(9, top, 1, low - top, INK.K);
  P.rect(W - 10, top, 1, low - top, INK.K);
  for (let x = 3; x < W - 3; x += 1) {
    P.dot(x, top + 1, INK.K);
    if (grain(x, 0) > 0.4) P.dot(x, top + 2, INK.K);
  }
  for (let x = 12; x < W - 12; x += 9) {
    P.rect(x, H - 7, 4, 3, INK.K);
    P.rect(x, H - 7, 3, 2, INK.Y);
  }
  P.rect(W / 2 - 27, 4, 54, top - 8, INK.K);
  P.rect(W / 2 - 26, 5, 52, top - 10, ink('#2d1030'));
  const half = reach(W);
  for (let n = 0; n < HOLES; n += 1) {
    const [x, y] = place(n, W, H);
    for (let j = -6; j <= 6; j += 1) {
      for (let i = -half; i <= half; i += 1) {
        const d = Math.hypot(i / half, j / 6.2);
        if (d > 1) continue;
        const c = d > 0.84 ? (j < 0 ? TURF[3] : GRASS) : j < -1 ? INK.K : ink('#241028');
        P.dot(x + i, y - 2 + j, c);
      }
    }
  }
  return P;
}
