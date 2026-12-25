// Where everybody stands on the first screen, and how they keep out of each
// other's way. A yard is `W` by `H` dots of `s` pixels, with the `panel` that has
// the install command on it and the `sign` beside the button as boxes in its
// dots. See docs/distribution/website.md *How it is drawn*.
import { clamp } from '../pixels.js';
import { rampAt } from './bay.js';

/** From this wide, in pixels, the words stand in the yard and not over it; below `PHONE` there is room for fewer. */
const [ROOMY, PHONE] = [1181, 760];

/**
 * Who stands where: the row of the `horizon`, the other `rocket` by its left
 * side and its foot, his `tin` can at its scale, and everybody else by the
 * middle of their feet. A pal jumps `high` dots.
 */
export function plan({ W, H, s, panel }) {
  if (W * s >= ROOMY) return wide(W, H, panel ? panel.x + panel.w : 158);
  return W * s < PHONE ? small(W, H) : middling(W, H);
}

function wide(W, H, edge) {
  const horizon = H - 76;
  const w = Math.round(clamp(W * 0.215, 62, 92));
  const rocket = { x: W - w + 5, y: horizon + 23, w };
  const mid = Math.round((edge + rocket.x - 22) / 2);
  const [from, to] = [mid + 28, W - 75];
  const roomy = to - from > 30;
  // Where there is less room between the panel and the rocket, the flag and the rock go to the left, and he to the right
  const tight = Math.max(0, Math.round(edge + 48 - mid));
  const back = Math.min(tight, 15);
  return {
    horizon, rocket,
    tin: { x: mid + 12, y: horizon + 19, k: 1.4 },
    crest: { x: mid - 20 + tight - back, y: H - 15 },
    flag: { x: Math.round(edge) - 21 - back, y: H - 14 },
    rock: { x: Math.round(edge) - 6 - back, y: H - 5 },
    pals: [
      { who: 'sprout', x: roomy ? Math.round((from + to) / 2) - 1 : to - 27, y: horizon + (roomy ? 32 : 30), high: 34 },
      { who: 'twin', x: Math.min(from, to), y: H - 9, high: 29 },
      { who: 'bloom', x: roomy ? Math.min(rocket.x - 2, to) : to, y: roomy ? H - 16 : horizon + 34, high: 24 },
    ],
  };
}

function middling(W, H) {
  const horizon = H - 88;
  const roomy = W > 225;
  const w = roomy ? 62 : 46;
  const x = W - w + 4;
  const pole = Math.round(W * (roomy ? 0.32 : 0.36));
  return {
    horizon,
    rocket: { x, y: horizon + 20, w },
    tin: { x: Math.round(x * (roomy ? 0.5 : 0.62)), y: horizon + 18, k: 1.4 },
    crest: { x: Math.round(W * (roomy ? 0.2 : 0.19)), y: H - 37 },
    flag: { x: pole, y: H - 34 },
    rock: { x: pole + 16, y: H - 30 },
    pals: [
      { who: 'twin', x: roomy ? Math.round(x * 0.86) : x - 12, y: H - 9, high: roomy ? 34 : 16 },
      { who: 'bloom', x: x + (roomy ? 16 : 22), y: H - 24, high: roomy ? 24 : 20 },
      { who: 'sprout', x: Math.round(x * 0.8), y: H - 47, high: 24 },
    ],
  };
}

function small(W, H) {
  const horizon = H - 86;
  const x = W - 34;
  const narrow = W < 116;
  return {
    horizon,
    rocket: { x, y: horizon + 14, w: 42 },
    tin: { x: Math.round(x * 0.66), y: horizon + 13, k: 1 },
    crest: { x: 29, y: H - 41 },
    flag: { x: narrow ? 60 : 66, y: H - 38 },
    rock: { x: narrow ? 74 : 82, y: H - 37 },
    pals: [
      { who: 'twin', x: Math.min(x + 20, W - 13), y: H - 36, high: 12 },
      ...(W > 189 ? [{ who: 'bloom', x: Math.round(x / 2) + 41, y: H - 50, high: 24 }] : []),
    ],
  };
}

/** Where the other rocket is loaded: how high the hatch is, and where the ramp ends. */
export function bayOf({ rocket: { x, y, w } }) {
  if (w < 50) return { low: true, wide: 9, flat: x + 13, top: [x + 11, y + 1], foot: [x + 22, y + 4], legs: [], gap: 6 };
  const size = (v) => Math.round((v * w) / 62);
  const door = x + size(17);
  return { low: false, wide: 11, flat: door + 5, top: [door, y - size(10)], foot: [x + size(41), y + 7], legs: [door - 9, door + 4], gap: 8 };
}

