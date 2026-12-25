// Between two sections the noodle crosses the page, and each time somebody has
// found a use for it. See docs/distribution/website.md *The page*.
import { Layers } from '../layers.js';
import { kept } from '../page.js';
import { INK } from '../paints.js';
import { Pix } from '../pixels.js';
import { within } from '../stage.js';
import { Banjo } from './crossings/banjo.js';
import { Birds } from './crossings/birds.js';
import { Cat } from './crossings/cat.js';
import { Skipping } from './crossings/skipping.js';
import { Train } from './crossings/train.js';
import { Tug } from './crossings/tug.js';
import { Washing } from './crossings/washing.js';
import { lane } from './noodle.js';

/** From the top of the page to its foot. The first comes in at the right, and they take turns. */
export const CROSSINGS = [Birds, Cat, Skipping, Banjo, Tug, Train, Washing];

/** How far above and below a strip a pointer is still noticed, in dots. */
const REACH = 4;

export class Crossing {
  constructor(page, strip, noodle, i) {
    this.page = page;
    this.noodle = noodle;
    this.box = strip.querySelector('.scene');
    this.layers = new Layers(page, this.box);
    this.who = new CROSSINGS[i]();
    this.leftward = i % 2 === 0;
    this.back = kept();
    page.stage.play(this.box, 18, (t, still) => this.draw(t, still), strip);
  }

  draw(t, still) {
    const { page, who } = this;
    const { s, W, H, sheets: [P] } = this.layers.begin();
    const foot = H - 5;
    P.copy(this.back([W, H], () => {
      const Q = new Pix(W, H);
      who.alley(Q, foot);
      return Q;
    }));
    const [x, y] = within(this.box, page.pointer).map((v) => v / s);
    who.play(P, {
      t: still ? 0 : t,
      still,
      foot,
      eaten: this.noodle.eaten,
      from: lane(page, this.leftward),
      to: lane(page, !this.leftward),
      pointer: !still && x > 0 && y > -REACH && y < H + REACH ? { x, y } : undefined,
    });
    P.rect(0, 0, W, 1, INK.K);
    P.rect(0, H - 1, W, 1, INK.K);
    this.layers.show();
  }
}
