import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { surrounds } from '../testkit/crest.js';
import { AGENTS, COMMANDS } from '../public/js/facts.js';
import { FIRES } from '../public/js/camp/fire.js';
import { TAKES } from '../public/js/camp/photo.js';
import { TABS } from '../public/js/camp/pitches.js';
import { SHOTS } from '../public/js/camp/shots.js';
import { GASES } from '../public/js/camp/stove.js';
import { THINGS } from '../public/js/camp/things.js';

/** His things in rows of `across`, as they lie on the blanket, with the bag after them. */
const spread = (left, top, wide, high, across) => [...Object.keys(THINGS).map((name) => `.spread [data-gear=${name}]`), '.spread [data-pack]']
  .map((selector, i) => [selector, [left + (i % across) * wide, top + Math.floor(i / across) * high, wide, high]]);

// Where things are, near enough: left, top, width, height. The first line that fits an element counts.
const WIDE = {
  size: [1440, 900],
  places: [
    ['.camp', [0, 0, 1440, 7950]], ['.board canvas', [72, 491, 664, 230]], ['.sign canvas', [72, 1003, 700, 154]],
    ['.hill, .hill .scene', [0, 0, 1440, 969]], ['h1', [65, 75, 1303, 236]], ['h1 span', [65, 36, 543, 314]],
    ['.hill .lede', [72, 337, 610, 128]], ['.clearing', [784, 351, 584, 330]], ['.road p', [72, 831, 760, 54]],
    ['#sites', [0, 969, 1440, 1171]], ['.pitches', [72, 1219, 1296, 440]],
    ['#to-bag', [0, 2150, 1440, 188]], ['#to-bag canvas', [0, 2090, 1440, 248]],
    ['#bag, #bag .scene', [0, 2338, 1440, 835]], ['.spread, .spread canvas', [581, 2450, 787, 573]], ...spread(581, 2450, 157, 191, 5),
    ['#to-stories', [0, 3173, 1440, 188]], ['#to-stories canvas', [0, 3113, 1440, 248]],
    ['#stories', [0, 3361, 1440, 987]], ['.stage, .stage canvas', [72, 3549, 616, 548]],
    ['#to-fire', [0, 4348, 1440, 188]], ['#to-fire canvas', [0, 4288, 1440, 248]],
    ['#fire', [0, 4536, 1440, 748]], ['.blaze, .blaze canvas', [72, 4722, 726, 556]],
    ['#to-night', [0, 5284, 1440, 188]], ['#to-night canvas', [0, 5224, 1440, 248]],
    ['#night', [0, 5472, 1440, 644]], ['.case, .case canvas', [650, 5518, 706, 470]],
    ['#to-stove', [0, 6116, 1440, 188]], ['#to-stove canvas', [0, 6056, 1440, 248]],
    ['#stove, #stove .scene', [0, 6304, 1440, 740]], ['.counter', [72, 6557, 686, 420]],
    ['#to-here', [0, 7043, 1440, 188]], ['#to-here canvas', [0, 6983, 1440, 248]],
    ['#here, #here .scene', [0, 7231, 1440, 716]], ['#here .lede', [72, 7428, 560, 64]], ['.lineup', [724, 7271, 644, 436]],
  ],
};
const PHONE = {
  size: [390, 844],
  places: [
    ['.camp', [0, 0, 390, 13730]], ['.board canvas', [20, 568, 350, 370]], ['.sign canvas', [20, 1596, 350, 170]],
    ['.hill, .hill .scene', [0, 0, 390, 1562]], ['h1', [16, 69, 354, 224]], ['h1 span', [16, 38, 296, 172]],
    ['.hill .lede', [20, 319, 350, 223]], ['.clearing', [20, 926, 350, 232]], ['.road p', [20, 1333, 350, 81]],
    ['#sites', [0, 1562, 390, 1886]], ['.pitches', [20, 2080, 350, 520]],
    ['#to-bag', [0, 3458, 390, 188]], ['#to-bag canvas', [0, 3398, 390, 248]],
    ['#bag, #bag .scene', [0, 3646, 390, 1660]], ['.spread, .spread canvas', [20, 4427, 350, 775]], ...spread(20, 4427, 116, 155, 3),
    ['#to-stories', [0, 5306, 390, 188]], ['#to-stories canvas', [0, 5246, 390, 248]],
    ['#stories', [0, 5494, 390, 1800]], ['.stage, .stage canvas', [20, 5860, 350, 400]],
    ['#to-fire', [0, 7294, 390, 188]], ['#to-fire canvas', [0, 7234, 390, 248]],
    ['#fire', [0, 7482, 390, 1502]], ['.blaze, .blaze canvas', [20, 7847, 350, 430]],
    ['#to-night', [0, 8983, 390, 188]], ['#to-night canvas', [0, 8923, 390, 248]],
    ['#night', [0, 9171, 390, 1119]], ['.case, .case canvas', [32, 9896, 326, 230]],
    ['#to-stove', [0, 10290, 390, 188]], ['#to-stove canvas', [0, 10230, 390, 248]],
    ['#stove, #stove .scene', [0, 10478, 390, 1494]], ['.counter', [20, 10908, 350, 330]],
    ['#to-here', [0, 11972, 390, 188]], ['#to-here canvas', [0, 11912, 390, 248]],
    ['#here, #here .scene', [0, 12160, 390, 1567]], ['#here .lede', [20, 12320, 350, 128]], ['.lineup', [20, 12832, 350, 330]],
  ],
};

