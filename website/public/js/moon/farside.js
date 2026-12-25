// The far side: a dark ball that turns out to be code wherever a light falls on
// it. A visitor has a lamp of their own, or sends one scout round eight times, or
// four at once. See docs/distribution/website.md *The page*.
import { Layers, painting } from '../layers.js';
import { CAST, CREST, DOZE } from '../mascots.js';
import { kept, say } from '../page.js';
import { INK } from '../paints.js';
import { Pix, clamp, ease, grain, lerp } from '../pixels.js';
import { within } from '../stage.js';
import { LOST, SPOTS, flag, lost, names } from './finds.js';
import { halo, space } from './ground.js';
import { Neighbour } from './neighbour.js';
import { across, code, darkSide, onBall } from './orb.js';
import { LAMP, lasts, team, way } from './rounds.js';
import { speech } from './speech.js';
import { wear } from './suits.js';

const NOTES = {
  start: 'Eight places down there parse a date. Look for them with your own lamp, or send somebody round.',
  one: 'Round he goes, alone, and he reads every line himself.',
  four: 'Four go at once. He stays here, so you still have somebody to talk to.',
  oneBack: 'Eight times round. He found them all, and his head is full of other people\'s date formats.',
  fourBack: 'Twice round each, all at once. They only bring back what matters.',
  sock: ' And a sock, and somebody wanted that.',
  some: (n) => `You found ${n} of the eight yourself. It is quite restful.`,
  all: 'All eight, by hand, with a lamp. You did not need any of us.',
};

/** The light a visitor has, in dots about the pointer, for dots of 3 pixels and of 4: how far it reaches, and how far it can be seen. */
const LIGHT = { 3: { reaches: 10, seen: 9 }, 4: { reaches: 13, seen: 12 } };
/** How long it burns after the pointer last moved, how long the name of a find is up, and how long a flag takes to stand, in ms. */
const [BURNS, NAMED, STANDS] = [3500, 1700, 260];
/** How long the way from their last round to the edge of the ball takes, which is when the others sit down. */
const SITS = 900;

/** Where the ball is in its box, and how many dots it is to its edge. Somebody has to fit on top of it. */
export function ballIn({ x, y, w, h }, s) {
  const over = s === 3 ? 12 : 13;
  return { x: Math.round(x + w / 2), y: Math.round(y + (h + over) / 2), R: Math.floor(Math.min(w, h - over) / 2) - 3 };
}

export class Farside {
  constructor(page, section, mission) {
    [this.page, this.mission] = [page, mission];
    const find = (selector) => section.querySelector(selector);
    [this.orb, this.note] = [find('.orb'), find('[data-note]')];
    this.rows = [...section.querySelectorAll('.finds li')];
    this.layers = new Layers(page, find('.scene.rounds'));
    this.codes = kept();
    this.neighbour = new Neighbour(() => {
      mission.findSock();
      page.stage.changed();
    });
    this.startOver();
    say(this.note, NOTES.start);

    for (const button of section.querySelectorAll('[data-send]')) button.addEventListener('click', () => this.send(button.dataset.send));
    // A page that stands still follows the lamp as well, one frame at a time
    for (const type of ['pointermove', 'pointerdown']) this.orb.addEventListener(type, () => page.stage.changed());

    const words = [...section.querySelectorAll('h2, .intro, .ctl, .note, .finds, .how')];
    painting(page, find('.ground canvas'), (W, H, s) => {
      const P = new Pix(W, H);
      const clear = words.map((element) => page.boxOf(element, section)).map(({ x, y, w, h }) => [x / s - 3, y / s - 2, w / s + 6, h / s + 4]);
      space(P, 0, H, { seed: 77, flat: true, dense: 0.0046, clear });
      const { x, y, R } = this.ball(s);
      halo(P, x - R * 0.3, y, R * 1.18, INK.f, 0.3);
      P.disc(x, y, R + 1, INK.K);
      P.paste(darkSide(R), x - R - 1, y - R - 1);
      return P;
    }, Math.ceil);
    page.stage.play(this.layers.box, 20, (t, still) => this.draw(t, still));
  }

  /** Nobody is out, and nothing has been found. */
  startOver() {
    this.run = '';
    this.back = false;
    /** When each place was found, by its number on the list. */
    this.found = new Map();
    this.byHand = 0;
    /** How far along their way each scout has lit it. */
    this.lit = [];
    this.seen?.clear();
    this.changes = (this.changes ?? 0) + 1;
    this.neighbour.startOver();
    for (const row of this.rows) row.dataset.found = 'false';
  }

  get away() {
    return Boolean(this.run) && !this.back;
  }

  ball(s) {
    const { x, y, w, h } = this.page.boxOf(this.orb, this.layers.box);
    return ballIn({ x: x / s, y: y / s, w: w / s, h: h / s }, s);
  }

