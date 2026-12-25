// What everybody wears outside: a bubble with somebody in it. See
// docs/distribution/website.md *How it is drawn*.
import { CREST } from '../mascots.js';
import { INK, SEAM, TINT } from '../paints.js';
import { Pix, ink, mixInk } from '../pixels.js';

/** An ink that lets some of what is behind it through. */
const thin = (hex, share) => ((Math.round(share * 255) << 24) | (ink(hex) & 0xffffff)) >>> 0;

const GLASS = thin('#8fc4f4', 0.34);
const [GLEAM, EDGE, RIM] = ['#e6f6ff', '#b9dcf6', '#3a5f8f'].map(ink);

/** Lays one sheet over another. Where the upper one is glass, what was there still shows through it. */
export function over(P, sheet, x, y, flipped = false) {
  const [left, top] = [Math.round(x), Math.round(y)];
  for (let j = Math.max(0, -top); j < Math.min(sheet.h, P.h - top); j += 1) {
    for (let i = Math.max(0, -left); i < Math.min(sheet.w, P.w - left); i += 1) {
      const c = sheet.d[j * sheet.w + (flipped ? sheet.w - 1 - i : i)];
      if (!c) continue;
      const k = (top + j) * P.w + left + i;
      const own = P.d[k];
      P.d[k] = c >>> 24 > 250 || !own ? c : mixInk(own, c, (c >>> 24) / 255);
    }
  }
}

const made = new Map();

/** Somebody in their suit, `u` dots to a dot of theirs: painted once for each face, and kept with its middle and how far that is off the ground. */
function suit(who, art, u) {
  const key = `${who} ${u} ${art.join()}`;
  if (made.has(key)) return made.get(key);
  const wide = 18 * u;
  const [rx, ry] = [wide / 2 + 2.4 * u, 7.6 * u];
  const S = new Pix(Math.ceil(rx * 2) + 5, Math.ceil(ry * 2) + 5);
  const left = Math.floor(rx - wide / 2) + 2;
  const [mx, my] = [left + wide / 2 - 0.5, Math.ceil(ry) + 1.5];
  S.mascot(art, left, Math.round(my - (who === 'crest' ? 5 : 5.6) * u), u, TINT[who], SEAM);
  for (let y = 0; y < S.h; y += 1) {
    for (let x = 0; x < S.w; x += 1) {
      const inside = ((x - mx) / rx) ** 2 + ((y - my) / ry) ** 2;
      if (inside <= 1) {
        const a = Math.atan2((y - my) / ry, (x - mx) / rx);
        // The sun is up on the left, and what it lights shines back from below
        if (inside > 0.66 && inside < 0.84 && a > -2.75 && a < -1.85) S.dot(x, y, INK.w);
        else if (inside > 0.72 && inside < 0.84 && a > 0.5 && a < 1.1) S.dot(x, y, GLEAM);
        else if (!S.at(x, y)) S.dot(x, y, inside > 0.84 ? EDGE : GLASS);
      } else if (((x - mx) / (rx + 1)) ** 2 + ((y - my) / (ry + 1)) ** 2 <= 1) S.dot(x, y, RIM);
    }
  }
  const one = { poses: [{ sheet: S, mx, my }], up: Math.round(my + ry) - my };
  made.set(key, one);
  return one;
}

/** The same, turned a quarter to the right. */
function turned({ sheet, mx, my }) {
  const Q = new Pix(sheet.h, sheet.w);
  for (let y = 0; y < sheet.h; y += 1) for (let x = 0; x < sheet.w; x += 1) Q.d[x * Q.w + Q.w - 1 - y] = sheet.d[y * sheet.w + x];
  return { sheet: Q, mx: Q.w - 1 - my, my: mx };
}

/** Somebody in a suit that rests at `y` with its middle over `x`, after so many quarter turns in the air. */
export function wear(P, who, art, x, y, u, turn = 0) {
  const { poses, up } = suit(who, art, u);
  const quarters = ((turn % 4) + 4) % 4;
  while (poses.length <= quarters) poses.push(turned(poses.at(-1)));
  const { sheet, mx, my } = poses[quarters];
  over(P, sheet, x - Math.round(mx), y - up - my);
}

/** Crest at home, without his bubble, for the corner of the page. */
export function portrait() {
  const P = new Pix(20, 14);
  P.mascot(CREST.right, 1, 1, 1, TINT.crest, SEAM);
  return P;
}
