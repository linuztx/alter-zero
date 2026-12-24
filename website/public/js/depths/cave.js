// The dark: a painting nobody sees whole, six pairs of eyes, and a light on the
// end of a fish. See docs/distribution/website.md *The page*.
import { dots, plate } from '../dressing.js';
import { CAST, CREST, blocks } from '../mascots.js';
import { kept, lay, say } from '../page.js';
import { FONT, HUE, INK, SEA, TINT } from '../paints.js';
import { Pix, clamp, grain, ink, mixInk, pickInk, rnd } from '../pixels.js';
import { fit, within } from '../stage.js';
import { ground, reef } from './reef.js';

const FPS = 24;
/** Milliseconds the light stays on somebody who was asked for by name. */
const AIMED = 3600;
/** And until somebody who has just been caught can be surprised again. */
const CALM = 5000;

/** Where each of them lives, in dots, in a cave `W` by `H`. */
export function homes(W, H, small) {
  const sitting = (share, up = 8) => [W * share, ground(W * share, W, H, small) - up];
  if (small) {
    return {
      twin: sitting(0.14), skiter: [W * 0.34, H * 0.13], bloom: [W * 0.5, H * 0.47],
      crest: sitting(0.46), sprout: sitting(0.66, 34), gem: sitting(0.8, 13),
    };
  }
  return {
    twin: sitting(0.105), skiter: [W * 0.392, H * 0.075], bloom: [W * 0.43, H * 0.47],
    crest: sitting(0.52), sprout: sitting(0.645), gem: sitting(0.79, 13),
  };
}

/** The light, and the fish it belongs to. */
export class Lure {
  constructor(x, y) {
    this.x = x;
    this.y = y;
    /** The fish's top left corner, and which way it faces. */
    this.fishX = x - 30;
    this.fishY = y + 12;
    this.way = 1;
  }

  /** Goes some of the way to `x`, `y`, as far as it gets in so many `frames`; the fish keeps behind its own light. */
  follow(x, y, quick, frames = 1) {
    const share = (pace) => 1 - (1 - pace) ** frames;
    const light = share(quick ? 0.3 : 0.06);
    this.x += (x - this.x) * light;
    this.y += (y - this.y) * light;
    const ahead = this.x - (this.fishX + 15);
    if (Math.abs(ahead) > 6) this.way = Math.sign(ahead);
    const fish = share(0.07);
    this.fishX += (this.x + (this.way > 0 ? -46 : 16) - this.fishX) * fish;
    this.fishY += (this.y + 2 - this.fishY) * fish;
  }
}

export class Cave {
  constructor(dive, section) {
    this.dive = dive;
    this.canvas = section.querySelector('.cave');
    this.count = section.querySelector('.caught');
    this.portraits = section.querySelector('.portraits');
    /** Whoever has a name on the page lives here. Under the 404 page nobody does. */
    this.names = [...section.querySelectorAll('[data-who]')];
    /** Who has been caught in the light, and when they last were. */
    this.caught = new Map();
    /** Who was asked for by name, and when. */
    this.wanted = { who: null, t: -Infinity };
    this.painted = kept();
    this.lure = null;
    /** When it last moved. */
    this.moved = 0;
    for (const name of this.names) name.addEventListener('click', () => this.seek(name.dataset.who));
    dive.stage.play(this.canvas, FPS, (t, still) => this.draw(t, still));
    if (this.portraits) dive.stage.play(this.portraits, 6, (t, still) => this.drawPortraits(t, still));
  }

  seek(who) {
    this.wanted = { who, t: performance.now() };
    this.catch(who);
    this.dive.stage.changed();
  }

  catch(who) {
    this.caught.set(who, performance.now());
    const n = this.caught.size;
    say(this.count, n < this.names.length ? `${n} of ${this.names.length} caught in the light`
      : 'All six. In the app, /mascot puts your favourite on the startup banner');
  }

