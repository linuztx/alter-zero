// Closing time: the bill, the stall in the morning, and whoever had the other end
// of the noodle. See docs/distribution/website.md *The page*.
import { Layers, painting } from '../layers.js';
import { CREST, DOZE } from '../mascots.js';
import { kept, say } from '../page.js';
import { INK, SEAM, TINT } from '../paints.js';
import { clock, lineFor } from './bill.js';
import { BLUE, dish } from './bowls.js';
import { cat, curled, guest } from './folk.js';
import { caps } from './letters.js';
import { morning, receipt, shut } from './morning.js';
import { crawl, lane, metres, strand } from './noodle.js';
import { icePop, saucer, stranger } from './strangers.js';

/** From this width on the scene is beside the words, not under them. The style sheet has the same. */
const WIDE = 1311;
const PHONE = 760;

/** How far above the foot of the picture the noodle in the margin ends and the one in the picture begins, in pixels. The style sheet has the same. */
export function tail(page) {
  if (page.width >= WIDE) return 244;
  return page.width >= PHONE ? 320 : 240;
}

/** Where the stall is, in dots, on a page `W` dots wide. */
function middle(W, width) {
  if (width >= WIDE) return Math.round(W / 2 + 22);
  return Math.round(width >= PHONE ? W * 0.56 : W / 2 + 14);
}

/** How far a guest sits from the noodle, so that it can hang. */
const slack = (W, width) => (width >= WIDE ? 15 : W > 200 ? 14 : 5);

/**
 * Where everybody is on a page `W` dots wide, with the noodle in the margin at `column`: the stall from
 * `left` to `right` with Crest in front, the guest, `u` dots to a dot of theirs, and whoever else there is room for.
 */
export function plan(W, { width, column, eaten }) {
  const mid = middle(W, width);
  const [left, right] = [mid - 33, mid + 33];
  const crest = mid - 28;
  const waits = column + slack(W, width);
  // With all of it inside they are half as big again. On the smallest phones that is more than fits
  const other = eaten ? { x: Math.min(Math.max(1, column - 3), crest - 49), u: 3 } : { x: waits, u: 2 };
  const beside = Math.max(eaten ? column + 52 : waits + 37, left - 23);
  return {
    mid, left, right, crest, guest: other,
    yeti: beside < left - 13 ? beside : undefined,
    coon: W - right > 74 ? right + 26 : undefined,
    broom: W - right > 16 ? right + 13 : undefined,
    wall: width >= WIDE ? left - 20 : undefined,
  };
}

/** The most empty bowls that anybody has balanced on that counter. */
const PILE = 12;
/** For how long they wobble once they have eaten all of it, and for how long Crest has his arms up about that, in ms. */
const [WOBBLES, CHEERS] = [800, 2300];
/** How often there is a hiccup, and how long one takes. */
const [HICCUPS, HIC] = [3400, 260];

/** The noodle from the margin to a mouth at `to`: it hangs down, and then along the ground. */
function hangs(from, to, chew, W) {
  const points = [from];
  const [x, y] = from;
  const belly = (3 + chew) * (W < 180 ? 0.4 : 1);
  for (let j = 1; j <= 10; j += 1) {
    const k = j / 10;
    const curve = Math.sin(k * Math.PI);
    points.push([x - curve * belly + (to[0] - 1 - x) * k ** 3, y + (to[1] - y + 5 * curve ** 2 * k) * Math.min(1, k * 1.06)]);
  }
  points.push(to);
  return points;
}

const WORDS = {
  whole: 'Slurp it up',
  going: 'Slurping…',
  eaten: 'Boil another',
  gone: 'Gone. Somewhere above, a cat and two children with no skipping rope have questions.',
};
const all = (long) => `All ${long} metres of it, from his pot on the first screen to here. Guess who had the other end.`;

/** What a bill counts by itself. What was hot has a name as well, and the clock is ours. */
const COUNTED = ['bowls', 'toppings', 'cooked', 'tickets', 'burnt'];

export class Closing {
  constructor(page, section, bill, noodle) {
    this.page = page;
    this.bill = bill;
    this.noodle = noodle;
    this.came = performance.now();
    const find = (selector) => section.querySelector(selector);
    this.section = section;
    this.last = find('.last');
    this.counts = Object.fromEntries([...COUNTED, 'hot', 'clock'].map((name) => [name, find(`[data-count="${name}"]`)]));
    this.hot = find('[data-hot]');
    this.line = find('[data-line]');
    this.note = find('[data-noodle]');
    this.button = find('[data-slurp]');
    this.button.addEventListener('click', () => noodle.slurp());
    noodle.listen(() => this.settle());
    bill.listen(() => this.settle());

    painting(page, find('.ground'), (W, H, s) => this.street(W, H, s), Math.ceil);
    painting(page, find('.bill canvas'), receipt);
    this.layers = new Layers(page, find('.last .scene'));
    this.shut = kept();
    page.stage.play(this.layers.box, 14, (t, still) => this.draw(t, still));
    this.lift = new Layers(page, find('.lift'));
    page.stage.play(this.lift.box, 14, (t, still) => this.fly(t, still));
    this.write();
  }

  /** Something on the bill has changed, or the noodle. */
  settle() {
    this.write();
    this.page.stage.changed();
  }

  write() {
    const { bill, noodle, counts } = this;
    for (const name of COUNTED) say(counts[name], String(bill[name]));
    say(counts.hot, String(bill.hot.count));
    say(this.hot, bill.hot.what);
    say(this.line, lineFor(bill));
    say(this.button, noodle.going ? WORDS.going : noodle.eaten ? WORDS.eaten : WORDS.whole);
    say(this.note, noodle.eaten ? WORDS.gone : all(metres(this.page)));
  }

