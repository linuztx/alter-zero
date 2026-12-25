// Five folders, as five vegetables. Each of them is drawn out of its own code, and
// what the search is after only shows once it has been cut.
// See docs/distribution/website.md *The page*.
import { lay } from '../page.js';
import { FONT, INK, shades } from '../paints.js';
import { Pix, mixInk, pickInk } from '../pixels.js';

const LIGHT_LEAF = (leaf) => mixInk(leaf, INK.G, 0.5);

/**
 * What grows in each folder. The body goes from its left end to the share `to` of
 * the length, and `r` says how thick it is along the way, as a share of the height.
 * `hits` are the calls that read a date: about which column, how far down, and the words.
 */
export const GREENS = [
  { // A radish
    folder: 'src/', skin: shades('#ffffff', '#eef4e4', '#d3dfc0', '#a9bc8e'), type: ['#8ea377', '#6f8659'], leaf: INK.h,
    to: 0.72, r: (u) => (u < 0.1 ? 0.16 + u * 3.4 : 0.5 + Math.min(0.48, (u - 0.1) * 1.5)),
    behind: (P, at) => [[-0.62, 1], [0.62, 1], [0, 0]].forEach(([lean, more]) => at.leaf(P, lean, at.over + more, 2.4)),
    hits: [[1, 0.25, 'strptime('], [10, 0.75, 'parse(']],
    code: 'def bill(food, tax): return food + tax def split(total, people): share, left = divmod(total, people) return [share + (n < left) for n in range(people)] class Line: def join(self, name): self.waiting.append(name) ',
  },
  { // A carrot
    folder: 'tests/', skin: shades('#ffb35c', '#f7902f', '#dd6d1c', '#a94a12'), type: ['#ffe9c0', '#ffd08a'], leaf: INK.g,
    to: 0.72, r: (u) => 0.12 + 0.76 * u ** 0.62, mark: (x, y) => ((x * 3 + (y >> 1) * 7) % 17 < 2 ? 1 : 0),
    behind: (P, at) => [[-0.52, 0], [0.52, 0], [0, 1]].forEach(([lean, more]) => at.leaf(P, lean, at.over + more, 1.3)),
    hits: [[1, 0.5, 'strptime('], [10, 0.25, 'parse(']],
    code: 'class Split(TestCase): def test_even(self): self.assertEqual(split(900, 3), [300, 300, 300]) def test_nothing_goes_missing(self): self.assertEqual(sum(split(1000, 3)), 1000) ',
  },
  { // A cucumber
    folder: 'web/', skin: shades('#5fb35a', '#3f8f4c', '#2b6f40', '#1c4a34'), type: ['#d8f7a8', '#a5dc7c'], leaf: INK.i,
    to: 0.93, r: () => 0.74, bend: 1.6, mark: (x, y, v) => (Math.abs(v % 0.5) < 0.1 ? -0.8 : 0),
    behind: (P, { long, mid, over }) => {
      P.rect(long - 1, mid(long) - 1, over, 3, INK.K);
      P.rect(long - 1, mid(long), over - 1, 1, INK.g);
    },
    hits: [[1, 0.5, 'new Date('], [10, 0.25, 'Date.parse(']],
    code: 'const rows = await (await fetch("/menu")).json(); for (const row of rows) list.append(dish(row)); <ul id="menu"></ul> button.onclick = () => order(row.id); ',
  },
  { // An aubergine
    folder: 'jobs/', skin: shades('#8d4fae', '#6b3590', '#4e2470', '#331650'), type: ['#ecc8ff', '#c795ec'], leaf: INK.h,
    to: 0.82, r: (u) => (u < 0.36 ? 0.72 + 0.28 * Math.sin((u / 0.36) * (Math.PI / 2)) : 1 - (u - 0.36) * 0.78), blunt: 3,
    front: cap,
    hits: [[7, 0.5, 'date -d']],
    code: '15 3 * * * python3 close.py --yesterday >> close.log 0 9 * * 1 python3 order.py --supplier noodles set -eu; cd /srv/till; tar czf backup.tgz data ',
  },
  { // An ear of corn
    folder: 'docs/', skin: shades('#ffe680', '#f8c93a', '#dfa023', '#ab7014'), type: ['#8a5208', '#6e3e06'], leaf: INK.g,
    to: 0.84, r: (u) => (u < 0.25 ? 0.42 + u * 1.5 : 0.8), mark: (x, y) => (x % 3 === 0 || y % 3 === 0 ? 0.7 : 0),
    front: husk,
    hits: [],
    code: 'Prices are in cents. The till closes at a quarter past three. Ask before you change a price. A table can split its bill, and nobody loses a cent. ',
  },
];

