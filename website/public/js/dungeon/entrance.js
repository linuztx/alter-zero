// The way in: Crest and his friends in front of the biggest bug in the codebase.
// It is made of code, and it was one missing semicolon all along.
// See docs/distribution/website.md *The page*.
import { Layers } from '../layers.js';
import { CREST } from '../mascots.js';
import { say } from '../page.js';
import { FONT, INK } from '../paints.js';
import { clamp, ease, ink, lerp, mixInk, rnd } from '../pixels.js';
import { Creature, GONE, eye, print, scatter } from './code.js';
import { RISE, embers, sconce } from './fire.js';
import { flameOf, friend, guide } from './folk.js';
import { FLOOR, HEART, SPACE, ladybird, semicolon } from './ladybird.js';
import { HUE, Room, kindle, lamp } from './light.js';
import { STONE, arch, bricks, moss, paving, pillar } from './stone.js';
import { Wisp, scratch } from './wisp.js';

const WORDS = {
  fix: { button: 'Fix the bug', note: 'Fourteen thousand lines, and it has been here since 2009.', told: 'You put the bug back. Nobody has ever done that before.' },
  back: { button: 'Put it back', note: 'It was one missing semicolon. It says it is sorry.', told: 'The bug falls apart. It was one missing semicolon.' },
};

/** Below this width the text goes over the bug instead of beside it. */
const STACKED = 1181;
/** From this width there is room to stand on the floor beside the install panel. */
const ROOMY = 1380;

/**
 * Where everything is in a scene of `w` by `h` pixels: Crest, his friends and
 * the way down in dots of `s` pixels, the bug and what is scratched into the
 * walls in pixels. `iron` is the box of the install panel.
 */
export function plan(w, h, s, iron) {
  const small = w < 760;
  const stacked = !small && w < STACKED;
  // In one column the words beside the button run in under his feet, so the floor is deeper
  let floor = 50;
  if (small) floor = 79;
  else if (stacked) floor = 60;
  const ground = Math.ceil(h / s) - floor;
  const k = small ? clamp(w / 760, 0.46, 0.8) : Math.min(clamp(w / 1412, 0.7, 1.3), (h - 150) / SPACE.h);
  const bug = { x: w - SPACE.w * k, y: (ground + 11) * s - SPACE.h * k, k };
  const left = small ? 3 : Math.round(clamp(w * 0.05, 20, 72) / s) - 1 + Math.round(Math.max(0, w - 1440) / 2 / s);
  const beside = w > ROOMY;
  let x = left + 108;
  if (small) x = 24;
  else if (beside) x = Math.round((iron.x + iron.w) / s) - 13;
  const crest = { x, y: ground + (small ? 27 : 24) };
  return {
    small, ground, bug, crest,
    // Where the semicolon stops to say it is sorry: beside him, and over the words about it
    sorry: { x: crest.x + (small ? 40 : 60), y: ground + 15 },
    // The middle of the way down, half as wide as it is
    hole: { x: Math.round((bug.x + 470 * k) / s), half: Math.round(small ? 50 : 88 * k) },
    post: small ? null : { x: Math.round(bug.x / s) - 12, y: stacked ? ground - 86 : 66 },
    friends: small ? [] : [['twin', 0], ['gem', -4], ['bloom', 1], ['sprout', -4]].map(([who, down], i) => ({ who, x: left + i * 20, y: ground + 19 + down })),
    words: scratched({ small, stacked, beside, w, h, right: iron.x + iron.w }).map(([text, wordX, wordY, tilt]) => ({ text, x: wordX, y: wordY, tilt })),
  };
}

function scratched({ small, stacked, beside, w, h, right }) {
  if (small) return [["// don't touch, it works", w * 0.06, h * 0.72, -0.04], ['// sorry', w * 0.1, h * 0.79, 0.05]];
  if (stacked) return [["// don't touch, it works", w * 0.05, h - 600, -0.03], ['// sorry', w * 0.08, h - 490, 0.05]];
  const low = h < 830;
  return [
    ...(low ? [] : [["// don't touch, it works", w * 0.53, h * 0.115, -0.03]]),
    ['// TODO 2009', w * 0.82, h * 0.07, 0.04],
    beside ? ['// sorry', right - 61, low ? 198 : 268, -0.08] : ['// sorry', w * 0.535, h * 0.26, -0.08],
    ['// works on my machine', w * 0.74, h * 0.93, 0.02],
  ];
}

/** How long the semicolon is in the air, and when it goes through. */
const FLIGHT = 520;
const THROUGH = 560;
/** How long it takes to put a bug back together, and how far apart it is when that begins. */
const MEND = 900;
const APART = 1500;
/** When something small has got out from under the pieces, and how long it walks. */
const OUT = 1500;
const STROLL = 2600;

