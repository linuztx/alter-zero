import test from 'node:test';
import assert from 'node:assert/strict';
import { read } from '../testkit/repo.js';
import { CAST, CREST, blocks } from '../public/js/mascots.js';

const literal = (art) => `&[${art.map((row) => `"${row}"`).join(', ')}]`;

test('the six mascots are the app\'s own', () => {
  const source = read('src/app/mascot.rs');
  assert.deepEqual(Object.keys(CAST), ['crest', 'bloom', 'sprout', 'twin', 'skiter', 'gem']);
  for (const [name, art] of Object.entries(CAST)) {
    const mascot = name[0].toUpperCase() + name.slice(1);
    assert.ok(source.includes(`Self::${mascot} => ${literal(art)}`), mascot);
  }
});

test('Crest\'s faces are the app\'s own', () => {
  const source = read('src/app/mascot_motion.rs');
  const names = { shut: 'SHUT', left: 'LOOK_LEFT', right: 'LOOK_RIGHT', wide: 'WIDE', flare: 'FLARE', arms: 'ARMS_HIGH', asleep: 'ASLEEP', squashed: 'ASLEEP_LOW' };
  assert.deepEqual(Object.keys(CREST), ['rest', ...Object.keys(names)]);
  const row = (text) => {
    const [, constant, i] = text.match(/^(\w+)\[(\d)\]$/) || [];
    return constant ? frame(constant)[i] : JSON.parse(text);
  };
  // A frame may borrow a row from another: `&[SHUT[0], "▝▜━███━▛▘", SHUT[2]]`
  const frame = (constant) => source.match(new RegExp(`const ${constant}: Art = &\\[(.*)\\];`))[1].split(', ').map(row);
  for (const [face, constant] of Object.entries(names)) assert.deepEqual(CREST[face], frame(constant), constant);
});

test('every frame is block art the painter can read, on the app\'s nine cells', () => {
  for (const art of [...Object.values(CREST), ...Object.values(CAST)]) {
    assert.equal(art.length, 3);
    for (const row of art) assert.ok([...row].length <= 10, row);
    assert.doesNotThrow(() => blocks(art), art.join('/'));
  }
  assert.throws(() => blocks(['x']), /x/);
});

test('a cell is two dots wide and four tall, and a quadrant fills its quarter', () => {
  assert.deepEqual(blocks(['█']), [[0, 0, 2, 4]]);
  assert.deepEqual(blocks([' ▗']), [[3, 2, 1, 2]]);
  assert.deepEqual(blocks(['', '▀']), [[0, 4, 1, 2], [1, 4, 1, 2]]);
});

test('a sleeping eye is a line, not a hole', () => {
  const eyes = blocks(['━']);
  assert.equal(eyes.length, 1);
  const [, top, wide, high] = eyes[0];
  assert.deepEqual([wide, high], [2, 1]);
  assert.ok(top > 0 && top < 4);
});
