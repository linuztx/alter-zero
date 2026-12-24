// It runs on your tokens: a coin leaves the row that was clicked and lands in
// the slot, unless it isn't needed. See docs/distribution/website.md *The page*.
import { awning } from '../dressing.js';
import { CAST } from '../mascots.js';
import { kept, lay, say } from '../page.js';
import { INK, RAMP, TINT } from '../paints.js';
import { Pix, clamp, ease, ink, pickInk } from '../pixels.js';
import { fit, within } from '../stage.js';

/** What Skiter says for a coin, by the way in that its provider has. */
const THANKS = {
  sign: (name) => `${name}: thank you. Sign in once with /login.`,
  key: (name) => `${name}: thank you. Paste the key once with /login.`,
  own: (name) => `${name}: runs on your own machine. Keep your coin.`,
  odd: (name) => `${name}: that works too, unofficially.`,
  junk: () => 'A shirt button: nice try.',
};

/** Milliseconds in the air on the way to the slot, and on the way back out of it. */
const IN = 720;
const OUT = 980;
/** Pixels from the top of the booth to the slot. */
const SLOT = 398;
const U = 4;

export class Tokens {
  constructor(fair, section) {
    this.fair = fair;
    this.section = section;
    this.air = section.querySelector('.air');
    this.kiosk = section.querySelector('.kiosk');
    this.booth = this.kiosk.querySelector('canvas');
    this.till = this.kiosk.querySelector('.till');
    this.coins = [];
    this.fed = -Infinity;
    this.front = kept();
    for (const coin of section.querySelectorAll('[data-way]')) {
      coin.addEventListener('click', () => this.pay(coin.textContent, coin.dataset.way, coin));
    }
    fair.stage.play(this.air, 30, () => this.drawCoins());
    fair.stage.play(this.booth, 16, (t, still) => this.drawBooth(t, still));
  }

  pay(name, way, button) {
    const thanks = THANKS[way](name);
    if (this.fair.stage.calm) {
      say(this.till, thanks);
      return;
    }
    const { left, top } = button.getBoundingClientRect();
    const [x, y] = within(this.air, { x: left + 12, y: top + 23 });
    this.coins.push({ x, y, t: performance.now(), junk: way === 'junk', back: way === 'junk' || way === 'own' });
    this.fair.later('till', IN, () => {
      this.fed = performance.now();
      say(this.till, thanks);
    });
  }

  drawCoins() {
    const [g, w, h] = fit(this.air);
    g.clearRect(0, 0, w, h);
    const now = performance.now();
    this.coins = this.coins.filter((coin) => now - coin.t < (coin.back ? IN + OUT : IN + 40));
    if (!this.coins.length) return;
    const { fair, section, kiosk } = this;
    const slot = [
      fair.leftOf(kiosk) - fair.leftOf(section) + kiosk.offsetWidth / 2,
      fair.topOf(kiosk) - fair.topOf(section) + SLOT,
    ];
    for (const coin of this.coins) {
      const [x, y, strength] = flight(coin, slot, now - coin.t);
      g.globalAlpha = strength;
      drawCoin(g, Math.round(x / U) * U, Math.round(y / U) * U, Math.abs(Math.cos(now / 80)), coin.junk);
    }
    g.globalAlpha = 1;
  }

  drawBooth(t, still) {
    const { g, w, s, W, H, P } = this.fair.paper(this.booth, U);
    const fed = performance.now() - this.fed;
    const glad = fed < 1200;
    P.copy(this.front([W, H], () => front(W, H)));
    awning(P, 1, 0, W - 2, 'gold', glad ? t * 3 : t, still);
    // Skiter follows the pointer along the counter, and hops when a coin lands
    const { pointer } = this.fair;
    const lean = still || pointer.t < 0 ? 0 : clamp((within(this.booth, pointer)[0] - w / 2) / 160, -1, 1) * 5;
    const hop = glad && !still ? Math.round(Math.abs(Math.sin(fed / 90)) * 3) : 0;
    P.mascot(CAST.skiter, W / 2 - 18 + lean, COUNTER - 23 - hop, 2, TINT.skiter);
    P.rect(8, COUNTER, W - 16, 1, INK.K);
    if (!still && (glad || Math.floor(t / 420) % 2 === 0)) P.rect(W / 2 - 1, 96, 3, 8, ink('#fffbe6'));
    lay(g, P, s);
  }
}

