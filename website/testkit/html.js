// Reads a page of ours into elements: enough of HTML for the files in public/,
// which close what they open. See docs/distribution/website.md *Working on it*.

const VOID = new Set(['br', 'hr', 'img', 'input', 'link', 'meta', 'wbr']);
const ENTITY = { '&amp;': '&', '&lt;': '<', '&gt;': '>', '&quot;': '"', '&#39;': "'", '&nbsp;': ' ' };
const decode = (text) => text.replace(/&(amp|lt|gt|quot|#39|nbsp);/g, (entity) => ENTITY[entity]);

/** What a search finds. It can be walked through and counted, but as in a browser it is no array. */
class Found {
  constructor(elements) { Object.assign(this, elements, { length: elements.length }); }
  [Symbol.iterator]() { return Array.prototype.values.call(this); }
  forEach(call) { Array.prototype.forEach.call(this, call); }
}

export class Element {
  constructor(tag, attributes = {}) {
    this.tag = tag;
    this.attributes = attributes;
    this.parentNode = null;
    this.nodes = [];
    this.style = {};
    this.listeners = {};
    const element = this;
    this.dataset = new Proxy({}, {
      get: (_, key) => element.attributes[dataName(key)],
      set: (_, key, value) => { element.attributes[dataName(key)] = String(value); return true; },
    });
    this.classList = {
      contains: (name) => this.classes().includes(name),
      add: (name) => { if (!this.classes().includes(name)) this.attributes.class = [...this.classes(), name].join(' '); },
      remove: (name) => { this.attributes.class = this.classes().filter((c) => c !== name).join(' '); },
    };
  }

  classes() { return (this.attributes.class || '').split(/\s+/).filter(Boolean); }
  get className() { return this.attributes.class || ''; }
  set className(names) { this.attributes.class = names; }
  get id() { return this.attributes.id || ''; }
  get tagName() { return this.tag.toUpperCase(); }
  get children() { return this.nodes.filter((node) => node instanceof Element); }
  get hidden() { return 'hidden' in this.attributes; }
  set hidden(on) { if (on) this.attributes.hidden = ''; else delete this.attributes.hidden; }
  getAttribute(name) { return this.attributes[name] ?? null; }
  setAttribute(name, value) { this.attributes[name] = String(value); }
  get textContent() { return this.nodes.map((node) => (typeof node === 'string' ? node : node.textContent)).join(''); }
  set textContent(text) { this.nodes = [String(text)]; }

  /** Every element under this one, in the order they are written. */
  all() { return this.children.flatMap((child) => [child, ...child.all()]); }
  querySelectorAll(selector) { return new Found(this.all().filter((element) => element.matches(selector))); }
  querySelector(selector) { return this.querySelectorAll(selector)[0] || null; }
  closest(selector) { return this.matches(selector) ? this : this.parentNode?.closest(selector) ?? null; }

  matches(selector) {
    return selector.split(',').some((path) => {
      const steps = path.trim().split(/\s+/);
      if (!this.is(steps.pop())) return false;
      let from = this.parentNode;
      while (steps.length) {
        while (from && !from.is(steps.at(-1))) from = from.parentNode;
        if (!from) return false;
        steps.pop();
        from = from.parentNode;
      }
      return true;
    });
  }

  /** One step of a selector: a tag, an id, classes and attributes, in any mix. */
  is(step) {
    const parts = step.match(/^[a-z][a-z0-9]*|#[\w-]+|\.[\w-]+|\[[^\]]+\]/g) || [];
    if (parts.join('') !== step) throw new Error(`the stand-in can't read the selector "${step}"`);
    return parts.every((part) => {
      if (part[0] === '#') return this.id === part.slice(1);
      if (part[0] === '.') return this.classes().includes(part.slice(1));
      if (part[0] !== '[') return this.tag === part;
      const [, name, , value] = part.match(/^\[([\w-]+)(="?([^"\]]*)"?)?\]$/);
      return name in this.attributes && (value === undefined || this.attributes[name] === value);
    });
  }

  addEventListener(type, listener) { (this.listeners[type] ||= []).push(listener); }
  dispatch(type, event = {}) {
    for (const listener of this.listeners[type] || []) listener({ type, target: this, currentTarget: this, ...event });
  }
}

const dataName = (key) => `data-${key.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`)}`;

/** The page as a tree under one root, whose children are the doctype's `html`. */
export function parse(html, make = (tag, attributes) => new Element(tag, attributes)) {
  const root = make('#document', {});
  const open = [root];
  const token = /<!--[\s\S]*?-->|<!doctype[^>]*>|<(\/?)([a-z][a-z0-9]*)((?:\s+[a-z][a-z0-9:-]*(?:="[^"]*")?)*)\s*>|[^<]+|</gi;
  for (const [text, closing, name, rest] of html.matchAll(token)) {
    const inside = open.at(-1);
    if (text === '<') throw new Error(`a stray < in <${inside.tag}>`);
    if (!name) {
      if (text[0] !== '<') inside.nodes.push(decode(text));
      continue;
    }
    const tag = name.toLowerCase();
    if (closing) {
      if (inside.tag !== tag) throw new Error(`</${tag}> closes <${inside.tag}>`);
      open.pop();
      continue;
    }
    const attributes = {};
    for (const [, key, , value] of rest.matchAll(/([a-z][a-z0-9:-]*)(="([^"]*)")?/gi)) {
      if (key in attributes) throw new Error(`${key} is given twice on <${tag}>`);
      attributes[key] = decode(value ?? '');
    }
    const element = make(tag, attributes);
    element.parentNode = inside;
    inside.nodes.push(element);
    if (!VOID.has(tag)) open.push(element);
  }
  if (open.length > 1) throw new Error(`<${open.at(-1).tag}> is never closed`);
  return root;
}
