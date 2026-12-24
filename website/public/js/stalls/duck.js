// The rubber duck Crest comes down the slide in, typed out level and leaned as
// it is painted. See docs/distribution/website.md *The page*.
import { INK, TINT } from '../paints.js';

const DUCK = [
  '............................KKKKKK........',
  '..........................KKYYYYYYKK......',
  '.........................KYYWWYYYYYYK.....',
  '.........................KYWYYYYYYYYYK....',
  '.........................KYYYYYYYWKYYK....',
  'KK.......................KYYYYYYYKKYYKKK..',
  'KYK......................KYYYYYYYKKYYRRRK.',
  'KYYK.....................KyYYYYYYYYYYRRRRK',
  'KYYYK....................KyYYYYYPPYYYrrrK.',
  'KYYYYK....................KyYYYYYYYYYKKK..',
  '.KYYYYKK..................KyYYYYYYYYK.....',
  '.KYYYYYYK.................KyYYYYYYYYK.....',
  '.KyYYYYYYKK................KyYYYYYYYK.....',
  '..KYYYYYYYYKKK.............KYYYYYYYYYK....',
  '..KYWYYYYYYYYYKKK.......KKKYYYYYYYYYYK....',
  '..KYWYYYYYYYYYYYYKKKKKKKYYYYYYYYYYYYYK....',
  '..KyYYKYYYYYYYYYYKYYYYYYYYYYYYYYYYYYYK....',
  '..KYYYKyYYYYYYYYYKYYYYYYYYYYYYYYYYYYyK....',
  '...KYYYKyyYYYYYyKYYYYYYYYYYYYYYYYYYyK.....',
  '...KyYYYKKKKKKKKYYYYYYYYYYYYYYYYYYyyK.....',
  '....KyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyK......',
  '.....KooooyyyyyyyyyyyyyyyyyyyyoooKK.......',
  '.....KKKKKKKKKKKKKKKKKKKKKKKKKKKK.........',
];

/** The dark he sits in, from the row of its beak down: on the stripes alone his blue would be lost. */
const HOLLOW = [
  '........................KKK.',
  '........................KKK.',
  '.........K..............KKK.',
  '........KKKKKKKKKKKKKKKKKKKK',
  '........KKKKKKKKKKKKKKKKKKKK',
  '........KKKKKKKKKKKKKKKKKKKK',
  '............KKKKKKKKKKKKKKKK',
  '............KKKKKKKKKKKKKKKK',
];
const BEAK = DUCK.findIndex((row) => row.endsWith('K'));

/** From the tip of its tail to the middle of him, and from the top of its head to the top of his, in dots. */
const SEAT = [17, 3];
/** It leans with the slide, by a dot in every six: no step goes through its eye or its beak, and only one through the wing. */
const STEP = 6;

/** Paints him in the duck: his middle at `x`, its keel on row `y`. Turned to the `left`, it is on its way back up. */
export function duck(P, face, x, y, left) {
  const top = y - DUCK.length + 1;
  const paint = (rows, from) => rows.forEach((row, j) => [...row].forEach((letter, i) => {
    const lean = Math.floor(i / STEP) - 2;
    if (INK[letter]) P.dot(left ? x + SEAT[0] - 1 - i : x - SEAT[0] + i, from + j + (left ? -lean : lean), INK[letter]);
  }));
  paint(HOLLOW, top + BEAK);
  P.mascot(face, x - 9, top + SEAT[1], 1, TINT.crest, INK.K);
  paint(DUCK, top);
}
