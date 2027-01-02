// A browser page small enough for `node --test`: it parses the markup the
// server really renders and runs the website's own scripts on it, so a
// selector that no longer matches the page is a failing test. It knows only
// what those scripts use; the real browsers are checked by hand.
import vm from 'node:vm';

import { SITE_SCRIPT, THEME_BOOT } from '../src/site-client.js';

const VOID = new Set(['meta', 'link', 'input', 'br', 'hr', 'col']);
const ENTITIES = { amp: '&', lt: '<', gt: '>', quot: '"', '#39': "'" };
const decode = (text) => text.replace(/&(amp|lt|gt|quot|#39);/g, (_, name) => ENTITIES[name]);
const camel = (name) => name.replace(/-([a-z])/g, (_, letter) => letter.toUpperCase());
const kebab = (name) => name.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`);

class Node {
  constructor(document, tag, attributes = {}) {
    Object.assign(this, { document, tag, attributes, children: [], parent: null, listeners: {}, tabIndex: undefined });
    const node = this;
    this.dataset = new Proxy({}, {
      get: (_, name) => (typeof name === 'string' ? node.attributes[`data-${kebab(name)}`] : undefined),
      set: (_, name, value) => { node.attributes[`data-${kebab(name)}`] = String(value); return true; },
      has: (_, name) => `data-${kebab(name)}` in node.attributes,
    });
    const classes = () => new Set((node.attributes.class ?? '').split(/\s+/).filter(Boolean));
    this.classList = {
      contains: (name) => classes().has(name),
      toggle: (name, on) => {
        const now = classes();
        if (on ?? !now.has(name)) now.add(name); else now.delete(name);
        node.attributes.class = [...now].join(' ');
      },
      add: (name) => node.classList.toggle(name, true),
    };
  }

  get className() { return this.attributes.class ?? ''; }
  set className(value) { this.attributes.class = value; }
  get textContent() { return this.children.map((child) => (typeof child === 'string' ? child : child.textContent)).join(''); }
  set textContent(value) { this.children = [String(value)]; }
  get value() {
    // A browser drops the one newline right after the tag.
    if (this.tag === 'textarea') return this.typed ?? this.textContent.replace(/^\n/, '');
    return this.typed ?? this.attributes.value ?? '';
  }
  set value(text) { this.typed = text; }
  get checked() { return this.ticked ?? 'checked' in this.attributes; }
  set checked(on) { this.ticked = on; }
  get disabled() { return 'disabled' in this.attributes; }
  get hidden() { return 'hidden' in this.attributes; }
  set hidden(on) { if (on) this.attributes.hidden = ''; else delete this.attributes.hidden; }
  getAttribute(name) { return this.attributes[name] ?? null; }
  setAttribute(name, value) { this.attributes[name] = String(value); }

  append(...nodes) {
    for (const node of nodes) {
      if (typeof node !== 'string') node.parent = this;
      this.children.push(node);
    }
  }

  replaceChildren(...nodes) { this.children = []; this.append(...nodes); }

  *all() {
    for (const child of this.children) {
      if (typeof child === 'string') continue;
      yield child;
      yield* child.all();
    }
  }

  matches(selector) {
    return selector.split(',').some((one) => {
      const parts = one.trim().split(/\s+/);
      if (!this.is(parts.pop())) return false;
      for (let node = this.parent; parts.length; node = node.parent) {
        if (!node) return false;
        if (node.is(parts.at(-1))) parts.pop();
      }
      return true;
    });
  }

  /** One compound selector: `tag.class[attribute=value]`. */
  is(compound) {
    const pieces = compound.match(/^[a-z*][a-z0-9]*|\.[\w-]+|\[[^\]]+\]/gi);
    if (!pieces || pieces.join('') !== compound) throw new Error(`this page's selectors can't read ${compound}`);
    return pieces.every((piece) => {
      if (piece.startsWith('.')) return this.classList.contains(piece.slice(1));
      if (!piece.startsWith('[')) return piece === '*' || piece === this.tag;
      const [, name, value] = /^\[([\w-]+)(?:="?([^"]*)"?)?\]$/.exec(piece);
      return name in this.attributes && (value === undefined || this.attributes[name] === value);
    });
  }

  querySelectorAll(selector) { return [...this.all()].filter((node) => node.matches(selector)); }
  querySelector(selector) { return this.querySelectorAll(selector)[0] ?? null; }
  closest(selector) { return this.matches(selector) ? this : this.parent?.closest?.(selector) ?? null; }

  /** A form's controls by name; a group of radios answers as one. */
  get elements() {
    const named = {};
    for (const node of this.querySelectorAll('input, textarea')) {
      const name = node.getAttribute('name');
      if (node.getAttribute('type') !== 'radio') { named[name] = node; continue; }
      named[name] ??= { radios: [], get value() { return this.radios.find((radio) => radio.checked)?.value ?? ''; } };
      named[name].radios.push(node);
    }
    return named;
  }

  addEventListener(type, listener) { (this.listeners[type] ??= []).push(listener); }

  fire(type, fields = {}) {
    const event = { type, target: this, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; }, ...fields };
    for (let node = this; node; node = node.parent) {
      for (const listener of node.listeners[type] ?? []) listener(event);
      if (/^mouse(enter|leave)$|^focus$/.test(type)) break; // these don't bubble
    }
    return event;
  }

  // Laid out in columns: a character is one wide, and a block fills its page.
  clientWidth = 100;
  getBoundingClientRect() { return { width: [...this.textContent].length }; }

  click() { this.clicks = (this.clicks ?? 0) + 1; return this.fire('click'); }
  focus() { this.document.activeElement = this; this.fire('focus'); }
}

function parse(document, markup) {
  const top = new Node(document, '#document');
  let here = top;
  const pattern = /<!doctype[^>]*>|<(script|style)\b[^>]*>[\s\S]*?<\/\1>|<\/([a-z0-9]+)>|<([a-z0-9]+)((?:\s+[a-zA-Z_:][\w:.-]*(?:="[^"]*")?)*)\s*(\/?)>|([^<]+)/gi;
  let end = 0;
  for (const match of markup.matchAll(pattern)) {
    if (match.index !== end) throw new Error(`markup this page can't read: ${markup.slice(end, match.index + 40)}`);
    end = match.index + match[0].length;
    const [, , close, open, attributes, empty, text] = match;
    if (text !== undefined) here.append(decode(text));
    else if (close) {
      if (here.tag !== close) throw new Error(`</${close}> closes <${here.tag}>`);
      here = here.parent;
    } else if (open) {
      const node = new Node(document, open, Object.fromEntries([...attributes.matchAll(/([\w:.-]+)(?:="([^"]*)")?/g)]
        .map(([, name, value]) => [name, decode(value ?? '')])));
      here.append(node);
      if (!empty && !VOID.has(open)) here = node;
    }
  }
  if (here !== top || end !== markup.length) throw new Error(`<${here.tag}> is never closed`);
  return top;
}

/** Open `markup` in a browser whose storage holds `saved`, and run its scripts. */
export function open(markup, { saved = {}, storage = true } = {}) {
  const document = { activeElement: null };
  const top = parse(document, markup);
  const store = { ...saved };
  const window = new Node(document, '#window');
  top.parent = window;
  Object.assign(document, {
    documentElement: top.querySelector('html'),
    querySelector: (selector) => top.querySelector(selector),
    querySelectorAll: (selector) => top.querySelectorAll(selector),
    createElement: (tag) => new Node(document, tag),
  });
  const blocked = () => { throw new Error('storage is blocked'); };
  const context = vm.createContext({
    document,
    addEventListener: (type, listener) => window.addEventListener(type, listener),
    localStorage: storage
      ? { getItem: (key) => store[key] ?? null, setItem: (key, value) => { store[key] = value; } }
      : { getItem: blocked, setItem: blocked },
  });
  vm.runInContext(THEME_BOOT, context);
  vm.runInContext(SITE_SCRIPT, context);
  return {
    document,
    store,
    find: (selector) => top.querySelector(selector),
    all: (selector) => top.querySelectorAll(selector),
    press: (key, target = top, fields = {}) => target.fire('keydown', { key, ...fields }),
    resize: () => window.fire('resize'),
  };
}
