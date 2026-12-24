// The dive: a page that is one body of water, with the surface at its top and
// the seabed at its end. See docs/distribution/website.md *The page*.
import { Page } from './page.js';
import { clamp } from './pixels.js';

/** Below this width the pictures are under the words, not beside them. */
const BESIDE = 1160;
/** How far down the headline's first line the surface runs. `style.css` changes the colour of the letters there. */
const AFLOAT = 0.73;

/**
 * Which of the sea's inks is `y` pixels down a page `height` long, with its
 * surface at `line`. It gets dark `soon` where words begin right under that.
 */
export function darkness(y, line, height, soon) {
  const down = y - line - 90;
  if (down < 0) return (down / 90 + 1) * 2;
  return 2 + (soon ? clamp(down / 90, 0, 1) : 0) + (down / (height - line - 90)) * (soon ? 8 : 9);
}

export class Dive extends Page {
  constructor(root, stage) {
    super(root, stage);
    this.title = root.querySelector('h1');
    this.hero = root.querySelector('.hero');
    /** How far down the page the bell hangs, once it does. */
    this.depth = undefined;
    /** When somebody last took the command. */
    this.cheered = -Infinity;
    /** When the plug was last pulled. In a still there is no time to drain: the sea is there, or it is `dry`. */
    this.pulled = -Infinity;
    this.dry = false;
  }

  get narrow() { return this.width < BESIDE; }

  /** The surface, through the first line of the headline wherever that wraps. */
  get waterline() {
    return Math.round(this.topOf(this.title) + parseFloat(getComputedStyle(this.title).lineHeight) * AFLOAT);
  }

  /** The lower edge of the window, on the page. */
  get low() { return innerHeight - this.root.getBoundingClientRect().top; }

  /** Tells which of the sea's inks is so many pixels down the page. */
  get shade() {
    const { waterline, height, narrow } = this;
    return (y) => darkness(y, waterline, height, narrow);
  }

  /** Where the bell hangs to begin with: under the boat, or under the words. */
  get mooring() {
    const { width, narrow } = this;
    return narrow ? { x: width * 0.5, y: this.hero.clientHeight - 255 } : { x: width * 0.775, y: this.waterline + 338 };
  }

  cheer() { this.cheered = performance.now(); }
  get cheering() { return performance.now() - this.cheered < 1200; }

  /** Milliseconds since the plug was pulled; a still shows a moment when the sea is gone, or one long after. */
  get unplugged() {
    if (this.stage.calm) return this.dry ? 5000 : Infinity;
    return performance.now() - this.pulled;
  }
}