  send(run) {
    const { page } = this;
    this.startOver();
    this.run = run;
    this.sentAt = performance.now();
    this.had = this.neighbour.worn;
    say(this.note, NOTES[run]);
    if (page.stage.calm) this.home();
    else page.later('scouts', lasts(run) + 60, () => this.home());
    page.stage.changed();
  }

  /** Everybody is back, and between them they have read all of it. */
  home() {
    const now = performance.now();
    this.back = true;
    this.homeAt = now;
    this.fill();
    SPOTS.forEach((_, i) => this.mark(i, -Infinity));
    this.neighbour.spot(-Infinity);
    if (this.page.stage.calm) this.neighbour.dress();
    say(this.note, NOTES[`${this.run}Back`] + (this.run === 'four' && !this.had ? NOTES.sock : ''));
    this.mission.search(true);
  }

  /** The `i`th place on the list was found `now`. */
  mark(i, now) {
    if (this.found.has(i)) return false;
    this.found.set(i, now);
    this.rows[i].dataset.found = 'true';
    return true;
  }

  fill() {
    this.seen?.d.fill(INK.w);
    this.changes += 1;
  }

  /** Light falls on everything `r` dots about a place on a ball with `R`, and what it has touched stays lit. */
  shine(R, x, y, r) {
    const { seen } = this;
    for (let j = Math.floor(y - r); j <= y + r; j += 1) {
      for (let i = Math.floor(x - r); i <= x + r; i += 1) {
        const d = Math.hypot(i - x, j - y);
        if (d > r || (d > r - 4 && grain(i, j) < (d - r + 4) / 4) || !onBall(R, i, j)) continue;
        const k = (j + R + 1) * seen.w + i + R + 1;
        if (seen.d[k]) continue;
        seen.d[k] = INK.w;
        this.changes += 1;
      }
    }
    const now = performance.now();
    const near = ([fx, fy]) => Math.hypot(fx * R - x, fy * R - y) < r - 1;
    const byHand = !this.run;
    SPOTS.forEach((spot, i) => {
      if (near(spot) && this.mark(i, now) && byHand) this.byHand += 1;
    });
    if (near(LOST)) {
      if (this.page.stage.calm) this.neighbour.dress();
      else this.neighbour.spot(now);
    }
    if (!byHand || !this.byHand) return;
    const all = this.byHand === SPOTS.length;
    say(this.note, all ? NOTES.all : NOTES.some(this.byHand));
    this.mission.search(all);
  }

  draw(t, still) {
    const { layers, page, neighbour, away } = this;
    const { s, sheets: [P] } = layers.begin();
    const now = performance.now();
    const ball = this.ball(s);
    const { x: ox, y: oy, R } = ball;
    if (this.seen?.w !== across(R)) {
      this.seen = new Pix(across(R), across(R));
      if (this.back) this.fill();
    }

    const scouts = this.run ? this.scouts(R, t, still, now) : [];
    const lamp = this.lamp(ball, s, now, still);
    if (lamp?.on && !away) this.shine(R, ...lamp.at, LIGHT[s].reaches);
    this.ground(ball, s);
    if (away) for (const scout of scouts) glow(P, ball, scout.lamp, R * 0.17, 0.34);
    else if (lamp?.on && !still) glow(P, ball, lamp.at, LIGHT[s].seen, 0.3);

    if (!still) neighbour.think(now, !away && !(now - this.homeAt < SITS));
    const named = this.flags(P, ball, t, still, now);
    scouts.forEach((scout, i) => {
      const blinks = !still && Math.floor(t / 300 + i * 4) % 12 === 0;
      let art = blinks ? DOZE[scout.who] : CAST[scout.who];
      if (scout.who === 'crest') {
        const goes = scout.turn > 0 ? CREST.right : CREST.left;
        art = blinks ? CREST.asleep : away ? goes : CREST.arms;
      }
      wear(P, scout.who, art, ox + scout.x, oy + scout.y, 1);
    });
    neighbour.draw(P, ball, { t, still, now, lamp: lamp?.at, scouts: away ? scouts : [] });
    const here = this.company(P, s, t, still);
    layers.show();

    names(layers, 1, named.map(({ x, y, ...find }) => ({ ...find, x: x * s, y: y * s })));
    const age = now - this.sentAt;
    speech(layers, 2, here && away && !still && age > 250 ? (age < 1300 ? 'So.' : 'How are you?') : '', here?.map((v) => v * s));
  }