  /** Behind all of it, down to the street that the picture stands on. */
  street(W, H, s) {
    const { page, last } = this;
    const foot = Math.round((page.topOf(last) + last.offsetHeight - page.topOf(this.section)) / s) - 6;
    return morning(W, H, { foot, mid: middle(W, page.width), wide: page.width >= WIDE });
  }

  /** The other two share a lift home. What is left of their supper goes with them, where there is room for it. */
  fly(t, still) {
    const { H, sheets: [P] } = this.lift.begin();
    const T = still ? 0 : t;
    saucer(P, 1 + Math.round(Math.sin(T / 1900)), 2 + Math.round(Math.sin(T / 700) * 1.4), T, { bag: H > 40, still });
    this.lift.show();
  }

  draw(t, still) {
    const { page, noodle } = this;
    const { s, W, H, sheets: [P] } = this.layers.begin();
    const foot = H - 6;
    const T = still ? 0 : t;
    const column = lane(page, false);
    const at = plan(W, { width: page.width, column, eaten: noodle.eaten });
    P.copy(this.shut([s, W, H, at.wall], () => shut(W, H, at)));
    this.write();
    say(this.counts.clock, clock(performance.now() - this.came));

    for (let i = 0; i < Math.min(PILE, this.bill.bowls); i += 1) dish(P, at.left - 6 + (i % 3 === 1 ? 1 : 0), foot - 36 - i * 3, { empty: true, paint: i % 2 ? BLUE : undefined });
    cat(P, at.mid + 6, foot - 99, { asleep: true });
    const snore = (t / 2600) % 1;
    if (!still && foot - 104 - snore * 6 > 0) caps(P, 'Z', at.mid + 24 + snore * 5, foot - 104 - snore * 6, INK.A);
    if (at.coon) curled(P, at.coon, foot, Math.floor(T / 1300) % 2);
    if (at.yeti) this.breakfast(P, at.yeti, foot, t, still);

    const pull = noodle.going && !still;
    const since = still ? Infinity : performance.now() - noodle.eatenAt;
    this.eats(P, at.crest, foot, T, { still, pull, cheers: noodle.eaten && since < CHEERS });
    this.end(P, at.guest, { W, foot, t, still, pull, since, top: H - Math.round(tail(page) / s), column });
    this.layers.show();
  }

  /** The yeti has found what shade there is, and an ice pop, which isn't going to last. */
  breakfast(P, x, foot, t, still) {
    const licks = !still && [3, 4].includes(Math.floor(t / 520) % 9);
    stranger(P, 'fur', x, foot, { look: 1, shut: licks });
    icePop(P, x + 18, foot - 17 - (licks ? 2 : 0));
    if (!still && t % 2600 < 900) P.dot(x + 22, foot - 6 + (t % 2600) / 160, INK.H);
  }

  /** Crest has a bowl of his own at last. */
  eats(P, x, foot, T, { still, pull, cheers }) {
    const sips = !still && !pull && Math.floor(T / 1700) % 3 === 1;
    let art = CREST.rest;
    if (pull) art = CREST.wide;
    else if (cheers) art = CREST.arms;
    else if (sips || Math.floor(T / 260) % 17 === 5) art = CREST.asleep;
    else if (Math.floor(T / 2900) % 3 === 2) art = CREST.left;
    P.mascot(art, x, foot - 33 - (sips && Math.floor(T / 210) % 2 ? 1 : 0), 3, TINT.crest, SEAM);
    const [bx, by] = [x + 21, foot - 6];
    if (sips) {
      for (let k = 0; k < 3; k += 1) {
        for (let j = 0; j < 6; j += 1) P.dot(bx + 4 + k * 3 + (Math.sin(j + T / 70 + k) > 0 ? 1 : 0), by - j + 1, INK.L);
      }
    }
    dish(P, bx, by);
    P.rect(bx + 1, by + 7, 12, 1, INK.K);
  }

  /** And here is the other end of it. */
  end(P, { x, u }, { W, foot, t, still, pull, since, top, column }) {
    const { eaten } = this.noodle;
    const T = still ? 0 : t;
    const hic = eaten && !still && t % HICCUPS < HIC;
    const wobble = eaten && since < WOBBLES ? Math.round(Math.abs(Math.sin(since / 130)) * 4 * (1 - since / WOBBLES)) : 0;
    const y = foot - 12 * u - wobble - (hic ? 3 : 0) + (pull && Math.floor(t / 70) % 2 ? 1 : 0);
    const closed = pull || (eaten && !hic) || Math.floor(T / 300) % 14 === 6;
    guest(P, 'skiter', x, y, u, closed ? DOZE.skiter : undefined);
    const mouth = [x + 3 * u, y + 6 * u];
    P.rect(mouth[0] - 2, mouth[1], 5, 4, INK.K);
    if (eaten) {
      if (hic) this.says(P, x + 18 * u - 10, y - 11);
      return;
    }
    const chew = pull ? Math.sin(t / 40) * 1.4 : Math.sin(T / 700) * 0.8;
    const path = hangs([column, top], [mouth[0], mouth[1] + 2], chew, W);
    strand(P, path);
    if (pull) crawl(P, path, t);
    else if (!still && Math.floor(t / 900) % 5 === 0) P.dot(mouth[0] + 3, mouth[1] - 1, INK.W);
  }

  says(P, x, y) {
    P.rect(x, y, 17, 9, INK.K);
    P.rect(x + 1, y + 1, 15, 7, INK.W);
    caps(P, 'HIC', x + 4, y + 2, INK.R);
  }
}
