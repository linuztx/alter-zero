// The way out: a sun made of tests that passed, and everybody who came along to see
// it. See docs/distribution/website.md *The page*.
import { Layers } from '../layers.js';
import { CREST } from '../mascots.js';
import { kept } from '../page.js';
import { FONT, INK, SEAM, TINT, ramp } from '../paints.js';
import { clamp, grain, lerp, pickInk, rnd } from '../pixels.js';
import { friend, guide, under } from './folk.js';
import { semicolon } from './ladybird.js';
import { MONSTERS } from './monsters.js';
import { OUTSIDE } from './run.js';
import { country, sky } from './sky.js';
import { bubble } from './speech.js';

/** Where everybody stands, for a `meadow` in dots on a scene `W` by `H`. */
export function plan(meadow, small, W, H) {
  const ground = Math.round(meadow.y + meadow.h) - (small ? 14 : 20);
  const land = (x) => ground + Math.round(Math.sin(x * 0.021 + 1) * 3 + Math.sin(x * 0.05) * 1.2);
  const tiny = meadow.w < 114;
  const right = Math.round(meadow.x + meadow.w);
  const post = right - (small ? (tiny ? 9 : 14) : 19);
  const crest = Math.round(meadow.x + (small ? meadow.w * (tiny ? 0.29 : 0.32) : clamp(meadow.w - 117, 14, 48)));
  const gap = Math.min(22, (post - crest - 54) / 2);
  const first = Math.min(crest + 37, post - 21 - gap * 2);
  // From the back to the front, each by the left of its feet
  let friends = [['gem', first + gap, -6], ['twin', first, 0], ['bloom', first + gap * 2, 0]];
  if (small) {
    friends = [['twin', crest + (tiny ? 30 : 35), 2], ['bloom', crest - 28, -3]];
    // A third one would be behind the lower sign on most phones
    if (crest + 49 + 18 <= post - 9) friends.unshift(['gem', crest + 49, -8]);
  }
  return {
    small, meadow, ground, land, post, crest, W, H,
    horizon: ground - (small ? 26 : 34),
    sun: Math.round(meadow.x + meadow.w * (small ? 0.5 : 0.46)),
    friends: friends.map(([who, x, down]) => ({ who, x: Math.round(x), down })),
    foot: (x) => land(x) + (small ? 1 : 3),
  };
}

export class Dawn {
  constructor(page, section, run) {
    this.page = page;
    this.run = run;
    this.box = section.querySelector('.scene');
    this.meadow = section.querySelector('.meadow');
    this.layers = new Layers(page, this.box);
    this.painted = kept();
    page.stage.play(this.box, 14, (t, still) => this.draw(t, still), section);
  }

  draw(t, still) {
    const { page, layers, run } = this;
    const { w, s, W, H, sheets: [P] } = layers.begin();
    const box = page.boxOf(this.meadow, this.box);
    const at = plan({ x: box.x / s, y: box.y / s, w: box.w / s, h: box.h / s }, w < 760, W, H);
    const place = [at.ground, at.sun, at.crest];
    layers.paint(0, place, (air) => sky(air, at));
    P.copy(this.painted([W, H, ...place], () => {
      const land = page.sheet('land', W, H);
      country(land, at);
      return land;
    }));
    this.shine(at, t, still, s);

    const glad = !still && Math.floor(t / 4000) % 3 === 0;
    const up = glad ? Math.floor(Math.abs(Math.sin(t / 130)) * 5) : 0;
    this.stand(P, at, { t, still, glad, up });
    const arms = signpost(P, at);
    friend(P, 'sprout', at.post - 9, arms.top - 4, t, 3, { still, joy: glad });
    if (!run.beaten.has('semicolon') && W > 290) watcher(P, W - 17, 27, t, still);
    layers.show();
    this.write(at, arms, glad && run.floor === OUTSIDE && t % 4000 < 2600, s);
  }

  /** The sun, its rays, and a few birds. */
  shine({ small, sun, horizon }, t, still, s) {
    const { w } = this.layers.frame;
    const [wide, high, round] = small ? [8, 12, 74] : [11, 16, 136];
    const x = sun * s;
    const y = (horizon - (small ? 13 : 25)) * s;
    const over = round + 160;
    const g = this.layers.type(0, { x: 0, y: y - over, w, h: horizon * s - y + over + 40 });
    g.font = `700 ${high - 1}px ${FONT.code}`;
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    disc(g, x, y, { wide, high, round, small }, still ? 0 : Math.floor(t / 700));
    rays(g, x, y, round, horizon * s, t, still);
    if (still) return;
    g.font = `700 20px ${FONT.code}`;
    g.fillStyle = '#2c2459';
    for (let i = 0; i < 5; i += 1) {
      const far = (t / 46000 + i * 0.037) % 1;
      const height = horizon * s * (0.42 - (i % 3) * 0.05) + Math.sin(t / 900 + i * 2) * 10 + Math.abs(i - 2) * 16;
      g.fillText(Math.floor(t / 260 + i) % 2 ? 'v' : '~', far * (w + 80) - 40, height);
    }
  }

