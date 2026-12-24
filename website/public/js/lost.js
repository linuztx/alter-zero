// The page that isn't there: the raccoon has eaten most of it, and Crest has
// come to see what the noise was. See docs/distribution/website.md *The page*.
import { FIR, fir, swell, tuft } from './camp/nature.js';
import { lantern, raccoon } from './camp/props.js';
import { CREST } from './mascots.js';
import { Page, kept, lay } from './page.js';
import { FONT, INK, SEAM, TINT, ramp } from './paints.js';
import { Pix, clamp, grain, ink, pickInk, rnd } from './pixels.js';
import { Stage, within } from './stage.js';

const PAW = [INK.D, INK.x, INK.X];
const PAPER = ink('#fffaea');
const FOUR = ['K..K', 'K..K', 'K..K', 'KKKK', '...K', '...K', '...K'];
const ZERO = ['.KK.', 'K..K', 'K..K', 'K..K', 'K..K', 'K..K', '.KK.'];

/** What is left of the page, with its number still on it. Everything above was the best part. */
function leftovers() {
  const P = new Pix(46, 28);
  const bites = [[3, 0, 6], [13, -1, 7], [25, -2, 7], [36, 0, 7], [46, 3, 7]];
  const paper = (x, y) => x >= 0 && y >= 0 && x < P.w && y < P.h && !bites.some(([a, b, r]) => Math.hypot(x - a, y - b) < r);
  for (let y = 0; y < P.h; y += 1) {
    for (let x = 0; x < P.w; x += 1) {
      if (!paper(x, y)) continue;
      const inside = paper(x - 1, y) && paper(x + 1, y) && paper(x, y - 1) && paper(x, y + 1);
      P.dot(x, y, inside ? PAPER : INK.K);
    }
  }
  [FOUR, ZERO, FOUR].forEach((figure, i) => figure.forEach((row, j) => [...row].forEach((dot, k) => {
    if (dot === 'K') P.rect(9 + i * 10 + k * 2, 9 + j * 2, 2, 2, INK.K);
  })));
  return P;
}

/** A sheet at twice its size. */
function twice(P, sheet, x, y) {
  for (let j = 0; j < sheet.h; j += 1) {
    for (let i = 0; i < sheet.w; i += 1) {
      const c = sheet.at(i, j);
      if (c) P.rect(x + i * 2, y + j * 2, 2, 2, c);
    }
  }
}

function crumbs(g, x, y, t) {
  g.font = `700 18px ${FONT.code}`;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  g.fillStyle = '#fffaea';
  for (let i = 0; i < 9; i += 1) {
    const age = ((t / 760 + rnd(i, 3)) % 1);
    const side = (rnd(i, 1) - 0.5) * 190;
    g.globalAlpha = 1 - age;
    g.fillText(".,'`:"[i % 5], x + side * (0.3 + age * 0.7), y - 26 * Math.sin(age * Math.PI) + age * 90);
  }
  g.globalAlpha = 1;
  g.textAlign = 'left';
}

const SKY = ['#0c2927', '#0f322e', '#143f36'].map(ink);
const LAWN = ramp('gghiijjJJqqQ');

/** The wood at night, with one patch of it lit. */
function night(W, H, ground, middle) {
  const P = new Pix(W, H);
  for (let y = 0; y < ground; y += 1) for (let x = 0; x < W; x += 1) P.dot(x, y, pickInk(SKY, (y / ground) * 2.2, x, y));
  for (let i = 0; i < W / 7; i += 1) P.dot(rnd(i, 1) * W, 4 + rnd(i, 2) * (ground - 50), i % 4 ? INK.D : INK.W);
  for (const [seed, shades, from, more] of [[3, FIR.night.slice(1), 26, 34], [40, FIR.dusk.slice(2), 14, 26]]) {
    for (let i = 0, x = -6; x < W + 10; i += 1) {
      // Smaller where the light is, so that nobody is lost in a tree
      const near = clamp(Math.abs(x - middle) / 90, 0.35, 1);
      fir(P, Math.round(x), ground - 2, Math.round((from + rnd(i, seed) * more) * near), shades, i + seed);
      x += 7 + rnd(i, seed + 1) * 11;
    }
  }
  for (let x = 0; x < W; x += 1) {
    const top = Math.round(ground - 6 + swell(x, 0.05, 1.6, 4));
    for (let y = top; y < H; y += 1) {
      const far = Math.hypot((x - middle + 8) / 3.4, (y - ground - 2) * 1.3);
      P.dot(x, y, pickInk(LAWN, 1 + far / 2.6 + (rnd(x >> 1, y) - 0.5) * 1.4, x, y));
    }
    if (rnd(x, 60) > 0.86) tuft(P, x, top + 3 + rnd(x, 61) * 20, INK[Math.abs(x - middle) < 60 ? 'h' : 'j'], x % 3 === 0);
  }
  // What he didn't care for
  for (let i = 0; i < 16; i += 1) P.rect(middle + (rnd(i, 7) - 0.4) * 110, ground + 5 + rnd(i, 8) * 12, 2, 1 + (i % 2), i % 3 ? PAPER : INK.w);
  return P;
}

const camp = new Page(document.querySelector('.camp'), new Stage());
const canvas = camp.root.querySelector('canvas');
const wood = kept();
const LEFT = leftovers();

/** He takes a bite, chews on it, and thinks about the next, in ms. */
const BITE = 3200;
const CHEWS = 1500;

camp.stage.play(canvas, 16, (t, still) => {
  const { g, s, W, H, P } = camp.paper(canvas);
  const small = s < 4;
  const ground = H - (small ? 24 : 28);
  const him = small ? Math.max(2, Math.round(W / 2) - 59) : Math.round(W / 2) - 66;
  const thief = him + (small ? 56 : 74);
  const [mouseX, mouseY] = within(canvas, camp.pointer);
  /** Nobody chews while he is being looked at. */
  const caught = Math.hypot(mouseX / s - thief - 18, mouseY / s - ground + 30) < 34;
  const eating = !still && !caught && t % BITE < CHEWS;

  P.copy(wood([W, H, ground, thief], () => night(W, H, ground, thief)));
  const flicker = still ? 0 : Math.round(Math.sin(t / 170) * 1.4);
  P.disc(him + 43, ground - 35, 17 + flicker, (x, y) => (Math.hypot(x - him - 43, y - ground + 35) / 19 < grain(x, y) ? INK.Z : P.at(x, y)));
  P.mascot(!still && Math.floor(t / 360) % 12 === 0 ? CREST.shut : CREST.right, him, ground - 23, 2, TINT.crest, SEAM);
  for (const [i, c] of [[-1, INK.K], [2, INK.K], [0, INK.B], [1, INK.b]]) P.line(him + 29 + i, ground - 10, him + 42 + i, ground - 43, c);
  lantern(P, him + 39, ground - 41, true, still ? 0 : t);

  const body = camp.sheet('raccoon', 36, 32);
  raccoon(body, 4, 1, { shut: !caught && !still && Math.floor(t / 330) % 13 === 0 });
  const nod = eating ? Math.floor(t / 130) % 2 : 0;
  twice(P, body, thief - 8, ground - 58 + nod);
  P.paste(LEFT, thief - 5, ground - 30);
  for (const x of [thief - 8, thief + 38]) P.box(x, ground - 20, 8, 8, PAW, INK.K);
  lay(g, P, s);

  if (eating) crumbs(g, (thief + 18) * s, (ground - 33) * s, t);
});