let visits = 0;

/** The page as a visitor finds it: the real index.html, with everything started. */
async function visit({ place = WIDE, before = () => {}, ...options } = {}) {
  const known = new Map();
  const layout = (element) => {
    if (!known.has(element)) known.set(element, place.places.find(([selector]) => element.matches(selector))?.[1]);
    return known.get(element);
  };
  const [width, height] = place.size;
  const page = browser('index.html', { width, height, layout, positioned: '.camp, section, footer, .hill, .ledge, .spread, .stage', fps: 10, ...options });
  before(page);
  visits += 1;
  await import(`../public/js/main.js?visit=${visits}`);
  await page.advance(300);
  return page;
}

const say = (page, selector) => page.find(selector).textContent;
const pressed = (page, name) => page.findAll(`button[data-${name}]`).filter((button) => button.getAttribute('aria-pressed') === 'true').map((button) => button.dataset[name]);

/** What to call a canvas by when it lets a test down. */
const home = ({ parentNode }) => parentNode.getAttribute('class') || parentNode.id;

/** Scrolls to a part of the page and stays there a while. */
async function go(page, selector, ms = 600) {
  page.scrollTo(page.find(selector).getBoundingClientRect().top + page.scrollY - 100);
  await page.advance(ms);
}

for (const [name, place] of [['a wide window', WIDE], ['a phone', PHONE]]) {
  test(`on ${name}, every scene plays all the way down the page`, async () => {
    const page = await visit({ place });
    for (let y = 0; y < page.find('.camp').clientHeight; y += place.size[1] * 0.7) {
      page.scrollTo(y);
      page.move(place.size[0] * 0.4, place.size[1] * 0.5);
      await page.advance(1500);
    }
    assert.deepEqual(page.errors, []);
    for (const canvas of page.findAll('canvas')) {
      assert.ok(page.drawn(canvas) > 0, `nothing was drawn on a canvas in ${home(canvas)}`);
    }
  });

  test(`on ${name}, no frame lays more than two layers on its canvas, whatever is pressed`, async () => {
    const page = await visit({ place });
    for (const canvas of page.findAll('canvas')) {
      const scene = canvas.closest('section, .ledge') || canvas.parentNode;
      page.scrollTo(canvas.getBoundingClientRect().top + page.scrollY - 100);
      await page.advance(1200);
      for (const button of scene.querySelectorAll('button')) {
        await page.press(button);
        await page.advance(300);
      }
      assert.ok(page.layers(canvas) <= 2, `${page.layers(canvas).toFixed(1)} layers in ${home(canvas)}`);
    }
    assert.deepEqual(page.errors, []);
  });

  test(`on ${name} with less motion, the page rests, and still answers every button`, async () => {
    const page = await visit({ place, calm: true });
    await page.advance(5000);
    assert.ok(page.idle, 'something is still running');
    for (const button of page.findAll('button')) {
      await page.press(button);
      await page.advance(6000);
      if (button.dataset.toast !== undefined) {
        // A marshmallow browns until it is taken off
        await page.press(button);
        await page.advance(3000);
      }
      assert.ok(page.idle, `still running after "${button.textContent}"`);
    }
    assert.deepEqual(page.errors, []);
  });

  test(`on ${name}, Crest stands out wherever he turns up`, async () => {
    const page = await visit({ place });
    const dark = async (selector, looked = 12) => {
      const looks = [];
      for (let i = 0; i < looked; i += 1) {
        await page.advance(300);
        const share = surrounds(page.sheet(page.find(selector)));
        if (share !== undefined) looks.push(share);
      }
      assert.ok(looks.length > looked / 2, `he was hardly on ${selector}`);
      const usual = looks.sort((a, b) => a - b)[looks.length >> 1];
      assert.ok(usual > 0.85, `${selector}: only ${Math.round(usual * 100)}% of what is round him is dark`);
    };
    await dark('.hill .scene');
    await go(page, '.pitches', 9000);
    await dark('.pitches');
    await go(page, '.stage');
    await dark('.stage canvas');
    await go(page, '.blaze');
    for (const mode of Object.keys(FIRES)) {
      await page.press(`[data-mode=${mode}]`);
      await dark('.blaze canvas');
    }
    await go(page, '.counter');
    await dark('#stove .scene');
    for (let cups = 0; cups < 6; cups += 1) await page.press('[data-gas=ollama]');
    await page.advance(3000);
    await dark('#stove .scene');
    await go(page, '.lineup');
    await dark('#here .scene');
  });
}

