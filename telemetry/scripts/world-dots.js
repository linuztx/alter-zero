// Turns the bundled outlines into the dots the website draws the world with:
//
//   node scripts/world-dots.js        rewrites src/world-dots.js
//
// A dot is a point of a staggered grid that falls inside a country. Doing that
// here rather than in the worker saves each page view a few hundred thousand
// comparisons and the worker the outlines. `test/dot-map.test.js` fails when
// the committed file is not what this makes. See world-map-data.md for where
// the outlines come from.
import { writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

import { COUNTRY_ANCHORS, COUNTRY_OUTLINES } from './world-map-data.js';

/** The grid: how far apart the dots are, and the part of the map it covers. */
const STEP = 7;
const [LEFT, TOP, RIGHT, BOTTOM] = [20, 24, 950, 375];

const rings = (path) => path.split('M').slice(1)
  .map((ring) => ring.replace('Z', '').split('L').map((point) => point.split(',').map(Number)));

/** Whether a point is inside a country: the even-odd rule over all its rings. */
function contains(shape, x, y) {
  let inside = false;
  for (const ring of shape) {
    for (let i = 0, j = ring.length - 1; i < ring.length; j = i, i += 1) {
      const [xi, yi] = ring[i], [xj, yj] = ring[j];
      if ((yi > y) !== (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) inside = !inside;
    }
  }
  return inside;
}

/**
 * Each country's dots as path data. Neighbours on a row are one line, which a
 * `0 7` dash with round caps draws as dots again; the half unit at its end
 * keeps the last one from being lost to rounding, and a dot on its own from
 * being a line of no length, which a dash draws nothing of.
 */
export function worldDots() {
  const shapes = COUNTRY_OUTLINES.map(([code, path]) => [code, rings(path)]).filter(([code]) => code !== 'AQ');
  const runs = {};
  for (let row = 0, y = TOP; y < BOTTOM; row += 1, y += STEP) {
    let open = null;
    const close = () => {
      if (open) runs[open.code] = `${runs[open.code] ?? ''}M${open.x} ${y}h${open.length * STEP || ''}.5`;
      open = null;
    };
    for (let x = LEFT + (row % 2 ? STEP / 2 : 0); x < RIGHT; x += STEP) {
      // An outline without a code is land all the same.
      const code = shapes.find(([, shape]) => contains(shape, x, y));
      const name = code && (code[0] || '--');
      if (open && open.code === name) open.length += 1;
      else {
        close();
        if (name) open = { code: name, x, length: 0 };
      }
    }
    close();
  }
  const lone = Object.fromEntries(COUNTRY_ANCHORS
    .filter(([code]) => !(code in runs) && code !== 'AQ')
    .map(([code, , x, y]) => [code, [x, y]]));
  return { runs, lone };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const { runs, lone } = worldDots();
  const list = (entries, print) => Object.entries(entries).sort(([a], [b]) => (a < b ? -1 : 1))
    .map(([code, value]) => `  '${code}': ${print(value)},`).join('\n');
  writeFileSync(new URL('../src/world-dots.js', import.meta.url), `// Made by scripts/world-dots.js from Natural Earth v5.1.2 (public domain): edit
// that, not this. Each country's dots on a grid ${STEP} units apart, as path data;
// '--' is land that has no two-letter code.
export const STEP = ${STEP};
export const COUNTRY_RUNS = {
${list(runs, (path) => `'${path}'`)}
};
// Countries too small to catch a dot, at their label's place.
export const LONE_COUNTRIES = {
${list(lone, ([x, y]) => `[${x}, ${y}]`)}
};
`);
  console.log(`${Object.keys(runs).length} countries in dots, ${Object.keys(lone).length} too small for one`);
}
