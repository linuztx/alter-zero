// Runs the scenes: each draws only while it is on screen, at its own rate, and
// all of them share one budget. See docs/distribution/website.md *How it is drawn*.

/** How much of the main thread the scenes may take between them. */
const SHARE = 0.3;
/** A frame this close to due is drawn now, since the next chance would be later still. */
const SLACK = 4;
/** How far outside the window a scene starts, to be moving by the time it is seen. */
const MARGIN = '80px';
/** The moment a still is drawn at. Every scene is written to look finished then. */
const STILL = 4000;

/** Milliseconds from one frame of a scene to its next, when all of them together take `load` of the thread. */
export const interval = (fps, load) => (1000 / fps) * Math.max(1, load / SHARE);

export class Stage {
  constructor() {
    this.scenes = [];
    this.booked = 0;
    this.motion = matchMedia('(prefers-reduced-motion: reduce)');
    this.motion.addEventListener('change', () => this.redraw());
    /** Whether the typefaces are in, so that what is written on a canvas has its own. */
    this.lettered = false;
    // The browser fetches a typeface for the text of the page, but not in time for what is only written on a canvas
    Promise.allSettled([...document.fonts].map((face) => face.load())).then(() => {
      this.lettered = true;
      this.redraw();
    });
  }

  /** The visitor asked for less motion, so every scene is one finished frame. */
  get calm() {
    return this.motion.matches;
  }

  /**
   * Shows `draw(time, still)` on `canvas` whenever `watched` is on screen. A
   * painting, with an `fps` of 0, is drawn again only when its size changes, or
   * when the function this returns is called.
   */
  play(canvas, fps, draw, watched = canvas) {
    const scene = { canvas, draw, fps, cost: 0, last: 0, on: false, stale: false };
    new IntersectionObserver((entries) => {
      scene.on = entries.at(-1).isIntersecting;
      this.wake();
    }, { rootMargin: MARGIN }).observe(watched);
    const again = () => {
      scene.stale = true;
      this.wake();
    };
    // The first call comes as soon as the canvas has a size, and books its first picture
    new ResizeObserver(again).observe(canvas);
    // Last, so that a scene with nowhere to play is turned away here rather than in the middle of a frame
    this.scenes.push(scene);
    return again;
  }

  /** Something a scene shows has changed. A moving page picks that up by itself; a still one needs a new frame. */
  changed() {
    if (this.calm) this.redraw(this.scenes.filter(({ fps }) => fps));
  }

  redraw(scenes = this.scenes) {
    for (const scene of scenes) scene.stale = true;
    this.wake();
  }

  wake() {
    this.booked ||= requestAnimationFrame((t) => this.frame(t));
  }

  frame(t) {
    this.booked = 0;
    const { calm } = this;
    const load = this.scenes.reduce((sum, scene) => sum + (scene.on ? (scene.cost * scene.fps) / 1000 : 0), 0);
    for (const scene of this.scenes) {
      if (!scene.on) continue;
      if (scene.stale || (!calm && t - scene.last >= interval(scene.fps, load) - SLACK)) this.paint(scene, t);
    }
    // One scene off screen per frame: none is blank when it is scrolled to, and no single frame pays for them all
    const waiting = this.scenes.find((scene) => scene.stale && !scene.on);
    if (waiting) this.paint(waiting, t);
    if (this.scenes.some((scene) => scene.stale || (scene.on && scene.fps && !calm))) this.wake();
  }

  paint(scene, t) {
    scene.stale = false;
    scene.last = t;
    if (!scene.canvas.clientWidth || !scene.canvas.clientHeight) return;
    const from = performance.now();
    try {
      scene.draw(this.calm ? STILL : t, this.calm);
    } catch (error) {
      // One broken scene doesn't stop the others
      this.scenes = this.scenes.filter((other) => other !== scene);
      console.error(error);
    }
    scene.cost += (Math.min(60, performance.now() - from) - scene.cost) * 0.1;
  }
}

/** Fits a canvas's bitmap to its box and returns its context, scaled so that a unit is a CSS pixel, with the box's size. */
export function fit(canvas) {
  const scale = Math.min(devicePixelRatio || 1, 2);
  const w = canvas.clientWidth;
  const h = canvas.clientHeight;
  const wide = Math.round(w * scale);
  const high = Math.round(h * scale);
  if (canvas.width !== wide || canvas.height !== high) {
    canvas.width = wide;
    canvas.height = high;
  }
  const g = canvas.getContext('2d');
  g.setTransform(scale, 0, 0, scale, 0, 0);
  return [g, w, h];
}

/** A point in the window as seen from an element's top left corner. */
export const within = (element, { x, y }) => {
  const box = element.getBoundingClientRect();
  return [x - box.left, y - box.top];
};
