import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { surrounds } from '../testkit/crest.js';
import { AGENTS, COMMANDS } from '../public/js/facts.js';
import { PARTS } from '../public/js/depths/porthole.js';
import { SAYS } from '../public/js/depths/tether.js';

// Where things are, near enough: left, top, width, height. The first line that fits an element counts.
const WIDE = {
  size: [1440, 900],
  places: [
    ['.dive, .water', [0, 0, 1440, 7950]], ['.bell', [0, 0, 260, 560]],
    ['.hero, .sea', [0, 0, 1440, 860]], ['h1', [72, 154, 900, 262]], ['.foam', [0, 214, 1440, 72]],
    ['#bench', [0, 860, 1440, 1140]], ['.ropes', [72, 1010, 1160, 640]],
    ['.whale', [0, 2020, 1440, 350]],
    ['#clear', [0, 2330, 1440, 950]], ['.glass', [496, 2460, 736, 760]], ['.brass', [472, 2436, 784, 808]], ['.glass img, .sight', [536, 2500, 656, 680]],
    ['#line', [0, 3280, 1440, 1080]], ['.tether', [72, 3620, 1160, 740]], ['.diver', [72, 3620, 400, 740]],
    ['[data-mode=manual]', [472, 3716, 760, 126]], ['[data-mode=edit]', [472, 3866, 760, 126]],
    ['[data-mode=auto]', [472, 4016, 760, 126]], ['[data-mode=master]', [472, 4166, 760, 126]],
    ['#dark', [0, 4360, 1440, 1480]], ['.cave', [0, 4720, 1440, 580]], ['.log, .portraits', [72, 5400, 1160, 400]],
    ['#air', [0, 5840, 1440, 640]], ['.helmet', [72, 5920, 560, 560]],
    ['#alone', [0, 6480, 1440, 560]], ['.post, .bottle', [692, 6544, 540, 440]], ['.letter', [882, 6574, 330, 366]],
    ['#install', [0, 7040, 1440, 910]], ['.bottom, .seabed', [0, 7510, 1440, 440]], ['.plug', [158, 7630, 132, 48]],
  ],
};
const PHONE = {
  size: [390, 844],
  places: [
    ['.dive, .water', [0, 0, 390, 11200]], ['.bell', [0, 0, 260, 560]],
    ['.hero, .sea', [0, 0, 390, 1330]], ['h1', [20, 116, 350, 262]], ['.foam', [0, 128, 390, 72]],
    ['#bench', [0, 1330, 390, 1900]], ['.ropes', [20, 1960, 350, 600]],
    ['.whale', [0, 3210, 390, 350]],
    ['#clear', [0, 3520, 390, 1300]], ['.glass', [14, 4320, 362, 374]], ['.brass', [-10, 4296, 410, 422]], ['.glass img, .sight', [44, 4350, 302, 314]],
    ['#line', [0, 4820, 390, 1300]], ['.tether', [20, 5140, 350, 980]], ['.diver', [20, 5140, 350, 340]],
    ['[data-mode=manual]', [20, 5480, 350, 126]], ['[data-mode=edit]', [20, 5630, 350, 126]],
    ['[data-mode=auto]', [20, 5780, 350, 150]], ['[data-mode=master]', [20, 5954, 350, 126]],
    ['#dark', [0, 6120, 390, 2000]], ['.cave', [0, 6460, 390, 580]], ['.log, .portraits', [20, 7140, 350, 960]],
    ['#air', [0, 8120, 390, 1200]], ['.helmet', [20, 8900, 350, 420]],
    ['#alone', [0, 9320, 390, 1080]], ['.post, .bottle', [20, 9800, 350, 560]], ['.letter', [112, 9820, 252, 500]],
    ['#install', [0, 10400, 390, 800]], ['.bottom, .seabed', [0, 10760, 390, 440]], ['.plug', [43, 10880, 132, 48]],
  ],
};

let visits = 0;

/** The page as a visitor finds it: the real index.html, with everything started. */
async function visit({ place = WIDE, ...options } = {}) {
  const known = new Map();
  const layout = (element) => {
    if (!known.has(element)) known.set(element, place.places.find(([selector]) => element.matches(selector))?.[1]);
    return known.get(element);
  };
  const [width, height] = place.size;
  const positioned = '.dive, .hero, h1, section, footer, .glass, .tether, .log, .post, .letter, .bottom';
  const page = browser('index.html', { width, height, layout, positioned, fps: 10, ...options });
  visits += 1;
  await import(`../public/js/main.js?visit=${visits}`);
  await page.advance(300);
  return page;
}

const say = (page, selector) => page.find(selector).textContent;
const pressed = (page, name) => page.findAll(`button[data-${name}]`).filter((button) => button.getAttribute('aria-pressed') === 'true').map((button) => button.dataset[name]);

/** Which letters can be read. */
const unrolled = (page) => page.findAll('.note').flatMap((note, i) => (note.hidden ? [] : [i]));

