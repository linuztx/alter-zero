// A stand-in for a browser: a page of ours, a clock the test turns by hand, and
// canvases that refuse what a real one would silently draw wrong. It judges no
// looks. See docs/distribution/website.md *Working on it*.
import { readFileSync } from 'node:fs';
import { Element, parse } from './html.js';

/** A typeface's measures, as shares of its size: above the line, below it, and up to the top of a capital. */
const [ASCENT, DESCENT, CAP] = [0.9, 0.3, 0.7];

/** Everything a scene may ask of a canvas. Each number has to be one: a real canvas ignores NaN without a word. */
class Context {
  constructor(canvas) {
    this.canvas = canvas;
    this.marks = 0;
    /** What has been written on it, and what of that is still there. */
    this.words = new Set();
    this.written = [];
    /** The last sheet of dots that was laid on it. */
    this.sheet = null;
    /** How many layers as big as itself this frame has laid on it, and the most that any frame did. */
    this.laid = 0;
    this.most = 0;
    this.transform = [1, 0, 0, 1, 0, 0];
    /** Where text has been written, as [left, top, right, bottom]: a letter is a solid block here. */
    this.blocks = [];
  }

  get size() { return parseFloat(this.font?.match(/([\d.]+)px/)?.[1]) || 16; }
  measureText(text) {
    return { width: text.length * this.size * 0.5, fontBoundingBoxAscent: this.size * ASCENT, fontBoundingBoxDescent: this.size * DESCENT };
  }
  /** What a canvas made for reading back holds: its text, and nothing else that was drawn on it. */
  getImageData(left, top, width, height) {
    const data = new Uint8ClampedArray(width * height * 4);
    for (let i = 0; i < width * height; i += 1) {
      const x = left + (i % width) + 0.5, y = top + Math.floor(i / width) + 0.5;
      if (this.blocks.some((block) => x > block[0] && y > block[1] && x < block[2] && y < block[3])) data[i * 4 + 3] = 255;
    }
    return { data, width, height };
  }
  putImageData(image) {
    if (image.data.length !== this.canvas.width * this.canvas.height * 4) throw new Error('the picture is not the canvas\'s size');
    this.sheet = image;
    this.marks += 1;
    // It covers the canvas and wipes out what was there, so a frame starts over with it
    this.laid = 1;
    this.most = Math.max(this.most, this.laid);
  }
  drawImage(image, ...numbers) {
    if (!image.width || !image.height) throw new Error('an empty sheet was drawn');
    this.sheet = image.context?.sheet ?? this.sheet;
    this.mark('drawImage', numbers);
    // The last four say where it goes, if there are that many
    const [x, y, w = image.width, h = image.height] = numbers.slice(numbers.length > 4 ? 4 : 0);
    const { width, height } = this.canvas;
    const shown = (from, size, all) => Math.max(0, Math.min(from + size, all) - Math.max(from, 0)) / all;
    this.laid += shown(x, w, width) * shown(y, h, height);
    this.most = Math.max(this.most, this.laid);
  }
  /** A canvas is fitted to its box when a frame begins. */
  setTransform(...numbers) {
    this.mark('setTransform', numbers);
    this.transform = numbers;
    this.laid = 0;
  }
  fillText(text, ...numbers) {
    if (typeof text !== 'string' || /undefined|NaN|null$/.test(text)) throw new Error(`"${text}" was written on a canvas`);
    this.words.add(text);
    this.mark('fillText', numbers);
    const [x, y] = numbers;
    this.written.push({ text, at: this.spot(x, y) });
    if (this.reads) this.blocks.push([x, y - this.size * CAP, x + this.measureText(text).width, y]);
  }
  strokeText(text, ...numbers) { this.fillText(text, ...numbers); }
  clearRect(...numbers) {
    this.mark('clearRect', numbers);
    const [x, y, w, h] = numbers;
    this.blocks = this.blocks.filter(([left, top, right, bottom]) => left < x || top < y || right > x + w || bottom > y + h);
    const [left, top] = this.spot(x, y);
    const [right, bottom] = this.spot(x + w, y + h);
    const all = left <= 0 && top <= 0 && right >= this.canvas.width && bottom >= this.canvas.height;
    this.written = this.written.filter(({ at: [X, Y] }) => !all && (X < left || Y < top || X > right || Y > bottom));
  }
  createLinearGradient(...numbers) {
    this.mark('createLinearGradient', numbers);
    const addColorStop = (at) => { if (!(at >= 0 && at <= 1)) throw new Error(`a colour was put at ${at}`); };
    return { addColorStop };
  }
  /** Where something at `x`, `y` is on the canvas itself. */
  spot(x, y) {
    const [a, b, c, d, e, f] = this.transform;
    return [a * x + c * y + e, b * x + d * y + f];
  }
  mark(what, numbers) {
    if (!numbers.every(Number.isFinite)) throw new Error(`${what}(${numbers.join(', ')})`);
    this.marks += 1;
  }
}
for (const name of ['arc', 'fillRect', 'lineTo', 'moveTo', 'rect', 'rotate', 'scale', 'translate']) {
  Context.prototype[name] = function (...numbers) { this.mark(name, numbers); };
}
for (const name of ['beginPath', 'fill', 'restore', 'save', 'stroke']) Context.prototype[name] = () => {};

