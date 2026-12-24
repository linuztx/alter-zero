// Everybody at the camp, lined up for a picture, with a gap for whoever is
// visiting. See docs/distribution/website.md *The page*.
import { BLINK, CAST, CREST, STARTLED } from '../mascots.js';
import { INK, SEAM, TINT } from '../paints.js';
import { ease, mixInk } from '../pixels.js';
import { HAT, mule } from './props.js';

/** The line-up as a sheet of this many dots: Crest, who is the bigger of the two in front, stands with his feet 6 dots above its foot. */
export const LINE = { wide: 166, narrow: 122, high: 62 };
/** Where the visitor's middle is from its left edge. */
export const gap = (small) => (small ? 39 : 64);

/** How long everybody is pleased about a visitor, and how long the visitor takes to drop in, in ms. */
const PLEASED = 1700;
const LANDED = 420;
const VISITOR = INK.y;
/** The visitor's shape without eyes or feet, and what is written on it. */
const BOARD = BLINK.twin.slice(0, 2);
const YOU = [
  '##..##..####..##..##',
  '##..##.##..##.##..##',
  '##..##.##..##.##..##',
  '##..##.##..##.##..##',
  '.#####..####...#####',
  '....##..............',
  '#####...............',
];

/**
 * Lines them up on a sheet of `LINE` dots. `came` is how many ms ago the visitor
 * joined, if they did; until then a board stands in for them. `pose` is what a
 * picture caught: `shut` eyes (one of them, or `all`), Crest `look`ing aside, a
 * `blur` or a `cheer`. While they are `still`, nobody blinks.
 */
export function lineUp(P, { small, came, t = 0, still = false, posing = false, pose = {} }) {
  const ground = LINE.high - 15;
  const pleased = came < PLEASED;
  const hop = (i) => (pleased ? Math.round(Math.abs(Math.sin(t / 115 + i)) * 5) : 0);
  const blinks = (i) => !still && Math.floor(t / 340 + i * 5) % 13 === 0;
  const shut = (who) => pose.shut === 'all' || pose.shut === who;
  const stand = (who, x, y, i) => {
    let art = posing ? STARTLED[who] : CAST[who];
    if (shut(who) || blinks(i)) art = BLINK[who];
    P.mascot(art, x, y - hop(i), 1, TINT[who], SEAM);
  };
  /** On a phone there is no room at the sides. */
  const left = small ? -23 : 0;

  if (!small) {
    stand('skiter', 1, ground - 12, 1);
    P.art(HAT, INK, 1, ground - 17 - hop(1));
    mule(P, 133, ground + 1, undefined, { t, seed: 2, blink: shut('mule') || blinks(6), ear: !still && Math.floor(t / 260) % 17 === 0 });
    stand('twin', 133, ground - 25, 4);
  }
  stand('bloom', 23 + left, ground - 12, 2);

  const top = ground - 23;
  const x = gap(small) - 18;
  // They land in front of the board, which nobody needs after that
  if (came === undefined || came < LANDED) standIn(P, x, top - 2);
  if (came !== undefined) {
    const fall = came < LANDED ? Math.round((1 - ease(came / LANDED)) * 44) : 0;
    const art = shut('visitor') || (blinks(8) && !pleased) ? BLINK.twin : CAST.twin;
    P.mascot(art, x, top - (fall || hop(8)), 2, VISITOR, SEAM);
  }

  let art = CREST.rest;
  if (pose.look) art = CREST.right;
  if (shut('crest') || blinks(3)) art = CREST.shut;
  if (pose.cheer || pleased) art = CREST.arms;
  const him = 88 + left * 1.2;
  if (pose.blur) for (const off of [-3, 3]) P.mascot(art, him + off, top - hop(3), 2, (k) => mixInk(TINT.crest(k), INK.W, 0.45));
  P.mascot(art, him, top - hop(3), 2, TINT.crest, SEAM);

  if (small) stand('twin', 101, ground - 12, 4);
  stand('gem', 33 + left * 0.9, ground + 1, 5);
  stand('sprout', 76 + left * 1.1, ground + 2, 7);
}

/**
 * Somebody has to keep the gap: a board cut to the visitor's shape, on a stake,
 * with the word on it. It is painted like everybody else, solid and with a seam.
 */
function standIn(P, x, y) {
  P.rect(x + 16, y + 14, 4, 13, SEAM);
  P.rect(x + 17, y + 14, 2, 12, INK.b);
  P.rect(x + 18, y + 14, 1, 12, INK.n);
  // As thick as a dot: the same board again, behind it. Both seams come first, or one would lie on the other's wood
  for (const seam of [SEAM, undefined]) {
    P.mascot(BOARD, x + 1, y + 1, 2, INK.B, seam);
    P.mascot(BOARD, x, y, 2, INK.W, seam);
  }
  P.art(YOU, { '#': INK.K }, x + 8, y + 6);
}