/** Whether somebody `half` dots to either side of `x` and `tall` high, with his feet at `y`, is behind the ramp or the other rocket. */
const inBay = (bay, x, y, half, tall) => x + half.near > bay.top[0] - 11 && y - tall < rampAt(bay, x + half.far);

/** Whether he would be behind the flag's cloth, or in front of it. */
const inFlag = (flag, x, y, half, tall) => y < flag.y && y > flag.y - 43 && x + half > flag.x && x - half < flag.x + 30 && y - tall < flag.y - 21;

/** Whether he would be behind one of the boxes with words on them. */
const inWords = (boxes, x, y, half, above, tall) => boxes.some((box) => x + half > box.x && x - half < box.x + box.w && y > box.y - above && y - tall < box.y + box.h);

const boxesOf = ({ panel, sign }) => [panel, sign].filter(Boolean);

/** The place nearest to `x`, `y` where Crest can stand: in front of both ships, and not behind anything a visitor reads. */
export function footing(yard, at, x, y) {
  const { W, H, s } = yard;
  const { flag, rock, horizon } = at;
  const [bay, boxes] = [bayOf(at), boxesOf(yard)];
  const roomy = W * s >= ROOMY;
  const phone = s === 3;
  const free = (a, b) => !(Math.abs(a - rock.x) < 34 && b > rock.y - 14 && b < rock.y + (phone ? 1 : 30))
    && !inBay(bay, a, b, { near: 24, far: 24 }, 33) && !inFlag(flag, a, b, 24, 36) && !inWords(boxes, a, b, 22, 6, 30);
  let best;
  let nearest = Infinity;
  for (let b = horizon + (roomy ? 30 : phone ? 20 : 26); b <= H - 6; b += 2) {
    for (let a = 26; a <= W - (roomy ? 88 : 24); a += 2) {
      const far = (a - x) ** 2 + (b - y) ** 2;
      if (far >= nearest || !free(a, b)) continue;
      nearest = far;
      best = { x: a, y: b };
    }
  }
  return best;
}

/** Where the others stand while Crest is at `crest`: at home, or if he is in the way there, in the nearest place where he is not. */
export function makeRoom(yard, at, crest) {
  const { W, H, s } = yard;
  const { flag, rock, horizon, pals } = at;
  const [bay, boxes] = [bayOf(at), boxesOf(yard)];
  const right = W - (W * s >= ROOMY ? 75 : 13);
  const taken = [];
  const onCrest = (a, b) => Math.abs(a - crest.x) < 38 && b > crest.y - 30 && b < crest.y + 17;
  // Whoever stands behind somebody needs room to jump, if there is any
  const clash = (one, a, b, room) => (Math.abs(one.x - a) < 20 && Math.abs(one.y - b) < 22 + room) || (Math.abs(one.x - a) < 26 && Math.abs(one.y - b) < 17);
  const inRoom = (one, a, b, high) => clash(one, a, b, one.y > b ? one.high : high);
  const free = (a, b, high) => !onCrest(a, b) && !(Math.abs(a - rock.x) < 25 && b > rock.y - 14 && b < rock.y + 16)
    && !inBay(bay, a, b, { near: 14, far: 25 }, 18 + high) && !inFlag(flag, a, b, 13, 19) && !inWords(boxes, a, b, 13, 1, 16);

  /** The nearest place to a pal's own that is free, and far enough from whoever has one already. */
  const find = ({ x, y, high }, near) => {
    let best;
    let nearest = Infinity;
    for (let dy = -28; dy <= 28; dy += 2) {
      for (let dx = -100; dx <= 100; dx += 2) {
        const [a, b, far] = [x + dx, y + dy, dx * dx + dy * dy * 2];
        if (far >= nearest || a < 14 || a > right || b < Math.min(y, horizon + 22) || b > H - 5) continue;
        if (!free(a, b, high) || taken.some((one) => near(one, a, b, high))) continue;
        nearest = far;
        best = { x: a, y: b };
      }
    }
    return best;
  };
  return pals.map((pal) => {
    const { x, y, high } = pal;
    // At home nobody is in anybody's way, but for those who had to move
    const away = onCrest(x, y) || taken.some((one) => one.moved && inRoom(one, x, y, high));
    const to = away ? find(pal, inRoom) ?? find(pal, (one, a, b) => clash(one, a, b, 0)) ?? { x, y } : { x, y };
    taken.push({ ...to, high, moved: to.x !== x || to.y !== y });
    return to;
  });
}