class Canvas extends Element {
  /** A canvas is wiped whenever its size is set, even to the same one. */
  get width() { return this.across; }
  set width(across) { this.across = across; if (this.context) this.context.written = []; }
  getContext(_, { willReadFrequently: reads = false } = {}) { return (this.context ||= Object.assign(new Context(this), { reads })); }
}

/**
 * Opens `file` from public/, or a page given as its markup. `layout` gives an element its place on the page as
 * `[left, top, width, height]`, or nothing for a plain block; `positioned` says
 * which elements the ones inside them are placed from. `fps` is how often the
 * screen is refreshed, and `faces` the typefaces its style sheet names.
 */
export function browser(file, {
  width = 1440, height = 900, calm = false, host = 'localhost', platform = 'Linux x86_64', clipboard = true, fps = 60,
  layout = () => undefined, positioned = '.nothing', faces = [],
} = {}) {
  const FRAME = 1000 / fps;
  const html = file.startsWith('<') ? file : readFileSync(new URL(`../public/${file}`, import.meta.url), 'utf8');
  const make = (tag, attributes) => {
    const element = tag === 'canvas' ? new Canvas(tag, attributes) : new Element(tag, attributes);
    const box = () => layout(element) || [0, 0, 640, 48];
    const base = () => element.parentNode?.closest(positioned) || null;
    const from = (i) => box()[i] - ((base() && layout(base())?.[i]) || 0);
    const read = {
      clientWidth: () => box()[2], clientHeight: () => box()[3], offsetWidth: () => box()[2], offsetHeight: () => box()[3],
      offsetLeft: () => from(0), offsetTop: () => from(1), offsetParent: base,
    };
    for (const [name, get] of Object.entries(read)) Object.defineProperty(element, name, { get });
    element.focus = () => {
      if (element.closest('[hidden]')) throw new Error('something hidden was given the focus');
      page.focused = element;
    };
    element.getBoundingClientRect = () => {
      const [left, top, w, h] = box();
      return { left, top: top - page.scrollY, width: w, height: h, right: left + w, bottom: top - page.scrollY + h };
    };
    return element;
  };
  const document = parse(html, make);
  document.documentElement = document.querySelector('html');
  document.createElement = make;
  document.fonts = new Set(faces.map((family) => ({
    family,
    load() {
      page.fetched.push(family);
      return family === 'missing' ? Promise.reject(new Error('no such typeface')) : Promise.resolve(this);
    },
  })));
  document.createRange = () => ({ selectNodeContents(element) { this.element = element; } });

  let now = 0, ids = 0;
  let queue = [];
  const wait = (run, at, frame) => { queue.push({ id: ++ids, run, at, frame }); return ids; };
  const cancel = (id) => { queue = queue.filter((job) => job.id !== id); };
  const motion = { matches: calm, listeners: [], addEventListener: (_, listener) => motion.listeners.push(listener) };
  const watching = [];
  const sized = [];
  const listeners = {};

  const page = {
    document, scrollY: 0, copied: [], errors: [], fetched: [], selected: null, focused: null,
    find: (selector) => document.querySelector(selector) || missing(selector),
    findAll: (selector) => [...document.querySelectorAll(selector)],
    /** Lets `ms` go by: timers and frames run in the order they are due. */
    async advance(ms) {
      const end = now + ms;
      for (;;) {
        await Promise.resolve();
        look();
        const next = queue.filter((job) => job.at <= end).sort((a, b) => a.at - b.at || a.id - b.id)[0];
        if (!next) break;
        now = Math.max(now, next.at);
        cancel(next.id);
        next.run(now);
      }
      now = end;
      await Promise.resolve();
    },
    async press(target, [x, y] = [1, 1]) {
      const element = typeof target === 'string' ? page.find(target) : target;
      element.dispatch('click', { clientX: x, clientY: y, pointerType: 'mouse' });
      for (let i = 0; i < 5; i += 1) await Promise.resolve();
    },
    /** Presses a key while `target` has the focus, and says whether the page kept it from the browser. */
    key(target, key, held = {}) {
      let kept = false;
      const element = typeof target === 'string' ? page.find(target) : target;
      element.dispatch('keydown', { key, ...held, preventDefault() { kept = true; } });
      return kept;
    },
    move(x, y) { tell('pointermove', { clientX: x, clientY: y, pointerType: 'mouse' }); },
    tap(x, y) { tell('pointerdown', { clientX: x, clientY: y, pointerType: 'touch' }); },
    scrollTo(y) { page.scrollY = y; tell('scroll', {}); },
    resize(w, h) { page.width = w; page.height = h; for (const observer of sized) observer.call(); },
    setCalm(on) { motion.matches = on; for (const listener of motion.listeners) listener(); },
    /** Is anything still booked? A page at rest has nothing. */
    get idle() { return queue.length === 0; },
    get frames() { return queue.filter((job) => job.frame).length; },
    drawn: (canvas) => canvas.context?.marks ?? 0,
    sheet: (canvas) => canvas.context?.sheet,
    /** The most that one frame has laid on a canvas, in layers as big as the canvas is. */
    layers: (canvas) => canvas.context?.most ?? 0,
    transform: (canvas) => canvas.context?.transform,
    /** What can be read on a canvas now. */
    written: (canvas) => canvas.context?.written.map(({ text }) => text) ?? [],
    /** Everything written on the canvases so far. */
    get words() { return new Set(page.findAll('canvas').flatMap((canvas) => [...(canvas.context?.words ?? [])])); },
    width, height,
  };
  const tell = (type, event) => { for (const listener of listeners[type] || []) listener({ type, ...event }); };
  const missing = (selector) => { throw new Error(`the page has no ${selector}`); };

  // What an IntersectionObserver would say, worked out from the layout
  const look = () => {
    for (const watch of watching) {
      const { top, bottom } = watch.element.getBoundingClientRect();
      const seen = bottom > -watch.margin && top < page.height + watch.margin;
      if (seen !== watch.seen) { watch.seen = seen; watch.call([{ target: watch.element, isIntersecting: seen }]); }
    }
  };

  const real = (element) => {
    if (!(element instanceof Element)) throw new TypeError('there is no such element to observe');
    return element;
  };

  const globals = {
    document,
    window: globalThis,
    get innerWidth() { return page.width; },
    get innerHeight() { return page.height; },
    devicePixelRatio: 1,
    location: { hostname: host },
    navigator: { platform, clipboard: { writeText: async (text) => { if (!clipboard) throw new Error('refused'); page.copied.push(text); } } },
    performance: { now: () => now },
    matchMedia: () => motion,
    // The type is as big as its line of the layout has room for
    getComputedStyle: (element) => ({ fontSize: `${element.offsetHeight / (ASCENT + DESCENT)}px` }),
    getSelection: () => ({ removeAllRanges() { page.selected = null; }, addRange(range) { page.selected = range.element; } }),
    addEventListener: (type, listener) => { (listeners[type] ||= []).push(listener); },
    removeEventListener: () => {},
    setTimeout: (run, ms = 0) => wait(run, now + ms, false),
    clearTimeout: cancel,
    requestAnimationFrame: (run) => wait(run, (Math.floor(now / FRAME + 1e-6) + 1) * FRAME, true),
    cancelAnimationFrame: cancel,
    ImageData: class { constructor(data, w, h) { Object.assign(this, { data, width: w, height: h }); } },
    IntersectionObserver: class {
      constructor(call, { rootMargin = '0px' } = {}) { this.call = call; this.margin = parseFloat(rootMargin); }
      observe(element) { watching.push({ element: real(element), call: this.call, margin: this.margin, seen: undefined }); }
    },
    ResizeObserver: class {
      constructor(call) { this.call = () => call([]); }
      observe(element) { sized.push(real(element) && this); wait(() => this.call(), now, false); }
    },
  };
  for (const [name, descriptor] of Object.entries(Object.getOwnPropertyDescriptors(globals))) {
    Object.defineProperty(globalThis, name, { ...descriptor, configurable: true });
  }
  console.error = (...what) => { page.errors.push(what); };
  return page;
}
