// The benchmark's figures are drawn, not typed: in pixel typefaces a 0, a 6 and
// an 8 look too much alike. See docs/distribution/website.md *How it is drawn*.

const drawn = {
  0: '01110 10001 10001 10001 10001 10001 01110',
  1: '00100 01100 00100 00100 00100 00100 01110',
  2: '01110 10001 00001 00110 01000 10000 11111',
  3: '01110 10001 00001 00110 00001 10001 01110',
  4: '00010 00110 01010 10010 11111 00010 00010',
  5: '11111 10000 11110 00001 00001 10001 01110',
  6: '00110 01000 10000 11110 10001 10001 01110',
  7: '11111 00001 00010 00100 01000 01000 01000',
  8: '01110 10001 10001 01110 10001 10001 01110',
  9: '01110 10001 10001 01111 00001 00010 01100',
};

export const DIGITS = Object.fromEntries(Object.entries(drawn).map(([digit, rows]) => [digit, rows.split(' ')]));
const ROWS = 7;

const advance = (c) => (c === '.' ? 2 : 6);

/** How wide a figure comes out with `u` pixels to the dot. */
export const figureWidth = (text, u) => [...text].reduce((n, c) => n + advance(c), -1) * u;

/** Writes a figure in round dots, its top left corner at `x`, `y`, in the context's fill colour. */
export function figures(g, text, x, y, u) {
  const r = u * 0.6;
  const lamp = (i, j) => {
    const cx = x + (i + 0.5) * u;
    const cy = y + (j + 0.5) * u;
    g.moveTo(cx + r, cy);
    g.arc(cx, cy, r, 0, 7);
  };
  g.beginPath();
  for (const c of text) {
    if (c === '.') lamp(0, ROWS - 1);
    else DIGITS[c].forEach((row, j) => [...row].forEach((on, i) => on === '1' && lamp(i, j)));
    x += advance(c) * u;
  }
  g.fill();
}