  draw(t, still) {
    const { dive, canvas } = this;
    const { g, w, s, W, H, P } = dive.paper(canvas);
    const small = s < 4;
    const top = dive.topOf(canvas);
    const { lit, murk } = this.painted([W, H, s, top, dive.height], () => {
      this.lure = null;
      return this.paint(W, H, s, top, small);
    });
    const home = homes(W, H, small);
    const quick = this.steer(t, still, home, W, H, s);
    const { lure } = this;

    P.copy(murk);
    const reach = small ? 42 : 60;
    shine(P, lit, lure, reach, still ? 0 : Math.sin(t / 90) * 0.12);
    const light = (x, y) => Math.max(0, 1 - Math.hypot(x - lure.x, y - lure.y) / reach);
    motes(P, light, t, still);
    let nearest = null;
    this.names.forEach((name, i) => {
      const { who } = name.dataset;
      const [x, y] = this.sitting(who, home[who], t, still);
      const seen = light(...home[who]);
      if (who === 'skiter') thread(P, x, y - 6, seen);
      if (seen > LIT) reveal(P, who, x, y, seen, this.jumping(who, still));
      else if (still || Math.sin(t / 700 + i * 2.1) > -0.86) eyes(P, x, y, this.caught.has(who) ? ink(HUE[who]) : EYES);
      if (quick && seen > 0.66 && performance.now() - (this.caught.get(who) ?? -Infinity) > CALM) this.catch(who);
      if (seen > 0.5 && seen > (nearest?.seen ?? 0)) nearest = { name, x, y, seen };
    });
    angler(P, lure, light, t, still);
    lay(g, P, s);
    if (nearest) label(g, nearest, s, w);
  }

  /** The lit painting in three strengths, and what is left of it without any light. */
  paint(W, H, s, top, small) {
    const { dive } = this;
    const day = reef(W, H, small);
    const night = new Pix(W, H);
    const { shade } = dive;
    // The page's own water, its weave lined up with the painting behind the page
    const offset = Math.round(top / s) & 3;
    for (let y = 0; y < H; y += 1) {
      for (let x = 0; x < W; x += 1) night.dot(x, y, pickInk(SEA, shade(top + y * s), x, y + offset));
    }
    const mixed = (strength) => {
      const Q = new Pix(W, H);
      for (let i = 0; i < Q.d.length; i += 1) Q.d[i] = mixInk(night.d[i], day.d[i], strength((i / W) | 0));
      return Q;
    };
    return {
      lit: [0.34, 0.68, 1].map((k) => mixed(() => k)),
      // It has no edges to give it away
      murk: mixed((y) => 0.085 * clamp(Math.min(y / 26, (H - y) / 34), 0, 1)),
    };
  }

  /** Sends the light to whoever was asked for, after the pointer, or wherever it likes, and returns whether somebody holds it. */
  steer(t, still, home, W, H, s) {
    const { dive, canvas, wanted } = this;
    const [px, py] = within(canvas, dive.pointer).map((v) => v / s);
    const now = performance.now();
    const held = !still && now - dive.pointer.t < 9000 && px > 0 && px < W && py > -3 && py < H + 3;
    const aim = home[still || now - wanted.t < AIMED ? wanted.who : null];
    let goal = [W * (0.45 + Math.sin(t / 5200) * 0.34), H * (0.52 + Math.sin(t / 3100) * 0.26)];
    if (aim) goal = [aim[0] + 12, aim[1] - 9];
    else if (held) goal = [px, py];
    else if (still) goal = [home.crest[0] + 4, home.crest[1] - 10];
    if (!this.lure || still) this.lure = new Lure(...goal);
    // By the clock, or it would never get to anybody where frames are few. In a still it has long been there
    this.lure.follow(...goal, held, still ? Infinity : clamp(((t - this.moved) * FPS) / 1000, 0, FPS));
    this.moved = t;
    return held;
  }

  jumping(who, still) {
    return !still && performance.now() - (this.caught.get(who) ?? -Infinity) < 700;
  }