/**
 * What happens `age` ms after the button was pressed: `shot` is how far the
 * semicolon has flown, `fall` how long the bug has been falling apart, and `walk`
 * how far the semicolon has walked, or nothing while it hasn't.
 */
export function timing(fixed, age) {
  if (!fixed) return { shot: 1, fall: age < MEND ? (1 - age / MEND) * APART : 0 };
  const fall = age - THROUGH;
  return { shot: clamp(age / FLIGHT, 0, 1), fall, walk: fall > OUT ? clamp((fall - OUT) / STROLL, 0, 1) : undefined };
}

/** How long the bug can do without being printed again: it is slow, and there is a lot of it. */
const REPRINT = 120;

export class Entrance {
  constructor(page, section, run) {
    this.page = page;
    this.run = run;
    this.box = section.querySelector('.scene');
    this.iron = section.querySelector('.board');
    this.note = section.querySelector('[data-note]');
    this.button = section.querySelector('[data-fix]');
    this.layers = new Layers(page, this.box);
    this.room = new Room();
    this.wisp = new Wisp(page, this.box);
    this.bug = new Creature(76, 37, 0, 52);
    this.fixed = false;
    this.changedAt = -Infinity;
    this.button.addEventListener('click', () => this.fix());
    page.stage.play(this.box, 15, (t, still) => this.draw(t, still), section);
  }

  fix() {
    this.fixed = !this.fixed;
    this.changedAt = performance.now();
    const words = this.fixed ? WORDS.back : WORDS.fix;
    say(this.button, words.button);
    say(this.note, words.note);
    if (this.fixed) this.run.beat('semicolon');
    else this.run.revive('semicolon');
    this.run.say(words.told);
    this.page.stage.changed();
  }

  draw(t, still) {
    const { page, layers, wisp } = this;
    const { w, h, s, W, H, sheets: [back, front] } = layers.begin();
    const at = plan(w, h, s, page.boxOf(this.iron, this.box));
    const { small, ground, crest, hole, post } = at;
    const now = timing(this.fixed, still ? Infinity : performance.now() - this.changedAt);
    wisp.fly(w, h, t, still);

    const torch = flameOf(crest.x, crest.y);
    const lamps = [lamp(torch.x, torch.y, small ? 90 : 150, 1.14, HUE.fire, 0)];
    if (post) lamps.push(lamp(post.x, post.y - 4, 66, 0.72, HUE.fire, 3));
    this.room.show(back, t, [ground, hole.x, hole.half, post?.x], (P) => hall(P, W, H, at), lamps);
    kindle(back, this.room.day, wisp.light(s, small ? 30 : 46));
    // Light comes up the steps that it stood in front of
    if (this.fixed && now.fall > 200) kindle(back, this.room.day, lamp(hole.x, ground - 30, clamp((now.fall - 200) / 20, 0, 70), 0.9, HUE.dawn));
    if (post) sconce(back, post.x, post.y, true, t);

    this.drawBug(at, torch, now, t, still);
    this.write(at, torch, now, t);
    this.stand(front, at, now, t, still);
    wisp.draw(front, s, t);
    layers.show();
  }

  /** The bug, or its pieces, on the canvas behind the words. */
  drawBug({ bug: at }, torch, { shot, fall }, t, still) {
    const { layers, bug, wisp } = this;
    const { w, h, s } = layers.frame;
    if (fall >= GONE) {
      if (this.printed) layers.type(0, { x: 0, y: 0, w: 0, h: 0 });
      this.printed = undefined;
      return;
    }
    if (fall > 0) {
      this.pieces ??= bug.pieces();
      const g = layers.type(0, { x: 0, y: at.y, w, h: h - at.y });
      g.translate(at.x, at.y);
      g.scale(at.k, at.k);
      scatter(g, this.pieces, fall, { hit: HEART, floor: FLOOR });
      this.printed = 'in pieces';
      return;
    }
    this.pieces = undefined;
    // It holds its breath while the semicolon is on its way
    const printed = [w, h, this.fixed ? t : Math.floor(t / REPRINT)].join();
    if (printed === this.printed) return;
    this.printed = printed;
    const { eyes } = ladybird(bug, still ? 1200 : t, [(torch.x * s - at.x) / at.k, (torch.y * s - at.y) / at.k - 20]);
    const g = layers.type(0, { x: at.x, y: at.y, w: SPACE.w * at.k, h: SPACE.h * at.k });
    g.translate(at.x, at.y);
    g.scale(at.k, at.k);
    print(g, bug, { flash: this.fixed && shot >= 1 });
    const look = {
      x: clamp((wisp.x - at.x - 196 * at.k) / 240, -1, 1),
      y: clamp((wisp.y - at.y - 410 * at.k) / 240, -1, 1),
      shut: !still && !this.fixed && Math.floor(t / 260) % 17 === 0,
    };
    // They open wide when it sees what is coming
    for (const [x, y, r] of eyes) eye(g, x, y, r + (this.fixed ? 1 : 0), s, look);
  }

