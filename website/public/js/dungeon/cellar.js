// Floor 6: the torch burns any oil. A bottle stands where its button is, until it
// is poured on the fire. See docs/distribution/website.md *The page*.
import { Layers } from '../layers.js';
import { CREST } from '../mascots.js';
import { dial, say } from '../page.js';
import { INK, ramp, shades } from '../paints.js';
import { Pix, clamp, ease, grain, lerp, pickInk, rnd } from '../pixels.js';
import { Blaze } from './blaze.js';
import { bottle, turned } from './bottles.js';
import { embers, flames } from './fire.js';
import { flameOf, guide, under } from './folk.js';
import { Room, kindle, lamp } from './light.js';
import { FIRES, ODD, OILS } from './oils.js';
import { bubble } from './speech.js';
import { STONE, arch, bricks, moss, paving } from './stone.js';
import { Wisp, scratch } from './wisp.js';

const KEYS = Object.keys(OILS);

/** After a bottle is picked, in ms: it is over the fire, the fire catches, the bottle is empty, it stands beside the bowl, and he is done being glad. */
const OVER = 640;
export const LIT = 780;
const EMPTY = 1300;
export const DOWN = 1800;
const GLAD = 2300;
/** How long the light takes to turn from one colour to the next, and in how many steps. */
const TURNS = 700;
const TINTS = 8;
/** How long the last bottle takes back to its shelf. */
const HOME = 620;
/** How far a bottle is tipped to pour. */
const TIPPED = 2.15;
/** From the top of a button down to the shelf that its bottle stands on, in dots. */
const SHELF = 28;

/** Where he, the fire, and the bottle that feeds it are, for a `hearth` in dots on a scene `W` dots wide. */
export function plan(hearth, small, W) {
  const ground = Math.round(hearth.y + hearth.h) - (small ? 14 : 18);
  const across = small ? 0.62 : hearth.w < 90 ? 0.5 : 0.56;
  const crest = { x: Math.round(hearth.x) + (small ? 21 : 14), y: ground + (small ? 6 : 8) };
  // On the narrowest phone the bowl moves over for him
  const fire = Math.max(Math.round(hearth.x + hearth.w * across), Math.min(crest.x + 43, W - 36));
  return {
    small, ground, fire, crest,
    stand: { x: Math.min(fire + (small ? 38 : 45), W - 13), y: ground + 7 },
    over: { x: fire + 21, y: ground - (small ? 76 : 92) },
  };
}

function arc(from, to, share, high) {
  const k = ease(share);
  return { x: lerp(from.x, to.x, k), y: lerp(from.y, to.y, k) - Math.sin(k * Math.PI) * high };
}

/** Where a bottle is `age` ms after it was picked up, and how far it is turned over. */
export function journey(age, { shelf, over, stand }) {
  if (age < OVER) return { ...arc(shelf, over, age / OVER, 26), turn: 0 - TIPPED * ease((age - 300) / 340) };
  if (age < EMPTY) return { ...over, turn: -TIPPED };
  if (age >= DOWN) return { ...stand, turn: 0 };
  const share = (age - EMPTY) / (DOWN - EMPTY);
  return { ...arc(over, stand, share, 8), turn: -TIPPED * (1 - ease(share)) };
}

const poured = (key) => {
  const { name, shade, glass } = OILS[key];
  if (ODD.includes(key)) return `The fire turns ${shade}, and spits a little. Mind your account.`;
  if (glass === 'keg') return `Home-made oil. The fire turns ${shade}, and it is all yours.`;
  return `You pour a little ${name} on it. The fire turns ${shade}.`;
};

const thought = (key) => (ODD.includes(key) ? 'careful' : OILS[key].glass === 'keg' ? 'home-made!' : 'ooh');

