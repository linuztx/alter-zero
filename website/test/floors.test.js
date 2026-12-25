import test from 'node:test';
import assert from 'node:assert/strict';
import { COMMANDS } from '../public/js/facts.js';
import { CHESTS } from '../public/js/dungeon/loot.js';
import { Board, FINDS } from '../public/js/dungeon/map.js';
import { OILS } from '../public/js/dungeon/oils.js';
import { FLOORS } from '../public/js/dungeon/run.js';
import { go, pressed, says, shown, told, visit } from '../testkit/visit.js';

test('both boards hand out the command, and the line at the foot says what they picked up', async () => {
  const page = await visit();
  for (const board of page.findAll('[data-install]')) {
    await page.press(board.querySelector('button[data-os=windows]'));
    await page.press(board.querySelector('[data-copy]'));
    assert.equal(board.querySelector('[data-copy]').textContent.trim(), 'Copied');
    await page.press(board.querySelector('button[data-os=unix]'));
    await page.advance(1000);
  }
  assert.deepEqual(page.copied, [COMMANDS.repository.windows, COMMANDS.repository.windows]);
  assert.equal(told(page), 'You pick up: one line of shell. It is not cursed.');
  assert.deepEqual(page.errors, []);
});

test('how to let him go again is said for the system that was picked', async () => {
  const page = await visit();
  const [unix, windows] = page.findAll('.bye [data-os]');
  assert.deepEqual([unix.hidden, windows.hidden], [false, true]);
  await page.press('button[data-os=windows]');
  assert.deepEqual([unix.hidden, windows.hidden], [true, false]);
});

test('the bug at the entrance can be fixed, and put back', async () => {
  const page = await visit();
  await page.press('[data-fix]');
  await page.advance(4000);
  assert.deepEqual([says(page, '[data-fix]'), says(page, '[data-tally=bugs]')], ['Put it back', '1']);
  assert.equal(says(page, '#top [data-note]'), 'It was one missing semicolon. It says it is sorry.');
  assert.match(told(page), /^The bug falls apart/);
  await page.press('[data-fix]');
  await page.advance(2000);
  assert.deepEqual([says(page, '[data-fix]'), says(page, '[data-tally=bugs]')], ['Fix the bug', '0']);
  assert.deepEqual(page.errors, []);
});

test('the lever lifts the doors, slowly or as fast as it really goes, and each measurement has its own hall', async () => {
  const page = await visit();
  await go(page, '.stage');
  const note = () => says(page, '#doors [data-note]');
  const notes = [note()];
  for (const metric of ['memory', 'idle', 'editing']) {
    await page.press(`[data-tab=${metric}]`);
    await page.advance(1500);
    assert.deepEqual(pressed(page, 'tab'), [metric]);
    notes.push(note());
  }
  assert.equal(new Set(notes).size, 4);
  // The lever is in the first hall, wherever it is pulled from
  await page.press('[data-pull=slow]');
  assert.deepEqual(pressed(page, 'tab'), ['startup']);
  await page.advance(4500);
  assert.match(told(page), /^You pull the lever/);
  await page.advance(1500);
  assert.match(told(page), /^The last door is up/);
  await page.press('[data-pull=real]');
  await page.advance(1000);
  assert.match(told(page), /^All four doors, at real speed/);
  assert.match(note(), /19 ms for him, half a second for the last/);
  assert.deepEqual(page.errors, []);
});

test('whatever is opened is described, and named on its chest from then on', async () => {
  const page = await visit();
  await go(page, '.chest');
  let open = 1;
  for (const [i, what] of CHESTS.entries()) {
    const label = () => says(page, `[data-chest=${what}] span`);
    if (what !== 'map') {
      assert.equal(label(), `Chest ${i + 1}`);
      open += 1;
    }
    await page.press(`[data-chest=${what}]`);
    assert.deepEqual([pressed(page, 'chest'), shown(page, '.card', 'card')], [[what], [what]]);
    assert.notEqual(label(), `Chest ${i + 1}`);
    assert.equal(says(page, '#chests [data-note]'), `${open} of 14 open.`);
    await page.advance(300);
  }
  assert.equal(says(page, '[data-tally=chests]'), '14');
  assert.match(told(page), /^That was the last one/);
  await page.press('[data-unlock]');
  assert.deepEqual([says(page, '[data-tally=chests]'), says(page, '[data-unlock]')], ['1', 'Open them all']);
  await page.press('[data-unlock]');
  await page.advance(3000);
  assert.deepEqual([says(page, '[data-tally=chests]'), says(page, '[data-unlock]')], ['14', 'Close them all']);
  assert.deepEqual(page.errors, []);
});

