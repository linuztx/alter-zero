// What the website's script adds to its pages (docs/distribution/telemetry.md
// *The website*): keys, the theme, the chart's readout and the preview. It
// runs here on the markup the server really renders.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { html } from '../src/html.js';
import { renderPage } from '../src/page.js';
import { THEMES } from '../src/site-style.js';
import { open } from './dom.js';

const KEY = 'alter-zero-telemetry-theme';
const shell = (body = html`<h1>Hi</h1>`) => renderPage({ title: 'x', here: 'overview', nonce: 'n', body });

test('the theme that was picked is the one that opens, and a bad one is the default', () => {
  for (const [theme] of THEMES) {
    assert.equal(open(shell(), { saved: { [KEY]: theme } }).document.documentElement.dataset.theme, theme);
  }
  for (const saved of ['', 'removed-theme', '__proto__', 'constructor', '<svg onload=alert(1)>']) {
    assert.equal(open(shell(), { saved: { [KEY]: saved } }).document.documentElement.dataset.theme, 'mocha', saved);
  }
  const blocked = open(shell(), { storage: false });
  assert.equal(blocked.document.documentElement.dataset.theme, 'mocha');
  blocked.press('t');
  assert.equal(blocked.document.documentElement.dataset.theme, 'macchiato', 'it still changes for this page');
});

test('t walks the themes, says which, and remembers it', () => {
  const page = open(shell());
  const label = page.find('[data-theme-button] span');
  assert.equal(label.textContent, 'Mocha');
  const walked = THEMES.map(() => { page.press('t'); return page.document.documentElement.dataset.theme; });
  assert.deepEqual(walked, [...THEMES.slice(1), THEMES[0]].map(([id]) => id));
  assert.equal(label.textContent, 'Mocha');
  assert.equal(page.store[KEY], 'mocha');
});

test('a key presses the thing that says it, and never while someone is typing', () => {
  const page = open(shell(html`<textarea name="x"></textarea><button type="button">b</button>`));
  const link = page.find('[data-key="a"]');
  assert.equal(page.press('a').defaultPrevented, true);
  assert.equal(link.clicks, 1);
  page.press('a', page.find('textarea'));
  for (const held of ['ctrlKey', 'metaKey', 'altKey', 'repeat']) page.press('a', undefined, { [held]: true });
  assert.equal(link.clicks, 1);
  page.press('a', page.find('button'));
  assert.equal(link.clicks, 2);
  assert.equal(page.press('Enter').defaultPrevented, false, 'a key nobody claims is left alone');
});