export class Cellar {
  constructor(page, section, run) {
    this.page = page;
    this.run = run;
    this.box = section.querySelector('.scene');
    this.hearth = section.querySelector('.hearth');
    this.racks = [...section.querySelectorAll('.rack')];
    this.buttons = [...section.querySelectorAll('[data-oil]')];
    this.name = section.querySelector('[data-oil-name]');
    this.note = section.querySelector('[data-oil-note]');
    this.layers = new Layers(page, this.box);
    this.room = new Room([0.22, 0.2, 0.25]);
    this.wisp = new Wisp(page, this.box);
    this.held = new Pix(40, 40);
    this.oil = 'chatgpt';
    /** The oil before this one, and when this one was picked. */
    this.last = undefined;
    this.pouredAt = -Infinity;
    this.press = dial(section, 'oil', (key) => this.pour(key));
    page.stage.play(this.box, 16, (t, still) => this.draw(t, still), section);
  }

  pour(key) {
    if (key === this.oil) return;
    this.last = this.oil;
    this.oil = key;
    this.pouredAt = performance.now();
    this.press(key);
    say(this.name, OILS[key].name);
    say(this.note, OILS[key].note);
    this.run.say(poured(key));
    this.page.stage.changed();
  }

  /** Where each bottle stands, and the boards under them, in dots. */
  shelves(s) {
    const { page, box, buttons, racks } = this;
    const inDots = (element) => {
      const { x, y, w, h } = page.boxOf(element, box);
      return { x: x / s, y: y / s, w: w / s, h: h / s };
    };
    const at = new Map(buttons.map((button) => {
      const { x, y, w } = inDots(button);
      return [button.dataset.oil, { x: Math.round(x + w / 2), y: Math.round(y) + SHELF }];
    }));
    const boards = racks.flatMap((rack) => {
      const { x, w } = inDots(rack);
      const rows = new Set([...rack.querySelectorAll('[data-oil]')].map((button) => at.get(button.dataset.oil).y));
      return [...rows].map((y) => ({ left: Math.round(x), right: Math.round(x + w), y }));
    });
    return { at, boards };
  }

  draw(t, still) {
    const { page, layers, wisp, oil, last } = this;
    const { w, h, s, W, H, sheets: [back, front] } = layers.begin();
    const small = w < 760;
    const box = page.boxOf(this.hearth, this.box);
    const hearth = { x: box.x / s, y: box.y / s, w: box.w / s, h: box.h / s };
    const at = { ...plan(hearth, small, W), wide: w >= 1280, top: hearth.y };
    const { ground, fire, crest } = at;
    const shelf = this.shelves(s);
    const age = still ? Infinity : performance.now() - this.pouredAt;
    const burning = age > LIT ? oil : last ?? oil;
    const glad = age > LIT && age < GLAD;
    wisp.fly(w, h, t, still);

    // The light turns in steps, since the whole room is lit again for each
    const caught = Math.round(clamp((age - LIT) / TURNS, 0, 1) * TINTS) / TINTS;
    const from = FIRES[last ?? oil].glow;
    const hue = FIRES[oil].glow.map((part, i) => lerp(from[i], part, caught));
    const torch = flameOf(crest.x, crest.y);
    const lamps = [
      lamp(fire, ground - 58, small ? 120 : 190, glad ? 1.46 : 1.2, hue, 0),
      lamp(fire, ground - 34, 70, 0.5, hue),
      lamp(torch.x, torch.y, small ? 60 : 78, 0.8, hue),
      ...KEYS.filter((key) => key !== oil).map((key) => lamp(shelf.at.get(key).x, shelf.at.get(key).y - 12, 26, 0.62, FIRES[key].glow)),
    ];
    const boards = shelf.boards.flatMap(({ left, right, y }) => [left, right, y]);
    this.room.show(back, t, [ground, fire, ...boards], (P) => cellar(P, W, H, at, shelf.boards), lamps);
    kindle(back, this.room.day, wisp.light(s, small ? 28 : 42, 0.8));

    const { body, css, torch: colours } = FIRES[burning];
    const size = small ? 0.72 : 1;
    flames(back, fire, ground - 30, Math.round(26 * size), Math.round((glad ? 104 : 88) * size), t * 0.8, 5, body);
    flames(back, fire - 4, ground - 30, Math.round(17 * size), Math.round((glad ? 78 : 62) * size), t, 2, body);
    this.write(at, { burning, css, glad, age, t, still }, s);

    let art = CREST.right;
    if (glad) art = CREST.arms;
    else if (!still && Math.floor(t / 310) % 13 === 0) art = CREST.shut;
    guide(front, crest.x, crest.y, t, { flame: colours, art, up: glad ? Math.floor(Math.abs(Math.sin(age / 120)) * 5) : 0 });
    this.bottles(front, shelf.at, at, age);
    wisp.draw(front, s, t);
    layers.show();
  }

