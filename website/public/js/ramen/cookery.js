// The pass: Crest cooks behind it, and whoever ordered sits in front.
// See docs/distribution/website.md *The page*.
import { CREST, DOZE } from '../mascots.js';
import { INK, shades } from '../paints.js';
import { Pix, clamp, ease, ink, lerp, mixInk, pickInk, rnd } from '../pixels.js';
import { BLUE, bowl, dish } from './bowls.js';
import { dumpling } from './dishes.js';
import { cook, guest } from './folk.js';
import { caps, capsWide } from './letters.js';
import { halo } from './night.js';
import { balloon } from './speech.js';
import { WALL } from './stall.js';
import { stranger } from './strangers.js';
import { FLAME, fire } from './walls.js';

/** How far the top of the pass is above the floor, in dots. */
const PASS = 46;

/** Where everything is in a picture of `W` by `H` dots of `s` pixels each. The slips of paper hang over the top of it. */
export function plan(W, H, s) {
  const pass = H - PASS;
  return {
    pass,
    top: s < 4 ? 57 : 51,
    crest: { x: Math.round(W * 0.06), y: pass - 33 },
    wok: { x: W - 26, foot: pass - 13 },
    seats: [0.17, 0.5, 0.83].map((k) => Math.round(W * k)),
  };
}

const STEEL = shades('#dfe7ee', '#8d97a8', '#4a5366');
const FRAME = shades('#e9eef5', '#aab6c6', '#6b7690');
const IRON = shades('#6b7690', '#454e6c', '#2b3150', '#1c2038');
const RED = [INK.T, INK.r];
const GREEN = [INK.g, INK.h];

/** The wall he cooks at, seen through a frame of steel, with his bowls on a shelf and his ladles on a rail. */
function galley(W, H, { pass, top }) {
  const P = new Pix(W, H);
  P.rect(2, top - 3, W - 4, pass - top + 6, INK.K);
  P.box(3, top - 2, W - 6, pass - top + 3, FRAME, INK.K);
  P.rect(6, top + 1, W - 12, pass - top, INK.K);
  for (let y = top + 2; y < pass; y += 1) {
    for (let x = 7; x < W - 7; x += 1) P.dot(x, y, pickInk(WALL, Math.hypot((x - W * 0.42) / (W * 0.56), (y - top - 26) / 58) * 3.3, x, y));
  }
  const shelf = top + 21;
  P.rect(12, shelf, W - 62, 1, ink('#9c5030'));
  P.rect(12, shelf + 1, W - 62, 1, ink('#7a3826'));
  for (let k = 0; k < (W - 66) / 15 - 0.4; k += 1) {
    const stack = 1 + Math.floor(rnd(k, 5) * 3);
    for (let j = 0; j < stack; j += 1) dish(P, 13 + k * 15, shelf - 6 - j * 3, { empty: true, paint: [RED, BLUE, GREEN][Math.floor(rnd(k, j) * 3)] });
  }
  P.rect(W - 46, top + 6, 36, 1, INK.K);
  [6, 11, 8, 12].forEach((long, k) => {
    const [x, y] = [W - 42 + k * 9, top + 7 + long];
    P.rect(x, top + 7, 1, long, INK.K);
    if (k % 2) {
      P.disc(x, y + 2, 3, INK.K);
      P.disc(x, y + 2, 2, INK.s);
    } else {
      P.rect(x - 2, y - 1, 5, 6, INK.K);
      P.rect(x - 1, y, 3, 4, INK.B);
    }
  });
  return P;
}

/** The pass, down to the floor. */
function board(W, H, { pass }) {
  const P = new Pix(W, H);
  P.rect(0, pass, W, 6, INK.K);
  P.rect(1, pass + 1, W - 2, 2, ink('#f0b06a'));
  P.rect(1, pass + 3, W - 2, 2, INK.b);
  P.rect(3, pass + 6, W - 6, H - pass - 6, INK.K);
  P.rect(4, pass + 6, W - 8, H - pass - 6, INK.q);
  for (let x = 4; x < W - 4; x += 9) {
    P.rect(x, pass + 6, 1, H - pass, INK.m);
    P.rect(x + 1, pass + 6, 1, H - pass, ink('#85452d'));
  }
  return P;
}

/** A wok with its rim at `y`, and its handle pushed down by `lean`. */
function wok(P, x, y, lean) {
  const [cx, top] = [Math.round(x), Math.round(y)];
  [INK.K, INK.b, INK.K].forEach((c, i) => P.line(cx - 18, top + 1 + i, cx - 33, top - 6 + i - lean, c));
  for (let j = 0; j < 11; j += 1) {
    const half = Math.round(19 * Math.sqrt(1 - (j / 11) ** 2));
    for (let i = -half; i <= half; i += 1) P.dot(cx + i, top + j, Math.abs(i) === half || j > 9 ? INK.K : pickInk(IRON, 0.3 + j / 5 + i / 30, cx + i, top + j));
  }
  P.rect(cx - 20, top - 1, 41, 2, INK.K);
  P.rect(cx - 19, top - 1, 39, 1, ink('#9aa5bd'));
}

