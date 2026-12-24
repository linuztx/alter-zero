// The top of the page: his camp on the hill, with the headline for a cliff and
// everybody else still on the road. See docs/distribution/website.md *The page*.
import { FONT, INK, SEAM, TINT, ramp } from '../paints.js';
import { BLINK, CAST, CREST, STARTLED } from '../mascots.js';
import { kept, lay } from '../page.js';
import { Pix, clamp, ease, grain, lerp, pickInk, rnd } from '../pixels.js';
import { within } from '../stage.js';
import { cutCliff } from './cliff.js';
import { caravan, flag, windAt } from './mules.js';
import { CLEAR, FIR, PEAKS, fir, flower, mountains, sun, swell, tuft } from './nature.js';
import { CLOTH, flames, hankie, logs, ring, tent } from './props.js';
import { Sparks } from './sparks.js';

/** Dots of mountain past either edge, so that they can shift as the pointer moves. */
const SPARE = 12;
/** The moment of a gale that is shown to somebody who asked for less motion. */
const MID_GALE = 1200;
/** Below this many dots across it is a phone's page. */
const NARROW = 200;

export class Hill {
  constructor(camp, section) {
    this.camp = camp;
    this.section = section;
    this.canvas = section.querySelector('.scene');
    this.words = [...section.querySelectorAll('h1 span')];
    this.lede = section.querySelector('.lede');
    this.clearing = section.querySelector('.clearing');
    this.note = section.querySelector('.road p');
    this.set = kept();
    this.sparks = new Sparks();
    this.gust = -Infinity;
    this.cheered = -Infinity;
    this.gale = false;
    this.seen = 0;
    this.walked = 0;
    this.drift = 0;
    this.lean = 0;
    section.querySelector('[data-wind]').addEventListener('click', () => this.blow());
    camp.stage.play(this.canvas, 18, (t, still) => this.draw(t, still));
  }

  /** With less motion a press shows the gale as one picture, and the next the calm again. */
  blow() {
    this.gust = performance.now();
    this.gale = !this.gale;
    this.camp.stage.changed();
  }

  /** Somebody took the command. */
  cheer() {
    if (this.camp.stage.calm || !this.fire) return;
    this.cheered = performance.now();
    this.sparks.throw(...this.fire, 70);
  }

  draw(t, still) {
    const { g, w, h, s, W, H, P } = this.camp.paper(this.canvas);
    const set = this.scenery(s, W, H);
    let age = Math.max(0, t - this.gust);
    if (still) age = this.gale ? MID_GALE : Infinity;
    const wind = windAt(age);
    const past = still ? 0 : Math.min(100, t - (this.seen || t));
    this.seen = t;
    this.walked = still ? 10 : this.walked + past * 0.006 * (1 - wind);
    this.drift += past * (0.007 + wind * 0.24);

    const [mouse] = within(this.canvas, this.camp.pointer);
    const aim = still || mouse < -999 ? 0 : clamp((mouse / w - 0.5) * 2, -1, 1);
    this.lean += (aim - this.lean) * 0.08;
    lay(g, set.view(this.lean), s);
    clouds(g, w, set.cliff.base * s, this.drift);

    P.copy(set.land);
    for (const tree of set.trees) if (!tree.front) bend(P, tree, wind, t);
    if (W > NARROW) this.friends(P, set.cliff, t, wind);
    this.campsite(P, set, t, { still, wind, mouse: mouse / s });
    const flags = caravan(P, { road: set.road, walked: this.walked, t, age, wind });
    for (const tree of set.trees) if (tree.front) bend(P, tree, wind, t);
    if (set.cliff.stop) fullStop(P, set.cliff.stop, W > NARROW ? 1 : 0.8, wind, t);
    lay(g, P, s);

    for (const [label, x, y] of flags) flag(g, label, x * s, y * s, s, wind, t);
    if (wind) leaves(g, w, h, wind, age);
    if (!still) this.sparks.draw(g, t);
    // The headline can go: it is in the picture now
    this.section.dataset.cut = true;
  }

