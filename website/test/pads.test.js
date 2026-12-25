// The benchmark: four rockets and one button (public/js/moon/pads.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { AGENTS, BENCH } from '../public/js/facts.js';
import { Mission } from '../public/js/moon/mission.js';
import { HOME, Pads, figure, flight, noteFor, times } from '../public/js/moon/pads.js';
import { Page } from '../public/js/page.js';
import { NIGHT } from '../public/js/paints.js';
import { Stage } from '../public/js/stage.js';
import { browser } from '../testkit/browser.js';
import { BLUES, surrounds } from '../testkit/crest.js';

const METRICS = Object.keys(BENCH);

test('every figure is written as it was measured', () => {
  assert.deepEqual(AGENTS.map((_, i) => figure('startup', i)), ['19 ms', '338 ms', '381 ms', '505 ms']);
  assert.deepEqual(AGENTS.map((_, i) => figure('memory', i)), ['12.30 MiB', '296.24 MiB', '195.90 MiB', '445.78 MiB']);
  assert.equal(figure('idle', 0), '0.000%');
  assert.equal(figure('editing', 3), '16.824%');
});

test('each rocket leaves when the agent on board is ready, and comes back once the last one has left', () => {
  for (const slow of [1, 10]) {
    BENCH.startup.values.forEach((ms, i) => {
      const trip = times(i, slow);
      assert.equal(trip.leaves, ms * slow);
      const at = (T) => flight(T, trip, 200);
      assert.deepEqual(at(-1), { up: 0, burns: 0 });
      assert.equal(at(trip.leaves - 1).up, 0);
      assert.equal(at(trip.leaves - 1).burns, 0);
      const [soon, later] = [at(trip.leaves + 200), at(trip.leaves + 800)];
      assert.ok(soon.burns === 1 && soon.up > 0 && later.up > soon.up * 8, 'it gathers speed');
      assert.ok(at(trip.back + 100).up < at(trip.back + 10).up, 'then it comes down');
      assert.deepEqual(at(HOME * 20), { up: 0, burns: 0 }, 'and stands where it stood');
      if (i) assert.ok(trip.back > times(3, slow).leaves);
    });
    // His is up and down again before anybody else has moved, unless it is at real speed
    if (slow === 10) assert.ok(times(0, slow).back < times(1, slow).leaves);
  }
});

test('the note says what is compared, and how it went', () => {
  assert.match(noteFor({ metric: 'startup' }), /ten times slower than life/);
  assert.match(noteFor({ metric: 'startup', ran: 'slow' }), /before the second one moved/);
  assert.match(noteFor({ metric: 'startup', ran: 'real' }), /real speed/);
  assert.match(noteFor({ metric: 'memory' }), /to scale/);
  assert.match(noteFor({ metric: 'idle', ran: 'slow' }), /nobody asks for anything/);
  assert.match(noteFor({ metric: 'editing' }), /while you type/);
});

/** The section in a window of 1440 or 390 pixels, laid out as the page does it. */
const WIDE = { stage: [72, 300, 1296, 452], deck: [72, 672, 1296, 80], pads: [0, 338, 676, 1014].map((x) => [72 + x, 672, 282, 80]), air: [0, 0, 1440, 752] };
const PHONE = { stage: [4, 200, 382, 404], deck: [4, 526, 382, 78], pads: [0, 97, 194, 291].map((x) => [4 + x, 526, 91, 78]), air: [0, 0, 390, 900] };
const MARKUP = `<html><body><div class="moon"><section id="pads">
  <div class="scene ground"><canvas class="dots"></canvas></div>
  <div class="air"><div class="scene"><canvas class="dots"></canvas></div><div class="in"><h2>Four rockets</h2><p class="intro"></p>
  <div class="tabs">${METRICS.map((metric) => `<button data-metric="${metric}" aria-pressed="false"></button>`).join('')}</div>
  <div class="ctl" data-for="startup"><button data-launch="slow">Launch</button><button data-launch="real">At real speed</button></div>
  <div class="ctl" data-for="editing" hidden><input class="field" type="text" placeholder="Type anything"></div>
  <p class="note" data-note></p>
  <div class="stage"><div class="deck">${AGENTS.map((name) => `<div class="pad"><b>${name}</b><span class="figure"></span></div>`).join('')}</div></div></div></div>
  <div class="plan"></div></section></div></body></html>`;

function open({ width = 1440, calm = false } = {}) {
  const at = width < 760 ? PHONE : WIDE;
  const page = browser(MARKUP, {
    width, height: 900, calm, layout: (element) => {
      if (element.classList.contains('pad')) return at.pads[page.findAll('.pad').indexOf(element)];
      for (const name of ['deck', 'stage']) if (element.classList.contains(name)) return at[name];
      if (element.closest('.air') && element.closest('.scene')) return at.air;
      if (element.closest('.in')) return [72, 40, 400, 60];
      return at.air;
    },
  });
  const mission = new Mission();
  const pads = new Pads(new Page(page.find('.moon'), new Stage()), page.find('#pads'), mission);
  const says = () => page.findAll('.figure').map((words) => words.textContent);
  const sheet = () => page.sheet(page.find('.air canvas'));
  return { page, mission, pads, says, sheet, note: () => page.find('[data-note]').textContent };
}