/** His stove. The wok only leaves the ring while there is something to toss. */
function stove(P, { pass, wok: { x, foot } }, { cooking, asking, t, still }) {
  P.box(x - 21, pass - 12, 43, 13, STEEL, INK.K);
  for (const k of [-12, 0, 12]) {
    P.disc(x + k, pass - 6, 2.4, INK.K);
    P.dot(x + k, pass - 7, INK.S);
  }
  if (!asking) {
    halo(P, x, foot - 6, 34, ink('#ff9a4a'), cooking ? 0.8 : 0.3);
    fire(P, x, foot, cooking ? 13 : 4, cooking ? 13 : 9, still ? 0 : t, cooking ? FLAME.wok : FLAME.gas, 2);
  }
  wok(P, x, foot - 11 - (cooking ? Math.abs(Math.sin(t / 310)) * 5 : 0), cooking ? Math.sin(t / 310) * 2 : 0);
  if (!cooking) return;
  for (let k = 0; k < 9; k += 1) {
    const q = (t / 620 + k / 9) % 1;
    P.rect(x + (k - 4) * 2.7 + Math.sin(q * 6 + k) * 3, foot - 12 - Math.sin(q * Math.PI) * (20 + (k % 3) * 5), 3, 2, [INK.L, INK.G, INK.H, INK.W, INK.o][k % 5]);
  }
}

/** A little card that stands before a plate. */
function tag(P, x, y, text, hot = false) {
  const wide = capsWide(text) + 8;
  const left = Math.round(x - wide / 2);
  P.rect(left - 1, y - 1, wide + 2, 12, INK.K);
  P.rect(left, y, wide, 10, hot ? INK.y : INK.W);
  P.rect(left, y + 9, wide, 1, hot ? INK.z : INK.v);
  caps(P, text, left + 4, y + 2, hot ? INK.R : INK.q);
}

/** How long everybody is glad about what they got, how long they take to sit down, and how long a dumpling is in the air, in ms. */
const [GLAD, SITS, HOPS] = [1100, 420, 520];
const glad = ({ cooking, asking, won }) => !cooking && !asking && won < GLAD;
/** How far below their seat somebody still is, or how far over it for joy. */
const seated = (now, i) => Math.round((1 - ease(clamp(now.age / SITS, 0, 1))) * 26) - (glad(now) ? Math.round(Math.abs(Math.sin(now.won / 170 + i)) * 4) : 0);

/** Ten dumplings between three: one is left over, until it is found who pays the last cent. */
function shared(P, { pass, seats }, now) {
  const { t, still, step, line } = now;
  const hop = step < 7 ? 0 : clamp(line / HOPS, 0, 1);
  const from = Math.round(P.w * 0.665) - 4;
  seats.forEach((x, i) => {
    P.rect(x - 16, pass + 2, 32, 3, INK.K);
    P.rect(x - 15, pass + 1, 30, 2, INK.W);
    P.rect(x - 11, pass + 3, 22, 1, INK.v);
    for (const [dx, dy] of [[-10, -3], [0, -3], [-5, -7]]) dumpling(P, x + dx, pass + dy);
    tag(P, x, pass + 9, !i && hop === 1 ? '3.34' : '3.33', !i && hop === 1);
  });
  const [to, k] = [seats[0] + 4, ease(hop)];
  dumpling(P, lerp(from, to, k), lerp(pass - 2, pass - 11, k) - Math.sin(k * Math.PI) * 26);
  if (!hop) balloon(P, from + 6, pass - 26, '?');

  ['tin', 'slime', 'fur'].forEach((who, i) => {
    const joy = glad(now);
    const beat = still ? 9 : Math.floor(t / 270 + i * 5) % 17;
    // They all look at it, and then two of them at him who got it
    let look = 0;
    if (!joy && hop < 1) look = seats[i] < from ? 1 : -1;
    else if (!joy && i && beat < 7) look = -1;
    stranger(P, who, seats[i] - 12, P.h + seated(now, i), { shut: joy || beat === 0, look, ...(i ? {} : { key: still ? 0 : (Math.floor(t / 260) % 16) * 0.3927 }) });
  });
}

/** One of the old crew in the seat at `x`. */
function sitter(P, who, x, now) {
  const blinks = !now.still && Math.floor(now.t / 270 + x) % 17 === 0;
  guest(P, who, x - 20, P.h - 22 + seated(now, x), 2, glad(now) || blinks ? DOZE[who] : undefined);
}

