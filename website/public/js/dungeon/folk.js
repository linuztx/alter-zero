// Who is down here: Crest with his torch, his friends, and three good fighters in
// a great deal of armour. See docs/distribution/website.md *How it is drawn*.
import { BLINK, CAST, CREST } from '../mascots.js';
import { INK, SEAM, TINT, ramp } from '../paints.js';
import { Pix } from '../pixels.js';
import { flames } from './fire.js';

/** What somebody stands on: a pool of shadow. */
export function under(P, x, y, half) {
  for (let j = -1; j <= 1; j += 1) {
    const w = half - Math.abs(j) * 3;
    P.rect(x - w, y + j, w * 2, 1, INK.k);
  }
}

/** Where the light of Crest's torch comes from, when the middle of his feet is at `x`, `y` and he faces right (1) or left (-1). */
export const flameOf = (x, y, face = 1) => ({ x: Math.round(x) + (face > 0 ? 22 : -23), y: Math.round(y) - 35 });

/**
 * Crest, with the middle of his feet at `x`, `y`, and a torch in the hand he
 * faces. `up` lifts him off the ground, `bare` leaves his hands empty, and
 * `flame` is the shades his torch burns in. Returns where its light comes from.
 */
export function guide(P, x, y, t, { face = 1, art, up = 0, bare = false, shadow = true, flame } = {}) {
  const left = Math.round(x) - 18;
  const top = Math.round(y) - 22 - up;
  const from = flameOf(x, y - up, face);
  if (shadow) under(P, left + 18, Math.round(y), 20);
  P.mascot(art ?? (face > 0 ? CREST.right : CREST.left), left, top, 2, TINT.crest, SEAM);
  if (!bare) {
    const torch = from.x;
    const tip = from.y + 9;
    P.rect(torch - 2, tip, 5, 19, INK.K);
    P.rect(torch - 1, tip, 3, 18, INK.b);
    P.rect(torch - 1, tip, 1, 18, INK.B);
    P.rect(torch - 3, tip - 2, 7, 5, INK.K);
    P.rect(torch - 2, tip - 1, 5, 3, INK.l);
    flames(P, torch, tip - 3, 6, 21, t, 1, flame);
    P.rect(torch - 2, tip + 9, 5, 4, SEAM);
    P.rect(torch - 1, tip + 9, 3, 3, TINT.crest(face > 0 ? 1 : 0));
  }
  return from;
}

/** What they put on for this: Bloom is the wizard, and Gem brought a helmet. Each with its place on the head. */
export const HATS = {
  bloom: {
    art: ['......KKK', '.....KAaK', '....KAaK.', '....KAaK.', '...KAaaK.', '..KAAaaK.', '..KAAAaaK', '..KyyyyyK', '.KKKKKKKKK.', 'KAAAAAAAAaK', '.KKKKKKKKK.'],
    x: 3, y: -9,
  },
  gem: {
    art: ['....KKK', '...KsSsK', '..KsSsssK', '..KsssssdK', '..KssssddK', '.KKKKKKKKKK', 'KdddDDDDDDDK', '.KKKKKKKKKK'],
    x: 3, y: -6,
  },
};

/** One of his friends: `x` is their left side and `y` their feet. `i` sets them apart, so that they don't all blink at once. */
export function friend(P, who, x, y, t, i, { still = false, joy = false } = {}) {
  let up = 0;
  if (joy) up = Math.floor(Math.abs(Math.sin(t / 130 + i)) * 5);
  else if (!still) up = Math.sin(t / 260 + i * 1.7) > 0.5 ? 1 : 0;
  const top = y - 12 - up;
  under(P, x + 9, y, 9);
  P.mascot(!still && Math.floor(t / 300 + i * 5) % 14 === 0 ? BLINK[who] : CAST[who], x, top, 1, TINT[who], SEAM);
  const hat = HATS[who];
  if (hat) P.art(hat.art, INK, x + hat.x, top + hat.y);
}

/** The colour, the light and the shade of each plume. */
const PLUMES = [null, 'uUc', 'oOp', 'gGh'].map((letters) => letters && ramp(letters));
const KNIGHT = [
  '.........1111...........', '.......1122221..........', '......112222331.........', '......12233331KK........', '.......KKKKKK31KK.......', '......KSSsssdKK31K......',
  '.....KSSssssssdK.KK.....', '.....KSsssssssddK.......', '....KSssssssssddDK......', '....KsKKKKKKKKKKDK......', '....KsKEEKKKKEEKDK......', '....KsKKKKKKKKKKDK......',
  '....KSssKdKdKdsdDK......', '....KSssssssssddDK......', '.....KSssssssddDK.......', '..KKKKKssssdddDKKKKK....', '.KSSssKSKKKKKKDKSSsdK...', '.KSsssKSSssssdDKSssdK...',
  '.KsssdKSsssssdDKsssdK...', '..KKKKSSssssssdDKKKK....', '.KSsdKSssssssddDKSsdK...', '.KSsdKSssssssddDKSsdK...', '.KssdKSsssssdddDKssdK...', '.KKKKKKKKKKKKKKKKKKKK...',
  '.KnnNKZyyyKyyyyZKnnNK...', '..KKKKKKKKKKKKKKKKKK....', '.....KSssdDKSssdDK......', '.....KSssdDKSssdDK......', '.....KSssdDKSssdDK......', '.....KKKKKKKKKKKKK......',
  '.....KssddDKssddDK......', '....KSsssdDKSsssdDK.....', '....KKKKKKKKKKKKKKK.....',
];
/** Rows of the suit that are legs: they stay on the ground when the rest of it moves. */
const LEGS = 26;

/** A knight with the middle of its feet at `x`, `y`. `who` is 1 to 3: the suit is the same, and only the plume differs. */
export function knight(P, x, y, who, { shut = false, up = 0, flipped = false, shadow = true } = {}) {
  const [own, light, shade] = PLUMES[who];
  const inks = { ...INK, 1: INK.K, 2: own, 3: shade, E: shut ? INK.X : INK.Y };
  if (shadow) under(P, x, y, 12);
  P.art(KNIGHT.slice(0, LEGS), inks, x - 11, y - 32 - up, flipped);
  P.art(KNIGHT.slice(LEGS), inks, x - 11, y - 7, flipped);
  P.art(KNIGHT.slice(0, 2), { 1: INK.K, 2: light }, x - 11, y - 32 - up, flipped);
}

/** A knight's eyes by themselves, which can be seen in the dark. The same `x` and `y` as for the knight. */
export function stare(P, x, y) {
  P.art(KNIGHT.slice(0, LEGS), { E: INK.Y }, x - 11, y - 32);
}

/** A Z that somebody asleep lets go of, `u` dots thick. */
export function zed(P, x, y, u, c) {
  P.rect(x, y, 4 * u, u, c);
  P.line(x + 4 * u - 1, y + 1, x, y + 4 * u - 2, c);
  P.rect(x, y + 4 * u - 1, 4 * u, u, c);
}

/** Crest by himself, as he stands beside his name at the top of the page. */
export function portrait() {
  const P = new Pix(20, 14);
  P.mascot(CREST.right, 1, 1, 1, TINT.crest, SEAM);
  return P;
}