  /** Him with his torch blown out, his friends, and whoever they beat on the way, who has nowhere else to be. */
  stand(P, { small, meadow, crest, friends, foot }, { t, still, glad, up }) {
    const { beaten } = this.run;
    let art = CREST.rest;
    if (glad) art = CREST.arms;
    else if (!still && Math.floor(t / 310) % 13 === 0) art = CREST.shut;
    guide(P, crest, foot(crest) + 4, t, { art, up, bare: true });
    smoking(P, crest + 23, foot(crest) - 18 - up, t);
    const order = { twin: 0, gem: 1, bloom: 2 };
    for (const { who, x, down } of friends) friend(P, who, x, foot(x) + down + 1, t, order[who], { still, joy: glad });
    ['one', 'two', 'three'].filter((foe) => beaten.has(foe)).forEach((foe, i) => {
      const { remains } = MONSTERS[foe];
      const half = remains[0].length >> 1;
      const x = small ? Math.round(meadow.x) + 9 + i * 15 : crest - 54 - i * 22;
      const y = foot(x) + (small ? 14 : 13) + (i % 2) * 3;
      under(P, x, y, half);
      P.art(remains, INK, x - half, y - remains.length + 1 - (still ? 0 : Math.floor(Math.abs(Math.sin(t / 260 + i)) * 2)));
    });
    if (!beaten.has('semicolon')) return;
    // The bug from the entrance is a semicolon now, on a lead
    const side = small ? 1 : -1;
    const x = crest + (small ? 27 : -33);
    const y = foot(x) + (small ? 15 : 14);
    semicolon(P, x, y, t, { still });
    for (let i = 0; i <= 14; i += 1) {
      const k = i / 14;
      P.rect(lerp(crest + side * 17, x - side * 5, k), lerp(foot(crest) - 6, y - 13, k) + Math.sin(k * Math.PI) * 7, 2, 1, i % 2 ? INK.t : INK.T);
    }
  }

  /** What the signs say, and he. */
  write(at, arms, says, s) {
    const { small, meadow, crest, foot, ground, W, H, post } = at;
    const named = !small && meadow.w > 150;
    const top = Math.min(arms.main.y - 20, foot(crest) - 62) * s;
    const part = { x: 0, y: top, w: W * s, h: (named ? H : ground + 4) * s - top };
    this.layers.keep(1, [says, post, crest, ground], (g) => {
      g.textAlign = 'center';
      g.textBaseline = 'middle';
      g.fillStyle = '#2b1a12';
      g.font = `700 ${small ? 14 : 20}px ${FONT.code}`;
      g.fillText('main', arms.main.x * s, arms.main.y * s);
      g.fillText('prod', arms.prod.x * s, arms.prod.y * s);
      if (named) {
        g.font = `700 14px ${FONT.code}`;
        g.fillText('node_modules', (Math.round(meadow.x + meadow.w) - 23.5) * s, (H - 27.5) * s + 1);
      }
      if (says) bubble(g, 'daylight!', crest * s, (foot(crest) - (small ? 40 : 46)) * s, { room: W * s });
    }, part);
  }
}

const PASSED = 'passed ok ';

/** The sun, written out of tests that passed. They go by, one letter for each `roll`. */
function disc(g, x, y, { wide, high, round, small }, roll) {
  const rows = Math.ceil(round / high);
  const half = (j) => Math.sqrt(Math.max(0, round * round - (j * high) ** 2));
  g.fillStyle = small ? '#fff1bf' : '#ffdf8e';
  for (let j = -rows; j <= rows; j += 1) {
    const columns = Math.floor(half(j) / wide);
    if (half(j)) g.fillRect(x - columns * wide - wide / 2, y + j * high - high / 2, columns * wide * 2 + wide, high + 0.5);
  }
  const letters = { '#e9a13c': [], '#d97f34': [], '#bf5a3a': [] };
  for (let j = -rows; j <= rows; j += 1) {
    const columns = Math.ceil(half(j) / wide) - 1;
    for (let i = -columns; i <= columns; i += 1) {
      const far = Math.hypot(i * wide, j * high) / round;
      const n = (((i + j * 3 + roll) % PASSED.length) + PASSED.length) % PASSED.length;
      letters[far < 0.45 ? '#e9a13c' : far < 0.78 ? '#d97f34' : '#bf5a3a'].push([PASSED[n], x + i * wide, y + j * high]);
    }
  }
  for (const [colour, all] of Object.entries(letters)) {
    g.fillStyle = colour;
    for (const one of all) if (one[0] !== ' ') g.fillText(...one);
  }
}

