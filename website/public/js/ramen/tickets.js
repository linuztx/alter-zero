// Press for a ticket: a vending machine with a button for every way to connect a
// model, the ticket that comes out, and the line at the door.
// See docs/distribution/website.md *The page*.
import { Layers, painting } from '../layers.js';
import { dial, kept, say } from '../page.js';
import { INK, shades } from '../paints.js';
import { Pix, ink, pickInk } from '../pixels.js';
import { cat } from './folk.js';
import { caps } from './letters.js';
import { MAKERS, SMALL_PRINT } from './makers.js';
import { sky, stars, towers } from './night.js';
import { queue } from './queue.js';
import { cabinet, lights, paper, slot, tray } from './vending.js';

const NIGHT = shades('#0c0b22', '#13112f', '#1b1742', '#281d56', '#3d2768', '#55306f');
const ROAD = shades('#221c46', '#1a1539', '#130f2c');
const FAR = { wall: ink('#15122f'), edge: ink('#221d48'), lights: shades('#5a4c90', '#7a5a78', '#4d6a90'), low: 30, high: 84, wide: 30, lit: 0.22 };
const NEAR = { wall: ink('#0f0d26'), edge: ink('#1d1940'), lights: shades('#ffd98a', '#8fe0ff', '#ffb0c8'), low: 14, high: 46, wide: 38, lit: 0.12 };

/** The street the machine stands in, `W` by `H` dots, with no star between the rows of the heading. */
function street(W, H, [top, bottom] = [0, 0]) {
  const P = new Pix(W, H);
  const foot = H - 30;
  sky(P, foot, NIGHT);
  stars(P, foot, Math.round(W / 5), 4, (x, y) => y < top || y > bottom);
  towers(P, foot, 21, FAR);
  towers(P, foot, 33, NEAR);
  for (let y = foot; y < H; y += 1) {
    for (let x = 0; x < W; x += 1) P.dot(x, y, y === foot ? ink('#5a4c90') : pickInk(ROAD, 0.3 + (y - foot) / 18 + (Math.sin(x * 0.08 + y * 0.9) > 0.7 ? -0.4 : 0), x, y));
  }
  P.rect(0, H - 3, W, 3, INK.K);
  return P;
}

/** The number of the ticket that is in the machine when the page opens. */
const FIRST = 17;
/** How far above the name of a ticket it is torn off, in pixels, and how long the cat looks up when one is sold, in ms. */
const [TEAR, LOOKS] = [11, 900];

export class Tickets {
  constructor(page, section, bill) {
    this.page = page;
    this.bill = bill;
    this.section = section;
    this.maker = 'chatgpt';
    this.sold = 1;
    this.soldAt = -Infinity;
    this.press = dial(section, 'ticket', (maker) => this.buy(maker));
    this.stub = section.querySelector('.stub');
    this.words = Object.fromEntries(['number', 'name', 'how', 'small'].map((name) => [name, section.querySelector(`[data-${name}]`)]));

    const find = (selector) => section.querySelector(selector);
    painting(page, find('.ground'), (W, H, s) => this.ground(W, H, s), Math.ceil);
    painting(page, find('.cabinet'), cabinet);
    painting(page, find('.coins canvas'), slot);
    this.reprint = painting(page, find('.stub canvas'), (W, H, s) => paper(W, H, Math.round((this.words.name.offsetTop - TEAR) / s), this.colour));

    const scene = (selector, fps, draw) => {
      const layers = new Layers(page, find(selector));
      const keep = kept();
      page.stage.play(layers.box, fps, (t, calm) => {
        const { W, H, sheets: [P] } = layers.begin();
        if (W && H) draw(P, { t: calm ? 0 : t, still: calm, age: calm ? Infinity : performance.now() - this.soldAt, keep: (paint) => keep([W, H], paint) });
        layers.show();
      });
    };
    scene('.lights', 14, (P, now) => lights(P, { maker: MAKERS[this.maker], ...now }));
    scene('.doze', 8, (P, now) => this.doze(P, now));
    scene('.tray', 14, (P, now) => tray(P, { colour: this.colour, ...now }));
    const [door, corner] = [kept(), kept()];
    scene('.line', 14, (P, now) => queue(P, {
      colour: this.colour, sold: this.sold, ...now,
      keep: (part, paint) => (part === 'door' ? door : corner)([P.w, P.h], paint),
    }));
  }

  get colour() { return ink(MAKERS[this.maker].colour); }

  ground(W, H, s) {
    const { y, h } = this.page.boxOf(this.section.querySelector('.head'), this.section);
    return street(W, H, [y / s, (y + h) / s]);
  }

  buy(maker) {
    this.maker = maker;
    this.sold += 1;
    this.soldAt = performance.now();
    this.bill.buy();
    const { name, how, way } = MAKERS[maker];
    this.press(maker);
    say(this.words.number, `Ticket ${String(FIRST - 1 + this.sold).padStart(3, '0')}`);
    say(this.words.name, name);
    say(this.words.how, how);
    say(this.words.small, SMALL_PRINT[way]);
    this.stub.dataset.flip = this.sold % 2 ? 'a' : 'b';
    this.reprint();
    this.page.stage.changed();
  }

  /** The cat, who sleeps on top of the machine because it is warm there. */
  doze(P, { t, still, age }) {
    const up = age < LOOKS;
    cat(P, 1, P.h - 10, { asleep: !up });
    if (up || still) return;
    const k = (t / 2400) % 1;
    caps(P, 'Z', 15 + k * 5, P.h - 13 - k * 5, k < 0.8 ? INK.W : INK.d);
  }
}