test('a fight is told line by line, and with less motion it is all there', async () => {
  const page = await visit();
  await go(page, '.ring');
  for (const [i, foe] of ['one', 'two', 'three'].entries()) {
    await page.press(`[data-foe=${foe}]`);
    for (const [selector, name] of [['.beast', 'beast'], ['.tale', 'tale'], ['.entry-for', 'entry']]) assert.deepEqual(shown(page, selector, name), [foe]);
    // What is about to be said waits in the composer
    const asked = says(page, `[data-tale=${foe}] .you`);
    assert.deepEqual([says(page, '[data-draft]'), page.find('.leaf').dataset.on, says(page, '[data-fight]')], [asked, 'true', 'Send him in']);
    await page.press('[data-fight]');
    const step = () => Number(page.find('.pit .screen').dataset.step);
    assert.deepEqual([step(), says(page, '[data-draft]'), page.find('.leaf').dataset.on], [1, '', 'false']);
    let last = 1;
    for (let ms = 0; ms < 7000; ms += 200) {
      await page.advance(200);
      assert.ok(step() - last <= 1 || ms > 3000, 'it was all said at once');
      last = step();
    }
    assert.equal(last, 8);
    assert.equal(page.find('.busy').dataset.on, 'false');
    assert.deepEqual([says(page, '[data-fight]'), says(page, '[data-tally=bugs]')], ['Fight it again', String(i + 1)]);
  }
  // Somebody who turns to another monster in the middle of a fight has left that one
  await page.press('[data-fight]');
  await page.advance(1000);
  await page.press('[data-foe=one]');
  await page.advance(8000);
  assert.equal(page.find('.pit .screen').dataset.step, '0');
  assert.deepEqual(page.errors, []);

  const calm = await visit({ calm: true });
  await calm.press('[data-foe=two]');
  await calm.press('[data-fight]');
  assert.deepEqual([calm.find('.pit .screen').dataset.step, says(calm, '[data-tally=bugs]')], ['8', '1']);
});

test('each key turns, asks or is looked at, by the mode he is in', async () => {
  const page = await visit();
  await go(page, '.keys');
  const open = () => shown(page, '.guard [data-show]', 'show').filter((part) => /^ask/.test(part));
  const try_ = async (mode, key) => {
    await page.press(`[data-mode=${mode}]`);
    await page.press(`[data-key=${key}]`);
  };
  const PROMPT = { change: 'askChange', run: 'askRun', rm: 'askRm' };
  for (const [mode, asks] of [['manual', ['change', 'run', 'rm']], ['edit', ['run', 'rm']], ['auto', []], ['master', []]]) {
    for (const key of ['read', 'change', 'run', 'rm']) {
      await try_(mode, key);
      assert.deepEqual(open(), asks.includes(key) ? [PROMPT[key]] : [], `${key} in ${mode}`);
      if (asks.includes(key)) assert.equal(says(page, `[data-key=${key}] .aside`), '(asks you)');
      await page.advance(3000);
      assert.equal(says(page, '[data-mode-name]'), `⏵⏵ ${mode}`);
      assert.equal(page.find('[data-restore]').hidden, !(mode === 'master' && key === 'rm'));
    }
  }
  // The owl takes a moment, and lets the tests through but not the rest
  await try_('auto', 'run');
  assert.equal(told(page), 'The owl reads it twice.');
  await page.advance(2000);
  assert.match(told(page), /^The owl nods/);
  await page.press('[data-key=rm]');
  await page.advance(2000);
  assert.match(told(page), /^The owl has seen that one before/);
  assert.equal(says(page, '[data-tally=bugs]'), '0');
  assert.deepEqual(page.errors, []);
});

test('all three answers to each question do what they say, and leave the keyboard somewhere', async () => {
  const page = await visit();
  await go(page, '.keys');
  for (const key of ['change', 'run', 'rm']) {
    for (const answer of ['yes', 'always', 'no']) {
      await page.press('[data-mode=manual]');
      await page.press(`[data-key=${key}]`);
      const prompt = page.findAll('.guard .ask').find(({ dataset }) => dataset.on === 'true');
      await page.press(prompt.querySelector(`[data-say=${answer}]`));
      await page.advance(500);
      const lost = key === 'rm' && answer !== 'no';
      assert.equal(page.find('.keys').dataset.gone, String(lost));
      assert.equal(page.focused, page.find(lost ? '[data-restore]' : `[data-key=${key}]`));
      if (lost) {
        await page.press('[data-restore]');
        assert.equal(page.focused, page.find('[data-key=rm]'));
        assert.deepEqual(pressed(page, 'mode'), ['auto']);
      } else if (answer === 'always') {
        // It isn't asked again
        await page.press(`[data-key=${key}]`);
        assert.equal(page.findAll('.guard .ask').filter(({ dataset }) => dataset.on === 'true').length, 0, key);
        assert.deepEqual(pressed(page, 'mode'), [key === 'change' ? 'edit' : 'manual']);
      }
    }
  }
  assert.equal(says(page, '[data-run=homes]'), '2');
  assert.deepEqual(page.errors, []);
});

