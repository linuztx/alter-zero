import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { BLUES, surrounds } from '../testkit/crest.js';
import { AGENTS, COMMANDS } from '../public/js/facts.js';
import { INK } from '../public/js/paints.js';

// Where things are, near enough: left, top, width, height. The first line that fits an element counts.
const WIDE = {
  size: [1440, 900],
  places: [
    ['.fair, .sky', [0, 0, 1440, 8000]], ['.rider', [0, 0, 240, 280]],
    ['.gate, .wheel', [0, 0, 1440, 900]], ['.sign, .sign canvas', [72, 98, 770, 460]],
    ['#derby', [0, 900, 1440, 900]], ['#derby canvas', [72, 1190, 1160, 400]],
    ['#striker', [0, 1800, 1440, 1100]], ['#striker canvas', [72, 2100, 1160, 456]],
    ['#show', [0, 2900, 1440, 1150]], ['#show figure, .house', [72, 3150, 1160, 740]],
    ['.cloth, .shade', [222, 3190, 860, 584]], ['.crowd', [72, 3590, 1160, 300]],
    ['#bugs', [0, 4050, 1440, 750]], ['.pit, .pit canvas', [612, 4170, 620, 560]],
    ['#rides', [0, 4800, 1440, 850]], ['.chart', [72, 5080, 1160, 470]], ['.ride', [72, 5080, 620, 470]],
    ['[data-mode=master]', [712, 5080, 520, 108]], ['[data-mode=auto]', [712, 5188, 520, 134]],
    ['[data-mode=edit]', [712, 5322, 520, 108]], ['[data-mode=manual]', [712, 5430, 520, 108]],
    ['#tokens, .air', [0, 5650, 1440, 800]], ['.kiosk, .kiosk canvas', [832, 5780, 400, 560]],
    ['#closing', [0, 6450, 1440, 750]], ['.night', [0, 6890, 1440, 308]],
    ['#home', [0, 7200, 1440, 800]], ['.claw, .claw canvas', [812, 7316, 420, 604]],
  ],
};
const PHONE = {
  size: [390, 844],
  places: [
    ['.fair, .sky', [0, 0, 390, 11500]], ['.rider', [0, 0, 240, 280]],
    ['.gate, .wheel', [0, 0, 390, 1500]], ['.sign, .sign canvas', [20, 98, 350, 480]],
    ['#derby', [0, 1500, 390, 1000]], ['#derby canvas', [20, 1800, 350, 400]],
    ['#striker', [0, 2500, 390, 1300]], ['#striker canvas', [20, 2800, 350, 456]],
    ['#show', [0, 3800, 390, 1100]], ['#show figure, .house', [20, 4100, 350, 480]],
    ['.cloth, .shade', [42, 4140, 306, 348]], ['.crowd', [20, 4280, 350, 300]],
    ['#bugs', [0, 4900, 390, 1300]], ['.pit, .pit canvas', [20, 5500, 350, 440]],
    ['#rides', [0, 6200, 390, 1300]], ['.chart', [20, 6500, 350, 900]], ['.ride', [20, 6500, 350, 360]],
    ['[data-mode=master]', [20, 6880, 350, 134]], ['[data-mode=auto]', [20, 7014, 350, 160]],
    ['[data-mode=edit]', [20, 7174, 350, 134]], ['[data-mode=manual]', [20, 7308, 350, 134]],
    ['#tokens, .air', [0, 7500, 390, 1700]], ['.kiosk, .kiosk canvas', [20, 8500, 350, 560]],
    ['#closing', [0, 9200, 390, 1000]], ['.night', [0, 9850, 390, 308]],
    ['#home', [0, 10200, 390, 1300]], ['.claw, .claw canvas', [20, 10700, 350, 604]],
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
  const positioned = '.fair, .gate, .sign, section, figure, .cloth, .pit, .chart, .kiosk, footer, .claw';
  const page = browser('index.html', { width, height, layout, positioned, fps: 10, ...options });
  visits += 1;
  await import(`../public/js/main.js?visit=${visits}`);
  await page.advance(300);
  return page;
}

const say = (page, selector) => page.find(selector).textContent;
const pressed = (page, selector) => page.findAll(selector).filter((button) => button.getAttribute('aria-pressed') === 'true');

/** Scrolls to a part of the page and stays there a while. */
async function go(page, selector, ms = 600) {
  page.scrollTo(page.find(selector).getBoundingClientRect().top + page.scrollY - 100);
  await page.advance(ms);
}

for (const [name, place] of [['a wide window', WIDE], ['a phone', PHONE]]) {
  test(`on ${name}, every scene plays all the way down the page`, async () => {
    const page = await visit({ place });
    for (let y = 0; y < page.find('.fair').clientHeight; y += place.size[1] * 0.7) {
      page.scrollTo(y);
      page.move(place.size[0] * 0.4, place.size[1] * 0.5);
      await page.advance(1500);
    }
    assert.deepEqual(page.errors, []);
    for (const canvas of page.findAll('canvas')) {
      if (canvas.matches('.rider') && place === PHONE) continue;
      assert.ok(page.drawn(canvas) > 0, `nothing was drawn on ${canvas.getAttribute('class') || canvas.parentNode.getAttribute('class')}`);
    }
  });

  test(`on ${name}, every ride runs its whole course`, async () => {
    const page = await visit({ place });
    await go(page, '#rides');
    for (const mode of ['master', 'auto', 'edit', 'manual']) {
      await page.press(`[data-mode=${mode}]`);
      await page.advance(18000);
      assert.deepEqual(pressed(page, '[data-mode]').map((level) => level.dataset.mode), [mode]);
    }
    assert.deepEqual(page.errors, []);
    for (const said of ['Deployed.', 'Fine. Off you go.', 'Edited app.rs.', 'May I run the tests?', 'Yes']) {
      assert.ok(page.words.has(said), `nobody said "${said}"`);
    }
  });

  test(`on ${name}, Crest stands out wherever he turns up`, async () => {
    const page = await visit({ place });
    /** Most of the time, that is: the tower or a barrier may be in front of him for a moment. */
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
    // The claw machine is what the others are held to
    await go(page, '#home');
    await dark('.claw canvas');
    await go(page, '#derby');
    await dark('#derby canvas');
    await go(page, '#striker');
    await dark('#striker canvas');
    if (place === WIDE) await dark('.rider');
    await go(page, '#bugs');
    await page.press('.fix');
    await page.advance(1500);
    await dark('.pit canvas');
    await go(page, '#rides');
    for (const mode of ['master', 'auto', 'edit', 'manual']) {
      await page.press(`[data-mode=${mode}]`);
      await dark('.ride');
    }
    await go(page, '#closing');
    await dark('.night');
  });

  test(`on ${name} with less motion, the page rests, and still answers every button`, async () => {
    const page = await visit({ place, calm: true });
    await page.advance(5000);
    assert.ok(page.idle, 'something is still running');
    for (const button of page.findAll('button')) {
      await page.press(button);
      await page.advance(6000);
      assert.ok(page.idle, `still running after "${button.textContent || button.getAttribute('aria-label')}"`);
    }
    assert.deepEqual(page.errors, []);
  });
}

/** Where on the page the slide's own canvas has dots that `wanted` picks, in pixels across; nothing if it has none. */
function across(page, wanted) {
  const canvas = page.find('.rider');
  const { data, width } = page.sheet(canvas);
  const [, left] = canvas.style.transform.match(/^translate\((-?\d+)px/).map(Number);
  const columns = [...new Uint32Array(data.buffer)].flatMap((dot, i) => (wanted(dot) ? [left + (i % width) * 4] : []));
  return columns.length ? [Math.min(...columns), Math.max(...columns) + 4] : undefined;
}
const him = (dot) => BLUES.has(dot);
const beak = (dot) => dot === INK.R;

for (const width of [1000, 1440]) {
  test(`${width} pixels wide, all of the duck is on the page wherever he waits`, async () => {
    const places = [['.fair, .sky', [0, 0, width, 8000]], ...WIDE.places];
    const page = await visit({ place: { size: [width, 900], places } });
    for (let y = 0; y < 7100; y += 710) {
      page.scrollTo(y);
      await page.advance(3000);
      assert.ok(across(page, him) && across(page, beak), `he is behind the tower at ${y}`);
      assert.ok(across(page, Boolean)[1] <= width, `the duck is cut off at ${y}`);
    }
  });
}

test('the duck looks where he is going', async () => {
  const page = await visit();
  /** Which side of him its beak is, each time that both can be seen. */
  const sides = async (ms) => {
    const seen = new Set();
    for (let i = 0; i < ms; i += 100) {
      await page.advance(100);
      const [face, bill] = [across(page, him), across(page, beak)];
      if (face && bill) seen.add(bill[0] > face[0] ? 'right' : 'left');
    }
    return [...seen];
  };
  page.scrollTo(6000);
  assert.deepEqual(await sides(3000), ['right']);
  page.scrollTo(0);
  assert.deepEqual(await sides(800), ['left']);
  await page.advance(3000);
  assert.deepEqual(await sides(300), ['right'], 'he should turn round again once he is up');
});

test('both tickets hand out the command', async () => {
  const page = await visit();
  for (const ticket of page.findAll('.ticket')) {
    await page.press(ticket.querySelector('button[data-os=windows]'));
    await page.press(ticket.querySelector('.stub'));
    assert.equal(ticket.querySelector('.stub').textContent.trim(), 'Copied');
    await page.press(ticket.querySelector('button[data-os=unix]'));
    await page.advance(1000);
  }
  assert.deepEqual(page.copied, [COMMANDS.repository.windows, COMMANDS.repository.windows]);
  assert.deepEqual(page.errors, []);
});

test('the race waits to be seen, and is announced as it is run', async () => {
  const page = await visit();
  assert.equal(say(page, '#derby .note'), '');
  await go(page, '#derby', 1500);
  assert.match(say(page, '#derby .note'), /^Alter Zero is in\./);
  await page.advance(6000);
  assert.match(say(page, '#derby .note'), /^Measured from launch/);
  await page.press('[data-race=real]');
  await page.advance(200);
  assert.equal(say(page, '#derby .note'), '');
  await page.advance(2500);
  assert.match(say(page, '#derby .note'), /^That was all four of them\./);
  for (const agent of AGENTS) assert.ok(page.words.has(agent), agent);
});

test('whacking makes it worse, and finding the cause ends it', async () => {
  const page = await visit();
  await go(page, '#bugs', 1500);
  const holes = page.findAll('.hole');
  await page.press(holes[1]);
  await page.advance(400);
  assert.equal(say(page, '#bugs .note'), 'Got one. That makes 3.');
  await page.press('.fix');
  // One that was hit just before mustn't talk over him
  assert.equal(say(page, '#bugs .note'), 'Looking for where they come from…');
  await page.advance(2000);
  assert.equal(say(page, '#bugs .note'), 'One cause, one fix, no bugs.');
  assert.ok(page.words.has('0 bugs'));
  await page.press(holes[4]);
  assert.equal(say(page, '#bugs .note'), 'Nothing in there. It really is fixed.');
  await page.press('.fix');
  await page.advance(1000);
  assert.equal(say(page, '.fix'), 'Send Alter Zero down there');
  assert.ok(page.words.has('2 bugs'));
});

test('letting the bugs back in straight away is not undone by the fix that was under way', async () => {
  const page = await visit();
  await go(page, '#bugs');
  await page.press('.fix');
  await page.advance(300);
  await page.press('.fix');
  await page.advance(4000);
  assert.equal(say(page, '#bugs .note'), 'You asked for this.');
});

test('whoever stands in the light is told to sit down', async () => {
  const page = await visit();
  await go(page, '#show');
  const { left, top } = page.find('.cloth').getBoundingClientRect();
  const at = { clientX: left + 200, clientY: top + 100, pointerType: 'mouse' };
  page.move(at.clientX, at.clientY);
  page.find('#show figure').dispatch('pointermove', at);
  await page.advance(300);
  assert.ok(page.words.has('Down in front!'));
  // A finger only scrolls the page
  const phone = await visit({ place: PHONE });
  await go(phone, '#show');
  phone.find('#show figure').dispatch('pointermove', { ...at, clientX: 190, pointerType: 'touch' });
  await phone.advance(300);
  assert.ok(!phone.words.has('Down in front!'));
});

test('the reels change the picture and what is said over it', async () => {
  const page = await visit();
  const said = new Set();
  for (const reel of ['plan', 'dials', 'wide', 'picture']) {
    await page.press(`[data-reel=${reel}]`);
    assert.equal(page.find('.film').dataset.reel, reel);
    said.add(say(page, '.line'));
  }
  assert.equal(said.size, 4);
  assert.deepEqual(pressed(page, 'button[data-reel]').map((button) => button.dataset.reel), ['picture']);
});

test('every coin gets an answer that says how that provider is connected', async () => {
  const page = await visit();
  await go(page, '#tokens');
  const says = { sign: /Sign in once/, key: /Paste the key once/, own: /your own machine/, odd: /unofficially/, junk: /^A shirt button/ };
  for (const coin of page.findAll('[data-way]')) {
    await page.press(coin);
    await page.advance(1000);
    assert.match(say(page, '.till'), says[coin.dataset.way]);
    assert.ok(say(page, '.till').startsWith(coin.textContent.trim()), say(page, '.till'));
  }
});

test('the claw brings up what it hangs over', async () => {
  const page = await visit();
  await go(page, '.claw');
  await page.press('[data-claw=drop]');
  await page.advance(200);
  assert.equal(say(page, '.claw .note'), 'Steady…');
  await page.advance(4500);
  assert.match(say(page, '.claw .note'), /^(Crest|Bloom|Sprout|Twin|Skiter|Gem) is yours\. Try \/mascot\.$/);
});

test('one stall that can\'t open doesn\'t close the others', async (t) => {
  const page = browser('index.html', { fps: 10 });
  page.find('.kiosk').nodes = [];
  visits += 1;
  await import(`../public/js/main.js?visit=${visits}`);
  await page.advance(500);
  assert.equal(page.errors.length, 1);
  await page.press('.gate .stub');
  assert.equal(page.copied.length, 1);
  assert.ok(page.drawn(page.find('.night')) > 0);
  t.diagnostic(String(page.errors[0]));
});

test('the 404 page is the fair at night, with him sweeping up', async () => {
  const layout = (element) => (element.matches('.fair, .sky') ? [0, 0, 1440, 900] : element.matches('.night') ? [0, 592, 1440, 308] : undefined);
  for (const calm of [false, true]) {
    const page = browser('404.html', { layout, positioned: '.fair', fps: 10, calm });
    visits += 1;
    await import(`../public/js/closed.js?visit=${visits}`);
    await page.advance(1000);
    page.move(700, 700);
    await page.advance(1000);
    assert.deepEqual(page.errors, []);
    assert.ok(page.drawn(page.find('.night')) > 0 && page.drawn(page.find('.sky')) > 0);
    assert.equal(page.idle, calm);
  }
});