  /** What stands still, painted once for each way the page can lie. */
  scenery(s, W, H) {
    const { camp, canvas } = this;
    const box = (element) => {
      const { x, y, w, h } = camp.boxOf(element, canvas);
      return { x: x / s, y: y / s, w: w / s, h: h / s };
    };
    const size = parseFloat(getComputedStyle(this.words[0]).fontSize) / s;
    const words = this.words.map((word) => ({ text: word.textContent, ...box(word) }));
    const clearing = box(this.clearing);
    const lede = box(this.lede);
    const note = box(this.note);
    const loaded = document.fonts.check(`800 40px ${FONT.text}`);
    const things = [W, H, size, loaded, ...[...words, clearing, lede, note].flatMap(({ x, y, w, h }) => [x, y, w, h])];
    return this.set(things, () => {
      const cliff = cutCliff(W, H, words, size);
      const road = W > NARROW ? H - 48 : Math.round(note.y) - 17;
      /** Where the meadow begins, a little above the foot of the cliff. */
      const ridge = (x) => cliff.base - 2 + swell(x, 0.021, 2.6, 1.2) + Math.abs(x / W - 0.5) * 5;
      return {
        cliff, clearing, road,
        view: range(W, H, cliff.base),
        land: meadow({ W, H, cliff, ridge, road, lede, clearing }),
        trees: plant({ W, ridge, road, clearing }),
      };
    });
  }

  /** Two who climbed the headline. */
  friends(P, { tops, base }, t, wind) {
    const sit = (who, x, y, i) => {
      let art = Math.floor(t / 420 + i) % 9 === 0 ? BLINK[who] : CAST[who];
      if (wind > 0.3) art = STARTLED[who];
      const shiver = wind > 0.3 ? Math.round(Math.sin(t / 50 + i)) : 0;
      P.mascot(art, x - 9 + shiver, y - 10, 1, TINT[who], SEAM);
    };
    const first = tops.find(([, y]) => y < base - 20);
    if (first) {
      const x = first[0] + 13;
      sit('sprout', x, Math.min(...tops.filter((top) => Math.abs(top[0] - x) < 2).map(([, y]) => y)), 1);
    }
    const last = tops.filter(([x, y]) => x > P.w * 0.6 && y < base - 24);
    if (last.length) sit('twin', ...last[Math.floor(last.length * 0.3)], 5);
  }

  /** The tent, the fire, and Crest with his supper on one stick and all he brought on another. */
  campsite(P, { clearing: { x, y, w, h }, ...set }, t, { still, wind, mouse }) {
    const base = Math.round(y + h - 4);
    const wide = w > 126;
    const z = wide ? 0.88 : 0.74;
    const half = 30 * z;
    const door = Math.round(x + half + (wide ? 6 : 1));
    const him = Math.round(x + w * (wide ? 0.69 : 0.6));
    const fire = Math.min(Math.round(x + w - 15), him + 40);
    this.fire = [fire * this.camp.dot, (base - 14) * this.camp.dot];

    trodden(P, x + w / 2, base, w / 2 + 16);
    if (wide) {
      let art = Math.floor(t / 500) % 7 === 0 ? BLINK.bloom : CAST.bloom;
      if (wind > 0.3) art = STARTLED.bloom;
      P.mascot(art, door - half - 12, base - 5, 1, TINT.bloom, SEAM);
    }
    const sway = wind * Math.sin(t / 45) * 2.4 + wind * 4;
    const pole = tent(P, { x: door, base, half, high: 46 * z, deep: 40 * z, cloth: CLOTH.orange, sway, lit: true });
    P.line(door - half, base, door - half - 7, base + 3, INK.L);
    pennant(P, pole, wind, t);

    ring(P, fire, base, 13);
    logs(P, fire, base + 1, 10);
    flames(P, fire + Math.round(wind * 3), base - 1, 8, 24 - wind * 8 + Math.sin(t / 200) * 1.5, t, 1);

    const ducked = wind > 0.35;
    const top = base - 21 + (ducked ? 3 : 0);
    const joy = t - this.cheered;
    const hop = !still && joy < 900 ? Math.abs(Math.sin(joy / 100)) * 7 : 0;
    for (let i = 0; i < 3; i += 1) P.line(him - 24 + i, base + 2, him - 19 + i, top - 15, i === 1 ? INK.B : INK.K);
    const bagX = him - 20 + Math.round(wind * 12 + Math.sin(t / 420) * (1 + wind * 2));
    const bagY = top - 13 - Math.round(wind * 6);
    P.line(him - 18, top - 15, bagX + 3, bagY + 1, INK.K);
    hankie(P, bagX, bagY + 1);

    let art = Math.floor(t / 380) % 11 === 0 ? CREST.shut : this.glance(mouse - him, t);
    if (ducked) art = CREST.squashed;
    if (hop) art = CREST.arms;
    P.mascot(art, him - 18 + (ducked ? Math.round(Math.sin(t / 60)) : 0), top - hop, 2, TINT.crest, SEAM);
    if (!hop) marshmallow(P, him + 15, top + 12, fire - 4, base - 19 + Math.round(Math.sin(t / 700) * 2));
  }