/** A newcomer gets a little of everything, with the names on it. */
function tour(P, { pass, seats }, now) {
  const count = now.cooking ? clamp(now.step - 2, 0, 3) : 3;
  [['MENU', RED], ['LINE', BLUE], ['BILL', GREEN]].slice(0, count).forEach(([name, [light, dark]], i) => {
    const x = seats[i];
    bowl(P, x, pass - 6, 13, { tilt: 0.24, deep: 0.6, fill: INK.z, paint: [mixInk(light, INK.W, 0.3), light, dark, mixInk(dark, INK.K, 0.4)] });
    P.rect(x - 5, pass - 7, 5, 2, INK.W);
    P.dot(x - 3, pass - 6, INK.y);
    P.rect(x + 2, pass - 8, 4, 2, INK.H);
    P.dot(x + 6, pass - 6, INK.g);
    tag(P, x, pass + 9, name);
  });
  sitter(P, 'sprout', seats[1], now);
  // and has only just got off the train
  const x = seats[1] + 25;
  P.rect(x, P.h - 16, 17, 13, INK.K);
  P.rect(x + 1, P.h - 15, 15, 11, INK.b);
  P.rect(x + 1, P.h - 11, 15, 1, INK.N);
  P.rect(x + 7, P.h - 12, 3, 3, INK.y);
  P.rect(x + 5, P.h - 19, 7, 1, INK.K);
  for (const side of [5, 11]) P.rect(x + side, P.h - 18, 1, 2, INK.K);
}

/** How many coins each answer is worth, and how soon the next one falls, in ms. */
const COINS = { whole: 6, food: 4, fixed: 1 };
const COIN = 170;

/** The jar fills with whatever was decided. */
function tips(P, { pass }, now) {
  const x = Math.round(P.w * 0.58);
  const count = now.cooking || now.asking ? 0 : COINS[now.tip];
  P.rect(x - 11, pass - 21, 22, 25, INK.K);
  P.rect(x - 10, pass - 20, 20, 23, ink('#bfe6ea'));
  P.rect(x - 10, pass - 20, 4, 23, ink('#e8fbff'));
  P.rect(x + 7, pass - 20, 3, 23, ink('#8fbcc6'));
  P.rect(x - 13, pass - 24, 26, 4, INK.K);
  P.rect(x - 12, pass - 23, 24, 2, INK.T);
  P.rect(x - 6, pass - 23, 12, 1, INK.K);
  const falling = Math.min(count, now.won / COIN);
  for (let k = 0; k < Math.ceil(falling); k += 1) {
    const y = lerp(pass - 40, pass - 1 - Math.floor(k / 3) * 5, clamp(falling - k, 0, 1) ** 2);
    const cx = x - 6 + (k % 3) * 6;
    P.disc(cx, y, 2.8, INK.K);
    P.disc(cx, y, 1.9, INK.y);
    P.dot(cx - 1, y - 1, INK.Y);
  }
  tag(P, x, pass + 9, 'TIPS');
  sitter(P, 'skiter', x, now);
}

const MEALS = { cent: shared, tour, tip: tips };

/** What his face says about it. */
function face({ cooking, asking, step, won, t, still }) {
  if (asking) return step > 2 ? CREST.flare : CREST.left;
  if (cooking) return Math.floor(t / 460) % 2 ? CREST.arms : CREST.right;
  if (won < 1000) return CREST.arms;
  if (still) return CREST.rest;
  if (Math.floor(t / 260) % 16 === 5) return CREST.asleep;
  return Math.floor(t / 2600) % 3 === 1 ? CREST.left : CREST.rest;
}

/**
 * Paints the pass with one `order` on it. `step` lines of its tale are on the
 * screen, and he is `cooking` or `asking`, or done. `age`, `line` and `won` say
 * how many ms it is since it was ordered, since the last line and since the end.
 */
export function cookery(P, s, { keep = (part, paint) => paint(), ...now }) {
  const { w: W, h: H } = P;
  const here = plan(W, H, s);
  const { crest, pass } = here;
  const { t, cooking, asking, won } = now;
  P.copy(keep(0, () => galley(W, H, here)));
  stove(P, here, now);
  let up = cooking ? Math.floor(t / 150) % 2 : 0;
  if (!cooking && !asking && won < 1000) up = Math.round(Math.abs(Math.sin(won / 160)) * 4);
  cook(P, crest.x, crest.y - up, 3, face(now));
  if (asking && now.step > 2) balloon(P, crest.x + 62, pass - 47, '?');
  P.paste(keep(1, () => board(W, H, here)), 0, 0);
  MEALS[now.order](P, here, now);
}
