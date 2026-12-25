// He comes home as the page is read to its end: a fire, three parachutes and a
// splash. Then he has a look round, and the last crate comes down after him with
// two who came along. Under that it says what the visitor did up there. See
// docs/distribution/website.md *The page*.
import { Layers, painting, show } from '../layers.js';
import { CREST } from '../mascots.js';
import { say } from '../page.js';
import { FONT, INK, SEAM, TINT, codeWide } from '../paints.js';
import { Pix, clamp, ease } from '../pixels.js';
import { afloat, duck, raft } from './afloat.js';
import { TALL, capsule, flames, glow, tail } from './capsule.js';
import { three } from './chute.js';
import { arrival, clears, comesFrom, fall, read, seaAt } from './descent.js';
import { caps } from './letters.js';
import { ALL } from './mission.js';
import { moonlet, morning } from './morning.js';
import { PATCH, sew } from './patch.js';
import { speech } from './speech.js';
import { glints, rings, spray } from './water.js';

/** The most he can fall, and go up again, in a second: shares of all the way. */
const [FALLS, RISES] = [0.42, 0.7];
/** He is in the water from here on, and out of it again when he is as far back as this. */
const [WET, DRY] = [0.985, 0.97];
/** Ms after that: his parachutes lie on the water, he is out of the hatch, and what he says is over. */
const [SETTLED, OUT, DONE] = [1500, 1900, 5200];
const LOADED = ['The other one has', 'finished loading.'];
const NOTHING = { x: 0, y: 0, w: 0, h: 0 };

/** The raft's own sheet, and where on it its middle and the water are. */
const RAFT = { w: 74, h: 96, x: 37, y: 72 };
/** The same for the capsule. */
const CAPSULE = { w: 57, h: 44, x: 28, y: 42 };

export class Splash {
  /** Calls `falling` with how far he has come, from 0 to 1, whenever that changes. */
  constructor(page, section, mission, falling) {
    [this.page, this.section, this.mission, this.falling] = [page, section, mission, falling];
    [this.drop, this.sea] = [section.querySelector('.drop'), section.querySelector('.seagrid')];
    [this.words, this.panel] = [section.querySelector('.intro'), section.querySelector('.panel')];
    this.layers = new Layers(page, section.querySelector('.scene.water'));
    this.fell = 0;

    const [patch, ...ashore] = this.sea.children;
    const words = [...section.querySelectorAll('h2, .intro'), ...ashore];
    painting(page, section.querySelector('.ground canvas'), (W, H, s) => this.ground(new Pix(W, H), s, words), Math.ceil);
    page.stage.play(this.layers.box, 20, (t, still) => this.draw(t, still));
    const again = page.stage.play(patch, 0, () => {
      const P = page.sheet('patch', PATCH, PATCH);
      sew(P, mission);
      show(patch, P, patch.clientWidth / PATCH);
    });
    mission.listen(() => {
      this.count();
      again();
    });
    this.count();
  }

  count() {
    const { prints, mended, rooms, homes, sock, rank } = this.mission;
    const run = {
      prints: prints.toLocaleString('en-US'),
      problems: `${mended.size} of ${ALL.problems}`,
      rooms: `${rooms.size} of ${ALL.rooms}`,
      homes: String(homes),
      socks: `${sock ? 1 : 0} of ${ALL.socks}`,
    };
    for (const dd of this.section.querySelectorAll('[data-run]')) say(dd, run[dd.dataset.run]);
    say(this.section.querySelector('[data-rank]'), `${rank.name}.`);
    say(this.section.querySelector('[data-why]'), rank.why);
  }

  /** Where everything is, in dots. */
  places(s) {
    const spot = (element) => {
      const { x, y, w, h } = this.page.boxOf(element, this.section);
      return { x: x / s, y: y / s, w: w / s, h: h / s };
    };
    const [drop, sea, small] = [spot(this.drop), spot(this.sea), s === 3];
    return { spot, drop, small, horizon: Math.round(sea.y - (small ? 26 : 23)), beside: (W) => drop.x > W * 0.3 };
  }

  /** Where the other rocket is, up there: its middle and how big its Moon is. */
  above({ drop, small }, W) {
    if (small) return [Math.round(W - 26), Math.round(drop.y + 24), 11];
    return [W < 208 ? W - 19 : Math.round(Math.min(W - 24, drop.x + drop.w - 16)), Math.round(drop.y + 17), 13];
  }

