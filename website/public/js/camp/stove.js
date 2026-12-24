// Coffee at dawn. Whatever a visitor would connect goes under the pot, and he
// drinks what comes out of it. See docs/distribution/website.md *The page*.
import { CREST } from '../mascots.js';
import { dial, kept, lay, say } from '../page.js';
import { FONT, INK, SEAM, TINT, ramp } from '../paints.js';
import { Pix, clamp, grain, ink, lerp, mixInk, pickInk, rnd } from '../pixels.js';
import { bench, burner, canister, gasRing, mug, percolator, woodFire } from './kitchen.js';
import { fir, flower, skyline, swell, tuft } from './nature.js';
import { raccoon } from './props.js';

/** Every way to connect a model, by its button (`data-gas`): what it takes, and the shades of its canister. A model of your own burns as wood. */
export const GASES = {
  chatgpt: { how: 'A ChatGPT plan that comes with Codex, such as Plus or Pro.', can: 'IEj' },
  copilot: { how: 'Your Copilot plan. Copilot Free counts too, once you switch it on.', can: 'sDx' },
  console: { how: 'Your Console account, billed to your API organisation.', can: 'LnN' },
  pass: { how: 'A ClinePass subscription.', can: 'aAf' },
  zero: { how: 'A key from the Agent Zero dashboard.', can: 'UuV' },
  anthropic: { how: 'A key from the Claude Console.', can: 'Opr' },
  cline: { how: 'A key, paid from your Cline credits.', can: 'FHR' },
  meta: { how: 'A Meta Model API key, for Muse models.', can: 'ucV' },
  cloud: { how: 'A key from ollama.com.', can: 'SdD' },
  router: { how: 'One key for models from many places.', can: 'aAf' },
  venice: { how: 'A key from Venice.', can: 'YzZ' },
  ollama: { how: 'Your own wood. It runs on this machine, or another one of yours.' },
  studio: { how: 'Your own wood. Start its server and he finds it.' },
  grok: { how: 'A SuperGrok subscription. xAI has not documented this sign-in for other apps.', can: 'dxK' },
  gravity: { how: 'Your Antigravity quota. Google may restrict accounts used outside Antigravity.', can: 'gij' },
  muse: { how: 'A Meta account with a Muse subscription. This sign-in is not official.', can: 'ucf' },
};

const CUPS = [
  'Nobody talks to him before coffee.',
  'One cup. He can see now.',
  'Two cups. Good morning.',
  'Three cups. He has tidied the tent.',
  'Four cups. He is reading your old commits.',
  'Five cups. Somebody take the pot away.',
  'That is enough coffee.',
];
const MOST = 9;

export const cupNote = (cups) => CUPS[Math.min(cups, CUPS.length - 1)];

/** His face after so many cups. */
export function howAwake(cups) {
  if (!cups) return CREST.asleep;
  if (cups > 5) return CREST.flare;
  return cups > 2 ? CREST.wide : CREST.left;
}

/** What happens after a press, in ms: the old can is out, the new one is in, it is lit, the pot boils, and he drinks. */
const [OUT, IN, LIT, BOILS, POURED, DRUNK] = [220, 440, 620, 1500, 2300, 3400];
/** Dots down to the top of the log, on a sheet `HIGH` dots high. */
const HIGH = 122;
const TOP = HIGH - 20;

export class Stove {
  constructor(camp, section) {
    this.camp = camp;
    this.canvas = section.querySelector('.scene');
    this.counter = section.querySelector('.counter');
    this.names = Object.fromEntries([...section.querySelectorAll('[data-gas]')].map(({ dataset, textContent }) => [dataset.gas, textContent]));
    this.about = section.querySelector('[data-says=gas]');
    this.mood = section.querySelector('[data-says=cups]');
    this.morning = kept();
    this.gas = 'chatgpt';
    this.before = this.gas;
    this.cups = 0;
    this.lit = -Infinity;
    this.press = dial(section, 'gas', (gas) => this.brew(gas));
    camp.stage.play(this.canvas, 20, (t, still) => this.draw(t, still));
  }

  brew(gas) {
    this.before = this.gas;
    this.gas = gas;
    this.cups = Math.min(MOST, this.cups + 1);
    this.lit = performance.now();
    this.press(gas);
    say(this.about, `${this.names[gas]}. ${GASES[gas].how}`);
    say(this.mood, cupNote(this.cups));
    this.camp.stage.changed();
  }