/** The aubergine's cap, with its points going down over the skin, and its stalk. */
function cap(P, { W, long, mid, inside }) {
  const c = mid(long);
  P.rect(long - 1, c - 2, W - long, 5, INK.K);
  P.rect(long - 1, c - 1, W - long - 1, 3, INK.g);
  P.rect(long - 1, c + 1, W - long - 1, 1, INK.i);
  [5, 1, 3, 6, 2, 1, 4, 7, 3, 1, 5, 2, 4].forEach((point, n) => {
    const q = n - 6;
    const from = long - 3 - point;
    for (let x = from; x < long + 1; x += 1) {
      if (inside(Math.min(x, long - 2), c + q)) P.dot(x, c + q, x === from || Math.abs(q) === 6 ? INK.K : q < 0 ? INK.g : INK.h);
    }
  });
}

/** Two leaves folded back along the cob. */
function husk(P, { W, H, long, mid }) {
  const reach = W * 0.46;
  for (const side of [-1, 1]) {
    for (let q = 0; q < reach; q += 1) {
      const k = q / reach;
      const y = mid(long) + side * (H / 2 - 1.5) * Math.min(1, 0.25 + k * 2.2) * (1 - Math.max(0, k - 0.75) * 0.6);
      const thick = Math.max(1, Math.round((1 - k) * 4.2));
      for (let j = -1; j <= thick; j += 1) {
        let c = side < 0 ? INK.g : INK.h;
        if (j === -1 || j === thick) c = INK.K;
        else if (j === 0) c = INK.G;
        P.dot(W - 2 - q, y - side * j, c);
      }
    }
  }
}

/** One of them, `W` by `H` dots. `long` is how far its body goes, and `inside` says whether a dot belongs to that. */
export function grow(i, W, H) {
  const { skin, leaf: ink, to, r, bend = 0, blunt = 1, mark = () => 0, behind, front } = GREENS[i];
  const P = new Pix(W, H);
  const long = Math.round(W * to);
  const mid = (x) => (H - 1) / 2 - (bend ? Math.sin((x / long) * Math.PI) * bend - bend / 2 : 0);
  const inside = (x, y) => {
    if (x < 0 || x >= long || y < 0 || y >= H) return false;
    // Its ends are round
    const end = [0.55, 0.8, 0.92][Math.min(x, (long - 1 - x) * blunt)] ?? 1;
    return Math.abs(y - mid(x)) < r(x / (long - 1)) * (H / 2) * end;
  };
  /** A leaf out of the crown: a pale rib with a blade on either side of it, and a dark line round it all. */
  const leaf = (sheet, lean, far, fat) => {
    const Q = new Pix(W, H);
    const rib = [];
    for (let q = 0; q <= far * 2; q += 1) {
      const k = q / far / 2;
      const [x, y] = [Math.round(long - 2 + k * far * Math.cos(lean)), Math.round(mid(long - 1) + k * far * Math.sin(lean) + k * k * lean * 1.6)];
      const blade = k < 0.16 ? 0 : Math.round(fat * Math.max(0, Math.sin(Math.min(1, (k - 0.1) * 1.02) * Math.PI)) ** 0.7);
      for (let j = -blade; j <= blade; j += 1) Q.dot(x, y + j, j < 0 ? LIGHT_LEAF(ink) : j > 1 ? INK.i : ink);
      rib.push([x, y]);
    }
    for (const [x, y] of rib) Q.dot(x, y, INK.G);
    for (let y = 0; y < H; y += 1) {
      for (let x = 0; x < W; x += 1) if (!Q.at(x, y) && (Q.at(x - 1, y) || Q.at(x + 1, y) || Q.at(x, y - 1) || Q.at(x, y + 1))) sheet.dot(x, y, INK.K);
    }
    sheet.paste(Q, 0, 0);
  };
  const at = { W, H, long, over: W - long, mid, inside, leaf };
  behind?.(P, at);
  for (let y = 0; y < H; y += 1) {
    for (let x = 0; x < long; x += 1) {
      if (!inside(x, y)) continue;
      const v = (y - mid(x)) / (H / 2);
      const edge = !inside(x - 1, y) || !inside(x + 1, y) || !inside(x, y - 1) || !inside(x, y + 1);
      P.dot(x, y, edge ? INK.K : pickInk(skin, 1.35 + v * 1.7 + mark(x, y, v), x, y));
    }
  }
  front?.(P, at);
  return { sheet: P, long, inside };
}

