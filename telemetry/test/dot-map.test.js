// The world as dots (docs/distribution/telemetry.md *The website*): a country
// is lit as a whole, by how many people are in it, and never a place in it.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { renderDotMap } from '../src/dot-map.js';
import { COUNTRY_RUNS, LONE_COUNTRIES, STEP } from '../src/world-dots.js';
import { worldDots } from '../scripts/world-dots.js';

const count = (text, pattern) => (text.match(pattern) ?? []).length;

test('the bundled dots are what the outlines make', () => {
  const made = worldDots();
  assert.deepEqual(made.runs, COUNTRY_RUNS, 'run `node scripts/world-dots.js` after changing the map');
  assert.deepEqual(made.lone, LONE_COUNTRIES);
  assert.ok(Object.keys(COUNTRY_RUNS).length > 130);
  assert.ok(!('AQ' in COUNTRY_RUNS), 'nobody pings from Antarctica, and it is half the map');
});

test('countries sit where they are', () => {
  const inside = (runs, [left, top, right, bottom]) => runs.match(/M([\d.]+) ([\d.]+)/g).every((move) => {
    const [x, y] = move.slice(1).split(' ').map(Number);
    return x >= left && x <= right && y >= top && y <= bottom;
  });
  // Rough bounds, to catch swapped or flipped coordinates.
  for (const [code, box] of Object.entries({ PH: [765, 175, 805, 225], AU: [760, 250, 870, 345], BR: [290, 205, 400, 320], IN: [640, 135, 730, 215] })) {
    assert.ok(inside(COUNTRY_RUNS[code], box), code);
  }
  assert.ok(LONE_COUNTRIES.SG[0] > 730 && LONE_COUNTRIES.SG[0] < 745, 'a country too small for a dot still has a place');
});

test('each country with people is one lit shape that says its name and number', () => {
  const map = String(renderDotMap([{ country: 'US', users: 448 }, { country: 'PH', users: 42 }, { country: 'SG', users: 1 }]));
  assert.match(map, /<svg[^>]*role="img"/);
  assert.equal(count(map, /class="lit/g), 3);
  assert.match(map, /data-country="PH"[^>]*><title>Philippines · 42 people<\/title>/);
  assert.match(map, /data-country="SG"[^>]*><title>Singapore · 1 person<\/title>/);
  assert.match(map, /class="land"/);
  assert.ok(map.includes(`stroke-dasharray="0 ${STEP}"`));
  assert.doesNotMatch(map, /<script|(?:src|href)=/);
});

test('the brightest country is the one with the most people', () => {
  const level = (map, code) => new RegExp(`class="lit l(\\d)"[^>]*data-country="${code}"`).exec(map)[1];
  const map = String(renderDotMap([{ country: 'US', users: 900 }, { country: 'DE', users: 300 }, { country: 'NZ', users: 2 }]));
  assert.equal(level(map, 'US'), '3');
  assert.equal(level(map, 'DE'), '2');
  assert.equal(level(map, 'NZ'), '1');
  assert.equal(level(String(renderDotMap([{ country: 'NZ', users: 2 }])), 'NZ'), '3', 'the scale is the page\'s own');
});

test('a place the map does not know is counted, never drawn somewhere', () => {
  const map = String(renderDotMap([
    { country: 'ZZ', users: 8 }, { country: '"><script>alert(1)</script>', users: 2 }, { country: 'QQ', users: 3 },
    { country: 'PH', users: Infinity }, { country: 'US', users: -4 }, null,
  ]));
  assert.equal(count(map, /class="lit/g), 0);
  assert.match(map, /13 people are somewhere the map doesn't show/);
  assert.doesNotMatch(map, /<script|NaN|Infinity/);
  for (const nothing of [undefined, null, []]) assert.match(String(renderDotMap(nothing)), /class="land"/);
});
