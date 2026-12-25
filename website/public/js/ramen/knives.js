// Many hands: one cook who goes from board to board, or five helpers at once who
// bring him a note each. See docs/distribution/website.md *The page*.
import { Layers } from '../layers.js';
import { CREST, DOZE } from '../mascots.js';
import { dial, kept, lay, say } from '../page.js';
import { FONT } from '../paints.js';
import { clamp, ease, lerp } from '../pixels.js';
import { block, cleaver, heap, note, plan, spike } from './board.js';
import { cook, guest } from './folk.js';
import { GREENS, piece, slice } from './greens.js';

/** How many places there are to find. */
export const ALL = GREENS.reduce((sum, { hits }) => sum + hits.length, 0);

/** With one knife: when he sets out for the first board, how long each takes him, how long he walks, and how long he chops. */
const [SETS_OUT, EACH, WALKS, CHOPS] = [500, 1650, 200, 1300];
/** When each board is begun, and how long it is chopped, in ms: one after the other, or all at once. */
const COURSES = {
  one: GREENS.map((_, i) => [SETS_OUT + WALKS + i * EACH, CHOPS]),
  five: [[0, 1900], [150, 1700], [60, 2150], [220, 2000], [110, 1500]],
};
/** When everybody is done, and how long they are glad about it. */
const DONE = { one: 9000, five: 3000 };
const GLAD = 1000;
/** With five: how long after the last cut a note leaves, how long it takes, and which place it gets on the spike. */
const [LEAVES, FLIES] = [120, 560];
const PLACES = [2, 1, 3, 4, 0];
const HELPERS = ['bloom', 'twin', 'sprout', 'gem', 'skiter'];
const BEAT = 90;

const SAID = {
  one: 'Seven places. And everything he read to find them is still on his head.',
  five: 'Seven places, from five boards at once. All he had to read was five notes.',
};

/** How much of a board has been cut after `age` ms, from 0 to 1. */
export function chopped(hands, i, age) {
  const [from, takes] = COURSES[hands][i];
  return clamp((age - from) / takes, 0, 1);
}

/** How many of the places have been found by then. */
export const found = (hands, age) => GREENS.reduce((sum, { hits }, i) => (
  sum + hits.filter((_, k) => chopped(hands, i, age) >= (k + 1) / (hits.length + 0.4)).length
), 0);

export class Knives {
  constructor(page, section) {
    this.page = page;
    this.note = section.querySelector('[data-note]');
    this.layers = new Layers(page, section.querySelector('.chops .scene'));
    this.back = kept();
    /** The pictures of the vegetables, by how big they are. */
    this.slices = new Map();
    this.cleaver = cleaver();
    this.hands = 'five';
    this.startedAt = -Infinity;
    this.press = dial(section, 'hands', (hands) => this.chop(hands));
    this.tell();
    page.stage.play(this.layers.box, 18, (t, still) => this.draw(t, still));
  }

  chop(hands) {
    this.hands = hands;
    this.startedAt = this.page.stage.calm ? -Infinity : performance.now();
    this.tell();
  }

  /** Counts what the knives have turned up so far. */
  tell() {
    const { page, hands } = this;
    const age = performance.now() - this.startedAt;
    this.press(hands);
    if (age < DONE[hands]) {
      say(this.note, `${found(hands, age)} of ${ALL} places so far…`);
      page.later('chop', BEAT, () => this.tell());
    } else {
      say(this.note, SAID[hands]);
    }
    page.stage.changed();
  }

  draw(t, still) {
    const { layers, hands, page } = this;
    const box = layers.box;
    const at = plan(box.clientWidth, box.clientHeight, page.dot);
    const { sheets: [P], s, W, H } = layers.begin(at.s);
    const now = { t, still, age: still ? Infinity : performance.now() - this.startedAt };
    P.copy(this.back([W, H, s], () => block(at)));
    if (hands === 'one') this.alone(P, at, now);
    else this.together(P, at, now);
    layers.show();
    // While nothing is cut they lie still
    const busy = now.age < DONE[hands];
    layers.keep(0, [s, hands, busy && t], (g) => this.write(g, at, now));
  }

  /** Him, wherever he is by now, with all that he has read so far on his head. */
  alone(P, { tall, boards }, { t, still, age }) {
    const i = clamp(Math.floor((age - SETS_OUT) / EACH), 0, 4);
    const [from, to] = [boards[Math.max(0, i - 1)].helper, boards[i].helper];
    const k = ease(clamp((age - SETS_OUT - i * EACH) / WALKS, 0, 1));
    const u = tall ? 2 : 3;
    const x = lerp(from.x, to.x, k) - (tall ? 0 : 8);
    const y = lerp(from.y, to.y, k) - (tall ? 2 : 13);
    const read = GREENS.reduce((sum, _, n) => sum + chopped('one', n, age), 0);
    const [walks, done] = [k < 1 && age > SETS_OUT, age > DONE.one];
    const chops = !walks && !done && read > i && read < i + 1;
    let hop = 0;
    if (walks) hop = Math.round(Math.abs(Math.sin(k * 9)) * 3);
    else if (chops) hop = Math.floor(t / 105) % 2;
    cook(P, x, y - hop, u, done ? CREST.squashed : chops ? CREST.right : CREST.rest);
    // The band stays on, and the pile stands on his ears, which have gone down by the end
    heap(P, x + 9 * u, y - hop + (done ? 2 : 0.5) * u, u, read, still ? 0 : Math.sin(t / 240));
  }

