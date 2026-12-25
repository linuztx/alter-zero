// What a scene needs to know about the page it is on: where things are, where
// the pointer is, and how big a dot is drawn. See docs/distribution/website.md
// *How it is drawn*.
import { Pix } from './pixels.js';
import { fit } from './stage.js';

/** Below this width a dot is finer, so that the pictures keep their detail on a phone. */
const PHONE = 760;

export class Page {
  constructor(root, stage) {
    this.root = root;
    this.stage = stage;
    /** Where in the window the pointer last was, and when. Only a mouse is still there after that. */
    this.pointer = { x: -9999, y: -9999, t: -Infinity, mouse: false };
    this.timers = new Map();
    this.sheets = new Map();
    // A finger that taps has nothing to move
    for (const type of ['pointermove', 'pointerdown']) {
      addEventListener(type, (event) => {
        this.pointer = { x: event.clientX, y: event.clientY, t: performance.now(), mouse: event.pointerType === 'mouse' };
      }, { passive: true });
    }
  }

  get width() { return this.root.clientWidth; }
  get height() { return this.root.clientHeight; }

  /** CSS pixels to a dot. */
  get dot() { return this.width < PHONE ? 3 : 4; }

  /** The line of the page in the middle of the window, where a visitor is reading. */
  get reading() { return innerHeight / 2 - this.root.getBoundingClientRect().top; }

  leftOf(element) {
    let x = 0;
    for (let e = element; e && e !== this.root; e = e.offsetParent) x += e.offsetLeft;
    return x;
  }

  topOf(element) {
    let y = 0;
    for (let e = element; e && e !== this.root; e = e.offsetParent) y += e.offsetTop;
    return y;
  }

  /** An element's box as seen from another's corner. */
  boxOf(element, from) {
    return {
      x: this.leftOf(element) - this.leftOf(from),
      y: this.topOf(element) - this.topOf(from),
      w: element.offsetWidth,
      h: element.offsetHeight,
    };
  }

  /** Runs `run` in `ms`, unless the same timer is set again first. */
  later(name, ms, run) {
    this.forget(name);
    this.timers.set(name, setTimeout(run, ms));
  }

  forget(name) {
    clearTimeout(this.timers.get(name));
  }

  /**
   * A canvas wiped and ready to draw on: its context `g` and size `w` by `h` in
   * CSS pixels, and a clear sheet `P` of `W` by `H` dots, `s` pixels each, to cover it.
   */
  paper(canvas, s = this.dot) {
    const [g, w, h] = fit(canvas);
    g.clearRect(0, 0, w, h);
    const W = Math.ceil(w / s);
    const H = Math.ceil(h / s);
    return { g, w, h, s, W, H, P: this.sheet(canvas, W, H) };
  }

  /** A clear sheet of dots. The same one comes back for the same `name`, since a scene needs a new one many times a second. */
  sheet(name, w, h) {
    const used = this.sheets.get(name);
    if (used && used.w === w && used.h === h) {
      used.clear();
      return used;
    }
    const sheet = new Pix(w, h);
    this.sheets.set(name, sheet);
    return sheet;
  }
}

/** Remembers what `paint` made for as long as `things` stay the same. */
export function kept() {
  let key;
  let made;
  return (things, paint) => {
    const now = things.join();
    if (now !== key) {
      key = now;
      made = paint();
    }
    return made;
  };
}

/** Lays a sheet, or the canvas one was made into, on a canvas: `s` pixels to the dot, with its corner at `x`, `y`. */
export function lay(g, sheet, s, x = 0, y = 0) {
  const picture = sheet instanceof Pix ? sheet.canvas() : sheet;
  g.imageSmoothingEnabled = false;
  g.drawImage(picture, x, y, picture.width * s, picture.height * s);
}

/** Words that a screen reader announces are only written when they change. */
export function say(element, text) {
  if (element.textContent !== text) element.textContent = text;
}

/** Buttons that work like a dial: one is pressed at a time, and `pick` hears what its `data-<name>` says. Returns what presses one. */
export function dial(root, name, pick) {
  const buttons = root.querySelectorAll(`button[data-${name}]`);
  for (const button of buttons) button.addEventListener('click', () => pick(button.dataset[name]));
  return (value) => {
    for (const button of buttons) button.setAttribute('aria-pressed', String(button.dataset[name] === value));
  };
}