/** Scrolls to a part of the page and stays there a while. */
async function go(page, selector, ms = 600) {
  page.scrollTo(page.find(selector).getBoundingClientRect().top + page.scrollY - 100);
  await page.advance(ms);
}

for (const [name, place] of [['a wide window', WIDE], ['a phone', PHONE]]) {
  test(`on ${name}, every scene plays all the way down the page`, async () => {
    const page = await visit({ place });
    for (let y = 0; y < page.find('.dive').clientHeight; y += place.size[1] * 0.7) {
      page.scrollTo(y);
      page.move(place.size[0] * 0.4, place.size[1] * 0.5);
      await page.advance(1500);
    }
    assert.deepEqual(page.errors, []);
    for (const canvas of page.findAll('canvas')) assert.ok(page.drawn(canvas) > 0, `nothing was drawn on ${canvas.getAttribute('class')}`);
  });

  test(`on ${name} with less motion, the page rests, and still answers every button`, async () => {
    const page = await visit({ place, calm: true });
    await page.advance(5000);
    assert.ok(page.idle, 'something is still running');
    for (const button of page.findAll('button')) {
      await page.press(button);
      await page.advance(6000);
      assert.ok(page.idle, `still running after "${button.textContent}"`);
    }
    assert.deepEqual(page.errors, []);
  });

  test(`on ${name}, Crest stands out wherever he turns up`, async () => {
    const page = await visit({ place });
    const dark = async (selector) => {
      const looks = [];
      for (let i = 0; i < 12; i += 1) {
        await page.advance(300);
        const share = surrounds(page.sheet(page.find(selector)));
        if (share !== undefined) looks.push(share);
      }
      assert.ok(looks.length > 6, `he was hardly on ${selector}`);
      const usual = looks.sort((a, b) => a - b)[looks.length >> 1];
      assert.ok(usual > 0.85, `${selector}: only ${Math.round(usual * 100)}% of what is round him is dark`);
    };
    await go(page, '#bench');
    await dark('.bell');
    await go(page, '.tether');
    for (const mode of Object.keys(SAYS)) {
      await page.press(`[data-mode=${mode}]`);
      await dark('.diver');
    }
    await go(page, '.cave');
    await page.press('[data-who=crest]');
    await dark('.cave');
    await go(page, '.helmet');
    for (const air of ['tank', 'hose']) {
      await page.press(`[data-air=${air}]`);
      await dark('.helmet');
    }
  });

  test(`on ${name}, he speaks up in every mode`, async () => {
    const page = await visit({ place });
    await go(page, '.tether');
    for (const mode of Object.keys(SAYS)) {
      await page.press(`[data-mode=${mode}]`);
      await page.advance(2600 * SAYS[mode].length);
      assert.deepEqual(pressed(page, 'mode'), [mode]);
      for (const line of SAYS[mode]) assert.ok(page.words.has(line), `nobody said "${line}"`);
    }
    assert.deepEqual(page.errors, []);
  });
}

test('both boxes hand out the command, and the boat and the bell are pleased', async () => {
  const page = await visit();
  for (const box of page.findAll('[data-install]')) {
    await page.press(box.querySelector('button[data-os=windows]'));
    await page.press(box.querySelector('[data-copy]'));
    assert.equal(box.querySelector('[data-copy]').textContent.trim(), 'Copied');
    await page.press(box.querySelector('button[data-os=unix]'));
    await page.advance(1000);
  }
  assert.deepEqual(page.copied, [COMMANDS.repository.windows, COMMANDS.repository.windows]);
  assert.deepEqual(page.errors, []);
});

test('the ropes carry every agent, and each measurement has its own marks', async () => {
  const page = await visit();
  await go(page, '.ropes', 2000);
  for (const agent of AGENTS) assert.ok(page.words.has(agent), agent);
  for (const [metric, mark] of [['startup', '500 ms'], ['idle', '2.5%'], ['editing', '16%'], ['memory', '400 MiB']]) {
    await page.press(`[data-metric=${metric}]`);
    await page.advance(1000);
    assert.deepEqual(pressed(page, 'metric'), [metric]);
    assert.ok(page.words.has(mark), mark);
  }
});

test('the bell says how deep it is, and puts up a sign while he is out', async () => {
  const page = await visit();
  await page.advance(1000);
  assert.ok(page.words.has('9 m'), [...page.words].filter((word) => / m$/.test(word)).join());
  page.scrollTo(7950 - 900);
  await page.advance(12000);
  assert.ok(page.words.has('10,935 m'));
  assert.deepEqual(page.errors, []);
});