  /** The five of them at their boards, and him at the end of the counter with the notes. */
  together(P, { tall, boards }, { t, still, age }) {
    const done = age > DONE.five;
    const glad = done && age < DONE.five + GLAD;
    HELPERS.forEach((who, i) => {
      const { x, y } = boards[i].helper;
      const blinks = !still && Math.floor(t / 260 + i * 5) % 19 === 0;
      let hop = 0;
      if (chopped('five', i, age) < 1) hop = -(Math.floor(t / 105 + i) % 2);
      else if (glad) hop = Math.round(Math.abs(Math.sin(age / 160 + i)) * 4);
      guest(P, who, x, y - hop - (tall ? 2 : 4) + (who === 'gem' ? 1 : 0), 2, blinks || (glad && who !== 'skiter') ? DOZE[who] : undefined);
    });
    const beat = still ? 0 : Math.floor(t / 2600) % 3;
    let art = CREST.right;
    if (glad) art = CREST.arms;
    else if (done) art = [CREST.rest, CREST.asleep, CREST.right][beat];
    cook(P, tall ? 4 : 2, tall ? 6 : 13, tall ? 2 : 3, art);

    const [x, y] = tall ? [58, 9] : [30, 46];
    spike(P, x, y);
    boards.forEach(({ helper }, i) => {
      const [from, takes] = COURSES.five[i];
      const q = clamp((age - from - takes - LEAVES) / FLIES, 0, 1);
      if (!q) return;
      const k = ease(q);
      const tilt = ((i * 37) % 5) - 2;
      note(P, lerp(helper.x + 12, x - 8, k) + tilt, lerp(helper.y, y + 16 - PLACES[i] * 4, k) - Math.sin(k * Math.PI) * 16, GREENS[i].skin[1]);
    });
  }

  picture(i, w, h, s) {
    const key = [i, w, h, s, this.page.stage.lettered].join();
    if (!this.slices.has(key)) this.slices.set(key, slice(i, w, h, s));
    return this.slices.get(key);
  }

  /** The vegetables, the cleavers and the folders' names are on a finer canvas, since they are there to be read. */
  write(g, at, { t, age }) {
    const { hands } = this;
    const { s, tall, boards, long, high } = at;
    const [w, h] = [long * s, high * s];
    const here = clamp(Math.floor((age - SETS_OUT) / EACH), 0, 4);
    boards.forEach(({ helper, green }, i) => {
      const { whole, open, cuts } = this.picture(i, w, h, s);
      const [x, y] = [green.x * s, green.y * s];
      const cut = chopped(hands, i, age);
      const [pieces, busy] = [cuts.length - 1, cut > 0 && cut < 1];
      const through = Math.min(pieces, Math.floor(cut * pieces + (busy ? 0.5 : 0)));
      // What has been cut comes apart by a dot
      let off = 0;
      for (let n = 0; n < pieces; n += 1) {
        const between = [cuts[n], cuts[n + 1]];
        piece(g, n < through ? open : whole, between, h, x + between[0] + off, y);
        if (n < through && n < pieces - 1) off += s;
      }
      if (hands === 'one' && i !== here) return;
      let knife = hands === 'one' ? { x: x + w - 10 * s, y: y - 9 * s } : { x: (helper.x + (tall ? 32 : 40)) * s, y: (tall ? helper.y + 9 : 34) * s };
      if (busy) knife = { x: x + cuts[Math.min(pieces, through + 1)] + Math.min(through, pieces - 1) * s - 4.5 * s, y: y + (4 - Math.abs(Math.sin(t / 66 + i)) * 10) * s };
      lay(g, this.cleaver, s, Math.round(knife.x / s) * s, Math.round(knife.y / s) * s);
    });
    this.names(g, at, age);
  }

  names(g, { s, tall, boards, long, W }, age) {
    // Beside the vegetables, if there is that much room, or else under them
    const beside = tall && W - long > 120;
    const size = beside ? 20 : tall || s < 4 ? 15 : 17;
    g.font = `700 ${size}px ${FONT.code}`;
    g.textBaseline = 'middle';
    g.textAlign = 'left';
    boards.forEach(({ green, label }, i) => {
      const { folder, hits } = GREENS[i];
      const x = beside ? (green.x + long + 8) * s : green.x * s + 2;
      const y = beside ? (green.y + 10) * s : label * s + (tall ? 8 : s < 4 ? 9 : 12);
      g.fillStyle = tall ? '#3a1420' : '#ffe3c0';
      g.fillText(folder, x, y);
      if (chopped(this.hands, i, age) < 1) return;
      if (tall) g.fillStyle = hits.length ? '#b01c34' : '#6d5026';
      else g.fillStyle = hits.length ? '#ffd23f' : '#e0b08c';
      g.fillText(hits.length ? `${hits.length} found` : 'nothing', x + ((folder.length + 1) * size) / 2, y);
    });
  }
}
