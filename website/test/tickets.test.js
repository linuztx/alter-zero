// The ticket machine: sixteen ways to connect a model (public/js/ramen/tickets.js,
// makers.js, vending.js, queue.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { luminance, surrounds } from '../testkit/crest.js';
import { read } from '../testkit/repo.js';
import { places } from '../testkit/signs.js';
import { WIDTHS, dotOf, marginOf } from '../testkit/widths.js';
import { Page } from '../public/js/page.js';
import { INK } from '../public/js/paints.js';
import { Pix, ink } from '../public/js/pixels.js';
import { Stage } from '../public/js/stage.js';
import { Bill } from '../public/js/ramen/bill.js';
import { MAKERS, SMALL_PRINT } from '../public/js/ramen/makers.js';
import { capsWide } from '../public/js/ramen/letters.js';
import { line, queue } from '../public/js/ramen/queue.js';
import { Tickets } from '../public/js/ramen/tickets.js';
import { INVITES, SOLD, cabinet, lights, paper, slot, tray } from '../public/js/ramen/vending.js';

const NAMES = Object.keys(MAKERS);

test('there is a button for every provider the app ships with, by how one connects to it', () => {
  // Two are better known by a shorter name
  const short = { 'Agent Zero API': 'Agent Zero', 'ChatGPT Codex': 'ChatGPT' };
  const shipped = read('providers.toml').split(/^\[providers\.(?=\w+\]$)/m).slice(1).map((text) => {
    const own = text.split(/^\[/m)[0];
    const value = (key) => own.match(new RegExp(`^${key} = "([^"]*)"`, 'm'))?.[1];
    const auth = value('auth');
    const way = !auth ? 'key' : auth === 'optional_key' ? 'own' : /unofficial/.test(value('description')) ? 'odd' : 'sign';
    return `${way}: ${short[value('name')] ?? value('name')}`;
  });
  assert.deepEqual(Object.values(MAKERS).map(({ way, name }) => `${way}: ${name}`).toSorted(), shipped.toSorted());
  for (const { way, how } of Object.values(MAKERS)) assert.ok(SMALL_PRINT[way] && /\.$/.test(how), how);
});

test('each has a light of its own behind it, and can be read in front of it', () => {
  const colours = Object.values(MAKERS).map(({ colour }) => colour);
  assert.equal(new Set(colours).size, 16);
  for (const colour of colours) assert.ok((luminance(ink(colour)) + 0.05) / (luminance(ink('#170d1c')) + 0.05) > 6, colour);
});

/** How wide the machine is inside in a window of this width, in dots, as the style sheet has it. */
const insideOf = (width) => {
  const all = Math.min(1296, width - 2 * marginOf(width));
  if (width < 760) return Math.ceil((all + 20 - 40) / dotOf(width));
  return Math.ceil(((width <= 1240 ? all : Math.min(824, all - 40)) - 60) / dotOf(width));
};

test('the sign says who has been picked, in full, and then goes back to asking', () => {
  for (const width of WIDTHS) {
    const W = insideOf(width);
    const H = width < 760 ? 16 : 15;
    for (const name of NAMES) {
      const maker = MAKERS[name];
      const P = new Pix(W, H);
      lights(P, { maker, age: SOLD - 100, t: 5000 });
      const own = [...P.d.keys()].filter((i) => P.d[i] === ink(maker.colour)).map((i) => i % W);
      assert.ok(own.length > 40 && Math.min(...own) >= 3 && Math.max(...own) < W - 3, `${maker.name} doesn't fit the sign at ${width}`);
      if (capsWide(`1 X ${maker.name.toUpperCase()}`, 2) > W - 8) assert.equal(places(P, maker.name.toUpperCase()).length, 1);
      lights(P, { maker, age: Infinity, t: 0, still: true });
      assert.ok(P.d.includes(ink(maker.colour)), 'at rest it shows the choice');
    }
    const P = new Pix(W, H);
    lights(P, { maker: MAKERS.ollama, age: SOLD + 1, t: 9000 });
    assert.ok(!P.d.includes(ink(MAKERS.ollama.colour)) && P.d.includes(INVITES));
  }
});

test('the machine stands on two feet, with a dark window for its buttons and its name on top', () => {
  for (const [W, H] of [[206, 170], [106, 340], [94, 340]]) {
    const P = cabinet(W, H);
    assert.ok(luminance(P.at(W >> 1, H >> 1)) < 0.03, 'the buttons are on something dark');
    assert.ok(luminance(P.at(3, H >> 1)) > 0.3, 'its sides are bright');
    const foot = Array.from({ length: W }, (_, x) => Boolean(P.at(x, H - 1)));
    assert.deepEqual([foot[W >> 1], foot[14], foot[W - 15]], [false, true, true]);
    assert.ok([...P.d.slice(W * 5, W * 20)].filter((dot) => dot === INK.R).length > 60, 'no name on it');
  }
  const P = slot(26, 15);
  assert.ok(P.at(13, 4) && luminance(P.at(13, 3)) < 0.02);
});

test('a ticket has the colour of what was picked, and is notched where it is torn off', () => {
  const colour = ink('#36cbea');
  const P = paper(104, 76, 24, colour);
  assert.equal(P.at(50, 2), colour);
  for (const x of [0, 103]) {
    assert.equal(P.at(x, 24), 0, 'no notch');
    assert.ok(P.at(x, 18) && P.at(x, 30));
  }
  const dashes = Array.from({ length: 80 }, (_, i) => P.at(12 + i, 24) === INK.v);
  assert.ok(dashes.includes(true) && dashes.includes(false));
  // Paper all the way down, and a torn foot
  assert.ok(luminance(P.at(50, 40)) > 0.7);
  const foot = Array.from({ length: 104 }, (_, x) => Boolean(P.at(x, 75)));
  assert.ok(foot.includes(true) && foot.includes(false));
});

test('somebody has an arm in the tray, and a ticket comes past it', () => {
  const at = (age) => {
    const P = new Pix(110, 33);
    tray(P, { colour: ink('#a6d840'), age, t: 4000 });
    return P;
  };
  assert.ok(!at(Infinity).d.includes(ink('#a6d840')));
  assert.ok([300, 450, 600].some((age) => at(age).d.includes(ink('#a6d840'))));
});

test('whoever is at the front hands in a ticket and goes inside, and the next one is another', () => {
  const [first, second] = [line(1), line(2)];
  assert.equal(first[1], second[0], 'the line moves up by one');
  for (let sold = 1; sold < 12; sold += 1) assert.equal(new Set(line(sold)).size, 3);
  for (const W of [90, 113, 141]) {
    for (let age = 0; age < 2400; age += 60) {
      const P = new Pix(W, 45);
      queue(P, { colour: ink('#f4c22c'), sold: 3, age, t: 7000 + age });
      const dark = surrounds({ data: P.d, width: P.w }, { band: true });
      assert.ok(dark > 0.85, `${W} wide after ${age}: ${dark}`);
    }
  }
});

const SECTION = `<html><body><section><canvas class="ground"></canvas><div class="head"><h2>x</h2></div><div class="machine"><canvas class="cabinet"></canvas>
<div class="doze"><canvas class="dots"></canvas></div><div class="lights"><canvas class="dots"></canvas></div>
${NAMES.map((name) => `<button type="button" data-ticket="${name}" aria-pressed="${name === 'chatgpt'}"></button>`).join('')}
<div class="coins"><canvas></canvas></div><div class="tray"><canvas class="dots"></canvas></div></div>
<div class="stub"><canvas></canvas><p><span data-number>Ticket 017</span></p><p data-name>ChatGPT</p><p data-how>${MAKERS.chatgpt.how}</p><p data-small>${SMALL_PRINT.sign}</p></div>
<div class="line"><canvas class="dots"></canvas></div></section></body></html>`;

/** The whole section at 1440 pixels, as big as its style sheet makes it. */
const BOXES = {
  SECTION: [0, 0, 1440, 1000], '.head': [72, 48, 1296, 110], '.machine': [72, 260, 824, 640], '.doze': [600, 120, 108, 72],
  '.lights': [102, 286, 764, 60], '.coins': [760, 420, 98, 60], '.tray': [540, 700, 420, 132],
  '.stub': [936, 400, 432, 304], '[data-name]': [964, 505, 376, 36], '.line': [936, 716, 432, 180],
};

function open(options = {}) {
  const page = browser(SECTION, { positioned: 'section, .stub, .machine', layout: (el) => (Object.entries(BOXES).find(([selector]) => el.matches(selector.toLowerCase())) ?? [null, [0, 0, 1440, 900]])[1], ...options });
  const bill = new Bill();
  new Tickets(new Page(page.find('section'), new Stage()), page.find('section'), bill);
  return { page, bill, says: () => ['number', 'name', 'how', 'small'].map((name) => page.find(`[data-${name}]`).textContent) };
}

test('a press sells a ticket: the paper, the number and the bill all say so', async () => {
  const { page, bill, says } = open();
  await page.advance(100);
  assert.deepEqual(says(), ['Ticket 017', 'ChatGPT', MAKERS.chatgpt.how, SMALL_PRINT.sign]);
  assert.equal(bill.tickets, 0);
  assert.equal(page.find('.stub').dataset.flip, undefined, 'nothing drops in before somebody has pressed');
  await page.press('[data-ticket="muse"]');
  assert.deepEqual(says(), ['Ticket 018', 'Meta Muse', MAKERS.muse.how, SMALL_PRINT.odd]);
  assert.equal(bill.tickets, 1);
  assert.deepEqual(page.findAll('[aria-pressed="true"]').map((button) => button.dataset.ticket), ['muse']);
  // It drops in once more each time, so the style sheet has two names for that
  const { flip } = page.find('.stub').dataset;
  await page.press('[data-ticket="muse"]');
  assert.equal(says()[0], 'Ticket 019');
  assert.deepEqual([flip, page.find('.stub').dataset.flip], ['b', 'a']);
  await page.advance(6000);
  assert.deepEqual(page.errors, []);
});

test('with less motion there is a ticket all the same, and then the page rests', async () => {
  const { page, says } = open({ calm: true });
  await page.advance(300);
  assert.ok(page.idle);
  await page.press('[data-ticket="ollama"]');
  await page.advance(300);
  assert.equal(says()[1], 'Ollama');
  assert.ok(page.idle);
});

test('the paper and the machine follow their panels when the window changes', async () => {
  const boxes = structuredClone(BOXES);
  const { page } = open({ layout: (el) => (Object.entries(boxes).find(([selector]) => el.matches(selector.toLowerCase())) ?? [null, [0, 0, 1440, 900]])[1] });
  await page.advance(200);
  const size = (selector) => [page.find(selector).width, page.find(selector).height];
  assert.deepEqual([size('.stub canvas'), size('.cabinet')], [[108, 76], [206, 160]]);
  boxes['.stub'][2] = 360;
  boxes['.machine'][2] = 700;
  page.resize(1300, 900);
  await page.advance(200);
  assert.deepEqual([size('.stub canvas'), size('.cabinet')], [[90, 76], [175, 160]]);
});