test('pointing at the picture, or at a button beside it, moves the sight', async () => {
  const page = await visit();
  await go(page, '.glass');
  const glass = page.find('.glass');
  const { left, top, width } = page.find('.glass img').getBoundingClientRect();
  const over = (part, type, pointerType) => {
    const [x0, y0, x1, y1] = PARTS[part].map((v) => (v * width) / 914);
    glass.dispatch(type, { clientX: left + (x0 + x1) / 2, clientY: top + (y0 + y1) / 2, pointerType });
  };
  assert.deepEqual(pressed(page, 'part'), ['picture']);
  over('list', 'pointermove', 'mouse');
  assert.deepEqual(pressed(page, 'part'), ['list']);
  // A finger that moves is scrolling the page, and one that taps is pointing
  over('step', 'pointermove', 'touch');
  assert.deepEqual(pressed(page, 'part'), ['list']);
  over('step', 'pointerdown', 'touch');
  assert.deepEqual(pressed(page, 'part'), ['step']);
  page.find('button[data-part=footer]').dispatch('mouseenter');
  assert.deepEqual(pressed(page, 'part'), ['footer']);
  await page.advance(500);
  assert.deepEqual(page.errors, []);
});

test('whoever is asked for by name is found by the light, and counted once', async () => {
  const page = await visit();
  await go(page, '.cave');
  assert.equal(say(page, '.caught'), 'Nobody caught yet');
  const everybody = page.findAll('[data-who]');
  assert.equal(everybody.length, 6);
  await page.press(everybody[0]);
  await page.press(everybody[0]);
  assert.equal(say(page, '.caught'), '1 of 6 caught in the light');
  await page.advance(3000);
  // The light is on him, so his name is over him, with what he guards
  assert.ok(page.words.has('Twin') && page.words.has('/fork'));
  for (const who of everybody.slice(1)) await page.press(who);
  assert.match(say(page, '.caught'), /^All six\. In the app, \/mascot /);
  assert.deepEqual(page.errors, []);
});

test('a light brought near enough catches somebody without being told', async () => {
  const page = await visit();
  await go(page, '.cave');
  const { left, top, width, height } = page.find('.cave').getBoundingClientRect();
  for (let x = 0.02; x < 1; x += 0.02) {
    page.move(left + width * x, top + height * 0.7);
    await page.advance(300);
  }
  assert.match(say(page, '.caught'), /^[1-6] of 6 caught in the light$|^All six/);
});

test('he breathes through the hose or the tank', async () => {
  const page = await visit();
  await go(page, '.helmet');
  assert.deepEqual(pressed(page, 'air'), ['hose']);
  assert.ok(page.words.has('CLOUD') && page.words.has('LOCAL'));
  await page.press('[data-air=tank]');
  await page.advance(1000);
  assert.deepEqual(pressed(page, 'air'), ['tank']);
  assert.deepEqual(page.errors, []);
});

test('each bottle brings up the next letter, one at a time', async () => {
  const page = await visit();
  await go(page, '.post');
  for (const [now, next] of [[0, 1], [1, 2], [2, 0]]) {
    await page.press('.throw');
    // In too much of a hurry
    await page.press('.throw');
    await page.advance(1000);
    assert.deepEqual(unrolled(page), [now]);
    await page.advance(4000);
    assert.deepEqual(unrolled(page), [next]);
  }
  assert.deepEqual(page.errors, []);
});

test('with less motion the next letter is simply there', async () => {
  const page = await visit({ calm: true });
  await page.press('.throw');
  assert.deepEqual(unrolled(page), [1]);
});

test('"Do not pull" does what everybody hopes, and says so to somebody who can\'t see it', async () => {
  const page = await visit();
  page.scrollTo(7950 - 900);
  await page.advance(1000);
  assert.equal(say(page, '.heard'), '');
  await page.press('.plug');
  await page.advance(4000);
  assert.ok(page.words.has('Put it back.'));
  assert.match(say(page, '.heard'), /Put it back\./);
  // It is coming back by itself
  await page.press('.plug');
  await page.advance(6500);
  assert.ok(page.words.has('Thank you.'));
  assert.match(say(page, '.heard'), /Thank you\./);
  assert.deepEqual(page.errors, []);
});

test('one scene that can\'t open doesn\'t close the others', async (t) => {
  const page = browser('index.html', { fps: 10 });
  page.find('.copper').nodes = [];
  visits += 1;
  await import(`../public/js/main.js?visit=${visits}`);
  await page.advance(500);
  assert.equal(page.errors.length, 1);
  await page.press('.hero [data-copy]');
  assert.equal(page.copied.length, 1);
  assert.ok(page.drawn(page.find('.seabed')) > 0);
  t.diagnostic(String(page.errors[0]));
});

test('on the 404 page there is only the dark, and a light to make sure with', async () => {
  const layout = (element) => (element.matches('.dive, .water') ? [0, 0, 1440, 900] : element.matches('.cave') ? [0, 320, 1440, 580] : undefined);
  for (const calm of [false, true]) {
    const page = browser('404.html', { layout, positioned: '.dive', fps: 10, calm });
    visits += 1;
    await import(`../public/js/lost.js?visit=${visits}`);
    await page.advance(1000);
    page.move(700, 700);
    await page.advance(1000);
    assert.deepEqual(page.errors, []);
    assert.ok(page.drawn(page.find('.cave')) > 0 && page.drawn(page.find('.water')) > 0);
    assert.deepEqual([...page.words], [], 'somebody is in there');
    assert.equal(page.idle, calm);
  }
});