  /** He watches the pointer, or his marshmallow when nothing has moved for a while. */
  glance(off, t) {
    if (t - this.camp.pointer.t > 4000) return CREST.right;
    if (Math.abs(off) <= 14) return CREST.wide;
    return off < 0 ? CREST.left : CREST.right;
  }
}

/**
 * An afternoon sky, and two ranges of mountains with their feet at `horizon`.
 * Returns how that looks to somebody who leans to one side, from -1 to 1: what
 * is nearer moves further.
 */
function range(W, H, horizon) {
  const sky = new Pix(W, Math.min(H, horizon + 12));
  for (let y = 0; y < sky.h; y += 1) {
    for (let x = 0; x < W; x += 1) sky.dot(x, y, pickInk(CLEAR, (y / horizon) * 6.2, x, y));
  }
  sun(sky, W * 0.555, horizon * 0.38, Math.min(25, W * 0.11), 7);

  const tall = horizon * 0.93;
  const rise = (points) => points.map(([k, share]) => [k, tall * share]);
  const far = rise([[0, 0.5], [0.12, 0.82], [0.2, 0.56], [0.36, 0.97], [0.5, 0.5], [0.63, 0.7], [0.8, 0.99], [0.9, 0.6], [1, 0.8]]);
  const near = rise([[0, 0.5], [0.09, 0.3], [0.27, 0.52], [0.42, 0.26], [0.6, 0.5], [0.74, 0.3], [0.88, 0.56], [1, 0.34]]);
  const peaks = [
    mountains(W + 2 * SPARE, sky.h, horizon, far, 5, 3, PEAKS.far, tall * 0.62),
    mountains(W + 2 * SPARE, sky.h, horizon, near, 4, 8, PEAKS.near),
  ];
  const view = new Pix(W, sky.h);
  const seen = kept();
  return (lean) => {
    const at = [4, 8].map((dots) => Math.round(-lean * dots) - SPARE);
    return seen(at, () => {
      view.copy(sky);
      peaks.forEach((peak, i) => view.paste(peak, at[i], 0));
      return view.canvas();
    });
  };
}

const GRASS = ramp('gghiijjJJq');
const VERGE = ramp('ijJ');
const DIRT = ramp('LlBbnNNNmmmmM');

