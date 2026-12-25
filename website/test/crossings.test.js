import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { CROSSINGS } from '../public/js/ramen/crossings.js';
import { Pix } from '../public/js/pixels.js';
import { STRAND, TURNS } from '../public/js/ramen/noodle.js';
import { WIDTHS, dotOf } from '../testkit/widths.js';

const NOODLE = new Set(STRAND.slice(0, 3));

/** One frame of a crossing, with the noodle coming in at the right or the left. */
function frame(crossing, width, { t = 0, still = false, eaten = false, pointer, i = 0 } = {}) {
  const W = Math.ceil(width / dotOf(width));
  const H = Math.ceil(124 / dotOf(width));
  const [near, far] = [6, W - 7];
  const [from, to] = i % 2 ? [near, far] : [far, near];
  const P = new Pix(W, H);
  crossing.play(P, { t, still, eaten, pointer, from, to, foot: H - 5 });
  return { P, from, to };
}

/** Where a sheet has the noodle's own colours in a row. */
const noodle = (P, y) => [...Array(P.w).keys()].filter((x) => NOODLE.has(P.at(x, y)));

test('on every way across, the noodle comes in on one side and goes out on the other', () => {
  browser('<html><body></body></html>');
  assert.equal(CROSSINGS.length, TURNS);
  for (const width of WIDTHS) {
    CROSSINGS.forEach((Crossing, i) => {
      const crossing = new Crossing();
      for (const t of [0, 700, 1400, 9000]) {
        const { P, from, to } = frame(crossing, width, { t, i });
        const top = noodle(P, 1);
        const bottom = noodle(P, P.h - 1);
        assert.ok(top.some((x) => Math.abs(x - from) <= 3), `${Crossing.name} starts at ${top} at ${width}, not at ${from}`);
        assert.ok(bottom.some((x) => Math.abs(x - to) <= 3), `${Crossing.name} ends at ${bottom} at ${width}, not at ${to}`);
        // It gets from one side to the other in one piece
        const columns = [...Array(P.w).keys()].filter((x) => x > Math.min(from, to) && x < Math.max(from, to));
        const missing = columns.filter((x) => ![...Array(P.h).keys()].some((y) => NOODLE.has(P.at(x, y))));
        assert.ok(missing.length < 40 + P.w * 0.05, `${Crossing.name} has a hole of ${missing.length} at ${width}`);
      }
    });
  }
});

test('once the noodle is eaten, everybody is still there, with nothing to hold', () => {
  browser('<html><body></body></html>');
  CROSSINGS.forEach((Crossing, i) => {
    const whole = frame(new Crossing(), 1440, { t: 700, i }).P;
    const { P } = frame(new Crossing(), 1440, { t: 700, eaten: true, i });
    assert.ok(noodle(P, 1).length === 0 && noodle(P, P.h - 1).length === 0, Crossing.name);
    // The last train has gone, whoever is left
    if (Crossing.name !== 'Train') assert.ok(P.d.filter(Boolean).length > 100, Crossing.name);
    assert.ok(P.d.some((dot, at) => dot !== whole.d[at]), Crossing.name);
  });
});

test('each of them goes on by itself, and notices a pointer', () => {
  browser('<html><body></body></html>');
  CROSSINGS.forEach((Crossing, i) => {
    const run = (pointer) => {
      const crossing = new Crossing();
      let last;
      for (let t = 5000; t < 7000; t += 55) last = frame(crossing, 1440, { t, i, pointer: pointer && { x: 178 + Math.sin(t) * 8, y: 14 + Math.cos(t / 60) * 12 } }).P;
      return last;
    };
    const [alone, again, watched] = [run(), run(), run(true)];
    assert.deepEqual([...alone.d], [...again.d], `${Crossing.name} is never the same twice`);
    if (Crossing.name !== 'Train') assert.ok(alone.d.some((dot, at) => dot !== watched.d[at]), `${Crossing.name} notices nobody`);
    const moments = [5333, 6400, 7300].map((t) => frame(new Crossing(), 1440, { t, i }).P);
    assert.ok(moments.some((moment) => alone.d.some((dot, at) => dot !== moment.d[at])), `${Crossing.name} stands still`);
  });
});

test('what stands behind them fills the strip, and is the same every time', () => {
  browser('<html><body></body></html>');
  for (const width of [390, 1440, 2560]) {
    for (const Crossing of CROSSINGS) {
      const [one, other] = [0, 1].map(() => {
        const P = new Pix(Math.ceil(width / dotOf(width)), Math.ceil(124 / dotOf(width)));
        new Crossing().alley(P, P.h - 5);
        return P;
      });
      assert.ok(one.d.every(Boolean), `${Crossing.name} at ${width}`);
      assert.deepEqual([...one.d], [...other.d]);
    }
  }
});