test('both boards hand out the command, and whoever takes one is in the picture', async () => {
  const page = await visit();
  await go(page, '.lineup');
  assert.ok(page.words.has('you'));
  assert.equal(say(page, '#here .note'), 'Everybody is here but you. Copy the line and get in.');
  for (const board of page.findAll('[data-install]')) {
    await page.press(board.querySelector('button[data-os=windows]'));
    await page.press(board.querySelector('[data-copy]'));
    assert.equal(board.querySelector('[data-copy]').textContent.trim(), 'Copied');
    await page.press(board.querySelector('button[data-os=unix]'));
    await page.advance(1000);
  }
  assert.deepEqual(page.copied, [COMMANDS.repository.windows, COMMANDS.repository.windows]);
  assert.equal(say(page, '#here .note'), 'There you are. Now everybody hold still.');
  assert.deepEqual(page.errors, []);
});

test('how to take the tent down again is said for the system that was picked', async () => {
  const page = await visit();
  const [unix, windows] = page.findAll('.leave [data-os]');
  assert.deepEqual([unix.hidden, windows.hidden], [false, true]);
  await page.press('button[data-os=windows]');
  assert.deepEqual([unix.hidden, windows.hidden], [true, false]);
});

test('the wind goes for everybody\'s load', async () => {
  const page = await visit();
  await page.press('[data-wind]');
  await page.advance(6000);
  for (const agent of AGENTS.slice(1)) assert.ok(page.words.has(agent), agent);
  assert.deepEqual(page.errors, []);
});

test('every measurement has a campground of its own, described to somebody who can\'t see it', async () => {
  const page = await visit();
  await go(page, '.pitches', 8000);
  for (const agent of AGENTS) assert.ok(page.words.has(agent), agent);
  for (const metric of ['memory', 'idle', 'editing', 'startup']) {
    await page.press(`[data-metric=${metric}]`);
    await page.advance(1500);
    assert.deepEqual(pressed(page, 'metric'), [metric]);
    assert.equal(page.find('.pitches').getAttribute('aria-label'), TABS[metric].seen(metric));
  }
  await page.press('[data-whistle=real]');
  await page.advance(4000);
  assert.match(say(page, '#sites .note'), /real speed: half a second for the last one/);
  assert.deepEqual(page.errors, []);
});