/** The meadow the words stand on, darker as it comes nearer so that they can be read, and the road along its front. */
function meadow({ W, H, cliff, ridge, road, lede, clearing }) {
  const P = new Pix(W, H);
  for (let x = 0; x < W; x += 1) {
    const top = Math.round(ridge(x));
    const kerb = road + Math.round(swell(x, 0.05, 0.8, 2));
    const beside = ease((x - lede.x - lede.w - 8) / 60);
    for (let y = top; y < H; y += 1) {
      const k = (y - top) / (road - top);
      const from = lede.y - 3;
      const under = y < from
        ? 0.4 + ((y - top) / Math.max(4, from - top)) * 2.9
        : 3.3 + ((y - lede.y) / (road - lede.y)) * 3.3;
      const fold = Math.sin((y - top) * 0.16 + x * 0.018) * 0.35 + (rnd(x >> 2, y >> 1) - 0.5) * 0.5;
      let c = pickInk(GRASS, lerp(under, 0.4 + k * 6.6, beside) + fold, x, y);
      if (y > kerb - 3) c = pickInk(VERGE, (y - kerb + 3) * 0.5, x, y);
      if (y > kerb) c = pickInk(DIRT, (y - kerb) * 0.5 + (rnd(x >> 1, y) - 0.5) * 0.9, x, y);
      if (y === top) c = INK.G;
      P.dot(x, y, c);
    }
  }
  // Grass and flowers wherever there is nothing to read
  for (let i = 0; i < W * 0.9; i += 1) {
    const x = Math.floor(rnd(i, 1) * W);
    const y = Math.floor(ridge(x) + 6 + rnd(i, 2) ** 0.7 * (road - ridge(x) - 12));
    const onWords = x > lede.x - 4 && x < lede.x + lede.w + 4 && y > lede.y - 6 && y < lede.y + lede.h + 4;
    if (onWords || (x < clearing.x - 14 && x > 12 && i % 5)) continue;
    const k = (y - ridge(x)) / (road - ridge(x));
    if (rnd(i, 5) < 0.22 && x > W * 0.52) flower(P, x, y, [INK.W, INK.F, INK.y][i % 3]);
    else tuft(P, x, y, INK[k < 0.3 ? 'G' : k < 0.6 ? 'g' : 'h'], i % 3 === 0);
  }
  for (let i = 0; i < W / 8; i += 1) {
    const y = road + 4 + rnd(i, 22) * 30;
    P.rect(rnd(i, 21) * W, y, 2 + rnd(i, 3) * 2, 1, INK[y < road + 8 ? 'L' : i % 2 ? 'N' : 'M']);
  }
  P.paste(cliff.P, 0, 0);
  // The tops of the trees below
  for (let x = -4, i = 0; x < W + 8; i += 1) {
    fir(P, Math.round(x), H + 3, Math.round((10 + rnd(i, 71) * 14) * (i % 6 === 0 ? 1.3 : 1)), FIR.dusk, i + 90);
    x += 5 + rnd(i, 72) * 9;
  }
  for (let x = 0; x < W; x += 1) {
    for (let y = H - 5; y < H; y += 1) if ((y - H + 6) / 6 > grain(x, y)) P.dot(x, y, INK.J);
  }
  return P;
}

/** The firs at the sides, each on a sheet of its own so that the wind can bend it. Those in `front` stand before the road. */
function plant({ W, ridge, road, clearing }) {
  const trees = [];
  const add = (x, y, h, shades, seed, front = false) => {
    const half = Math.ceil(h * 0.34) + 5;
    const T = new Pix(half * 2 + 1, h + 4);
    fir(T, half, h + 2, h, shades, seed);
    trees.push({ T, x: Math.round(x - half), y: Math.round(y - h - 2), h, seed, front });
  };
  const small = W < NARROW;
  const onRidge = [[-0.004, 34], [0.032, 22], [0.985, 40], [0.945, 25], [0.452, 15], [0.468, 9]];
  onRidge.forEach(([k, h], i) => add(k * W, ridge(k * W) + 3, h * (small ? 0.7 : 1), FIR.day, i + 3));
  const foot = clearing.y + clearing.h;
  const inMeadow = [[0.997, foot - 12, 60], [0.93, clearing.y + 6, 30], ...(small ? [] : [[0.006, foot - 6, 66]])];
  inMeadow.forEach(([k, y, h], i) => add(k * W, y, h, FIR.mid, i + 31));
  const byRoad = [[-0.012, 74], [1.012, 88], [0.968, 46]];
  byRoad.forEach(([k, h], i) => add(k * W, road + 1, h * (small ? 0.62 : 1), FIR.dusk, i + 51, true));
  return trees;
}

/** Draws a tree leaning: it always stirs a little, and in a gale it bows. */
function bend(P, { T, x, y, h, seed }, wind, t) {
  const lean = wind * h * 0.13 + Math.sin(t / 900 + seed) * (0.4 + wind * 1.6) + Math.sin(t / 90 + seed) * wind * 1.2;
  for (let j = 0; j < T.h; j += 1) {
    const up = 1 - j / T.h;
    const X = x + Math.round(lean * up ** 1.5);
    const Y = y + j + Math.round(wind * up * 2);
    for (let i = 0; i < T.w; i += 1) {
      const c = T.d[j * T.w + i];
      if (c) P.dot(X + i, Y, c);
    }
  }
}

/** Bare earth where he has been walking about. */
function trodden(P, middle, y, half) {
  for (let i = -half; i < half; i += 1) {
    for (let j = 0; j < 13; j += 1) {
      const off = (i / half) ** 2 + ((j - 3) / 11) ** 2;
      const x = Math.floor(middle + i);
      if (off < 1 && (1 - off) * 1.6 > grain(x, y + j)) P.dot(x, y + j - 1, INK[j < 3 ? 'l' : j < 7 ? 'B' : 'b']);
    }
  }
}

