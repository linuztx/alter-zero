// What is painted in the ramen page's small capitals, letter by letter.
// See docs/distribution/website.md *Working on it*.
import { Pix } from '../public/js/pixels.js';
import { caps, capsWide } from '../public/js/ramen/letters.js';

/** Every place on `sheet` where `text` stands in one ink, as `[x, y, ink]`. */
export function places(sheet, text) {
  const word = new Pix(capsWide(text), 5);
  caps(word, text, 0, 0, 1);
  const dots = [...word.d].map((dot, i) => [i % word.w, Math.floor(i / word.w), dot]);
  const [first] = dots.filter(([, , dot]) => dot);
  const found = [];
  for (let y = 0; y <= sheet.h - word.h; y += 1) {
    for (let x = 0; x <= sheet.w - word.w; x += 1) {
      const c = sheet.at(x + first[0], y + first[1]);
      if (c && dots.every(([dx, dy, dot]) => (sheet.at(x + dx, y + dy) === c) === Boolean(dot))) found.push([x, y, c]);
    }
  }
  return found;
}
