// The bar at the foot of the window: what was said last, how far they are, and
// which floor this is. The sheet outside adds it all up. See
// docs/distribution/website.md *The page*.
import { say } from '../page.js';
import { BUGS, CHESTS, OUTSIDE, clock, rankFor } from './run.js';

/** How long after a scroll the floor is looked up, in ms. It is measured, so not at every step. */
const LOOK = 160;

const name = (floor) => ({ 0: 'Entrance', [OUTSIDE]: 'Outside' })[floor] ?? `Floor ${floor}`;

/** What the sheet says about a `run`. */
export function score(run) {
  return {
    bugs: `${run.bugs} of ${BUGS}`,
    chests: `${run.chests} of ${CHESTS}`,
    map: `${run.mapped}%`,
    homes: String(run.ruined),
    clock: clock(run.spent),
    rank: `${rankFor(run)}.`,
    again: run.everything ? 'Go round again' : 'Go back down for the rest',
  };
}

export class Log {
  constructor(page, run) {
    this.page = page;
    this.run = run;
    const { root } = page;
    this.says = root.querySelector('.says');
    this.where = root.querySelector('.where');
    this.tallies = root.querySelectorAll('[data-tally]');
    this.cells = root.querySelectorAll('[data-run]');
    this.passages = [...root.querySelectorAll('.slab')];
    this.began = performance.now();
    run.listen(() => this.write());
    addEventListener('scroll', () => this.soon(), { passive: true });
    addEventListener('resize', () => this.soon());
    this.look();
  }

  soon() {
    if (this.looking) return;
    this.looking = true;
    this.page.later('floor', LOOK, () => this.look());
  }

  look() {
    this.looking = false;
    this.run.reach(this.floor(), performance.now() - this.began);
  }

  /** The passages that somebody reading here has come through. */
  floor() {
    const { page, passages } = this;
    const { reading } = page;
    return passages.filter((passage) => reading > page.topOf(passage) + passage.offsetHeight / 2).length;
  }

  write() {
    const { run } = this;
    say(this.says, run.message);
    say(this.where, name(run.floor));
    for (const tally of this.tallies) say(tally, String(run[tally.dataset.tally]));
    const now = score(run);
    for (const cell of this.cells) say(cell, now[cell.dataset.run]);
  }
}
