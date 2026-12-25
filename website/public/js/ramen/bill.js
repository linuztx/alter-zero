// What a guest has had. It all goes on one bill, and none of it costs anything.
// See docs/distribution/website.md *The page*.

/** What each permission mode is called on the bill. */
const HEATS = {
  manual: { count: 0, what: 'Chillies' },
  edit: { count: 1, what: 'Chilli' },
  auto: { count: 2, what: 'Chillies' },
  master: { count: 1, what: 'Volcano' },
};

/** How many toppings there are, not counting what nobody should put in ramen. */
export const TOPPINGS = 12;

export class Bill {
  constructor() {
    /** Bowls brought by the bell. */
    this.bowls = 0;
    this.cooked = 0;
    this.tickets = 0;
    /** Home folders. */
    this.burnt = 0;
    this.tasted = new Set();
    this.mode = 'auto';
    this.listeners = [];
  }

  listen(listener) {
    this.listeners.push(listener);
  }

  tell() {
    for (const listener of this.listeners) listener();
  }

  serve() {
    this.bowls += 1;
    this.tell();
  }

  /** What is in their bowl now. A topping that is taken out again has still been tasted. */
  taste(toppings) {
    const before = this.toppings;
    for (const topping of toppings) this.tasted.add(topping);
    if (this.toppings !== before) this.tell();
  }

  cook() {
    this.cooked += 1;
    this.tell();
  }

  heat(mode) {
    this.mode = mode;
    this.tell();
  }

  buy() {
    this.tickets += 1;
    this.tell();
  }

  burn() {
    this.burnt += 1;
    this.tell();
  }

  get toppings() { return this.tasted.size; }
  get hot() { return HEATS[this.mode]; }
}

/** What the cook says to that. */
export function lineFor({ bowls, toppings, cooked, tickets, burnt }) {
  if (burnt) return 'About the kitchen: we will say it was the cat.';
  if (toppings === TOPPINGS) return 'All twelve toppings. The cook would like to shake your hand.';
  if (!(bowls + toppings + cooked + tickets)) return 'You have not touched anything. Was it the lighting?';
  return 'Come back any time. He is open all night.';
}

/** `ms` as minutes and seconds. */
export function clock(ms) {
  const seconds = Math.floor(ms / 1000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}