  /** Where somebody is just now. Being caught makes anybody jump. */
  sitting(who, [x, y], t, still) {
    const since = performance.now() - this.caught.get(who);
    const jump = this.jumping(who, still) ? Math.abs(Math.sin(since / 110)) * 5 : 0;
    // Bloom floats
    const float = who === 'bloom' && !still ? Math.sin(t / 900) * 2 : 0;
    return [Math.round(x), Math.round(y - jump + float)];
  }

  drawPortraits(t, still) {
    const { portraits, names, caught } = this;
    const [g, w, h] = fit(portraits);
    g.clearRect(0, 0, w, h);
    names.forEach((name, i) => {
      const { who } = name.dataset;
      const { offsetLeft: x, offsetTop: y } = name.parentNode;
      const seen = caught.has(who);
      const nod = seen && !still && Math.sin(t / 500 + i) > 0.6 ? 4 : 0;
      g.fillStyle = seen ? HUE[who] : '#0f4354';
      for (const [bx, by, bw, bh] of blocks(CAST[who])) g.fillRect(x + bx * 4, y + 14 - nod + by * 4, bw * 4, bh * 4);
      if (seen) return;
      g.fillStyle = '#7fd6cb';
      g.font = `700 34px ${FONT.sign}`;
      g.textBaseline = 'middle';
      g.textAlign = 'center';
      g.fillText('?', x + 36, y + 40);
      g.textAlign = 'left';
    });
  }
}

const DARK = ink('#04141f');
const PALE = ink('#dffcf0');
const EYES = ink('#ffe27a');
/** From here on you see who it is, not only the eyes. */
const LIT = 0.085;

/** Uncovers the painting round the light, stronger the nearer, the three strengths woven into each other. */
function shine(P, lit, { x: cx, y: cy }, reach, flicker) {
  for (let y = Math.max(0, (cy - reach) | 0); y < Math.min(P.h, cy + reach); y += 1) {
    for (let x = Math.max(0, (cx - reach) | 0); x < Math.min(P.w, cx + reach); x += 1) {
      const d = Math.hypot(x - cx, y - cy) / reach;
      if (d >= 1) continue;
      const v = (1 - d) * 4.6 + flicker + grain(x, y) - 0.5;
      const i = y * P.w + x;
      if (v > 0.5) P.d[i] = lit[v > 2.4 ? 2 : v > 1.3 ? 1 : 0].d[i];
    }
  }
}

/** Specks sinking through the light. */
function motes(P, light, t, still) {
  for (let i = 0; i < 90; i += 1) {
    const x = (rnd(i, 1) * P.w + (still ? 0 : Math.sin(t / 3000 + i) * 6 + (t / 900) * (rnd(i, 4) - 0.5))) % P.w;
    const y = (rnd(i, 2) * P.h + (still ? 0 : (t / 420) * (0.4 + rnd(i, 3)))) % P.h;
    const seen = light(x, y);
    if (seen > 0.1) P.dot(x, y, mixInk(DARK, PALE, Math.min(1, seen * 1.6)));
  }
}

/** What Skiter hangs by. Out of the light it is only a dotted line. */
function thread(P, x, end, seen) {
  for (let y = 0; y < end; y += 1) if (seen > 0.2 || y % 3 === 0) P.dot(x, y, mixInk(DARK, PALE, Math.max(0.12, seen)));
}

function reveal(P, who, x, y, seen, jumping) {
  const strength = Math.min(1, seen * 1.9);
  const tint = TINT[who];
  const art = who === 'crest' && jumping ? CREST.arms : CAST[who];
  P.mascot(art, x - 9, y - 5, 1, (k) => mixInk(DARK, typeof tint === 'function' ? tint(k) : tint, strength), DARK);
}

function eyes(P, x, y, c) {
  P.rect(x - 4, y - 1, 2, 2, c);
  P.rect(x + 3, y - 1, 2, 2, c);
}