  ground(P, s, words) {
    const places = this.places(s);
    morning(P, {
      level: places.horizon,
      wide: places.beside(P.w),
      clear: words.map(places.spot).map(({ x, y, w, h }) => [x - 3, y - 2, w + 6, h + 4]),
    });
    moonlet(P, ...this.above(places, P.w));
    return P;
  }

  /** Falls on, as far as the page has been read, and returns how many ms he has been in the water: less than none if he isn't. */
  come(t, still, { h, s, horizon, top }) {
    const { page, section } = this;
    const want = still ? 1 : read(page.reading - page.topOf(section), { window: innerHeight, section: h, sea: (horizon + 34) * s, top });
    const dt = clamp(t - (this.t ?? t), 0, 80) / 1000;
    this.t = t;
    const was = this.fell;
    this.fell = still ? 1 : was + clamp(want - was, -RISES * dt, FALLS * dt);
    if (this.fell !== was) this.falling(this.fell);
    if (this.fell > WET) this.wetAt ??= performance.now();
    if (this.fell < DRY) this.wetAt = undefined;
    if (this.wetAt === undefined) return -1;
    return still ? Infinity : performance.now() - this.wetAt;
  }

  draw(t, still) {
    const { layers } = this;
    const { w, h, s, W, H, sheets: [P] } = layers.begin();
    const { spot, drop, small, horizon, beside } = this.places(s);
    const moon = this.above({ drop, small }, W);
    const note = this.noted(moon, { s, w, small });
    const [level, x0] = [horizon + 14, seaAt(drop, W, small, note.x)];
    const from = comesFrom({ x: x0, level, small }, { words: spot(this.words), panel: spot(this.panel), moon });
    const age = this.come(t, still, { h, s, horizon, top: from[1] < 0 ? undefined : from[1] * s });
    const at = fall(this.fell, { x: x0, level, from });
    const bob = still || age < 0 ? 0 : Math.sin(t / 620) * 1.2 + 2;
    const sways = still || at.burns ? 0 : Math.sin(t / 900) * 4 * (1 - at.e);
    const [x, y] = [at.x + sways, at.y + bob];
    const view = { t, still, small, W, x, y, level, horizon, age, blinks: !still && Math.floor(t / 310) % 12 === 0 };

    if (at.burns) glow(P, Math.round(x), Math.round(y) - 4, 27, t);
    else {
      three(P, x, y - TALL + 1, {
        open: clamp((this.fell - 0.4) / 0.1, 0, 1), down: age < 0 ? 0 : ease(age / SETTLED), sea: horizon + 5, small, t, still,
      });
    }
    this.lands(P, view, at.burns);
    if (age >= 0 && !still) {
      if (age < SETTLED) spray(P, x, level - 4, age, 1, 0);
      rings(P, x, level + 1, age, small ? 22 : 40);
    }
    this.follows(P, view, arrival(age, { x: x0, level, W, small }, still));
    this.waits(P, view, beside(W));
    if (!still) glints(P, horizon, t, small ? 14 : 34, [...this.sea.children].map(spot));
    layers.show();

    const [left, up, across, down] = tail(small);
    const burning = at.burns && this.fell > 0.002;
    const g = layers.type(0, burning ? { x: (x - left) * s, y: (y - up) * s, w: across * s, h: down * s } : NOTHING);
    if (burning) flames(g, x, y, { s, t, small, roof: from[2] });
    speech(layers, 1, !still && age > 2500 && age < DONE ? 'It smells of duck.' : '', [(x - 14) * s, (y - 64) * s]);
    this.loaded(note, s, age > SETTLED || clears({ burns: at.burns, x: x0, y, small }, note));
  }

