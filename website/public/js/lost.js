// The page that isn't there. See docs/distribution/website.md *The page*.
import { Layers, painting } from './layers.js';
import { CREST } from './mascots.js';
import { cord } from './moon/cord.js';
import { HALF, between, chase, letterbox, places, stray } from './moon/drift.js';
import { dust, hills, shadow, skyline, space } from './moon/ground.js';
import { local } from './moon/local.js';
import { speech } from './moon/speech.js';
import { wear } from './moon/suits.js';
import { Page } from './page.js';
import { Pix, clamp } from './pixels.js';
import { Stage, within } from './stage.js';

const lost = new Page(document.querySelector('.lost'), new Stage());
const air = lost.root.querySelector('.scene.drift');
const layers = new Layers(lost, air);
/** How close a pointer may come to the page, in dots, before that moves out of its way, and how far it has moved. */
const SHY = 34;
let moved = [0, 0];

painting(lost, lost.root.querySelector('.ground canvas'), (W, H, s) => {
  const P = new Pix(W, H);
  const { floor, holds, page } = places(W, H, s === 3);
  const top = skyline(W, [[0, floor - 17], [0.3, floor - 23], [0.6, floor - 18], [1, floor - 22]], 2.4, 29);
  const words = [...lost.root.querySelectorAll('h1, .lead, .go')].map((element) => {
    const { x, y, w, h } = lost.boxOf(element, air);
    return [x / s, y / s, w / s, h / s];
  });
  space(P, 0, floor - 12, { seed: 61, clear: words });
  hills(P, top, skyline(W, [[0, 9], [0.2, 15], [0.45, 5], [0.7, 12], [1, 18]], 3, 31));
  dust(P, { top, seed: 35, clear: [[holds - 16, floor - 6, 34, 9], [page[0] - 20, floor - 6, 34, 9]] });
  shadow(P, page[0], floor, 26, 1);
  letterbox(P, page[0], floor);
  return P;
}, Math.ceil);

/** Where the page has got to: it is a little out of reach of a pointer as well, but never closer to him. */
function drift(t, still, [x, y], { s, W }) {
  const [left, top] = within(air, lost.pointer).map((v) => v / s);
  const [across, down] = [x - left, y - top];
  const far = Math.hypot(across, down);
  const push = still || far > SHY ? 0 : ((SHY - far) * 0.5) / (far || 1);
  moved = [across, down].map((way, i) => moved[i] + (way * push - moved[i]) * 0.16);
  const [sways, bobs] = still ? [0, 0] : [Math.sin(t / 1900) * 2, Math.sin(t / 1300) * 2.4];
  return [clamp(x + Math.max(0, moved[0] + sways), 0, W - HALF[0] - 1), y + clamp(moved[1] + bobs, -14, 14)].map(Math.round);
}

lost.stage.play(air, 20, (t, still) => {
  const { s, W, H, sheets: [P] } = layers.begin();
  const { floor, holds, near, far, page } = places(W, H, s === 3);
  const { out, tug, says } = chase(t, still);
  const bob = still ? 0 : Math.sin(t / 900) * 1.4 * (1 - out);
  const [x, y] = between(near, far, out);
  const [cx, cy] = [Math.round(x), Math.round(y + bob)];

  stray(P, ...drift(t, still, page, { s, W }), still ? 0.35 : t / 1500);

  // Whoever holds the other end is nearly taken along
  const [stands, off] = [holds + Math.round(tug * 2), Math.round(Math.sin(tug * Math.PI) * 5)];
  const blinks = !still && Math.floor(t / 140) % 27 === 0;
  shadow(P, stands + 2, floor, 24, 1);
  const right = out === 1 ? [13, -8, 1, 1] : [10, -5, 3, 4];
  const shoulder = local(P, stands, floor - off, {
    socks: [1, 0, 1], right, left: [-10, 5, -3, 1], eyes: blinks ? 'shut' : 'open', look: [0.8, -0.8],
  });
  const hand = [shoulder[0] + right[0] + 1, shoulder[1] + right[1]];
  const tied = [cx - 19, cy + 8];
  const long = Math.hypot(far[0] - 19 - holds - 14, far[1] + 8 - shoulder[1] - off + 8);
  cord(P, hand, tied, Math.max(long, Math.hypot(tied[0] - hand[0], tied[1] - hand[1])), { t: still ? 0 : t, twang: tug * Math.sin(t / 26) * 2.4 });

  let art = CREST.right;
  if (tug) art = CREST.wide;
  else if (says) art = CREST.arms;
  else if (!still && Math.floor(t / 310) % 13 === 0) art = CREST.asleep;
  wear(P, 'crest', art, cx, cy + 16, 2);
  layers.show();
  speech(layers, 0, says, [(cx - 6) * s, (cy - 18) * s]);
});