test('the map can be searched alone or together, and the page says which was faster', async () => {
  const page = await visit();
  await go(page, '.map');
  const turns = (kind) => says(page, `[data-turns=${kind}]`);
  const before = says(page, '#party [data-note]');
  assert.deepEqual([turns('alone'), turns('split')], ['–', '–']);
  await page.press('[data-send=split]');
  await page.advance(1000);
  assert.ok(Number(turns('split')) > 0);
  await page.advance(20000);
  assert.equal(says(page, '#party [data-note]'), before);
  await page.press('[data-send=alone]');
  await page.advance(1500);
  assert.ok(shown(page, '.finds li', 'find').length < 8, 'the map is dark again for the next one');
  await page.advance(40000);
  assert.deepEqual(shown(page, '.finds li', 'find'), Object.keys(FINDS));
  assert.ok(Number(turns('alone')) > 3 * Number(turns('split')), `${turns('alone')} alone, ${turns('split')} together`);
  assert.equal(says(page, '#party [data-note]'), `Same map, same eight places. Alone it takes ${turns('alone')} turns, together ${turns('split')}.`);
  assert.match(says(page, '[data-run=map]'), /^(9\d|100)%$/);
  assert.deepEqual(page.errors, []);
});

test('he walks where the map is pressed, and a step for each arrow key', async () => {
  const page = await visit();
  await go(page, '.map');
  const percent = () => Number(says(page, '[data-run=map]').slice(0, -1));
  // Somewhere far from where he starts
  const board = new Board('wide');
  const [to] = [...board.finds.keys()].sort((a, b) => board.way(board.start, b).length - board.way(board.start, a).length);
  const { left, top, width, height } = page.find('.map').getBoundingClientRect();
  const began = percent();
  await page.press('.map', [left + ((to % board.columns) + 0.5) * (width / board.columns), top + (Math.floor(to / board.columns) + 0.5) * (height / board.rows)]);
  await page.advance(20000);
  assert.ok(percent() > began, `${percent()}% from ${began}%`);
  assert.deepEqual(shown(page, '.finds li', 'find').includes(board.finds.get(to)), true);
  assert.equal(told(page), `${FINDS[board.finds.get(to)]} parses a date here. By hand.`);

  // From the start of a new map, the keys take him out of the first room
  const other = await visit();
  await go(other, '.map');
  const way = board.way(board.start, to);
  let at = board.start;
  const keys = { [-1]: 'ArrowLeft', 1: 'ArrowRight', [-board.columns]: 'ArrowUp', [board.columns]: 'ArrowDown' };
  for (const next of way) {
    assert.ok(other.key('.map', keys[next - at]), 'the page would scroll under him');
    at = next;
  }
  assert.ok(shown(other, '.finds li', 'find').includes(board.finds.get(to)));
  // Any other key, and an arrow with something held down, are the browser's own
  assert.equal(other.key('.map', 'Tab'), false);
  assert.equal(other.key('.map', 'ArrowLeft', { altKey: true }), false);
  assert.deepEqual([...page.errors, ...other.errors], []);
});

test('every oil says what it is, and burns', async () => {
  const page = await visit();
  await go(page, '.hearth');
  for (const [key, { name, note }] of Object.entries(OILS).reverse()) {
    await page.press(`[data-oil=${key}]`);
    await page.advance(700);
    assert.deepEqual([pressed(page, 'oil'), says(page, '[data-oil-name]'), says(page, '[data-oil-note]')], [[key], name, note]);
  }
  await page.advance(4000);
  assert.deepEqual(page.errors, []);
});

test('somebody who does everything keeps the main branch, and can go round again', async () => {
  const page = await visit();
  await page.press('[data-fix]');
  for (const foe of ['one', 'two', 'three']) {
    await page.press(`[data-foe=${foe}]`);
    await page.press('[data-fight]');
    await page.advance(7000);
  }
  await page.press('[data-unlock]');
  await go(page, '.map');
  await page.press('[data-send=alone]');
  await page.advance(40000);
  await go(page, '.meadow', 3000);
  const cell = (name) => says(page, `[data-run=${name}]`);
  assert.deepEqual(['bugs', 'chests', 'homes', 'rank', 'again'].map(cell), ['4 of 4', '14 of 14', '0', 'Keeper of the main branch.', 'Go round again']);
  assert.equal(page.find('[data-run=again]').getAttribute('href'), '#doors');
  assert.equal(says(page, '.where'), 'Outside');
  assert.equal(told(page), FLOORS.at(-1));
  assert.ok(page.words.has('daylight!'));
  assert.deepEqual(page.errors, []);
});

test('a scene that can\'t open doesn\'t close the others', async () => {
  const page = await visit({ before: ({ find }) => { find('#chests').nodes = []; } });
  assert.equal(page.errors.length, 1);
  await go(page, '.ring', 1000);
  await page.press('[data-fight]');
  await page.press('[data-copy]');
  assert.equal(page.copied.length, 1);
  assert.equal(page.find('.pit .screen').dataset.step, '1');
  assert.equal(page.errors.length, 1);
});
