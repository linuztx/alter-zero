// What somebody down there says, on a scrap of paper with a tail.
// See docs/distribution/website.md *How it is drawn*.
import { FONT } from '../paints.js';
import { clamp } from '../pixels.js';

/** It is made of blocks this big, like everything else, in CSS pixels. */
const BLOCK = 4;
/** How high the paper is, and with its tail. */
const HIGH = 34;
export const SPEECH = { h: HIGH + 16, above: 4 };
const PAPER = '#fff6d8';
const LINE = '#07070d';
const TEXT = '#22130a';

const snap = (v) => Math.round(v / BLOCK) * BLOCK;

/**
 * Where a scrap goes whose text is `text` wide, in a picture `room` wide: with
 * its middle at `x` if it fits there. `lean` is how far to the side whoever says
 * it is, in tens of pixels or so, and its tail goes there.
 */
export function placed(text, x, lean, room) {
  const wide = Math.ceil((text + 26) / BLOCK) * BLOCK;
  const left = snap(clamp(x - wide / 2, 8, Math.max(8, room - wide - 8)));
  return { left, wide, tail: snap(clamp(x + lean * 40, left + 16, left + wide - 28)) };
}

export function bubble(g, text, x, y, { room, lean = 0, colour = PAPER }) {
  g.font = `700 16px ${FONT.code}`;
  const { left, wide, tail } = placed(g.measureText(text).width, x, lean, room);
  const top = snap(y);
  g.fillStyle = LINE;
  g.fillRect(left - 4, top, wide + 8, HIGH);
  g.fillRect(left, top - 4, wide, HIGH + 8);
  g.fillRect(tail - 4, top + HIGH, 20, 8);
  g.fillRect(tail, top + HIGH + 8, 12, 4);
  g.fillStyle = colour;
  g.fillRect(left, top, wide, HIGH);
  g.fillRect(tail, top + HIGH, 12, 4);
  g.fillRect(tail + 4, top + HIGH + 4, 4, 4);
  g.fillStyle = TEXT;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  g.fillText(text, left + wide / 2, top + 18);
}
