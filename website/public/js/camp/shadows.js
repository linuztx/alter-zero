// Three small things to hold up to a lantern, and what it makes of them.
// See docs/distribution/website.md *The page*.
import { ramp } from '../paints.js';

/** Fills loops of points on a sheet; a loop inside another is a hole. `c` gives the ink for each place. */
export function fillLoops(P, loops, c) {
  const heights = loops.flat().map(([, y]) => y);
  const bottom = Math.min(P.h - 1, Math.max(...heights));
  for (let y = Math.max(0, Math.floor(Math.min(...heights))); y <= bottom; y += 1) {
    const line = y + 0.5;
    const crossings = [];
    for (const loop of loops) {
      loop.forEach(([x0, y0], i) => {
        const [x1, y1] = loop[(i + 1) % loop.length];
        if (y0 <= line !== y1 <= line) crossings.push(x0 + ((line - y0) / (y1 - y0)) * (x1 - x0));
      });
    }
    crossings.sort((a, b) => a - b);
    for (let i = 0; i + 1 < crossings.length; i += 2) {
      for (let x = Math.round(crossings[i]); x < Math.round(crossings[i + 1]); x += 1) P.dot(x, y, c(x, y));
    }
  }
}

/** The other half of something that is the same on both sides. */
const mirrored = (half) => [...half, ...half.toReversed().map(([x, y]) => [-x, y])];
/** The same hole on both sides. */
const pair = (hole) => [hole.map(([x, y]) => [-x, y]), hole];

/** Each monster's outline and its holes, with its feet at 0, 0 and about 110 tall. */
export const SHADOWS = {
  one: [
    mirrored([
      [0, 95], [9, 96], [15, 113], [21, 95], [21, 86], [30, 79], [22, 75], [28, 68], [18, 64], [35, 59], [45, 68], [50, 78], [46, 89], [40, 103],
      [48, 93], [51, 107], [54, 93], [61, 104], [58, 89], [61, 76], [55, 58], [44, 44], [30, 40], [27, 22], [35, 6], [31, 0], [16, 0], [12, 14],
    ]),
    ...pair([[15, 88], [5, 82], [13, 80]]),
    [[-13, 74], [-8, 70], [-4, 74], [0, 70], [4, 74], [8, 70], [13, 74], [9, 63], [5, 66], [0, 62], [-5, 66], [-9, 63]],
  ],
  two: [
    [
      [-10, 108], [-3, 114], [0, 109], [5, 116], [8, 109], [15, 104], [18, 92], [12, 82], [20, 78], [27, 66], [26, 46], [33, 26], [30, 12], [36, 0],
      [18, 0], [18, 14], [10, 30], [4, 16], [6, 0], [-14, 0], [-7, 8], [-11, 30], [-8, 44], [-10, 57], [-20, 60], [-45, 59], [-51, 48], [-54, 58],
      [-58, 47], [-60, 59], [-65, 52], [-63, 66], [-52, 71], [-22, 74], [-6, 80], [-12, 87], [-15, 98],
    ],
    [[-9, 101], [-3, 101], [-3, 95], [-9, 95]],
    [[2, 100], [8, 99], [7, 94], [2, 95]],
    [[-10, 90], [-2, 88], [6, 90], [4, 86], [-8, 86]],
  ],
  three: [
    mirrored([
      [0, 112], [12, 109], [22, 99], [27, 84], [31, 70], [46, 78], [56, 74], [55, 64], [44, 56], [33, 50], [35, 24], [42, 4], [32, 11], [22, 0],
      [12, 10], [0, 1],
    ]),
    ...pair([[15, 95], [8, 95], [6, 88], [8, 80], [15, 80], [17, 88]]),
    [[-6, 72], [6, 72], [8, 64], [4, 55], [-4, 55], [-8, 64]],
  ],
};

/** The things themselves, as they stand on their stick: a bear, a robot and a ghost. */
export const PUPPETS = {
  one: [
    '.KK......KK.',
    'KnnK....KnnK',
    'KnNbKKKKbNnK',
    'KnKbbbbbbKnK',
    '.KKbKbbKbKK.',
    '..KbbbbbbK..',
    '..KbWKKWbK..',
    '...KbWWbK...',
    '..KbbbbbbK..',
    '..KbWWWWbK..',
    '..KbKWWKbK..',
    '...KK..KK...',
  ],
  two: [
    '....KKKKKKK...',
    '....KSSsssK...',
    '....KYKsYKK...',
    '....KSsssdK...',
    '.....KKKKK..KK',
    '.KKKKKttTTKKyK',
    'KssssKttTTKyKK',
    '.KKKKKttTTKKyK',
    '....KttTTTK.KK',
    '....KKKKKKK...',
    '....KsK.KsK...',
    '...KKKK.KKKK..',
  ],
  three: [
    '...KKKKKK...',
    '..KWWWWWwK..',
    '.KWWWWWWwwK.',
    '.KWKWWWKwwK.',
    '.KWKWWWKwwK.',
    '.KWWWWWWwwK.',
    '.KWWWKKWwwK.',
    '.KWWWWWWwwK.',
    '.KWtWWtWwtK.',
    '.KWWWWWWwwK.',
    '.KWKwWWKwwK.',
    '..K.KKK.KK..',
  ],
};

/** The lamp's glow through the canvas, from its middle outwards. */
export const GLOW = ramp('WYyzopPr');
