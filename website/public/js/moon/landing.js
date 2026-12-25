// The first screen: he has landed, and the rocket beside his is still being
// loaded. See docs/distribution/website.md *The page*.
import { Layers, painting } from '../layers.js';
import { CAST, CREST, DOZE, STARTLED, WALK } from '../mascots.js';
import { kept, say } from '../page.js';
import { FONT, INK } from '../paints.js';
import { Pix, lerp } from '../pixels.js';
import { within } from '../stage.js';
import { hatch, rampAt, spill } from './bay.js';
import { Home } from './earth.js';
import { progress, sign, words } from './giant.js';
import { kick, shadow } from './ground.js';
import { bootprint, flag, lander } from './lander.js';
import { AIR, Jump, Posts, Walk, height } from './legs.js';
import { lurker } from './local.js';
import { robot } from './robot.js';
import { Rock } from './rock.js';
import { scenery, yardOf } from './site.js';
import { Stevedore } from './stevedore.js';
import { wear } from './suits.js';
import { bayOf, footing, makeRoom, plan } from './yard.js';

const NOTES = {
  first: 'Gravity up here is one sixth of yours. {verb} the dust and he walks there.',
  jumped: 'Three seconds in the air. The same jump at home is half a second.',
  flipped: 'Show-off.',
  walked: 'No wind up here. Those footprints will still be there in a million years.',
  strolled: '{prints} footprints, good for a million years each.',
  dusty: 'It is getting everywhere, and he swept this morning.',
  crate: 'There were smaller crates inside.',
  rock: 'That one is only a rock.',
};

/** From how many footprints they are worth counting, and from how many he minds. */
const [COUNTED, MINDED] = [18, 45];

/** What the note beside the button says. `aside` is something that has just happened to somebody else, and `verb` what this visitor does to things. */
export function noteFor({ jumps, prints }, { aside, flipped, verb }) {
  let what = 'first';
  if (aside) what = aside;
  else if (prints >= MINDED) what = 'dusty';
  else if (prints >= COUNTED) what = 'strolled';
  else if (prints) what = 'walked';
  else if (flipped) what = 'flipped';
  else if (jumps) what = 'jumped';
  return NOTES[what].replace('{prints}', prints).replace('{verb}', verb);
}

/** How long a note about somebody else stays, in ms. */
const ASIDE = 6000;

/** Everybody else jumps after him, one a little later than the other. */
const later = (i) => 240 + i * 190;

/** When a dropped crate can be heard, or would be if there were any air, in ms after he let go of it. */
const CRASHES = [900, 2400];

/** What nobody walks to when it is clicked, since it has something of its own to do. */
const TAKEN = 'a, button, [role=slider], .panel, .jumper';

export class Landing {
  constructor(page, section, mission) {
    this.page = page;
    this.mission = mission;
    this.section = section;
    const find = (selector) => section.querySelector(selector);
    [this.ground, this.yard, this.scene] = [find('.ground canvas'), find('.yard'), find('.yard .scene')];
    [this.panel, this.board, this.globe, this.note] = [find('.panel'), find('.jumper'), find('.globe'), find('[data-note]')];
    this.verb = matchMedia('(hover: none)').matches ? 'Tap' : 'Click';

    this.layers = new Layers(page, this.scene);
    this.home = new Home(page, this.globe);
    [this.jump, this.walk, this.robot] = [new Jump(), new Walk(), new Stevedore()];
    this.rock = new Rock(performance.now());
    this.tin = kept();
    /** Where he has trodden, as a share of the width and in dots from the horizon, so that a print stays where it is in another window. */
    this.marks = [];

    find('[data-jump]').addEventListener('click', () => this.leap());
    section.addEventListener('click', (event) => this.click(event));
    this.repaint = painting(page, this.ground, (W, H, s) => this.paint(W, H, s), Math.ceil);
    page.stage.play(this.scene, 20, (t, still) => this.draw(t, still), section);
  }

  /** Where the page has everything, in pixels from the corner of the screen. */
  boxes() {
    const box = (element) => this.page.boxOf(element, this.section);
    const [yard, panel, board, globe] = [this.yard, this.panel, this.board, this.globe].map(box);
    return {
      s: this.page.dot, width: this.section.offsetWidth, yard, panel, sign: board, globe,
      words: [...this.section.querySelectorAll('h1, .lead')].map(box),
      menu: [...this.section.querySelectorAll('nav a')].filter((link) => link.offsetWidth).map(box),
    };
  }

