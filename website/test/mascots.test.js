import test from 'node:test';
import assert from 'node:assert/strict';
import { read } from '../testkit/repo.js';
import { BLINK, CAST, CREST, DOZE, SKITTER, STARTLED, WALK, blocks } from '../public/js/mascots.js';

const literal = (art) => `&[${art.map((row) => `"${row}"`).join(', ')}]`;

test('the six mascots are the app\'s own', () => {
  const source = read('src/app/mascot.rs');
  assert.deepEqual(Object.keys(CAST), ['crest', 'bloom', 'sprout', 'twin', 'skiter', 'gem']);
  for (const [name, art] of Object.entries(CAST)) {
    const mascot = name[0].toUpperCase() + name.slice(1);
    assert.ok(source.includes(`Self::${mascot} => ${literal(art)}`), mascot);
  }
});

/** A frame of `mascot`'s by the app's name for it. It may borrow a row from another: `&[SHUT[0], "▝▜━███━▛▘", SHUT[2]]` */
function frame(mascot, name) {
  if (name === 'REST') return CAST[mascot];
  const own = read('src/app/mascot_motion.rs').split(`\nmod ${mascot} {\n`)[1].split('\n}\n')[0];
  return own.match(new RegExp(`const ${name}: Art = &\\[(.*)\\];`))[1].split(', ').map((text) => {
    const [, constant, i] = text.match(/^(\w+)\[(\d)\]$/) || [];
    return constant ? frame(mascot, constant)[i] : JSON.parse(text);
  });
}

test('Crest\'s faces are the app\'s own', () => {
  const names = { shut: 'SHUT', left: 'LOOK_LEFT', right: 'LOOK_RIGHT', wide: 'WIDE', flare: 'FLARE', arms: 'ARMS_HIGH', asleep: 'ASLEEP', squashed: 'ASLEEP_LOW' };
  assert.deepEqual(Object.keys(CREST), ['rest', ...Object.keys(names)]);
  for (const [face, name] of Object.entries(names)) assert.deepEqual(CREST[face], frame('crest', name), name);
});

test('the six blink and start as they do in the app, where Gem never blinks', () => {
  const blinks = { crest: 'SHUT', bloom: 'SHUT', sprout: 'SHUT', twin: 'SHUT', skiter: 'SHUT', gem: 'REST' };
  const starts = { crest: 'WIDE', bloom: 'WIDE', sprout: 'ARMS_UP', twin: 'WIDE', skiter: 'PUFFED', gem: 'FACET_TALL' };
  for (const name of Object.keys(CAST)) {
    assert.deepEqual(BLINK[name], frame(name, blinks[name]), name);
    assert.deepEqual(STARTLED[name], frame(name, starts[name]), name);
  }
});

test('Crest walks on the app\'s feet, looking where he is going', () => {
  const steps = ['REST', 'PATTER_ONE', 'REST', 'PATTER_TWO'].map((name) => frame('crest', name)[2]);
  for (const way of ['left', 'right']) {
    assert.deepEqual(WALK[way], steps.map((feet) => [...CREST[way].slice(0, 2), feet]), way);
  }
});

test('Skiter runs on the app\'s legs', () => {
  assert.deepEqual(SKITTER, ['LEGS_RIGHT', 'LEGS_LEFT'].map((name) => frame('skiter', name)));
});

test('every frame is block art the painter can read, on the app\'s nine cells', () => {
  for (const art of [CREST, CAST, BLINK, DOZE, STARTLED].flatMap(Object.values).concat(WALK.left, WALK.right, SKITTER)) {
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

/** Every dot that a piece of block art fills. */
const dots = (art) => new Set(blocks(art).flatMap(([x, y, w, h]) =>
  Array.from({ length: w * h }, (_, i) => `${x + (i % w)},${y + Math.floor(i / w)}`)));

test('a sleeping eye is a thin line left open in his face, as the app cuts it', () => {
  const lids = read('src/app/mascot_motion.rs').match(/MASCOT_LIDS: \[char; 2\] = \['(.)', '(.)'\]/).slice(1);
  for (const lid of lids) {
    const filled = dots([lid]);
    const open = [...dots(['█'])].filter((dot) => !filled.has(dot)).map((dot) => dot.split(','));
    assert.deepEqual(open.map(([x]) => x), ['0', '1'], `${lid} leaves more open than a line across the eye`);
    assert.equal(open[0][1], open[1][1], `${lid} is not level`);
  }
});

test('asleep, his face is whole but for his two closed eyes, where the open ones were', () => {
  const [awake, asleep] = [dots(CREST.rest), dots(CREST.asleep)];
  const open = [...dots(CREST.shut)].filter((dot) => !asleep.has(dot));
  assert.deepEqual(open, ['4,5', '5,5', '12,5', '13,5']);
  for (const dot of open) assert.ok(!awake.has(dot), dot);
});

test('all six can close their eyes for longer than a blink: each open eye is a line where it was, and the rest of them stays', () => {
  assert.deepEqual(Object.keys(DOZE), Object.keys(CAST));
  assert.equal(DOZE.crest, CREST.asleep);
  for (const name of ['bloom', 'twin']) assert.deepEqual(DOZE[name], frame(name, 'ASLEEP'), name);
  for (const [name, art] of Object.entries(DOZE)) {
    const [head, face, feet] = CAST[name].map((row) => [...row]);
    const shut = art.map((row) => [...row]);
    const eyes = [head, face, feet].flatMap((row, y) => row.map((c, x) => (shut[y][x] === c ? '' : `${c}${shut[y][x]}`))).filter(Boolean);
    assert.equal(eyes.length, name === 'gem' ? 1 : 2, name);
    for (const eye of eyes) assert.match(eye, /^[▄▀]━$/, name);
  }
});