  /** Where everybody on this run is, seen from the middle of the ball, with what they light on their way. */
  scouts(R, t, still, now) {
    const { away } = this;
    return team(this.run).map(({ who, from, to, seat }, i) => {
      const path = way(R, from, to);
      const k = away ? clamp((now - this.sentAt) / lasts(this.run), 0, 1) * (path.length - 1) : path.length - 1;
      const step = Math.floor(k);
      const [a, b] = [path[step], path[Math.min(path.length - 1, step + 1)]];
      const lamp = [lerp(a[0], b[0], k - step), lerp(a[1], b[1], k - step)];
      const [x, y] = [lamp[0], lamp[1] + 8];
      if (away) {
        for (let q = this.lit[i] ?? 0; q <= step; q += 1) this.shine(R, path[q][0], path[q][1], R * LAMP);
        this.lit[i] = step;
        return { who, x, y, lamp, turn: b[2] };
      }
      const u = still ? 1 : ease((now - this.homeAt) / SITS);
      const hop = u === 1 && !still ? Math.abs(Math.sin(t / 170 + i)) * 3 : 0;
      return { who, x: lerp(x, Math.cos(seat) * (R + 1), u), y: lerp(y, Math.sin(seat) * (R + 1) + 3, u) - hop, lamp, turn: -1 };
    });
  }

  /** The visitor's lamp, seen from the middle of the ball: whether it is `on` the ball, or only near it. */
  lamp({ x: ox, y: oy, R }, s, now, still) {
    const { pointer } = this.page;
    if (!still && now - pointer.t > BURNS) return undefined;
    const at = within(this.layers.box, pointer).map((v, axis) => v / s - [ox, oy][axis]);
    const far = Math.hypot(...at);
    return far < R + 40 ? { at, on: far < R + 4 } : undefined;
  }

  /** The lit ground, on a canvas of its own under the dots. */
  ground({ x, y, R }, s) {
    const { layers, seen, page } = this;
    const [left, top, side] = [(x - R - 1) * s, (y - R - 1) * s, across(R) * s];
    const letters = this.codes([R, s, page.stage.lettered], () => code(R, s));
    layers.keep(0, [this.changes, left, top, side], (g) => {
      g.imageSmoothingEnabled = false;
      g.drawImage(seen.canvas(), left, top, side, side);
      g.globalCompositeOperation = 'source-in';
      g.drawImage(letters, left, top, side, side);
      g.globalCompositeOperation = 'source-over';
    }, { x: left, y: top, w: side, h: side });
  }

  /** A flag for everything that has been found, and the names of what has been found just now. */
  flags(P, { x: ox, y: oy, R }, t, still, now) {
    const { found, neighbour, rows } = this;
    const named = [];
    const place = ([fx, fy]) => [Math.round(ox + fx * R), Math.round(oy + fy * R)];
    const rise = (age) => (age < STANDS ? Math.round((1 - age / STANDS) * 10) : 0);
    for (const [i, at] of found) {
      const [x, y] = place(SPOTS[i]);
      const age = still ? Infinity : now - at;
      flag(P, x, y, rise(age), !still && Math.floor(t / 300 + SPOTS[i][0] * 9) % 2 === 1);
      if (age < NAMED) named.push({ name: rows[i].textContent.trim(), x, y: y - 15, age });
    }
    if (neighbour.lies(now)) {
      const [x, y] = place(LOST);
      const age = still ? Infinity : now - neighbour.seenAt;
      lost(P, x, y, rise(age));
      if (age < NAMED) named.push({ name: 'a sock', x, y: y - 15, age });
    }
    return named;
  }

  /** Crest stays with the visitor while the others are out. Returns where he says things, or nothing if it is he who is out. */
  company(P, s, t, still) {
    if (this.run === 'one') return undefined;
    const { x: left, y: top, h } = this.page.boxOf(this.orb, this.layers.box);
    const small = s === 3;
    const [x, y] = [left / s + (small ? 16 : 20), (top + h) / s - (small ? 4 : 12)];
    let art = CREST.right;
    if (!still && Math.floor(t / 310) % 13 === 0) art = CREST.asleep;
    else if (this.back) art = CREST.arms;
    else if (this.away) art = CREST.left;
    wear(P, 'crest', art, x, y + (still ? 0 : Math.sin(t / 800) * 1.4), small ? 1 : 2);
    return [x, y - (small ? 18 : 33)];
  }
}

/** The light of a lamp itself, `r` dots about a place on the ball and strongest there. */
function glow(P, { x: ox, y: oy, R }, [x, y], r, k) {
  for (let j = Math.floor(y - r); j <= y + r; j += 1) {
    for (let i = Math.floor(x - r); i <= x + r; i += 1) {
      const e = Math.hypot(i - x, j - y) / r;
      if (e < 1 && onBall(R, i, j) && grain(i, j) < k * (1 - e * e)) P.dot(ox + i, oy + j, INK.Y);
    }
  }
}