  /** The place itself, with every print that is in it. */
  paint(W, H, s) {
    const P = new Pix(W, H);
    const boxes = this.boxes();
    const { horizon, screen } = scenery(P, boxes);
    const [ox, oy] = [Math.round(boxes.yard.x / s), Math.round(boxes.yard.y / s)];
    this.site = { W, H, s, horizon, ox, oy, screen: [screen[0] - ox, screen[1] - oy, screen[2], screen[3]] };
    for (const { across, down, way } of this.marks) bootprint(P, Math.round(across * W) - 5, horizon + down - 2, way);
    return P;
  }

  draw(t, still) {
    const { layers, walk } = this;
    const { s, W, H, sheets: [P] } = layers.begin();
    const yard = yardOf(this.boxes());
    const at = plan(yard);
    const now = still ? Infinity : performance.now();
    this.settle(yard, at);
    const { me } = this;
    for (const print of walk.landed(now)) this.tread(print);
    const step = walk.at(now);
    if (step) [me.x, me.y] = [step.x, step.y];
    else if (walk.to) {
      Object.assign(me, walk.to);
      walk.stop();
    }

    const globe = this.page.boxOf(this.globe, this.scene);
    this.home.draw(layers, 0, globe, t, still);
    this.ship(P, at.tin, t, still);
    this.loading(P, s, t, still);
    this.point(s);

    const age = this.jump.age(now);
    const since = this.robot.since(t);
    const scene = { P, at, s, t, still, now, age, step, shocked: !still && since > CRASHES[0] && since < CRASHES[1] };
    this.robot.lands = Math.max(at.rocket.x + (at.rocket.w < 50 ? 2 : 22), this.crateAt(at) - 15);
    // Whoever stands further back is drawn first
    [
      [at.flag.y, () => flag(P, at.flag.x, at.flag.y, shaken(age - AIR))],
      ...at.pals.map((pal, i) => [this.posts.at(i, now).y, () => this.pal(scene, pal, i)]),
      [at.rocket.y + 7, () => this.load(scene)],
      [me.y, () => this.crest(scene)],
      [at.rock.y, () => this.stone(scene)],
    ].sort(([a], [b]) => a - b).forEach(([, draw]) => draw());
    layers.show();
  }

  /** In a yard of another size everybody goes back to their place. */
  settle(yard, at) {
    if (this.me?.W === yard.W && this.me.H === yard.H) return;
    this.me = { ...at.crest, W: yard.W, H: yard.H, strolled: false };
    this.posts = new Posts(at.pals.map(({ x, y }) => ({ x, y })));
    this.walk.stop();
  }

  /** His ship, which stands still but for its lamp. */
  ship(P, { x, y, k }, t, still) {
    const { sheet, lamp, ox, oy } = this.tin([k], () => {
      const own = new Pix(Math.round(60 * k), Math.round(58 * k));
      const [mid, foot] = [Math.round(30 * k), own.h - Math.round(5 * k)];
      return { sheet: own, ox: mid, oy: foot, ...lander(own, mid, foot, k, { shadow: false, lamp: false }) };
    });
    P.paste(sheet, x - ox, y - oy);
    P.dot(x - ox + lamp[0], y - oy + lamp[1], still || Math.floor(t / 600) % 2 ? INK.t : INK.T);
  }

  /** What the other rocket says it is doing. */
  loading(P, s, t, still) {
    if (!this.site) return;
    const { screen } = this.site;
    const { says } = progress(t, still);
    sign(P, screen, t, still);
    const [x, y, w, h] = screen.map((v) => v * s);
    this.layers.keep(1, [says, ...screen], (g) => words(g, screen, s, says, FONT.dial), { x, y, w, h });
  }

