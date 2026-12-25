// What hangs under the screen on the left: the time in Houston and in Tokyo,
// the Moon, which has no time zone yet, and a red telephone. See
// docs/distribution/website.md *How it is drawn*.
import { INK } from '../paints.js';
import { caps, centred } from './letters.js';

const PLACES = [['HOU', 'America/Chicago'], ['TYO', 'Asia/Tokyo'], ['MOON']];
const ROUND = Math.PI * 2;

/** What tells the time in every zone somebody has asked for, and nothing for a zone nobody knows. */
const known = new Map();

function clock(zone) {
  if (!known.has(zone)) {
    let time;
    try {
      time = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', hour12: false, timeZone: zone });
    } catch {
      // Then it stands still
    }
    known.set(zone, time);
  }
  return known.get(zone);
}

/** What time it is there: the hour, and the minutes past it. A clock that stands still stands at ten past ten, as they do in shops. */
export const hands = (date, zone) => clock(zone)?.format(date).split(':').map(Number) ?? [10, 10];

export function clocks(P, y, date) {
  const step = P.w / PLACES.length;
  PLACES.forEach(([name, zone], i) => {
    const [mx, my] = [Math.round(step * (i + 0.5)), y + 9];
    [[9, INK.K], [8, INK.S], [7, INK.K], [6.3, INK.w]].forEach(([r, c]) => P.disc(mx, my, r, c));
    if (zone) {
      const [hour, minute] = hands(date, zone);
      const hand = (share, long, c) => {
        const a = share * ROUND - Math.PI / 2;
        P.line(mx, my, mx + Math.cos(a) * long, my + Math.sin(a) * long, c);
      };
      hand(((hour % 12) + minute / 60) / 12, 3, INK.K);
      hand(minute / 60, 5, INK.t);
    } else caps(P, '?', mx - 1, my - 2, INK.K);
    centred(P, name, mx - step / 2, step + 1, y + 21, INK.W);
  });
}

/** Nobody can hear him, so the telephone rings: it `shakes` a dot to the left or the right. */
export function telephone(P, y, shakes) {
  const x = Math.round(P.w / 2) - 13 + shakes;
  const up = shakes ? 2 : 0;
  P.rect(x - 3, y + 17, 33, 4, INK.K);
  P.rect(x - 2, y + 18, 31, 2, INK.B);
  P.rect(x + 2, y + 5, 23, 12, INK.K);
  P.rect(x + 3, y + 6, 21, 10, INK.t);
  P.rect(x + 3, y + 14, 21, 2, INK.T);
  P.disc(x + 13, y + 11, 4, INK.K);
  P.disc(x + 13, y + 11, 3, INK.w);
  P.dot(x + 13, y + 11, INK.T);
  P.rect(x - 1, y - up, 29, 5, INK.K);
  P.rect(x, y + 1 - up, 27, 3, INK.t);
  P.rect(x, y + 1 - up, 27, 1, INK.O);
  for (const ear of [x - 1, x + 21]) {
    P.rect(ear, y + 3 - up, 7, 5, INK.K);
    P.rect(ear + 1, y + 3 - up, 5, 4, INK.t);
  }
}