const ANGLER = [
  '..........KKKKKKKK............',
  '.......KKKBBBBBBBBKKK.........',
  '.....KKBBBBBBBBBBBBBBKK.......',
  '....KBBBBBBbbbbBBBBBBBBKK.....',
  'K..KBBBBBbbbbbbbBBBEEEBBBK....',
  'KK.KBBBBbbbbbbbbbBBEKEBBBBK...',
  'KBKBBBBbbbbbbbbbbBBEEEBBBBBK..',
  'KBBBBBBbbbbbbbbbbbBBBBBBBTKT..',
  'KBBBBBbbFFFbbbbbbBBBBBTKTK....',
  'KBBBBBbFFFFFbbbbBBBTKTK.......',
  'KBKBBBbbFFFFbbbbBBKK..........',
  'KK.KBBBbbFFbbbBBBKT.T.T.T.....',
  'K..KBBBBbbbbbBBBBBKTKTKTKTKK..',
  '....KBBBBBBBBBBBBBBBBBBBBBK...',
  '.....KKBBBBBBBBBBBBBBBBKK.....',
  '.......KKKBBBBBBBBBKKKK.......',
  '..........KKKKKKKKK...........',
];
const SKIN = { K: '#06060f', B: '#5b3f8c', b: '#8a62b8', F: '#c07bd0', T: '#fff6dc', E: '#f3fff9' };
const LAMP = ink('#ffe89a');

/** Try not to think about it. */
function angler(P, lure, light, t, still) {
  const x = Math.round(lure.fishX);
  const y = Math.round(lure.fishY + (still ? 0 : Math.sin(t / 620) * 1.6));
  const seen = light(x + 15, y + 6) * 0.5 + 0.34;
  const inks = Object.fromEntries(Object.entries(SKIN).map(([letter, hex]) => {
    const own = letter === 'K' || letter === 'E' ? 1 : letter === 'T' ? Math.min(1, seen + 0.4) : seen;
    return [letter, mixInk(DARK, ink(hex), own)];
  }));
  P.art(ANGLER, inks, x, y, lure.way < 0);
  rod(P, x + (lure.way < 0 ? 8 : 21), y, lure);
  P.rect(lure.x - 2, lure.y - 1, 5, 3, LAMP);
  P.rect(lure.x - 1, lure.y - 2, 3, 5, LAMP);
  P.rect(lure.x - 1, lure.y - 1, 3, 3, INK.W);
}

const FIN = ink(SKIN.F);

/** From its forehead up and over to the light. */
function rod(P, x, y, lure) {
  const bend = [(x + lure.x) / 2, Math.min(y, lure.y) - 9];
  for (let i = 0; i <= 40; i += 1) {
    const k = i / 40;
    const [a, b, c] = [(1 - k) ** 2, 2 * k * (1 - k), k * k];
    P.dot(a * x + b * bend[0] + c * lure.x, a * (y + 1) + b * bend[1] + c * (lure.y - 1), mixInk(DARK, FIN, 0.5 + k * 0.5));
  }
}

/** Who that is, and what they guard. */
function label(g, { name, x, y }, s, w) {
  const { who, trick } = name.dataset;
  const title = name.textContent;
  g.textBaseline = 'middle';
  g.textAlign = 'left';
  g.font = `700 15px ${FONT.code}`;
  const small = g.measureText(trick).width;
  g.font = `700 32px ${FONT.sign}`;
  const big = g.measureText(title).width;
  const wide = dots(big + small + 40);
  const left = clamp(x * s - wide / 2, 8, w - wide - 8);
  const top = Math.max(8, (y - 8) * s - 66);
  plate(g, '#02080f', left, top, wide, 40);
  g.fillStyle = HUE[who];
  g.fillText(title, left + 14, top + 21);
  g.fillStyle = '#f3fff9';
  g.font = `700 15px ${FONT.code}`;
  g.fillText(trick, left + 26 + big, top + 22);
}