  pal({ P, t, still, now, age, shocked }, { who, high }, i) {
    const { x, y, hop } = this.posts.at(i, now);
    const own = age - later(i);
    const up = height(own, high) || (still ? 0 : Math.max(0, Math.sin(t / 1250 + i * 2.1) - 0.3) * 7);
    // He bends his knees as he lands
    const crouch = Math.abs(own - AIR) < 110 ? 1 : 0;
    let art = CAST[who];
    if (!still && (Math.floor(t / 300) + i * 5) % 14 === 0) art = DOZE[who];
    else if (height(own, 1) > 0.6 || shocked) art = STARTLED[who];
    shadow(P, x, y, Math.round(16 - up * 0.12), 1);
    wear(P, who, art, x, y - up - hop + crouch, 1);
    puffs(P, x, y, own, 1);
  }

  crest({ P, s, t, still, now, age, step, shocked }) {
    const { me: { x, y }, jump } = this;
    const high = Math.min(y - 40, s === 3 ? 74 : 96);
    const up = height(age, high);
    const flies = age > 0 && age < AIR;
    let art = this.looks(s, now);
    if (step?.hop) art = WALK[step.way > 0 ? 'right' : 'left'][step.foot ? 1 : 3];
    else if (age >= AIR && age < AIR + 170) art = CREST.squashed;
    else if (flies) art = up > high * 0.55 ? CREST.arms : CREST.wide;
    else if (!still && Math.floor(t / 310) % 13 === 0) art = CREST.asleep;
    else if (age >= AIR && age < AIR + 1400) art = CREST.arms;
    else if (shocked) art = CREST.wide;
    const breath = flies || step?.hop || still || Math.sin(t / 420) <= 0.6 ? 0 : 1;
    shadow(P, x + 3 - Math.round(up * 0.1), y - 1, Math.max(20, Math.round(46 - up * 0.16)), 3);
    wear(P, 'crest', art, x, y - up - (step?.hop ?? 0) - breath, 2, still ? 0 : jump.turns(now));
    puffs(P, x, y, age, 2);
  }

  /** He looks at the pointer while it moves, and otherwise at the other rocket. */
  looks(s, now) {
    const { pointer } = this.page;
    const right = now !== Infinity && pointer.t > now - 4000 ? within(this.scene, pointer)[0] / s - this.me.x : 60;
    if (right < -14) return CREST.left;
    return right > 14 ? CREST.right : CREST.rest;
  }

  /** Where the robot and what he holds is, or was when he let go of it. */
  crateAt(at) {
    const bay = bayOf(at);
    return Math.round(lerp(bay.foot[0], bay.top[0], this.robot.dropped?.up ?? this.robot.up));
  }

  /** He goes on loading, one crate at a time, and stops for a jump: who would not. */
  load({ P, at, t, still, age }) {
    const { robot: he } = this;
    const bay = bayOf(at);
    if (still) he.rest();
    else he.work(t, { gawks: age > 120 && age < 3300 });
    const x = Math.round(lerp(bay.foot[0], bay.top[0], he.up));
    const y = rampAt(bay, x);
    if (he.open > 0) hatch(P, bay, he.open, he.load, 0, 0);
    robot(P, x, y, { ...he.pose, spin: -x / 4.4, lit: still || Math.floor(t / 420) % 2 === 1 });
    he.stands = { x, y, tall: he.pose.crate ? 36 : 27 };
    if (!he.dropped) return;
    const from = this.crateAt(at);
    spill(P, from, rampAt(bay, from) - 34, he.lands, at.rocket.y + (bay.low ? 8 : 13), still ? 4000 : he.since(t));
  }

  /** One of the rocks by the flag. */
  stone({ P, s, at: { rock: { x, y } }, t, still, now, age }) {
    const { rock, me, walk, page: { pointer } } = this;
    const [px, py] = within(this.scene, pointer).map((v) => v / s);
    const near = (pointer.t > now - 5000 && Math.hypot(px - x, (py - y + 8) * 1.2) < 30)
      || (walk.to && Math.hypot(walk.to.x - x, walk.to.y - y) < 60)
      || (me.strolled && Math.abs(me.x - x) < 46 && Math.abs(me.y - y) < 40);
    const crest = { x: me.x - x, y: me.y - height(age, Math.min(me.y - 40, s === 3 ? 74 : 96)) - 15 - y };
    if (!still) rock.watch(now, { near, jumping: age > 200 && age < 3500 });
    shadow(P, x + 4, y, Math.round(24 + (still ? 0 : rock.up) * 60), 1);
    if (!still) kick(P, x, y, now - rock.startledAt, 14, 12, 9);
    lurker(P, x, y, still ? rock.stillPose(crest) : rock.pose(crest));
  }

