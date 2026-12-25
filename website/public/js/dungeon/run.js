// What a visitor has done down here, which the line at the foot of the window
// and the sheet at the end both tell. See docs/distribution/website.md *The page*.

/** How many of each there are to find. */
export const BUGS = 4;
export const CHESTS = 14;

/** What is said on coming to each floor, from the entrance to the outside. */
export const FLOORS = [
  'There is a bug here with 14,000 lines. It has not seen you yet.',
  'Floor 1. Four doors and a lever. Somebody has pulled it a lot.',
  'Floor 2. It smells of gold, and slightly of cat.',
  'Floor 3. Something down here is counting. It keeps getting it wrong.',
  'Floor 4. A row of keys. He would like to know which ones are yours.',
  'Floor 5. You hear every import in the building.',
  'Floor 6. A cellar full of lamp oil. Please mind the torch.',
  'You smell fresh air, and a build that passed.',
];
export const OUTSIDE = FLOORS.length - 1;
const QUIET = 'The entrance. It is very quiet without the bug.';

/** What somebody is called from so many points up. */
export const RANKS = [
  [24, 'Keeper of the main branch'],
  [13, 'Senior adventurer'],
  [6, 'Adventurer'],
  [2, 'Visitor with a torch'],
  [-Infinity, 'Took the stairs'],
];

export function rankFor({ bugs, chests, mapped, ruined }) {
  const map = mapped > 90 ? 3 : mapped > 30 ? 1 : 0;
  const points = bugs * 3 + (chests - 1) + map - ruined;
  return RANKS.find(([least]) => points >= least)[1];
}

export function clock(ms) {
  const seconds = Math.floor(ms / 1000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}

export class Run {
  constructor(message = FLOORS[0]) {
    this.message = message;
    this.floor = 0;
    /** How long they were below ground when they last came out, in ms. */
    this.spent = 0;
    this.beaten = new Set();
    // The first chest is open when they come in
    this.opened = new Set(['map']);
    /** How much of the map they have seen, in whole percent. */
    this.mapped = 0;
    /** How many home folders have been lost. */
    this.ruined = 0;
    this.listeners = [];
  }

  get bugs() { return this.beaten.size; }
  get chests() { return this.opened.size; }
  get everything() { return this.bugs === BUGS && this.chests === CHESTS; }

  /** Calls `hear` whenever something here has changed. */
  listen(hear) {
    this.listeners.push(hear);
  }

  changed() {
    for (const hear of this.listeners) hear();
  }

  say(message) {
    if (message === this.message) return;
    this.message = message;
    this.changed();
  }

  /** They have come to `floor`, `ms` after they went in. */
  reach(floor, ms) {
    if (floor === this.floor) return;
    // On the way back up, what was said last stays, unless it was about a floor
    if (floor > this.floor || FLOORS.includes(this.message)) {
      this.message = floor === 0 && this.beaten.has('semicolon') ? QUIET : FLOORS[floor];
    }
    if (floor === OUTSIDE) this.spent = ms;
    this.floor = floor;
    this.changed();
  }

  beat(bug) {
    if (this.beaten.has(bug)) return;
    this.beaten.add(bug);
    this.changed();
  }

  /** Puts a bug back where it was. */
  revive(bug) {
    if (this.beaten.delete(bug)) this.changed();
  }

  unlock(chest) {
    if (this.opened.has(chest)) return;
    this.opened.add(chest);
    this.changed();
  }

  lock(chest) {
    if (this.opened.delete(chest)) this.changed();
  }

  explore(percent) {
    if (percent === this.mapped) return;
    this.mapped = percent;
    this.changed();
  }

  ruin() {
    this.ruined += 1;
    this.changed();
  }
}