const RAYS = 40;

function rays(g, x, y, round, horizon, t, still) {
  for (let k = 0; k < 6; k += 1) {
    g.fillStyle = `rgb(255 236 170 / ${(0.9 - k * 0.14).toFixed(2)})`;
    for (let n = 0; n < RAYS; n += 1) {
      if (k >= (n % 2 ? 3 : 6)) continue;
      const angle = (n / RAYS) * Math.PI * 2 + (still ? 0 : t / 26000);
      const far = round + 22 + k * 19 + (still ? 0 : Math.sin(t / 700 + n) * 4);
      const down = y + Math.sin(angle) * far;
      if (down > horizon) continue;
      const slope = angle % Math.PI;
      let stroke = '/';
      if (slope < 0.4 || slope > 2.74) stroke = '-';
      else if (slope < 1.18) stroke = '\\';
      else if (slope < 1.96) stroke = '|';
      g.fillText(stroke, x + Math.cos(angle) * far, down);
    }
  }
}

/** His torch, which he doesn't need out here. */
function smoking(P, x, y, t) {
  P.rect(x - 2, y, 5, 19, INK.K);
  P.rect(x - 1, y, 3, 18, INK.b);
  P.rect(x - 1, y, 1, 18, INK.B);
  P.rect(x - 3, y - 2, 7, 5, INK.K);
  P.rect(x - 2, y - 1, 5, 3, INK.N);
  P.rect(x - 2, y + 9, 5, 4, SEAM);
  P.rect(x - 1, y + 9, 3, 3, TINT.crest(1));
  for (let i = 0; i < 16; i += 1) {
    const age = (t / 3400 + i / 16) % 1;
    if (grain(i * 3, Math.floor(age * 40)) <= age * 0.9) continue;
    P.rect(x + Math.round(Math.sin(age * 8 + i) * (1 + age * 5)), y - 3 - age * 34, age > 0.5 ? 2 : 1, 1, age > 0.5 ? INK.v : INK.W);
  }
}

const PLANK = ramp('LlBb');

/** Which way is which. Returns where the words go, and the top of the post. */
function signpost(P, { small, post, foot }) {
  const bottom = foot(post) + 2;
  const top = bottom - (small ? 34 : 46);
  P.rect(post - 2, top - 4, 5, bottom - top + 6, INK.K);
  P.rect(post - 1, top - 3, 3, bottom - top + 4, INK.b);
  P.rect(post - 1, top - 3, 1, bottom - top + 4, INK.B);
  const arm = (y, right, wide) => {
    const x = right ? post - 8 : post - wide + 8;
    P.rect(x - 1, y - 1, wide + 2, 13, INK.K);
    for (let j = 0; j < 11; j += 1) {
      for (let i = 0; i < wide; i += 1) P.dot(x + i, y + j, pickInk(PLANK, 0.6 + j * 0.14 + rnd(i >> 3, j + y) * 0.8, i, j));
      const tip = 5 - Math.abs(j - 5);
      P.rect(right ? x + wide : x - tip - 1, y + j, tip + 1, 1, INK.l);
      P.dot(right ? x + wide + tip + 1 : x - tip - 2, y + j, INK.K);
    }
    return { x: x + wide / 2, y: y + 6 };
  };
  return { top, main: arm(top, false, small ? 24 : 30), prod: arm(top + (small ? 14 : 17), true, small ? 13 : 24) };
}

/** The bug from the entrance, if nobody fixed it: it is still in there. */
function watcher(P, x, y, t, still) {
  for (let j = -8; j <= 9; j += 1) {
    const half = Math.round(14 * Math.sqrt(1 - (j / 10) ** 2) + rnd(j, 3) * 2);
    P.rect(x - half, y + j, half * 2, 1, INK.K);
  }
  if (!still && Math.floor(t / 260) % 19 === 0) return;
  const look = !still && Math.floor(t / 1700) % 3 ? -1 : 0;
  for (const side of [-5, 5]) {
    P.disc(x + side, y, 3, INK.z);
    P.disc(x + side, y, 2.3, INK.Y);
    P.rect(x + side + look, y, 2, 2, INK.K);
  }
}