/** How far apart the lines of the code are, in pixels, and how far in from the left they start. */
const [LINE, EDGE] = [13, 5];
/** How wide a letter is: narrower where the dots are finer, or the calls wouldn't fit. */
const letter = (s) => (s < 4 ? 5.5 : 6);

/** How many letters fit on one that is `long` dots of `s` pixels and `h` pixels high, and where the calls that read a date come. */
function rows(i, { long, h, s }) {
  const across = Math.floor((long * s - 8) / letter(s));
  const down = Math.floor((h - 4) / LINE);
  const found = GREENS[i].hits.map(([column, depth, call]) => {
    const from = Math.min(column, across - call.length);
    return { from, to: from + call.length, row: Math.round(depth * (down - 1)), call };
  });
  return { across, down, top: (h - down * LINE) / 2, found };
}

/** The code on it: each letter with the pixel its middle is on, its row, and which `hit` it is a part of, if any. */
export function letters(i, { inside, ...size }) {
  const { s } = size;
  const { across, down, top, found } = rows(i, size);
  const { code } = GREENS[i];
  const all = [];
  let n = i * 3;
  for (let row = 0; row < down; row += 1) {
    for (let column = 0; column < across; column += 1) {
      const [x, y] = [EDGE + (column + 0.5) * letter(s), top + (row + 0.5) * LINE];
      const hit = found.findIndex((word) => word.row === row && column >= word.from && column < word.to);
      if (hit >= 0) {
        all.push({ x, y, row, hit, c: found[hit].call[column - found[hit].from] });
        continue;
      }
      const c = code[n % code.length];
      n += 1;
      const dot = Math.round(x / s - 0.5);
      if (c !== ' ' && inside(dot, Math.round((y - 7) / s)) && inside(dot, Math.round((y + 5) / s))) all.push({ x, y, row, c });
    }
  }
  return all;
}

/** Where a knife goes through it, in pixels from its left: every few letters, and never through a call that was found. */
export function cuts(i, { long, w, h, s }) {
  const { across, found } = rows(i, { long, h, s });
  const whole = (column) => !found.some(({ from, to }) => from < column && column < to);
  const at = [0];
  let column = 0;
  while (column < across - 1) {
    let next = [5, 4, 3, 2, 1].map((more) => column + more).find(whole) ?? column + 6;
    while (!whole(next)) next += 1;
    column = next;
    if (column < across - 1) at.push(Math.round((EDGE + column * letter(s)) / s) * s);
  }
  at.push(w);
  return at;
}

/** Bitmap pixels to a CSS pixel. */
const FINE = 2;

/** It as two pictures of `w` by `h` pixels: whole, and as it is once it has been cut, with what was found in red. */
export function slice(i, w, h, s) {
  const { sheet, long, inside } = grow(i, w / s, h / s);
  const all = letters(i, { inside, long, h, s });
  const { down } = rows(i, { long, h, s });
  const [light, dark] = GREENS[i].type;
  const wide = letter(s);
  const [whole, open] = [false, true].map((cut) => {
    const canvas = document.createElement('canvas');
    canvas.width = w * FINE;
    canvas.height = h * FINE;
    const g = canvas.getContext('2d');
    g.setTransform(FINE, 0, 0, FINE, 0, 0);
    lay(g, sheet, s);
    g.textBaseline = 'middle';
    g.textAlign = 'center';
    const found = cut ? all.filter(({ hit }) => hit !== undefined) : [];
    for (const [out, c] of [[2, '#0b0a1a'], [0, '#e8222e']]) {
      g.fillStyle = c;
      for (const { x, y } of found) g.fillRect(x - wide / 2 - 1 - out, y - LINE / 2 - out, wide + 2 + out * 2, LINE + out * 2);
    }
    for (const { x, y, row, c, hit } of all) {
      const red = cut && hit !== undefined;
      g.font = `${red ? 700 : 600} ${wide * 2}px ${FONT.code}`;
      g.fillStyle = red ? '#ffffff' : row > down / 2 ? dark : light;
      g.fillText(c, x, y + 0.5);
    }
    return canvas;
  });
  return { whole, open, cuts: cuts(i, { long, w, h, s }) };
}

/** Draws what is between two pixels of such a picture, `h` high, with its corner at `x`, `y`. */
export function piece(g, picture, [from, to], h, x, y) {
  g.drawImage(picture, from * FINE, 0, (to - from) * FINE, h * FINE, x, y, to - from, h);
}
