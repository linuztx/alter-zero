import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { surrounds } from '../testkit/crest.js';
import { AGENTS, BENCH } from '../public/js/facts.js';
import { Pix } from '../public/js/pixels.js';
import { NOTES, SLOW, bowls, flame, kitchen, order } from '../public/js/ramen/kitchens.js';

/** One kitchen as it is `at` a moment, on a wide screen or a phone. */
function look(i, at, small = false) {
  const P = small ? new Pix(56, 118) : new Pix(75, 115);
  kitchen(P, i, { metric: 'startup', age: Infinity, real: false, grown: 1, t: 0, still: true, ...at });
  return P;
}

const seen = (P) => surrounds({ data: P.d, width: P.w }, { band: true });

test('the bowls come as late as the benchmark says, and in that order', () => {
  for (const [real, slower] of [[false, SLOW], [true, 1]]) {
    BENCH.startup.values.forEach((ms, i) => {
      assert.equal(order(i, ms * slower - 1, real).ready, false, AGENTS[i]);
      assert.equal(order(i, ms * slower, real).ready, true, AGENTS[i]);
      assert.equal(order(i, ms * slower + 250, real).late, 250);
      assert.ok(Math.abs(order(i, (ms * slower) / 2, real).part - 0.5) < 1e-9);
    });
  }
  // The first wait can be seen at all, and nobody has to sit through the last
  assert.ok(BENCH.startup.values[0] * SLOW > 150 && BENCH.startup.values[3] * SLOW < 6000);
});

test('a stack has a bowl for every 12.30 MiB, and it is the highest that fits', () => {
  assert.deepEqual(AGENTS.map((_, i) => bowls(i)), [1, 24, 16, 36]);
  // Down to where the first bowl of a stack is, nothing but the stack differs
  const top = (i) => {
    const [full, bare] = [1, 0].map((grown) => look(i, { metric: 'memory', grown }).d);
    const first = full.findIndex((dot, at) => dot !== bare[at]);
    return first < 0 ? Infinity : Math.floor(first / 75);
  };
  const tops = AGENTS.map((_, i) => top(i));
  assert.ok(tops[0] > tops[2] && tops[2] > tops[1] && tops[1] > tops[3] && tops[3] < 8, tops.join());
});

test('the flames are drawn to scale', () => {
  for (const metric of ['idle', 'editing']) {
    const { values } = BENCH[metric];
    values.forEach((value, i) => assert.ok(Math.abs(flame(metric, i) / flame(metric, 3) - value / values[3]) < 1e-9, `${metric} ${AGENTS[i]}`));
    // The tallest stays under the awning
    assert.ok(flame(metric, 3) > 50 && flame(metric, 3) < 75);
  }
});

test('Crest stands out in his kitchen, whatever is on, and nobody else is where he is', () => {
  browser('<html><body></body></html>');
  for (const small of [false, true]) {
    for (const metric of ['startup', 'memory', 'idle', 'editing']) {
      assert.ok(seen(look(0, { metric }, small)) > 0.85, `${metric} ${small ? 'on a phone' : ''}`);
      for (const i of [1, 2, 3]) assert.equal(seen(look(i, { metric }, small)), undefined, AGENTS[i]);
    }
  }
});

test('while an order is cooking everybody moves, and with it on the counter they rest', () => {
  for (const i of [0, 1, 2, 3]) {
    const [a, b] = [150, 320].map((t) => look(i, { age: 100, t, still: false }));
    assert.ok(a.d.some((dot, at) => dot !== b.d[at]), AGENTS[i]);
    const [raw, served] = [look(i, { age: 100 }), look(i, {})];
    assert.ok(raw.d.some((dot, at) => dot !== served.d[at]), AGENTS[i]);
  }
});

test('what the notes say about the figures is so', () => {
  assert.match(NOTES.memory, /One bowl is 12\.30 MiB/);
  assert.equal(Math.floor(BENCH.startup.values[3] / BENCH.startup.values[0]), 26);
  assert.match(NOTES.real, /twenty-six bowls/);
  assert.match(NOTES.startup, /ten times slower/);
  assert.equal(SLOW, 10);
});