  draw(t, still) {
    const { camp, canvas } = this;
    const { g, w, h, s, W, H } = camp.paper(canvas);
    const small = s < 4;
    const box = camp.boxOf(this.counter, canvas);
    const at = { x: Math.round(box.x / s), y: Math.round(box.y / s), wide: Math.round(box.w / s) };
    at.ground = at.y + Math.round(box.h / s);
    g.imageSmoothingEnabled = false;
    g.drawImage(this.morning([W, H, ...Object.values(at)], () => dawn(W, H, at)), 0, 0, W * s, H * s);

    const age = still ? Infinity : t - this.lit;
    const boiling = age > BOILS && age < DRUNK;
    // Later on it only simmers now and then
    const simmering = still || (this.cups > 0 && age >= DRUNK && Math.floor(t / 5200) % 3 === 0 && t % 5200 < 1500);
    const boil = boiling || simmering;
    const hot = age > LIT;
    /** How far a can has been pulled down out of the way, from 0 to 1. */
    const swap = age < IN ? Math.sin((Math.max(0, age) / IN) * Math.PI) : 0;
    const gas = age < OUT ? this.before : this.gas;

    const P = camp.sheet('counter', Math.min(W, Math.max(at.wide + 12, small ? 0 : 164)), HIGH);
    const x = small ? 32 : 40;
    const [left, top] = [at.x * s, (at.ground - HIGH + 4) * s];
    const drop = Math.round(swap * 40);
    const { can } = GASES[gas];
    if (can) {
      canister(P, x, TOP + 1 + drop, can);
      burner(P, x, TOP - 35 + drop);
      if (hot) gasRing(P, x, TOP - 34, still ? 1 : Math.floor(t / 70));
    } else {
      woodFire(P, x, TOP, drop, hot, t);
    }
    const rattle = boil && !still;
    percolator(P, x + (rattle ? Math.floor(t / 55) % 2 : 0), TOP - 38 - Math.round(swap * 17), rattle ? Math.round(rnd(Math.floor(t / 60), 1) * 3) : 0);
    bench(P, TOP + 1, Math.min(P.w - 4, small ? 110 : 158));

    const cups = age < POURED ? Math.max(0, this.cups - 1) : this.cups;
    const sip = age > POURED - 200 && age < POURED + 600;
    const him = this.drinker(P, x + (small ? 37 : 44), cups, sip, t, still);
    if (!small && P.w > 156) {
      const breath = Math.floor(t / 700) % 7 === 0 ? 1 : 0;
      raccoon(P, x + 86, TOP - 28 - breath, { shut: Math.floor(t / 330) % 12 === 0 });
    }
    lay(g, P, s, left, top);
    if (can && drop < 4) label(g, this.names[gas], left + (x + 0.5) * s, top + (TOP - 9) * s + 2, small);

    const steam = (X, Y, n, slow) => puff(g, left + X * s, top + Y, n, still ? undefined : t / slow, small);
    if (hot) steam(x + 24, (TOP - 71) * s, boil ? 7 : 4, boil ? 1100 : 2600);
    if (boil) steam(x, (TOP - 80) * s, 4, 900);
    if (cups && !sip) steam(him.mug[0] + 5, him.mug[1] * s - 6, 2, 1900);
    if (!cups && !sip) asleep(g, left + (him.x + 34) * s, top + him.y * s, still ? undefined : t / 3300);
    g.globalAlpha = 1;
    g.textAlign = 'left';
  }

  /** Crest at the end of the log, with a mug. Too much of it makes him shake. */
  drinker(P, x, cups, sip, t, still) {
    const shake = cups > 3 && !still ? Math.round((rnd(Math.floor(t / 40), 2) - 0.5) * Math.min(4, cups - 2)) : 0;
    const him = { x: x + shake, y: TOP - 22 };
    let art = howAwake(cups);
    if (art === CREST.left && Math.floor(t / 350) % 10 === 0) art = CREST.shut;
    if (sip) art = CREST.shut;
    P.mascot(art, him.x, him.y, 2, TINT.crest, SEAM);
    him.mug = [him.x - 9, him.y + (sip ? 3 : 11)];
    mug(P, ...him.mug, cups > 0 || sip);
    return him;
  }
}

/** A name on its canister, in two rows if it is long. */
function label(g, name, x, y, small) {
  const rows = name.length > 11 ? name.split(' ') : [name];
  let size = name.length > 9 ? 22 : 26;
  if (rows.length > 1) size = 17;
  const k = small ? 0.75 : 1;
  g.fillStyle = '#12211f';
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  g.font = `800 ${size * k}px ${FONT.text}`;
  rows.forEach((row, i) => g.fillText(row, x, y + (i - (rows.length - 1) / 2) * 19 * k));
}

/** Steam made of type, `n` wisps of it, at `phase` of its way up. With none it stands still. */
function puff(g, x, y, n, phase, small) {
  g.font = `700 ${small ? 17 : 24}px ${FONT.code}`;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  g.fillStyle = '#fff6d8';
  for (let i = 0; i < n; i += 1) {
    const up = phase === undefined ? (i + 0.5) / n : (phase + i / n) % 1;
    g.globalAlpha = Math.max(0, Math.sin(up * Math.PI) * 0.9);
    g.fillText("~()'~"[i % 5], x + Math.sin(up * 5 + i * 2) * (5 + up * 16), y - up * (small ? 60 : 104));
  }
}

function asleep(g, x, y, phase) {
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  g.fillStyle = '#fff6d8';
  for (let i = 0; i < 3; i += 1) {
    const up = phase === undefined ? 0.3 + i * 0.25 : (phase + i / 3) % 1;
    g.globalAlpha = Math.max(0, Math.sin(up * Math.PI));
    g.font = `700 ${16 + up * 16}px ${FONT.code}`;
    g.fillText('z', x + up * 40, y - up * 74);
  }
}