test('whatever is picked up has its label read, and all of it goes into the bag', async () => {
  const page = await visit();
  await go(page, '.spread');
  for (const name of Object.keys(THINGS)) {
    await page.press(`[data-gear=${name}]`);
    assert.deepEqual(pressed(page, 'gear'), [name]);
    assert.deepEqual(page.findAll('[data-card][data-on=true]').map((card) => card.dataset.card), [name]);
  }
  const [first, second] = page.findAll('[data-pack]');
  await page.press(first);
  await page.advance(4000);
  assert.match(say(page, '.cloth'), /12\.30 MiB/);
  await page.press(second);
  await page.advance(4000);
  assert.equal(say(page, '.cloth'), 'Go on. See what it weighs.');
  // Asking for something that is packed tips it out again
  await page.press(first);
  await page.press('[data-gear=map]');
  assert.equal(say(page, '.cloth'), 'Go on. See what it weighs.');
  assert.deepEqual(page.errors, []);
});

test('a story is told line by line, and with less motion it is all there', async () => {
  const page = await visit();
  await go(page, '.stage', 200);
  for (const button of page.findAll('button[data-tale]')) {
    await page.press(button);
    const lines = () => page.findAll('.tale').find((tale) => tale.dataset.on === 'true').querySelectorAll('[data-at]');
    const told = () => [...lines()].filter((line) => line.dataset.said === 'true').length;
    await page.advance(200);
    const soon = told();
    await page.advance(40000);
    assert.ok(soon < lines().length, 'it was all said at once');
    assert.equal(told(), lines().length);
  }
  await page.press('[data-twig]');
  assert.equal(say(page, '#stories .note'), 'Only the raccoon. Is that our sandwich?');
  await page.advance(9000);
  assert.deepEqual(page.errors, []);
  const calm = await visit({ calm: true });
  for (const button of calm.findAll('button[data-tale]')) {
    await calm.press(button);
    const tale = calm.findAll('.tale').find(({ dataset }) => dataset.on === 'true');
    assert.ok([...tale.querySelectorAll('[data-at]')].every((line) => line.dataset.said === 'true'));
  }
});

for (const [name, place] of [['on a wide window', WIDE], ['on a phone', PHONE]]) {
  test(`${name}, a story waits until its tent is seen, and goes on when only its screen still is`, async () => {
    const lines = (page) => [...page.findAll('.tale').find(({ dataset }) => dataset.on === 'true').querySelectorAll('[data-at]')];
    const told = (page) => lines(page).filter((line) => line.dataset.said === 'true').length;
    const past = (page) => page.scrollTo(page.find('.stage').getBoundingClientRect().bottom + page.scrollY + 100);

    const page = await visit({ place });
    await page.advance(20000);
    assert.equal(told(page), 1, 'only the question, for somebody still at the top of the page');
    await go(page, '.stage', 200);
    assert.equal(told(page), 1, 'it has only just begun');
    past(page);
    await page.advance(400);
    const painted = page.drawn(page.find('.stage canvas'));
    await page.advance(12000);
    assert.equal(told(page), lines(page).length);
    assert.equal(page.drawn(page.find('.stage canvas')), painted, 'a tent nobody can see is not painted');

    // Another one, picked with the tent out of sight already
    await page.press('button[data-tale=three]');
    await page.advance(1500);
    assert.equal(told(page), 2);
    await page.advance(12000);
    assert.equal(told(page), lines(page).length);

    // And for somebody who comes down the page in one go
    const hasty = await visit({ place });
    past(hasty);
    await hasty.advance(12000);
    assert.equal(told(hasty), lines(hasty).length);
    assert.deepEqual([...page.errors, ...hasty.errors], []);
  });
}

