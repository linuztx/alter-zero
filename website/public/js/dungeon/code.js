// Things made of code. A creature is a grid of characters, each with an ink of
// its own and something dark behind it, and it is lit by whoever holds the torch.
// See docs/distribution/website.md *How it is drawn*.
import { FONT, INK, shades } from '../paints.js';
import { Pix, clamp, ink, pickInk, rnd } from '../pixels.js';

/** A character's place in a creature, in the creature's own pixels, and the size it is printed in. */
export const CELL = { w: 9, h: 15 };
const FACE = `700 16px ${FONT.code}`;

/** What a shade is printed with, from hardly there to solid. */
const PRINT = [".'`,", ':;"~-', '=+<>^!', '/?|()[', '{}[]it', 'fn&%$x', '#@&%MW', '@#8%B&'];

export function unit(x, y, z) {
  const length = Math.hypot(x, y, z) || 1;
  return [x / length, y / length, z / length];
}

/** How far a point is from a line between two others, and how far along the line that is, from 0 to 1. */
export function along(x, y, ax, ay, bx, by) {
  const k = clamp(((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / ((bx - ax) ** 2 + (by - ay) ** 2 || 1), 0, 1);
  return [Math.hypot(x - ax - (bx - ax) * k, y - ay - (by - ay) * k), k];
}

/** A curve as a run of points: it starts at the first of four, ends at the last, and is pulled by the two between. */
export function bend([a, b, c, d], pieces = 14) {
  return Array.from({ length: pieces + 1 }, (_, i) => {
    const t = i / pieces;
    const m = 1 - t;
    return [0, 1].map((q) => m ** 3 * a[q] + 3 * m * m * t * b[q] + 3 * m * t * t * c[q] + t ** 3 * d[q]);
  });
}

const rgb = (r, g, b) => ((255 << 24) | (Math.min(255, b) << 16) | (Math.min(255, g) << 8) | Math.min(255, r)) >>> 0;

/** The light that comes from above on the left, whoever holds the torch. */
const ABOVE = unit(-0.62, -0.62, 0.62);

export class Creature {
  /** `cols` by `rows` characters; the middle of the first one is at `x`, `y`. */
  constructor(cols, rows, x, y) {
    Object.assign(this, { cols, rows, x, y });
    this.letters = new Array(cols * rows).fill(' ');
    this.inks = new Pix(cols, rows);
    this.backs = new Pix(cols, rows);
  }

  clear() {
    this.letters.fill(' ');
    this.inks.clear();
    this.backs.clear();
  }

  put(i, j, letter, own, back) {
    const n = j * this.cols + i;
    this.letters[n] = letter;
    this.inks.d[n] = own;
    this.backs.d[n] = back;
  }

  /**
   * Fills one place with what is there: it faces `normal`, its skin is `skin`
   * (red, green, blue), and the torch is at `torch`. `fill` is how much of the
   * light from above reaches it, `gloss` how much it shines, and `letter` is for
   * a creature that is all made of the same.
   */
  shade(i, j, [nx, ny, nz], skin, torch, t, { fill = 1, gloss = 0.4, letter = undefined } = {}) {
    const x = this.x + i * CELL.w;
    const y = this.y + j * CELL.h;
    const [lx, ly, lz] = unit(torch[0] - x, torch[1] - y, 210);
    const far = Math.hypot(torch[0] - x, torch[1] - y);
    const above = Math.max(0, nx * ABOVE[0] + ny * ABOVE[1] + nz * ABOVE[2]);
    const key = Math.max(0, nx * lx + ny * ly + nz * lz) * clamp(1.3 - far / 900, 0.1, 1);
    const shine = above ** 22 * gloss;
    const warm = (key * 0.72 + above * fill * 0.62) * (1 + Math.sin(t / 90) * 0.03 + Math.sin(t / 47) * 0.02);
    // A cold edge lifts it off the dark
    const rim = Math.max(0, nx * 0.6 - ny * 0.6) ** 2 * (1 - Math.max(0, nz)) * 1.7;
    const value = clamp(warm * 0.98 + shine * 0.6 + rim * 0.45, 0, 1);
    const set = PRINT[Math.min(7, Math.floor(value * 8.2))];
    const [r, g, b] = skin;
    this.put(
      i, j,
      letter ?? set[Math.floor(rnd(i * 3 + 1, j * 7 + Math.floor(t / 1500 + rnd(i, j))) * set.length)],
      rgb(r * (0.3 + warm * 1.3) + shine * 230 + rim * 70, g * (0.3 + warm * 1.12) + shine * 190 + rim * 120, b * (0.3 + warm * 0.86) + shine * 140 + rim * 230),
      rgb(r * (0.1 + warm * 0.62) + rim * 20, g * (0.1 + warm * 0.42) + rim * 34, b * (0.1 + warm * 0.44) + rim * 80),
    );
  }

  /**
   * Fills what is still empty in a box of its own pixels. `part` says what is at
   * a place, as the way it faces and its skin, or nothing; `look` is as for `shade`.
   * Whatever is in front has to go first.
   */
  fill([left, top, right, bottom], part, torch, t, look) {
    const first = { i: Math.max(0, Math.ceil((left - this.x) / CELL.w)), j: Math.max(0, Math.ceil((top - this.y) / CELL.h)) };
    const last = { i: Math.min(this.cols - 1, Math.floor((right - this.x) / CELL.w)), j: Math.min(this.rows - 1, Math.floor((bottom - this.y) / CELL.h)) };
    for (let j = first.j; j <= last.j; j += 1) {
      for (let i = first.i; i <= last.i; i += 1) {
        if (this.letters[j * this.cols + i] !== ' ') continue;
        const found = part(this.x + i * CELL.w, this.y + j * CELL.h);
        if (found) this.shade(i, j, ...found, torch, t, look);
      }
    }
  }

  /** Every character by itself, for when it comes apart. */
  pieces() {
    return this.letters.flatMap((letter, n) => (letter === ' ' ? [] : [{
      letter,
      x: this.x + (n % this.cols) * CELL.w,
      y: this.y + Math.floor(n / this.cols) * CELL.h,
      ink: css(this.inks.d[n]),
      back: css(this.backs.d[n]),
      own: rnd(n, 1),
      other: rnd(n, 2),
    }]));
  }
}

const css = (dot) => `rgb(${dot & 255} ${(dot >> 8) & 255} ${(dot >> 16) & 255})`;

/** What a creature turns for a moment when it is hit. */
const FLASH = '#fffbe6';

/**
 * Prints a creature on a clear canvas. A row goes down as one word, in white,
 * and then two small pictures with a dot to a character give each letter its ink
 * and put the dark behind it. A letter at a time would take fifty times as long.
 */
export function print(g, creature, { flash = false } = {}) {
  const { cols, rows, letters, inks, backs } = creature;
  const left = creature.x - CELL.w / 2;
  const top = creature.y - CELL.h / 2;
  const picture = (sheet) => g.drawImage(sheet.canvas(), left, top, cols * CELL.w, rows * CELL.h);
  g.save();
  g.font = FACE;
  g.textAlign = 'left';
  g.textBaseline = 'middle';
  g.fillStyle = FLASH;
  g.translate(left, creature.y);
  // Whichever typeface it turns out to be, a letter is as wide as its place
  g.scale(CELL.w / g.measureText('0').width, 1);
  for (let j = 0; j < rows; j += 1) {
    const row = letters.slice(j * cols, (j + 1) * cols).join('');
    if (row.trim()) g.fillText(row, 0, j * CELL.h);
  }
  g.restore();
  g.imageSmoothingEnabled = false;
  if (!flash) {
    g.globalCompositeOperation = 'source-in';
    picture(inks);
  }
  g.globalCompositeOperation = 'destination-over';
  picture(backs);
  g.globalCompositeOperation = 'source-over';
}

/** Milliseconds until a creature that came apart has gone. */
export const GONE = 3400;
/** How fast things fall, in pixels per ms, per ms. */
const FALL = 0.0011;

/**
 * Where a piece is, `ms` after the creature was hit at `hit`: it waits until the
 * blow has gone through it, falls to the floor, bounces once, and goes out.
 * `left` is how much of it can still be seen.
 */
export function drop({ x, y, own, other }, ms, [hitX, hitY], floor) {
  const age = ms - Math.hypot(x - hitX, y - hitY) * 0.55 - own * 120;
  if (ms >= GONE) return { x, y: floor, left: 0, fallen: true, age };
  if (age <= 0) return { x, y, left: 1, fallen: false, age };
  const ground = floor - other * 26;
  const lands = Math.sqrt((2 * Math.max(0, ground - y)) / FALL);
  const speed = (x - hitX) * 0.0007 + (own - 0.5) * 0.16;
  if (age < lands) return { x: x + speed * age, y: y + (FALL * age * age) / 2, left: 1, fallen: true, age };
  const since = age - lands;
  const up = 0.24 + other * 0.12;
  const hop = Math.min(since, (2 * up) / FALL);
  return {
    x: x + speed * (lands + Math.min(since, 700) * 0.6),
    y: ground - up * hop + (FALL * hop * hop) / 2,
    left: 1 - clamp((since - 500 - own * 900) / 700, 0, 1),
    fallen: true,
    age,
  };
}

/** Draws the pieces of a creature `ms` after it was hit. */
export function scatter(g, pieces, ms, { hit, floor }) {
  if (ms >= GONE) return;
  g.font = FACE;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  for (const piece of pieces) {
    const { x, y, left, fallen, age } = drop(piece, ms, hit, floor);
    if (left <= 0) continue;
    g.globalAlpha = left;
    if (!fallen) {
      g.fillStyle = piece.back;
      g.fillRect(Math.floor(x - CELL.w / 2), Math.floor(y - CELL.h / 2), CELL.w + 1, CELL.h + 1);
    }
    g.fillStyle = fallen && age < 90 ? FLASH : piece.ink;
    g.fillText(piece.letter, x, y);
  }
  g.globalAlpha = 1;
}

const LENS = ink('#160a18');
const LID = ink('#f6d34a');
const AMBER = shades('#fffbd0', '#ffe25a', '#f7b528', '#d9661f');
const eyes = new Map();

/**
 * An eye in dots of `s` pixels, `r` dots across each way. It looks towards `x`,
 * `y`, from -1 to 1 each way. There are few places it can look, so each is
 * painted once.
 */
export function eye(g, atX, atY, r, s, { x = 0, y = 0, shut = false, colours = AMBER } = {}) {
  const dx = Math.round(x * (r - 4));
  const dy = Math.round(y * 2);
  const name = [r, shut, dx, dy, colours[0]].join();
  let picture = eyes.get(name);
  if (!picture) {
    picture = openEye(r, dx, dy, shut, colours).canvas();
    eyes.set(name, picture);
  }
  const m = r + 2;
  g.imageSmoothingEnabled = false;
  g.drawImage(picture, Math.round(atX / s) * s - m * s, Math.round(atY / s) * s - m * s, picture.width * s, picture.height * s);
}

function openEye(r, dx, dy, shut, colours) {
  const P = new Pix(r * 2 + 5, r * 2 + 5);
  const m = r + 2;
  if (shut) {
    P.rect(1, m, r * 2 + 2, 1, LID);
    return P;
  }
  P.disc(m, m, r + 1, LENS);
  P.disc(m, m, r, (a, b) => pickInk(colours, Math.hypot(a - m + 1.5, b - m + 1.5) / (r / 3), a, b));
  if (r > 4) {
    P.rect(m - 1 + dx, m - Math.round(r / 2) + 1 + dy, 2 + (r > 6 ? 1 : 0), r - 1, LENS);
    P.rect(m - r / 2, m - r / 2 - 1, 2, 1, INK.W);
  }
  return P;
}