function pennant(P, { x, y }, wind, t) {
  P.rect(x, y - 9, 1, 10, INK.K);
  for (let i = 0; i < 13; i += 1) {
    const top = y - 9 + Math.round(Math.sin(i * 0.7 - t / (260 - wind * 160)) * (i / 8));
    const cut = i > 8 ? (i - 8) * 2 : 0;
    P.rect(x + 1 + i, top - 1, 1, 9 - cut, INK.K);
    if (i < 12) P.rect(x + 1 + i, top, 1, 7 - cut, i < 6 ? INK.y : INK.z);
  }
}

/** Held out on a stick from `x0`, `y0`, and brown on the side of the fire. */
function marshmallow(P, x0, y0, x, y) {
  P.line(x0, y0 + 1, x, y + 2, INK.K);
  P.line(x0, y0, x, y + 1, INK.L);
  P.rect(x - 1, y - 3, 7, 7, INK.K);
  P.rect(x, y - 2, 5, 5, INK.W);
  P.rect(x + 3, y - 1, 2, 4, INK.l);
  P.rect(x, y + 1, 5, 2, INK.l);
}

/** The headline ends on a small campfire. */
function fullStop(P, [x, y], size, wind, t) {
  logs(P, x, y + 1, Math.round(6 * size));
  flames(P, x + Math.round(wind * 3), y - 1, Math.round(5 * size), (15 - wind * 4) * size, t, 4);
}

/** Three humps to a cloud: where, how high, how wide. */
const HUMPS = [[-0.28, 3.1, 0.3], [0.06, 4.6, 0.36], [0.34, 2.9, 0.24]];
const CLOUD_ROWS = 6;

/** Clouds typed out, going by over the mountains. */
function clouds(g, w, sky, drift) {
  const n = w < 700 ? 2 : w < 1300 ? 4 : 5;
  const span = w + 460;
  g.font = `700 17px ${FONT.code}`;
  g.textBaseline = 'middle';
  g.textAlign = 'center';
  const letter = g.measureText('0').width;
  for (let i = 0; i < n; i += 1) {
    const x = ((i * span) / n + rnd(i, 4) * 90 + drift * (1 + rnd(i, 8) * 0.7)) % span - 230;
    const y = [0.2, 0.46, 0.1, 0.36, 0.26][i] * sky;
    const long = 20 + Math.floor(rnd(i, 3) * 12);
    for (let row = 0; row < CLOUD_ROWS; row += 1) {
      const up = CLOUD_ROWS - 0.7 - row;
      for (let c = 0; c < long; c += 1) {
        const across = (c + 0.5) / long - 0.5;
        const top = Math.max(...HUMPS.map(([at, high, wide]) => high * Math.sqrt(Math.max(0, 1 - ((across - at) / wide) ** 2))));
        if (up > top) continue;
        const v = rnd(c + i * 40, row);
        let [colour, letters] = ['#f4fbf0', '08%@8'];
        if (top - up < 1) [colour, letters] = ['#ffffff', 'o0c('];
        if (row === CLOUD_ROWS - 1) [colour, letters] = ['#a9d3c6', '~=-'];
        g.fillStyle = colour;
        g.fillText(letters[Math.floor(v * letters.length)], x + (c - long / 2) * letter, y + row * 14);
      }
    }
  }
  g.textAlign = 'left';
}

/** What the gale picks up, and the gale itself. */
function leaves(g, w, h, wind, age) {
  g.font = `700 18px ${FONT.code}`;
  g.textBaseline = 'middle';
  g.globalAlpha = Math.min(1, wind * 1.4);
  for (let i = 0; i < 46; i += 1) {
    const x = (rnd(i, 1) * (w + 400) + age * (0.55 + rnd(i, 2) * 0.88)) % (w + 400) - 200;
    const y = rnd(i, 3) * h + Math.sin(age / 160 + i) * 14;
    g.fillStyle = ['#ffffff', '#ff8a3d', '#a9cf5d'][i % 3];
    g.fillText(i % 3 ? '*%&,@'[i % 5] : '~~-=~--'.slice(0, 3 + (i % 5)), x, y);
  }
  g.globalAlpha = 1;
}