  /** What is scratched into the walls, the semicolon on its way, and the sparks off the torch. */
  write({ small, words, bug }, torch, { shot }, t) {
    const { layers, wisp } = this;
    const { w, h, s } = layers.frame;
    const [x, y] = [torch.x * s, torch.y * s];
    const flying = this.fixed && shot < 1;
    const top = flying || !small ? 0 : Math.min(y - 26 - RISE, ...words.map((word) => word.y - 24));
    const g = layers.type(1, { x: 0, y: top, w, h: h - top });
    const lit = [
      { x: wisp.x, y: wisp.y, reach: small ? 90 : 170, strength: 0.9 },
      { x, y, reach: small ? 130 : 260, strength: 0.5 },
    ];
    for (const { text, x: left, y: line, tilt } of words) scratch(g, text, left, line, lit, { tilt });
    if (flying) {
      const [toX, toY] = [bug.x + HEART[0] * bug.k, bug.y + HEART[1] * bug.k];
      const at = [lerp(x, toX, shot), lerp(y, toY, shot) - Math.sin(shot * Math.PI) * 90];
      g.font = `700 ${46 + shot * 20}px ${FONT.code}`;
      g.textAlign = 'center';
      g.textBaseline = 'middle';
      g.lineWidth = 8;
      g.strokeStyle = '#07070d';
      g.strokeText(';', ...at);
      g.fillStyle = '#ffd24a';
      g.fillText(';', ...at);
    }
    embers(g, x, y - 26, t, small ? 10 : 22);
  }

  /** Everybody who stands in front of it. */
  stand(P, { ground, crest, hole, sorry, friends }, { fall, walk }, t, still) {
    const joy = this.fixed && fall > 140 && fall < 3240;
    let art = CREST.right;
    if (joy) art = CREST.arms;
    else if (!still && Math.floor(t / 310) % 13 === 0) art = CREST.shut;
    guide(P, crest.x, crest.y, t, { art, up: joy ? Math.floor(Math.abs(Math.sin(fall / 120)) * 5) : Number(Math.sin(t / 300) > 0.2) });
    if (this.fixed && walk !== undefined) {
      semicolon(P, lerp(hole.x, sorry.x, ease(walk)), lerp(ground + 13, sorry.y, walk), t, { still, hop: walk < 1 ? 3 : 1 });
    }
    friends.forEach(({ who, x, y }, i) => friend(P, who, x, y, t, i, { still, joy }));
  }
}

const DEEP = ink('#3a3850');

/** The hall by day: a wall, and a way down in it with arch after arch. */
function hall(P, W, H, { small, ground, hole, post }) {
  const tall = Math.round(hole.half * 1.55);
  bricks(P, 0, 0, W, ground, 'gate');
  paving(P, ground, H - ground, 'gate');
  moss(P, 0, 24, W * 0.5, ground - 40, W / 9);
  moss(P, hole.x - hole.half - 26, ground - 60, hole.half * 2 + 50, 50, 12, 5);
  arch(P, hole.x, ground, hole.half, tall, 'gate', INK.X, 9);
  const stone = STONE.gate;
  [[0.72, 0.74, 9], [0.53, 0.56, 16], [0.39, 0.43, 21], [0.28, 0.33, 25]].forEach(([across, up, down], i) => {
    const deeper = i + 1;
    const half = hole.half * across;
    const base = ground - down;
    const spring = base - tall * up + half;
    for (let y = Math.floor(spring - half - 4); y < ground; y += 1) {
      for (let x = Math.floor(hole.x - half - 4); x <= hole.x + half + 4; x += 1) {
        const out = y < spring ? Math.hypot(x - hole.x, y - spring) : Math.abs(x - hole.x);
        const round = y < spring ? Math.atan2(y - spring, x - hole.x) * half : y;
        if (out <= half && y < base) P.dot(x, y, mixInk(DEEP, INK.K, deeper * 0.22));
        else if (out < half + 3 && y < base + 1) P.dot(x, y, mixInk(stone[(Math.floor(round / 6) & 1) + 2], INK.K, 0.12 + deeper * 0.16));
      }
    }
    // A step
    P.rect(hole.x - half - 2, base, half * 2 + 4, 1, mixInk(stone[1], INK.K, deeper * 0.17));
    P.rect(hole.x - half - 2, base + 1, half * 2 + 4, 3, mixInk(stone[3], INK.K, deeper * 0.17));
  });
  if (!small) {
    pillar(P, post.x, 0, ground + 2, 'gate');
    pillar(P, -2, 0, ground + 2, 'gate', 7);
  }
  // Rubble
  for (let i = 0; i < W / 18; i += 1) {
    P.rect(rnd(i, 80) * W, ground + 8 + rnd(i, 81) * (H - ground - 14), 2 + rnd(i, 82) * 3, 1 + rnd(i, 83) * 2, stone[4]);
  }
}