  /** Who is at a place in the yard, of those who mind being clicked. */
  whoIs(x, y) {
    const { stands } = this.robot;
    if (stands && Math.abs(x - stands.x) < 12 && y < stands.y + 4 && y > stands.y - stands.tall) return 'robot';
    const { rock } = plan(yardOf(this.boxes()));
    return Math.abs(x - rock.x) < 13 && y < rock.y + 3 && y > rock.y - 16 ? 'rock' : undefined;
  }

  /** The pointer is a hand over whoever has something to say about it. */
  point(s) {
    const { pointer } = this.page;
    if (!pointer.mouse) return;
    const over = String(Boolean(this.whoIs(...within(this.scene, pointer).map((v) => v / s))));
    if (this.section.dataset.over !== over) this.section.dataset.over = over;
  }

  leap() {
    this.walk.stop();
    if (this.page.stage.calm) {
      this.mission.jump();
    } else {
      this.flipped = this.jump.go(performance.now()) === 'flips';
      if (!this.flipped) this.mission.jump();
    }
    this.speak();
  }

  click(event) {
    if (!this.site || event.target.closest(TAKEN)) return;
    const [x, y] = within(this.scene, { x: event.clientX, y: event.clientY }).map((v) => Math.round(v / this.site.s));
    const who = this.whoIs(x, y);
    if (who === 'robot') this.fumble();
    else if (who === 'rock') this.startle();
    else if (y >= this.site.horizon - this.site.oy + 9 && y <= this.site.H - this.site.oy - 4) this.send(x, y);
  }

  /** He sets off for the nearest place to `x`, `y` where he can stand, and whoever is there makes room. */
  send(x, y) {
    const yard = yardOf(this.boxes());
    const at = plan(yard);
    const to = footing(yard, at, x, y);
    if (!to || !this.me) return;
    const { me, walk, page: { stage } } = this;
    const now = performance.now();
    me.strolled = true;
    const from = stage.calm ? me : walk.at(now) ?? me;
    walk.go({ x: from.x, y: from.y }, to, Math.max(now, this.jump.at + AIR + 150));
    this.posts.send(makeRoom(yard, at, to), walk.trip.at + Math.max(0, walk.lasts - 4 * 360), now);
    if (stage.calm) for (const print of walk.landed(Infinity)) this.tread(print);
    this.speak();
    stage.changed();
  }

  /** One foot comes down: `foot` says which, and the other one a little further back. */
  tread({ x, y, way, foot }) {
    const { W, horizon, ox, oy } = this.site;
    const [a, b] = [x + ox, y + oy + (foot ? 1 : -4)];
    this.marks.push({ across: a / W, down: b - horizon, way });
    const print = new Pix(10, 5);
    bootprint(print, 0, 0, way);
    this.ground.getContext('2d').drawImage(print.canvas(), a - 5, b - 2);
    this.mission.tread();
    this.speak();
  }

  /** With his hands full the robot drops what is in them, and it turns out there was more than one in it. */
  fumble() {
    const { page: { stage }, robot: he } = this;
    // Where nothing moves he would never pick it up again
    if (stage.calm && he.dropped) he.dropped = undefined;
    else if (he.poke(performance.now()) === 'drops') this.tell('crate');
    stage.changed();
  }

  startle() {
    this.rock.startle();
    this.tell('rock');
    this.page.stage.changed();
  }

  tell(aside) {
    this.aside = aside;
    this.speak();
    this.page.later('aside', ASIDE, () => {
      this.aside = undefined;
      this.speak();
    });
  }

  speak() {
    say(this.note, noteFor(this.mission, this));
  }
}

/** How far the flag swings, `age` ms after he landed beside it. */
const shaken = (age) => (age > 0 && age < 900 ? Math.sin(age / 45) * (1 - age / 900) : 0);

/** Dust, where somebody jumped `age` ms ago and where he comes down again, `u` times as much of it. */
function puffs(P, x, y, age, u) {
  kick(P, x, y, age, 12, 9 * u, 3);
  kick(P, x, y, age - AIR, 16, 11 * u, 5);
}
