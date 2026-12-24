import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { Install } from '../public/js/install.js';
import { Page } from '../public/js/page.js';
import { COMMANDS, DOMAIN } from '../public/js/facts.js';

const PLACE = `<div data-install>
<button data-os="unix">Linux and macOS</button><button data-os="windows">Windows PowerShell</button>
<code data-os="unix">${COMMANDS.repository.unix}</code>
<code data-os="windows" hidden>${COMMANDS.repository.windows}</code>
<button data-copy><span>Copy</span></button>
</div>`;

/** A page that hands the command out in two places, as ours do. `page.taken` counts the copies. */
function visit(options) {
  const page = browser(`<html><body>${PLACE}${PLACE}</body></html>`, options);
  page.taken = 0;
  new Install(new Page(page.find('body')), () => { page.taken += 1; });
  return page;
}

const { unix, windows } = COMMANDS.repository;
const shown = (page) => page.findAll('code').filter((code) => !code.hidden).map((code) => code.textContent);
const pressed = (page) => page.findAll('button[data-os]').filter((button) => button.getAttribute('aria-pressed') === 'true').map((button) => button.dataset.os);

test('it hands out the command for the system it is open on', () => {
  assert.deepEqual(shown(visit()), [unix, unix]);
  assert.deepEqual(shown(visit({ platform: 'MacIntel' })), [unix, unix]);
  assert.deepEqual(shown(visit({ platform: 'Win32' })), [windows, windows]);
});

test('a system picked in one place is picked everywhere', async () => {
  const page = visit({ platform: 'Win32' });
  assert.deepEqual(pressed(page), ['windows', 'windows']);
  await page.press(page.findAll('button[data-os=unix]')[1]);
  assert.deepEqual(shown(page), [unix, unix]);
  assert.deepEqual(pressed(page), ['unix', 'unix']);
});

test('whatever else a page says about one system is only said to its visitors', async () => {
  const page = browser(`<html><body>${PLACE}<p><span data-os="unix">rm</span><span data-os="windows" hidden>del</span></p></body></html>`, { platform: 'Win32' });
  new Install(new Page(page.find('body')), () => {});
  const said = () => page.findAll('span[data-os]').filter((span) => !span.hidden).map((span) => span.textContent);
  assert.deepEqual(said(), ['del']);
  await page.press('button[data-os=unix]');
  assert.deepEqual(said(), ['rm']);
  assert.ok(page.findAll('button').every((button) => !button.hidden));
});

test('only the site\'s own address hands out the short commands', async () => {
  const page = visit({ host: DOMAIN });
  assert.deepEqual(shown(page), [COMMANDS.domain.unix, COMMANDS.domain.unix]);
  await page.press('[data-copy]');
  await page.press('button[data-os=windows]');
  await page.press('[data-copy]');
  assert.deepEqual(page.copied, [COMMANDS.domain.unix, COMMANDS.domain.windows]);
});

test('the button that copied says so for a while, and the other one doesn\'t', async () => {
  const page = visit();
  const [first, second] = page.findAll('[data-copy]');
  await page.press(second);
  assert.deepEqual(page.copied, [unix]);
  assert.equal(page.taken, 1);
  assert.deepEqual([first.textContent, first.dataset.copied], ['Copy', undefined]);
  assert.deepEqual([second.textContent, second.dataset.copied], ['Copied', 'true']);
  await page.advance(3000);
  assert.deepEqual([second.textContent, second.dataset.copied], ['Copy', 'false']);
});

test('where the browser won\'t copy, the command is selected and the button says which keys to press', async () => {
  for (const [platform, keys] of [['Linux x86_64', 'Press Ctrl+C'], ['MacIntel', 'Press Cmd+C']]) {
    const page = visit({ platform, clipboard: false });
    await page.press('[data-copy]');
    const button = page.find('[data-copy]');
    assert.deepEqual([button.textContent, button.dataset.copied], [keys, 'false']);
    assert.equal(page.selected, page.find('code[data-os=unix]'));
    assert.deepEqual([page.copied, page.taken, page.errors], [[], 0, []]);
  }
});
