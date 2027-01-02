// Markup for the website's pages (docs/distribution/telemetry.md *The
// website*). Some of it prints words that strangers typed, on a screen that
// can publish to everyone, so a value is escaped unless it was built here:
// forgetting to think about it is the safe way round.

const ESCAPES = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };

/** HTML-escape a value, for text and for quoted attributes alike. */
export function escapeHtml(value) {
  return String(value).replace(/[&<>"']/g, (character) => ESCAPES[character]);
}

/** Markup that `html` built, or `raw` vouched for. Nothing else is. */
class Markup {
  #text;

  constructor(text) {
    this.#text = text;
  }

  toString() {
    return this.#text;
  }

  static textOf(value) {
    if (value === null || value === undefined || typeof value === 'boolean') return '';
    if (Array.isArray(value)) return value.map(Markup.textOf).join('');
    // A private field can't be forged by an object that only looks like one.
    if (typeof value === 'object' && #text in value) return value.#text;
    return escapeHtml(value);
  }
}

/** A template whose values are escaped; lists join, `null` and `false` vanish. */
export function html(strings, ...values) {
  return new Markup(strings.reduce((text, part, index) => text + Markup.textOf(values[index - 1]) + part));
}

/** Trusted markup: this project's own constants, never a value. */
export function raw(text) {
  return new Markup(text);
}