/** Where a coin is `age` milliseconds after it left, and how solid: in over an arc, and out again if it was not needed. */
function flight(coin, [tx, ty], age) {
  const k = age / IN;
  if (k <= 1) {
    const e = ease(k);
    return [coin.x + (tx - coin.x) * e, coin.y + (ty - coin.y) * e - Math.sin(k * Math.PI) * 150, 1];
  }
  const out = (age - IN) / OUT;
  return [tx - 90 * out, ty - 90 * out + 330 * out * out, 1 - out * out];
}

/** A coin or a button, seen edge on at 0 and full face at 1. */
function drawCoin(g, x, y, face, junk) {
  const [light, shade] = junk ? ['#e3c9a0', '#b08a62'] : ['#ffe27a', '#ffb62e'];
  for (let j = -4; j <= 4; j += 1) {
    const half = Math.max(1, Math.round(Math.sqrt(20 - j * j) * face));
    g.fillStyle = '#1a0b1f';
    g.fillRect(x - (half + 1) * U, y + j * U, (half * 2 + 2) * U, U);
    g.fillStyle = j < 0 ? light : shade;
    g.fillRect(x - half * U, y + j * U, half * 2 * U, U);
  }
  if (!junk || face <= 0.5) return;
  g.fillStyle = '#1a0b1f';
  for (const [i, j] of [[-2, -1], [1, -1], [-2, 1], [1, 1]]) g.fillRect(x + i * U, y + j * U, U, U);
}

/** Dots from the top of the booth to the counter. */
const COUNTER = 85;
const GLOOM = ['#5a2359', '#3a1240', '#241028'].map(ink);

/** The booth: a board for the words, the window, the counter, the slot, and the tray underneath. */
function front(W, H) {
  const P = new Pix(W, H);
  const middle = W / 2;
  P.rect(4, 16, W - 8, H - 16, INK.K);
  for (let y = 17; y < H; y += 1) {
    for (let x = 5; x < W - 5; x += 1) {
      const edge = x < 9 || x > W - 10;
      const plank = Math.floor((x - 9) / 9) % 2 ? 0.5 : 0;
      P.dot(x, y, edge ? pickInk(RAMP.wood, x < 9 ? 0.3 : 1.7, x, y) : pickInk(RAMP.teal, 0.9 + (y / H) * 1.2 + plank, x, y));
    }
  }
  P.rect(10, 24, W - 20, 27, INK.K);
  for (let y = 25; y < 50; y += 1) P.rect(11, y, W - 22, 1, y % 2 ? INK.K : ink('#241028'));
  P.rect(11, 25, W - 22, 1, INK.y);
  P.rect(11, 49, W - 22, 1, INK.o);
  P.rect(14, 54, W - 28, 32, INK.K);
  for (let y = 55; y < 85; y += 1) {
    for (let x = 15; x < W - 15; x += 1) P.dot(x, y, pickInk(GLOOM, Math.hypot(x - middle, y - 64) / 22, x, y));
  }
  P.rect(8, COUNTER, W - 16, 6, INK.K);
  for (let x = 9; x < W - 9; x += 1) {
    for (let j = 1; j < 5; j += 1) P.dot(x, COUNTER + j, pickInk(RAMP.wood, 0.2 + j * 0.45 + (x % 21 === 0 ? 1 : 0), x, j));
  }
  P.rect(middle - 13, 93, 26, 14, INK.K);
  for (let x = -12; x < 12; x += 1) {
    for (let j = 1; j < 13; j += 1) P.dot(middle + x, 93 + j, pickInk(RAMP.gold, 0.5 + j / 7, x + 40, j));
  }
  P.rect(middle - 1, 96, 3, 8, INK.K);
  P.rect(middle - 16, 113, 32, 14, INK.K);
  P.rect(middle - 14, 115, 28, 11, ink('#241028'));
  P.rect(middle - 14, 115, 28, 1, INK.u);
  return P;
}
