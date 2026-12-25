// What a visitor has done up here. It is read out when everybody is home again,
// and sewn onto a patch. See docs/distribution/website.md *The page*.

/** How many of each there are to find. */
export const ALL = { rooms: 14, problems: 3, socks: 1 };

/** Everybody comes home as something, by how many kinds of things they did. */
const RANKS = [
  { from: 6, name: 'Commander', why: 'You get the window seat.' },
  { from: 2, name: 'Crew', why: 'They let you press the buttons.' },
  { from: 0, name: 'Passenger', why: 'You slept most of the way.' },
];

export class Mission {
  constructor() {
    this.jumps = 0;
    this.prints = 0;
    this.launches = 0;
    /** The rooms that had the light on. In the first one it is on already. */
    this.rooms = new Set(['plan']);
    this.mended = new Set();
    /** Whether he did something for them out on his rope. */
    this.worked = false;
    /** Home folders. */
    this.homes = 0;
    /** Whether anybody has looked at the far side, and whether all of it is known. */
    this.searched = false;
    this.charted = false;
    this.sock = false;
    /** Whether they have had anybody on the radio. */
    this.tuned = false;
    this.listeners = [];
  }

  listen(listener) {
    this.listeners.push(listener);
  }

  tell() {
    for (const listener of this.listeners) listener();
  }

  jump() {
    this.jumps += 1;
    this.tell();
  }

  /** One more footprint. */
  tread() {
    this.prints += 1;
    this.tell();
  }

  launch() {
    this.launches += 1;
    this.tell();
  }

  enter(room) {
    this.add(this.rooms, room);
  }

  mend(problem) {
    this.add(this.mended, problem);
  }

  ruin() {
    this.homes += 1;
    this.tell();
  }

  work() {
    this.once('worked');
  }

  /** Somebody looked for something on the far side, and maybe that was `all` of it. */
  search(all) {
    this.once('searched');
    if (all) this.once('charted');
  }

  findSock() {
    this.once('sock');
  }

  tune() {
    this.once('tuned');
  }

  add(set, one) {
    if (set.has(one)) return;
    set.add(one);
    this.tell();
  }

  once(what) {
    if (this[what]) return;
    this[what] = true;
    this.tell();
  }

  /** How many kinds of things they have done. */
  get done() {
    const { jumps, prints, launches, rooms, mended, homes, worked, searched, tuned } = this;
    return [jumps || prints, launches, rooms.size > 2, mended.size, homes || worked, searched, tuned].filter(Boolean).length;
  }

  get rank() {
    return RANKS.find(({ from }) => this.done >= from);
  }
}
