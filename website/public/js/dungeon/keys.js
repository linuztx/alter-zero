// The four keys of floor 4: who holds which, what the app's screen says when one
// is tried, and what they look like. See docs/distribution/website.md *The page*.
import { INK, ramp } from '../paints.js';

/** Whoever may turn a key: he may, the owl reads it first, or the visitor is asked. */
export const HE = 0;
export const OWL = 1;
export const YOU = 2;

/** Who holds `key` in a permission mode. `rule` is whether "don't ask again" was said about running the tests. */
export function holder(key, { mode, rule = false }) {
  if (key === 'read' || mode === 'master') return HE;
  if (key === 'change') return mode === 'manual' ? YOU : HE;
  if (key === 'run' && rule) return HE;
  return mode === 'auto' ? OWL : YOU;
}

const ASKS = { change: 'askChange', run: 'askRun', rm: 'askRm' };

/** The parts of the screen that show, for the key that was tried and how it went: ask, check, yes, no or gone. */
export function showing({ key, answer, owl }) {
  const asks = answer === 'ask';
  const parts = [key || 'idle', asks ? ASKS[key] : 'base'];
  if (asks || answer === 'check') parts.push('wait');
  if (answer === 'yes' || answer === 'gone') parts.push('done');
  if (answer === 'no') parts.push('no', owl === 'no' ? 'denied' : 'refused');
  return new Set(parts);
}

/** Each key's metal from light to dark, and its bow, which says what it is for: 1, 2 and 3 are the metal. */
export const KEYS = {
  read: {
    metal: 'Ggh',
    bow: [
      '....KKKKK....',
      '..KK11111KK..',
      '.K112222211K.',
      'K11KKKKKKK12K',
      'K1KWWKKKWWK2K',
      'K1KWWKWKWWK2K',
      'K12KKKKKKK23K',
      '.K222222233K.',
      '..KK33333KK..',
    ],
  },
  change: {
    metal: 'Uuc',
    bow: [
      '..KKKKKKKKK..',
      '.K111111112K.',
      'K1111KKK1122K',
      'K11KKKWKKK22K',
      'K11KWWWWWK22K',
      'K11KKKWKKK23K',
      'K1222KKK2233K',
      '.K222222333K.',
      '..KKKKKKKKK..',
    ],
  },
  run: {
    metal: 'Yyz',
    bow: [
      '..KKKKKKKKK..',
      '.K111111111K.',
      'K11KK1111112K',
      'K11KKKK11122K',
      'K11KKKKKK222K',
      'K12KKKK22223K',
      'K12KK2222233K',
      '.K222223333K.',
      '..KKKKKKKKK..',
    ],
  },
  rm: {
    metal: 'ItT',
    bow: [
      '..KKKKKKKKK..',
      '.K111111111K.',
      'K11KKK1KKK12K',
      'K12KKK2KKK22K',
      'K1222KKK2223K',
      'K22222222233K',
      '.KK2K2K2K3KK.',
      '..K2K2K2K3K..',
      '...KKKKKKK...',
    ],
  },
};

/** How long the shaft is, and in which rows it has teeth. */
const SHAFT = 14;
const TEETH = [5, 6, 7, 10, 11, 12];

/** A key that hangs from `x`, `y`. `lean` is how far it leans, in dots to a row, and `lit` is when it is the one in question. */
export function hang(P, x, y, key, lean = 0, lit = false) {
  const metal = ramp(KEYS[key].metal);
  const [light, middle, dark] = lit ? [INK.W, metal[0], metal[1]] : metal;
  const at = (row) => Math.round(x + lean * row);
  P.rect(at(0), y, 1, 4, INK.K);
  KEYS[key].bow.forEach((row, j) => P.art([row], { ...INK, 1: light, 2: middle, 3: dark }, at(j + 3) - 6, y + 3 + j));
  for (let j = 0; j < SHAFT; j += 1) {
    const [left, top] = [at(j + 12), y + 12 + j];
    P.rect(left - 2, top, 5, 1, INK.K);
    P.dot(left - 1, top, light);
    P.dot(left, top, middle);
    P.dot(left + 1, top, dark);
    if (!TEETH.includes(j)) continue;
    P.rect(left + 2, top, 5, 1, INK.K);
    if (j % 5 === 1) P.rect(left + 1, top, 5, 1, middle);
  }
  P.rect(at(26) - 1, y + 26, 3, 1, INK.K);
}

/** What keeps a key swinging after it was carried to another hook. */
export class Swing {
  constructor(x) {
    this.x = x;
    this.speed = 0;
    this.lean = 0;
  }

  /** Moves it on by a frame, to `x`, and returns how far it leans. */
  move(x) {
    this.speed = (this.speed - (x - this.x) * 0.035 - this.lean * 0.22) * 0.8;
    this.lean += this.speed;
    this.x = x;
    return this.lean;
  }
}
