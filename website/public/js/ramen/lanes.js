// Beside every section the noodle hangs in the margin, and swings when somebody
// brushes past it. See docs/distribution/website.md *The page*.
import { Layers } from '../layers.js';
import { clamp } from '../pixels.js';
import { within } from '../stage.js';
import { Cord, crawl, gutter, inset, strand } from './noodle.js';

/** Dots from one of its points to the next. */
const STEP = 4;
/** A pointer this near to it, in dots, touches it, and can do that again after so many ms. */
const [NEAR, AGAIN] = [5, 90];
/** Further out than this, in dots, it is still moving. */
const MOVES = 0.35;
/** It takes this many points at either end to get from where the strips have it to its own bends. */
const ENDS = 8;

export class Lane {
  constructor(page, box, noodle) {
    this.page = page;
    this.noodle = noodle;
    this.box = box;
    this.right = box.classList.contains('right');
    this.layers = new Layers(page, box);
    this.touched = -Infinity;
    page.stage.play(box, 20, (t, still) => this.draw(t, still));
  }

  /** Where the pointer has gone past it since the last frame: how far down, and how hard. */
  brush(s, column) {
    const { pointer } = this.page;
    if (pointer.t === -Infinity) return undefined;
    const [x, y] = within(this.box, pointer).map((v) => v / s);
    const was = pointer.mouse ? this.was ?? x : x;
    this.was = x;
    const now = performance.now();
    if (pointer.t <= this.seen || now - this.touched < AGAIN || y < 0) return undefined;
    if (Math.min(x, was) > column + NEAR || Math.max(x, was) < column - NEAR) return undefined;
    this.seen = pointer.t;
    this.touched = now;
    return { y, push: clamp(x - was, -7, 7) || 4 };
  }

  draw(t, still) {
    const { page, noodle } = this;
    const { clientWidth: w, clientHeight: h } = this.box;
    const s = page.dot;
    const wide = w / s;
    const points = Math.ceil(h / s / STEP) + 1;
    if (this.cord?.at.length !== points || this.wide !== wide) {
      this.wide = wide;
      this.cord = new Cord(points, wide / 2 - 3);
      this.shown = undefined;
    }
    const column = (this.right ? gutter(page) - inset(page) : inset(page)) / s;
    let moving = false;
    if (!still) {
      const brushed = this.brush(s, column);
      if (brushed && brushed.y < h / s) this.cord.pluck(Math.floor(brushed.y / STEP), brushed.push);
      moving = this.cord.swing() > MOVES;
    }
    const pull = noodle.going && !still;
    // It hangs still nearly all of the time, and then there is nothing to paint
    const now = noodle.eaten ? 'gone' : 'hangs';
    if (!moving && !pull && now === this.shown) return;
    this.shown = moving || pull ? undefined : now;
    const { W, sheets: [P] } = this.layers.begin();
    if (!noodle.eaten) {
      const bends = W > 12 ? 1.6 : 0.8;
      const path = Array.from(this.cord.at, (out, j) => [
        column + (moving || pull ? out : 0) + Math.sin(j * 0.09 + (this.right ? 2 : 1)) * bends * Math.min(1, j / ENDS, (points - 1 - j) / ENDS),
        j * STEP,
      ]);
      strand(P, path);
      if (pull) crawl(P, path, t);
    }
    this.layers.show();
  }
}