  /** His capsule, and he on top of it once he is out. */
  lands(P, { t, still, small, x, y, level, horizon, age, blinks }, burns) {
    const [X, Y] = [Math.round(x), Math.round(y)];
    const out = age > OUT;
    let art = CREST.right;
    if (blinks) art = CREST.asleep;
    else if (burns) art = CREST.wide;
    else if (this.fell > 0.9) art = CREST.arms;
    const S = this.page.sheet('capsule', CAPSULE.w, CAPSULE.h);
    capsule(S, CAPSULE.x, CAPSULE.y, art, { hot: burns, empty: out });
    const top = Y - CAPSULE.y;
    if (age >= 0 || y > horizon + 4) afloat(P, S, X - CAPSULE.x, top, level - top, { half: 27, sag: 1.5, t, still });
    else P.paste(S, X - CAPSULE.x, top);
    if (!out) return;

    const rises = still ? 1 : ease((age - OUT) / 420);
    const cheers = still || age < DONE;
    const hop = !still && cheers ? Math.abs(Math.sin(t / 340)) * 4 : 0;
    let looks = Math.floor(t / 3600) % 2 ? CREST.right : CREST.left;
    if (blinks) looks = CREST.asleep;
    else if (cheers) looks = CREST.arms;
    else if (age < 9800) looks = CREST.right;
    P.mascot(looks, Math.round(x - 18), Math.round(y - TALL + 1 - 20 * rises - hop), 2, TINT.crest, SEAM);
  }

  /** The last crate, in the air and then beside him. */
  follows(P, { t, still, small, W, level }, crate) {
    if (!crate) return;
    const { x, landed } = crate;
    const dips = landed > 0 && landed < 900 && !still ? Math.sin((landed / 900) * Math.PI) * 5 : 0;
    const y = Math.round(crate.y + dips + (landed < 0 || still ? 0 : Math.sin(t / 760 + 1)));
    const S = this.page.sheet('raft', RAFT.w, RAFT.h);
    raft(S, RAFT.x, RAFT.y, { t, still, landed, sock: this.mission.sock, small });
    const [left, top] = [x - RAFT.x, y - RAFT.y];
    if (landed < 0) {
      P.paste(S, left, top);
      return;
    }
    afloat(P, S, left, top, level + 1 - top, { half: 22, t, still });
    if (still) return;
    if (landed < 1300) spray(P, x, level - 1, landed, 0.68, 40);
    if (landed < 700) return;
    // It takes more than that to wake him for good
    for (let n = 0; n < 2; n += 1) {
      const e = (t / 3000 + n / 2) % 1;
      if (e < 0.82) caps(P, 'Z', Math.min(W - 4, Math.round(x + 18 + e * (small ? 1 : 6) + Math.sin(e * 7) * 1.5)), Math.round(y - 36 - e * (small ? 9 : 13)), INK.K);
    }
  }

  /** Somebody has been waiting for him, and it is not the navy. */
  waits(P, { t, still, small, W, horizon }, beside) {
    const [from, far] = beside ? [0.3, 0.13] : [0.15, 0.05];
    const x = Math.round(W * (from + (still ? 0 : Math.sin(t / 9000) * far)));
    const y = horizon + (small ? 13 : 10) + (still ? 0 : Math.round(Math.sin(t / 700)));
    duck(P, x, y, !still && Math.cos(t / 9000) < 0);
  }

  /** Where it says something about the other one, up there: the box that takes, in dots. */
  noted([x, y, r], { s, w, small }) {
    const [size, line] = small ? [13, 18] : [15, 21];
    const half = Math.max(...LOADED.map((text) => codeWide(text, size))) / 2;
    const mid = Math.min(x * s, w - half - 10);
    const top = (y + r + 6) * s - size / 2;
    return { size, line, x: (mid - half) / s, y: top / s, w: (half * 2) / s, h: (line + size) / s };
  }

  /** Writes that, once he is out of its way. It has taken its time as well. */
  loaded({ size, line, x, y, w, h }, s, clear) {
    const box = { x: x * s - 10, y: y * s - 8, w: w * s + 20, h: h * s + 14 };
    this.layers.keep(2, [x, y, clear], (g) => {
      if (!clear) return;
      g.font = `500 ${size}px ${FONT.code}`;
      g.textAlign = 'center';
      g.textBaseline = 'middle';
      g.lineJoin = 'round';
      g.lineWidth = 6;
      g.strokeStyle = '#0a0a1c';
      g.fillStyle = '#e6d9ff';
      LOADED.forEach((text, i) => {
        const [mid, row] = [(x + w / 2) * s, y * s + size / 2 + i * line];
        g.strokeText(text, mid, row);
        g.fillText(text, mid, row);
      });
    }, clear ? box : NOTHING);
  }
}
