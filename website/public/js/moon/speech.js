// What somebody says out loud. See docs/distribution/website.md *How it is drawn*.
import { FONT, codeWide } from '../paints.js';
import { clamp } from '../pixels.js';

const SIZE = 16;
/** Its steps and its frame, in pixels: the same as a dot of the picture on a wide window. */
const D = 4;
const [EDGE, PAPER, WORDS] = ['#0a0812', '#ffffff', '#1a1630'];
const NOTHING = { x: 0, y: 0, w: 0, h: 0 };

const even = (v) => Math.round(v / D) * D;

/**
 * Puts `text` in a balloon on the `n`th canvas of type of a scene, with its tail
 * at `[x, y]` in pixels and `lean` of it to the left of that. Without a text the
 * canvas is empty.
 */
export function speech(layers, n, text = '', [x, y] = [0, 0], lean = 0.3) {
  if (!text) {
    layers.keep(n, [text], () => {}, NOTHING);
    return;
  }
  const wide = Math.ceil((codeWide(text, SIZE) + 26) / D) * D;
  const left = even(clamp(x - wide * lean, 8, layers.frame.w - wide - 8));
  const top = Math.max(8, even(y - 48));
  const tail = even(clamp(x, left + 12, left + wide - 24));
  layers.keep(n, [text, left, top, tail], (g) => {
    const box = (ink, ...sides) => {
      g.fillStyle = ink;
      g.fillRect(...sides);
    };
    box(EDGE, left - D, top, wide + D * 2, 34);
    box(EDGE, left, top - D, wide, 42);
    box(PAPER, left, top, wide, 34);
    box(EDGE, tail - D, top + 34, 20, 8);
    box(EDGE, tail, top + 42, 12, D);
    box(PAPER, tail, top + 34, 12, D);
    box(PAPER, tail + D, top + 38, D, D);
    g.font = `700 ${SIZE}px ${FONT.code}`;
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    g.fillStyle = WORDS;
    g.fillText(text, left + wide / 2, top + 18);
  }, { x: left - D, y: top - D, w: wide + D * 2, h: 50 });
}