/** How many rows of the sheet have something in them over the middle of each pad, down to its top. */
const heights = (sheet, width) => {
  const [at, s] = width < 760 ? [PHONE, 3] : [WIDE, 4];
  const dots = new Uint32Array(sheet.data.buffer);
  return at.pads.map(([x, y, w]) => {
    const [mid, foot] = [Math.round((x + w / 2) / s), Math.round(y / s) - 6];
    let n = 0;
    while (foot - n > 0 && dots[(foot - n) * sheet.width + mid]) n += 1;
    return n;
  });
};

test('pressing the button sends them off, counts while they wait, and ends on what was measured', async () => {
  const { page, mission, says, note } = open();
  await page.advance(200);
  const measured = says();
  assert.deepEqual(measured, AGENTS.map((_, i) => figure('startup', i)));
  await page.press('[data-launch=slow]');
  await page.advance(1500);
  const [mine, ...others] = says();
  assert.equal(mine, '19 ms');
  for (const other of others) assert.match(other, /^1[234]\d ms$/);
  await page.advance(12000);
  assert.deepEqual(says(), measured);
  assert.match(note(), /before the second one moved/);
  assert.equal(mission.launches, 1);
  assert.equal(page.find('[data-launch=slow]').textContent, 'Launch again');
  await page.press('[data-launch=real]');
  await page.advance(2000);
  assert.match(note(), /That was real speed/);
  assert.deepEqual(page.errors, []);
});

test('by memory, all four rockets are to scale', async () => {
  for (const width of [1440, 390]) {
    const { page, says, sheet } = open({ width });
    await page.advance(100);
    await page.press('[data-metric=memory]');
    await page.advance(2500);
    assert.deepEqual(says(), AGENTS.map((_, i) => figure('memory', i)));
    const [, codex, claude, open3] = heights(sheet(), width);
    const [, a, b, c] = BENCH.memory.values;
    assert.ok(Math.abs(codex / open3 - a / c) < 0.06, `${codex} to ${open3} at ${width}`);
    assert.ok(Math.abs(claude / open3 - b / c) < 0.06, `${claude} to ${open3} at ${width}`);
    assert.ok(page.find('.ctl[data-for=startup]').hidden, 'and nothing to launch');
  }
});

test('while you type, the engines burn as much as they were measured to', async () => {
  const { page, sheet, says } = open();
  await page.advance(100);
  await page.press('[data-metric=editing]');
  await page.advance(9100);
  const field = page.find('.field');
  assert.ok(!field.closest('[hidden]'));
  field.value = 'a';
  field.dispatch('input', {});
  await page.advance(120);
  // How many rows of flame hang under the engine over each pad: it ends 20 dots under the top of the stage
  const flames = () => {
    const own = sheet();
    const dots = new Uint32Array(own.data.buffer);
    return WIDE.pads.map(([x, , w]) => {
      let n = 0;
      while (dots[(75 + 20 + n) * own.width + Math.round((x + w / 2) / 4)]) n += 1;
      return n;
    });
  };
  const { idle: { values: idle }, editing: { values: busy } } = BENCH;
  const inScale = (got, values) => {
    const most = flames.most;
    got.forEach((rows, i) => assert.ok(Math.abs(rows - (values[i] / Math.max(...busy)) * most) < 3.5, `${rows} rows for ${values[i]}% of ${most}`));
  };
  [flames.most] = flames().slice(3);
  assert.ok(flames.most > 40, `${flames.most}`);
  inScale(flames(), busy);
  await page.advance(3000);
  inScale(flames(), idle);
  assert.deepEqual(says(), AGENTS.map((_, i) => figure('editing', i)));
});

test('until somebody types, the page does it for them, in the grey of a field that is empty', async () => {
  const { page } = open();
  await page.advance(100);
  await page.press('[data-metric=editing]');
  await page.advance(1500);
  assert.match(page.find('.field').getAttribute('placeholder'), /^why does/);
  page.find('.field').value = 'mine';
  page.find('.field').dispatch('input', {});
  const last = page.find('.field').getAttribute('placeholder');
  await page.advance(1000);
  assert.equal(page.find('.field').getAttribute('placeholder'), last);
});

test('Crest can be seen in every comparison', async () => {
  for (const width of [1440, 390]) {
    const { page, sheet } = open({ width });
    await page.advance(300);
    for (const metric of METRICS) {
      await page.press(`[data-metric=${metric}]`);
      await page.advance(1500);
      const own = sheet();
      const dots = new Uint32Array(own.data.buffer).map((dot) => dot || NIGHT[0]);
      // On a phone his pad has only room for the magnifying glass
      if (width < 760 && metric === 'memory') continue;
      assert.ok(dots.some((dot) => BLUES.has(dot)), `${metric} at ${width}: he is not there`);
      assert.ok(surrounds({ data: new Uint8ClampedArray(dots.buffer), width: own.width }) > 0.8, `${metric} at ${width}`);
    }
  }
});

test('with Reduce Motion one press shows the end of it, and nothing is booked', async () => {
  const { page, says, note, mission } = open({ calm: true });
  await page.advance(300);
  assert.ok(page.idle);
  await page.press('[data-launch=slow]');
  await page.advance(300);
  assert.deepEqual(says().slice(0, 2), ['19 ms', '338 ms']);
  assert.match(note(), /before the second one moved/);
  assert.equal(mission.launches, 1);
  assert.ok(page.idle);
});
