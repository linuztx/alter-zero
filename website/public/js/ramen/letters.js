// What is written in dots: little capitals for labels, signs in kana, and a pixel
// typeface that has to land on whole dots. See docs/distribution/website.md *How
// it is drawn*.
import { FONT } from '../paints.js';

/** Little capitals, five dots tall. */
export const CAPITALS = Object.fromEntries(Object.entries({
  A: '.#./#.#/###/#.#/#.#', B: '##./#.#/##./#.#/##.', C: '.##/#../#../#../.##', D: '##./#.#/#.#/#.#/##.', E: '###/#../##./#../###',
  F: '###/#../##./#../#..', G: '.##/#../#.#/#.#/.##', H: '#.#/#.#/###/#.#/#.#', I: '#/#/#/#/#', J: '..#/..#/..#/#.#/.#.', K: '#.#/#.#/##./#.#/#.#',
  L: '#../#../#../#../###', M: '#...#/##.##/#.#.#/#...#/#...#', N: '#..#/##.#/#.##/#..#/#..#', O: '.##./#..#/#..#/#..#/.##.', P: '##./#.#/##./#../#..',
  Q: '.##./#..#/#..#/#.##/.###', R: '##./#.#/##./#.#/#.#', S: '.##/#../.#./..#/##.', T: '###/.#./.#./.#./.#.', U: '#.#/#.#/#.#/#.#/###',
  V: '#.#/#.#/#.#/#.#/.#.', W: '#...#/#...#/#.#.#/##.##/#...#', X: '#.#/#.#/.#./#.#/#.#', Y: '#.#/#.#/.#./.#./.#.', Z: '###/..#/.#./#../###',
  0: '###/#.#/#.#/#.#/###', 1: '.#/##/.#/.#/.#', 2: '##./..#/.#./#../###', 3: '###/..#/.##/..#/###', 4: '#.#/#.#/###/..#/..#',
  5: '###/#../##./..#/##.', 6: '.##/#../###/#.#/###', 7: '###/..#/..#/.#./.#.', 8: '###/#.#/###/#.#/###', 9: '###/#.#/###/..#/##.', '.': '././././#',
  ':': './#/./#/.', '-': '.../.../###/.../...', '/': '..#/..#/.#./#../#..', '?': '##./..#/.#./.../.#.', '!': '#/#/#/./#', '%': '#.#/..#/.#./#../#.#',
  '+': '.../.#./###/.#./...', '~': '..../..../.#.#/#.#./....', '_': '.../.../.../.../###',
  ' ': '../../../../..',
}).map(([letter, rows]) => [letter, rows.split('/')]));

const capital = (letter) => {
  if (!CAPITALS[letter]) throw new Error(`there is no little capital "${letter}"`);
  return CAPITALS[letter];
};

/** Marks a sheet wherever a row has a `#`. */
export function glyph(P, rows, x, y, c, u = 1) {
  rows.forEach((row, j) => {
    for (let i = 0; i < row.length; i += 1) if (row[i] === '#') P.rect(x + i * u, y + j * u, u, u, c);
  });
}

/** How many dots a line of little capitals takes, `u` dots to a dot of theirs. */
export const capsWide = (text, u = 1) => [...text].reduce((sum, letter) => sum + (capital(letter)[0].length + 1) * u, -u);

export function caps(P, text, x, y, c, u = 1) {
  let left = Math.round(x);
  for (const letter of text) {
    glyph(P, capital(letter), left, Math.round(y), c, u);
    left += (capital(letter)[0].length + 1) * u;
  }
}

/** Small signs: ra, the long vowel lying down and standing up, me and n. */
export const KANA = {
  ra: ['.#######.', '.........', '#########', '........#', '.......#.', '.......#.', '......#..', '....##...', '..##.....'],
  bar: ['.........', '.........', '.........', '#........', '.########', '.........', '.........', '.........', '.........'],
  tall: ['....#....', '....#....', '....#....', '....#....', '....#....', '....#....', '....#....', '....#....', '.....#...'],
  me: ['.......#.', '.......#.', '..#...#..', '...#..#..', '....##...', '....##...', '...#..#..', '..#....#.', '##.......'],
  n: ['#........', '.##.....#', '...#....#', '.......#.', '.......#.', '......#..', '.....#...', '...##....', '###......'],
};

/** What the word on the signs reads, from left to right. */
export const RAMEN = [KANA.ra, KANA.bar, KANA.me, KANA.n];

/** The slate that the pixel typeface is written on, in CSS pixels, and how much of a dot has to be covered to count. */
const SLATE = { w: 420, h: 40, covered: 120 };
let slate;

/** The slate with the pixel typeface at hand. */
function pen(size) {
  if (!slate) {
    slate = document.createElement('canvas');
    slate.width = SLATE.w;
    slate.height = SLATE.h;
  }
  const g = slate.getContext('2d', { willReadFrequently: true });
  g.font = `${size}px ${FONT.dots}`;
  return g;
}

const across = (g, text) => Math.min(SLATE.w, Math.ceil(g.measureText(text).width) + 2);

/** How many dots `text` takes in the pixel typeface. */
export const typeWide = (text, size) => across(pen(size), text) - 2;

/** Sets `text` in the pixel typeface with its top left corner at `x`, `y`, and a `shade` behind it if there is one. Returns its width in dots. */
export function type(P, text, x, y, size, c, shade) {
  const g = pen(size);
  g.clearRect(0, 0, SLATE.w, SLATE.h);
  g.textBaseline = 'alphabetic';
  g.fillStyle = '#000';
  g.fillText(text, 1, 2 + Math.round(size * 0.875));
  const w = across(g, text);
  const h = Math.min(SLATE.h, size + 6);
  const { data } = g.getImageData(0, 0, w, h);
  const [left, top] = [Math.round(x) - 1, Math.round(y) - 2];
  for (const [out, own] of shade ? [[1, shade], [0, c]] : [[0, c]]) {
    for (let j = 0; j < h; j += 1) {
      for (let i = 0; i < w; i += 1) if (data[(j * w + i) * 4 + 3] > SLATE.covered) P.dot(left + i + out, top + j + out, own);
    }
  }
  return w - 2;
}