  /** The fire in the letters of whoever feeds it, what flies off it, and what he says. */
  write({ small, ground, fire, crest, top }, { burning, css, glad, age, t, still }, s) {
    const { layers, wisp, oil } = this;
    const { w } = layers.frame;
    const x = (fire + 0.5) * s;
    const [columns, rows, wide, high] = small ? [21, 20, 9, 13] : [25, 25, 11, 16];
    if (this.blaze?.w !== columns) {
      this.blaze = new Blaze(columns, rows);
      this.settled = undefined;
    }
    const index = KEYS.indexOf(burning);
    if (!still) {
      this.blaze.step(index, glad ? 1.3 : 0.98, t);
      this.settled = undefined;
    } else if (this.settled !== burning) {
      this.settled = burning;
      for (let i = 0; i < 60; i += 1) this.blaze.step(index, 1, i * 66);
    }
    const says = age > 900 && age < 3000;
    const from = small ? (ground - 150) * s : Math.max(0, Math.min(top, ground - 160) * s);
    const left = says ? 0 : x - 200;
    const g = layers.type(0, { x: left, y: from, w: x + 240 - left, h: (ground - 20) * s - from });
    this.blaze.print(g, x, (ground - 29) * s, wide, high);
    embers(g, x, (ground - 60) * s, t, small ? 10 : 24, css);
    if (!small && ground - 156 > top) {
      const lights = [{ x: wisp.x, y: wisp.y, reach: 170, strength: 0.9 }, { x: fire * s, y: (ground - 120) * s, reach: 300, strength: 0.62 }];
      scratch(g, '// temperature = 0.7', fire * s - 92, (ground - 150.5) * s, lights, { tilt: -0.03 });
    }
    if (says) bubble(g, thought(oil), crest.x * s, (crest.y - 40) * s, { room: w });
  }

  /** The bottles on their shelves, and the one that is on its way or open beside the bowl. */
  bottles(P, shelf, { stand, over }, age) {
    const { oil, last, held } = this;
    const flies = (key, { x, y, turn }) => {
      held.clear();
      bottle(held, 20, 34, key, { open: true });
      turned(P, held, x, y - 14, turn);
    };
    for (const key of KEYS) {
      const own = shelf.get(key);
      if (key === last && key !== oil && age < HOME) flies(key, { ...arc(stand, own, age / HOME, 40), turn: 0 });
      else if (key !== oil) bottle(P, own.x, own.y, key);
    }
    if (age >= DOWN) {
      under(P, stand.x, stand.y, 10);
      bottle(P, stand.x, stand.y, oil, { open: true });
      return;
    }
    flies(oil, journey(age, { shelf: shelf.get(oil), over, stand }));
    if (age < OVER || age >= EMPTY) return;
    for (let i = 0; i < 9; i += 1) {
      const down = (age / 330 + i / 9) % 1;
      P.rect(over.x - 15 - down * 3 + Math.sin(i * 3) * 1.4, over.y - 4 + down * 40, 2, 3, FIRES[oil].flame[i % 3]);
    }
  }
}

