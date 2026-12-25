// The page that isn't there. See docs/distribution/website.md *The page*.
import { Layers } from './layers.js';
import { CREST } from './mascots.js';
import { Page, kept } from './page.js';
import { FONT, INK, shades } from './paints.js';
import { Pix, ink, rnd } from './pixels.js';
import { cook, lantern, raccoon } from './ramen/folk.js';
import { type, typeWide } from './ramen/letters.js';
import { LIT, halo, sky, stars, towers } from './ramen/night.js';
import { puddles, rain, reflect } from './ramen/rain.js';
import { balloon } from './ramen/speech.js';
import { curtains, stallBack, stallFront } from './ramen/stall.js';
import { leaf, manners } from './ramen/supper.js';
import { Stage, within } from './stage.js';

const lost = new Page(document.querySelector('.lost'), new Stage());
const scene = lost.root.querySelector('.scene');
const words = lost.root.querySelector('main');
const layers = new Layers(lost, scene);
const [back, front, wet] = [kept(), kept(), kept()];
let pointedAt = -Infinity;

/** How much of the street there is before the stall, in dots. */
const STREET = 24;
const [WALL, EDGE] = shades('#171334', '#282150');
const SOLD = 'SOLD OUT';

/** The town with its lights on, and the back wall of the stall. No star is behind the words. */
function town(P, { foot, left, right }, above) {
  sky(P, foot);
  stars(P, foot, Math.round(P.w / 4), 3, (x, y) => y > above);
  halo(P, P.w / 2, foot, P.w * 0.5, ink('#ff6aa0'), 0.35, 0.42);
  towers(P, foot, 41, { wall: WALL, edge: EDGE, lights: LIT, wide: 28, low: 34, high: 84, lit: 0.1 });
  stallBack(P, left, right, foot, { sold: true });
}

/** The posts, the counter and the roof, with a notice on the counter. */
function shut(P, { foot, left, right }) {
  stallFront(P, left, right, foot);
  const wide = Math.round(typeWide(SOLD, 16)) + 9;
  const x = Math.round((left + right - wide) / 2);
  P.rect(x - 1, foot - 23, wide + 2, 19, INK.K);
  P.rect(x, foot - 22, wide, 17, INK.W);
  type(P, SOLD, x + 5, foot - 22, 16, INK.r);
}

/** What falls out of its mouth. */
function crumbs(g, x, y, t) {
  g.font = `700 18px ${FONT.code}`;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  g.fillStyle = '#fffaf0';
  for (let i = 0; i < 9; i += 1) {
    const age = (t / 700 + rnd(i, 3)) % 1;
    const side = (rnd(i, 1) - 0.5) * 150;
    g.globalAlpha = 1 - age;
    g.fillText("404.,'"[i % 6], x + side * (0.3 + age * 0.7), y - 26 * Math.sin(age * Math.PI) + age * 84);
  }
  g.globalAlpha = 1;
}

lost.stage.play(scene, 15, (t, still) => {
  const { s, W, H, sheets: [P] } = layers.begin();
  const roomy = W > 150;
  const foot = H - STREET;
  const wide = Math.min(W - 34, 128);
  const left = Math.round((W - wide) / 2);
  const at = { foot, left, right: left + wide };
  const T = still ? 0 : t;
  // The raccoon sits on the counter, where the lamps are
  const [x, y] = [left + (roomy ? 13 : 7), foot - 58];
  const [mouseX, mouseY] = within(scene, lost.pointer);
  if (Math.hypot(mouseX / s - x - 14, mouseY / s - y - 14) < 24) pointedAt = t;
  const does = manners(t, t - pointedAt, still);

  const { y: top, h: tall } = lost.boxOf(words.querySelector('.go'), scene);
  const picture = (paint) => () => {
    const sheet = new Pix(W, H);
    paint(sheet);
    return sheet;
  };
  P.copy(back([W, H, top], picture((Q) => town(Q, at, (top + tall) / s))));
  const beat = still ? 0 : (t / 1000) % 9;
  let art = CREST.left;
  if (does.burps) art = CREST.arms;
  else if (!still && Math.floor(t / 300) % 14 === 0) art = CREST.shut;
  else if (beat > 6 && beat < 7) art = CREST.rest;
  cook(P, Math.round((at.left + at.right) / 2) + (roomy ? 8 : 5), foot - 48 - (does.burps ? 2 : 0), 2, art);
  P.paste(front([W, H, lost.stage.lettered], picture((Q) => shut(Q, at))), 0, 0);
  curtains(P, Math.round((at.left + at.right) / 2) - 34, foot - 69, T);
  [[left + 10, 0], [at.right - 12, 2]].forEach(([to, late]) => lantern(P, to, foot - 60, still ? 0 : Math.round(Math.sin(t / 620 + late))));
  raccoon(P, x, y + (does.chews && Math.floor(t / 130) % 2 ? 1 : 0), { asleep: !still && !does.shy && Math.floor(t / 260) % 15 === 0 });
  leaf(P, x, foot - 50, does.bites);
  reflect(P, foot, T, { wet: wet([W, H], () => puddles(W, H - foot)), drops: !still });
  if (!still) rain(P, foot + 20, t, Math.round((W * H) / 420));
  if (does.burps) balloon(P, x + 21, foot - 76, 'burp');
  else if (does.shy) balloon(P, x + 21, foot - 76, roomy ? 'What page?' : 'Hm?');
  layers.show();

  const g = layers.type();
  if (does.chews) crumbs(g, (x + 9) * s, (y + 12) * s, t);
});