test('a marshmallow is done to a turn, or it isn\'t', async () => {
  for (const calm of [false, true]) {
    const page = await visit({ calm });
    await go(page, '.blaze');
    const toast = async (mode, seconds) => {
      await page.press(`[data-mode=${mode}]`);
      await page.press('[data-toast]');
      assert.equal(say(page, '[data-toast]'), 'Take it off');
      await page.advance(seconds * 1000);
      await page.press('[data-toast]');
      assert.equal(say(page, '[data-toast]'), 'Another one');
      return say(page, '#fire .note');
    };
    assert.match(await toast('auto', 3.7), /^Golden/);
    assert.match(await toast('auto', 9), /^Charcoal/);
    assert.match(await toast('master', 2), /^Charcoal. You did ask/);
    assert.match(await toast('manual', 9), /^Raw/);
    // What it has had from one fire it keeps over the next
    await page.press('[data-mode=auto]');
    await page.press('[data-toast]');
    await page.advance(2000);
    await page.press('[data-mode=edit]');
    await page.advance(3000);
    await page.press('[data-toast]');
    assert.match(say(page, '#fire .note'), /^Golden/);
    assert.deepEqual(page.errors, []);
  }
});

test('the camera shows the hour that was asked for, and says what is in it', async () => {
  const page = await visit();
  await go(page, '.case');
  for (const [shot, { time, note, seen }] of Object.entries(SHOTS)) {
    await page.press(`[data-shot=${shot}]`);
    await page.advance(600);
    assert.deepEqual(pressed(page, 'shot'), [shot]);
    assert.ok(page.words.has(time), time);
    assert.equal(say(page, '#night .note'), note);
    assert.ok(page.find('.case canvas').getAttribute('aria-label').endsWith(seen));
  }
  assert.deepEqual(page.errors, []);
});

test('every way to connect a model makes coffee, and says what it takes', async () => {
  const page = await visit();
  await go(page, '.counter');
  for (const [gas, { how }] of Object.entries(GASES)) {
    const button = page.find(`[data-gas=${gas}]`);
    await page.press(button);
    await page.advance(3600);
    assert.deepEqual(pressed(page, 'gas'), [gas]);
    assert.equal(say(page, '[data-says=gas]'), `${button.textContent}. ${how}`);
  }
  assert.equal(say(page, '[data-says=cups]'), 'That is enough coffee.');
  assert.deepEqual(page.errors, []);
});

test('the camera counts down, and every picture has its own trouble', async () => {
  const page = await visit();
  await go(page, '.lineup');
  for (let i = 0; i < TAKES.length + 1; i += 1) {
    await page.press('[data-shoot]');
    // In too much of a hurry
    await page.press('[data-shoot]');
    await page.advance(4000);
    assert.equal(say(page, '#here .note'), `Take ${i + 1}. ${TAKES[i % TAKES.length].note}`);
  }
  for (const word of ['3', '2', '1']) assert.ok(page.words.has(word), word);
  assert.deepEqual(page.errors, []);
  const calm = await visit({ calm: true });
  await calm.press('[data-shoot]');
  assert.equal(say(calm, '#here .note'), `Take 1. ${TAKES[0].note}`);
  assert.ok(!calm.words.has('3'));
});

test('one scene that can\'t open doesn\'t close the others', async (t) => {
  const page = await visit({ before: ({ find }) => { find('.blaze').nodes = []; } });
  assert.equal(page.errors.length, 1);
  await page.press('.hill [data-copy]');
  assert.equal(page.copied.length, 1);
  await go(page, '.lineup');
  assert.ok(page.drawn(page.find('#here .scene')) > 0);
  t.diagnostic(String(page.errors[0]));
});

test('on the 404 page the raccoon has the rest of it', async () => {
  const layout = (element) => (element.matches('.camp') ? [0, 0, 1440, 900] : element.matches('canvas') ? [0, 420, 1440, 480] : undefined);
  for (const calm of [false, true]) {
    const page = browser('404.html', { layout, positioned: '.camp', fps: 10, calm });
    visits += 1;
    await import(`../public/js/lost.js?visit=${visits}`);
    await page.advance(1000);
    page.move(750, 780);
    await page.advance(1000);
    assert.deepEqual(page.errors, []);
    assert.ok(surrounds(page.sheet(page.find('canvas'))) > 0.8);
    assert.equal(page.idle, calm);
    assert.ok(page.layers(page.find('canvas')) <= 2);
  }
});