const BACK = shades('#68666e', '#474650', '#2e2d36');
const BOARD = ramp('lBbn');
const IRON = ramp('sdDxX');

/** The cellar by day: a wall, a hearth, shelves, and the bowl it all burns in. */
function cellar(P, W, H, { small, wide, ground, fire }, boards) {
  bricks(P, 0, 0, W, H, 'cellar', { wide: 19, high: 9, seed: 22 });
  moss(P, 0, 8, W, H - 30, (W * H) / 2600, 8);
  if (small) {
    paving(P, ground - 6, 26, 'cellar');
  } else {
    paving(P, ground - 6, wide ? H - ground + 6 : 30, 'cellar');
    if (!wide) bricks(P, 0, ground + 24, W, H - ground - 24, 'cellar', { wide: 19, high: 9, seed: 23 });
    arch(P, fire, ground - 6, 44, 132, 'cellar', (x, y) => pickInk(BACK, Math.abs(x - fire) / 34 + (ground - y) / 150, x, y), 7);
  }
  for (const board of boards) plank(P, board);
  bowl(P, fire, ground);
}

function plank(P, { left, right, y }) {
  P.rect(left - 1, y, right - left + 2, 6, INK.K);
  for (let x = left; x < right; x += 1) {
    const joint = (x - left) % 61 === 0;
    P.dot(x, y + 1, INK.L);
    for (let k = 1; k < 4; k += 1) P.dot(x, y + 1 + k, joint ? INK.K : pickInk(BOARD, 0.5 + k * 0.6 + rnd(x >> 3, y + k) * 0.9, x, y + k));
    for (let k = 0; k < 5; k += 1) if (grain(x, k) > k / 5) P.dot(x, y + 6 + k, STONE.cellar[5]);
  }
  for (const x of [left + 3, right - 9]) {
    P.rect(x - 1, y + 5, 8, 8, INK.K);
    for (let k = 0; k < 6; k += 1) P.rect(x, y + 6 + k, 6 - k, 1, k ? INK.b : INK.B);
  }
}

/** The bowl, on a foot, with its rim at the bottom of the flames. */
function bowl(P, x, ground) {
  for (let j = 0; j < 15; j += 1) {
    const half = Math.round(31 * Math.sqrt(1 - (j / 17) ** 2));
    for (let i = -half; i <= half; i += 1) {
      let dot = pickInk(IRON, 0.8 + ((i + half) / (2 * half)) * 2 + j * 0.09, x + i, j);
      if (j < 3) dot = pickInk(IRON, j * 0.5 + Math.abs(i) / 40, i, j);
      P.dot(x + i, ground - 30 + j, Math.abs(i) >= half || j === 14 ? INK.K : dot);
    }
  }
  P.rect(x - 33, ground - 32, 67, 5, INK.K);
  for (let i = -32; i <= 32; i += 1) for (let j = 0; j < 3; j += 1) P.dot(x + i, ground - 31 + j, pickInk(IRON, j * 0.7 + ((i + 32) / 64) * 1.5, i, j));
  for (let i = -26; i <= 26; i += 13) {
    P.rect(x + i - 1, ground - 24, 3, 3, INK.K);
    P.dot(x + i, ground - 23, INK.s);
  }
  P.rect(x - 6, ground - 16, 13, 14, INK.K);
  for (let j = 0; j < 13; j += 1) for (let i = -5; i <= 5; i += 1) P.dot(x + i, ground - 16 + j, pickInk(IRON, 1 + (i + 5) / 5, i, j));
  P.rect(x - 19, ground - 4, 39, 7, INK.K);
  for (let j = 0; j < 5; j += 1) for (let i = -18; i <= 18; i += 1) P.dot(x + i, ground - 3 + j, pickInk(IRON, 0.7 + j * 0.4 + (i + 18) / 26, i, j));
}
