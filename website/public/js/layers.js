// What a scene is drawn on: sheets of dots, which the browser blows up, and type
// between or over them. See docs/distribution/website.md *How it is drawn*.
import { Pix } from './pixels.js';

/** Bitmap pixels to a CSS pixel, for type: finer than this nobody sees the difference. */
const FINEST = 2;

/** Shows a sheet on a canvas of its own, one pixel to the dot. The browser makes each dot `s` pixels wide. */
export function show(canvas, sheet, s) {
  if (canvas.width !== sheet.w || canvas.height !== sheet.h) {
    canvas.width = sheet.w;
    canvas.height = sheet.h;
  }
  place(canvas, { width: sheet.w * s, height: sheet.h * s });
  canvas.getContext('2d').putImageData(sheet.image, 0, 0);
}

/** Smaller than this, in dots, there is nothing to see. */
const LEAST = 8;

/**
 * A picture that stands still, as big as the element its canvas is in. `paint`
 * makes it, `W` by `H` dots of `s` pixels, and is asked again when there is a new
 * size, when the typefaces come in, or when what this returns is called.
 */
export function painting(page, canvas, paint, size = Math.round) {
  const panel = canvas.parentNode;
  return page.stage.play(panel, 0, () => {
    const s = page.dot;
    const [W, H] = [size(panel.clientWidth / s), size(panel.clientHeight / s)];
    // Not everything has a place on a phone
    if (W >= LEAST && H >= LEAST) show(canvas, paint(W, H, s), s);
  });
}

/** Writing a style the canvas has already would make the browser look at it again, many times a second. */
function place(canvas, numbers) {
  for (const [name, value] of Object.entries(numbers)) {
    const pixels = `${value}px`;
    if (canvas.style[name] !== pixels) canvas.style[name] = pixels;
  }
}

/**
 * The canvases of one scene, which are the children of `box` from the back to
 * the front: any number with the class `dots`, and any with the class `type`.
 * Dots that are `still` as well are painted once, with `paint`.
 */
export class Layers {
  constructor(page, box) {
    this.page = page;
    this.box = box;
    const dots = [...box.querySelectorAll('.dots')];
    const still = (canvas) => canvas.classList.contains('still');
    this.dots = dots.filter((canvas) => !still(canvas));
    this.stills = dots.filter(still);
    this.glyphs = [...box.querySelectorAll('.type')];
    /** What is on each canvas that `keep` and `paint` look after. */
    this.kept = new Map();
    this.painted = new Map();
  }

  /**
   * Begins a frame. The scene is `w` by `h` CSS pixels, and `W` by `H` dots of
   * `s` pixels each; `sheets` are clear, one for each canvas of dots.
   */
  begin(s = this.page.dot) {
    const w = this.box.clientWidth;
    const h = this.box.clientHeight;
    const W = Math.ceil(w / s);
    const H = Math.ceil(h / s);
    const sheets = this.dots.map((canvas) => this.page.sheet(canvas, W, H));
    this.frame = { w, h, s, W, H, sheets };
    return this.frame;
  }

  /** Shows what has been drawn on the sheets. */
  show() {
    const { s, sheets } = this.frame;
    sheets.forEach((sheet, i) => show(this.dots[i], sheet, s));
  }

  /** Dots that stay as they are, on the `n`th canvas that is `still`: `paint` paints them, and is asked again only when one of `things` changes, or the size. */
  paint(n, things, paint) {
    const { s, W, H } = this.frame;
    const now = [s, W, H, ...things].join();
    if (this.painted.get(n) === now) return;
    this.painted.set(n, now);
    const sheet = new Pix(W, H);
    paint(sheet);
    show(this.stills[n], sheet, s);
  }

  /** Type that stays as it is: `set` writes it, and is asked again only when one of `things` changes, the size, or the typefaces come in. */
  keep(n, things, set, part = undefined) {
    const { w, h } = this.frame;
    const now = [w, h, this.page.stage.lettered, ...things].join();
    if (this.kept.get(n) === now) return;
    this.kept.set(n, now);
    set(this.type(n, part));
  }

  /**
   * The `n`th canvas of type, clear, over the part of the scene that has some in
   * this frame: a big one costs more to wipe and to show than all of the letters
   * on it. What is written is still placed from the scene's own corner.
   */
  type(n = 0, part = { x: 0, y: 0, w: this.frame.w, h: this.frame.h }) {
    const { g, fresh, wipe } = this.open(n, part);
    if (!fresh) wipe();
    return g;
  }

  /**
   * The same with everything that was written on it before, for a scene that
   * writes only what has changed: `wipe` clears a box to write it again, or all
   * of it. The canvas is `fresh`, and so blank, when its size is new.
   */
  open(n, part) {
    const canvas = this.glyphs[n];
    const left = Math.max(0, Math.floor(part.x));
    const top = Math.max(0, Math.floor(part.y));
    const w = Math.max(0, Math.min(this.frame.w, Math.ceil(part.x + part.w)) - left);
    const h = Math.max(0, Math.min(this.frame.h, Math.ceil(part.y + part.h)) - top);
    const scale = Math.min(devicePixelRatio || 1, FINEST);
    const wide = Math.max(1, Math.round(w * scale));
    const high = Math.max(1, Math.round(h * scale));
    const fresh = canvas.width !== wide || canvas.height !== high;
    if (fresh) {
      canvas.width = wide;
      canvas.height = high;
    }
    place(canvas, { left, top, width: w, height: h });
    const g = canvas.getContext('2d');
    const write = () => g.setTransform(scale, 0, 0, scale, -left * scale, -top * scale);
    write();
    // Whole pixels of the bitmap, or the edges of a letter would stay behind
    const wipe = (box) => {
      const [x, right] = box ? [box.x, box.x + box.w].map((v) => Math.round((v - left) * scale)) : [0, wide];
      const [y, bottom] = box ? [box.y, box.y + box.h].map((v) => Math.round((v - top) * scale)) : [0, high];
      g.setTransform(1, 0, 0, 1, 0, 0);
      g.clearRect(x, y, right - x, bottom - y);
      write();
    };
    return { g, fresh, wipe };
  }
}
