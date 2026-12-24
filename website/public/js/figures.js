// The benchmark's figures are drawn, not typed: in pixel typefaces a 0, a 6 and
// an 8 look too much alike. See docs/distribution/website.md *How it is drawn*.

const drawn = {
  0: '01110 10001 10001 10001 10001 10001 10001 01110',
  1: '00100 01100 00100 00100 00100 00100 00100 01110',
  2: '01110 10001 00001 00001 00110 01000 10000 11111',
  3: '01110 10001 00001 00110 00001 00001 10001 01110',
  4: '00010 00110 01010 01010 10010 11111 00010 00010',
  5: '11111 10000 10000 11110 00001 00001 10001 01110',
  6: '00110 01000 10000 11110 10001 10001 10001 01110',
  7: '11111 00001 00001 00010 00010 00100 00100 00100',
  8: '01110 10001 10001 01110 10001 10001 10001 01110',
  9: '01110 10001 10001 10001 01111 00001 00010 01100',
};

export const DIGITS = Object.fromEntries(Object.entries(drawn).map(([digit, rows]) => [digit, rows.split(' ')]));
const ROWS = 8;

const advance = (c) => (c === '.' ? 2 : 6);

/** How wide a figure comes out with `u` pixels to the dot. */
export const figureWidth = (text, u) => [...text].reduce((n, c) => n + advance(c), -1) * u;

/** Writes a figure, its top left corner at `x`, `y`, in the context's fill colour. */
export function figures(g, text, x, y, u) {
  // A hair over the dot, or the background would show between two of them
  const dot = (i, j) => g.rect(x + i * u, y + j * u, u + 0.2, u + 0.2);
  g.beginPath();
  for (const c of text) {
    if (c === '.') dot(0, ROWS - 1);
    else DIGITS[c].forEach((row, j) => [...row].forEach((on, i) => on === '1' && dot(i, j)));
    x += advance(c) * u;
  }
  g.fill();
}