const SKY = ['#241f45', '#2c2650', '#372d5c', '#463569', '#5b3f72', '#7a4c74', '#a35f70', '#cf7c66', '#eda364', '#f9cf86', '#fff0bd'].map(ink);
const FAR = ['#9a5f78', '#6a4878', '#4d3a6c', '#3c2f5c'].map(ink);
const NEAR = ['#3a3560', '#2d3355', '#23384c'].map(ink);
const PINES = ['#5a5280', '#3f4268', '#2c3a55', '#21404a', '#1b3a40', '#16302f'].map(ink);
const LAWN = ramp('Gghijj');
const [STAR, CLOUD, INTO] = ['#8f83bd', '#f39a83', '#1f5a49'].map(ink);

/** First light: the sun is about to come up behind the counter, whose box `x`, `y`, `wide` stands on `ground`. */
function dawn(W, H, { x: left, y: above, wide, ground }) {
  const P = new Pix(W, H);
  const horizon = ground - 22;
  const sun = left + wide * 0.42;
  /** On a phone the counter is under the words, and what is in the sky keeps out of them. */
  const stacked = wide > W * 0.7;
  for (let y = 0; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) {
      const off = Math.hypot((x - sun) / 1.55, (y - horizon + 12) * 1.1);
      P.dot(x, y, pickInk(SKY, (Math.max(0, y) / horizon) ** 1.7 * 3.2 + Math.max(0, 7.4 - off / 9.6), x, y));
    }
  }
  for (let i = 0; i < 80; i += 1) {
    const x = rnd(i, 3) * W;
    const y = rnd(i, 4) ** 1.4 * horizon * 0.55;
    const clear = stacked ? y > above - 2 : (x < left + wide + 6 && y > 36) || x > W - 14;
    if (clear || y < 7) P.dot(x, y, i % 4 ? STAR : INK.W);
  }
  for (let i = 0; i < 6; i += 1) {
    const x = rnd(i, 7) * W;
    const y = stacked ? lerp(above, horizon, 0.16 + rnd(i, 8) * 0.6) : horizon * (0.48 + rnd(i, 8) * 0.34);
    const long = 20 + rnd(i, 9) * 46;
    for (let a = 0; a < long; a += 1) {
      for (let b = 0; b < 3; b += 1) {
        const sky = P.at(x + a, y + b);
        if (!sky || Math.abs(b - 1) * 6 >= Math.min(a, long - a)) continue;
        P.dot(x + a, y + b, mixInk(sky, CLOUD, Math.max(0.1, 0.5 - Math.abs(x + a - sun) / W)));
      }
    }
  }

  const far = skyline(W, [[0, 20], [0.16, 34], [0.34, 16], [0.52, 27], [0.7, 40], [0.86, 24], [1, 34]], 7, 3);
  const near = skyline(W, [[0, 7], [0.3, 12], [0.6, 6], [1, 13]], 3, 8);
  for (let x = 0; x < W; x += 1) {
    const lit = Math.max(0, 1 - Math.abs(x - sun) / 90);
    for (let y = Math.round(horizon - far[x]); y < horizon + 6; y += 1) {
      P.dot(x, y, pickInk(FAR, 2.3 - lit * 1.3 + (y - horizon + far[x]) * 0.03 + (rnd(x >> 1, y) - 0.5) * 0.5, x, y));
    }
    for (let y = Math.round(horizon - near[x]); y < H; y += 1) P.dot(x, y, pickInk(NEAR, (y - horizon + near[x]) * 0.1, x, y));
  }
  for (let i = 0, x = 0; x < W + 6; i += 1) {
    fir(P, Math.round(x), ground - 9 + Math.round(swell(x, 0.05, 2, 2)), Math.round(16 + rnd(i, 6) * 26), PINES, i + 31);
    x += 7 + rnd(i, 5) * 9;
  }

  for (let x = 0; x < W; x += 1) {
    const top = Math.round(ground - 12 + swell(x, 0.05, 1.8, 1));
    for (let y = top; y < H; y += 1) {
      const warm = 1 - clamp(Math.hypot((x - sun) / 80, (y - ground + 4) / 26), 0, 1);
      const v = 3.4 - warm * 2.4 + clamp((y - ground - 3) / 6, 0, 1.4) + (rnd(x >> 1, y) - 0.5) * 0.9;
      let c = pickInk(LAWN, v, x, y);
      if (y > H - 14 && (y - H + 14.5) / 14 > grain(x, y)) c = INTO;
      if (y === top) c = warm > 0.3 ? INK.G : INK.g;
      P.dot(x, y, c);
    }
    if (rnd(x, 60) > 0.82) tuft(P, x, top + 2 + rnd(x, 61) * 26, rnd(x, 62) > 0.5 ? INK.g : INK.h, x % 3 === 0);
    if (rnd(x, 63) > 0.955) flower(P, x, top + 6 + rnd(x, 64) * 18, [INK.W, INK.F, INK.y][x % 3]);
  }
  return P.canvas();
}
