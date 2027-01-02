// The shell every page of the website shares (docs/distribution/telemetry.md
// *The website*): what the browser is told, and the small pieces they are all
// drawn with.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Script } from 'node:vm';

import { html } from '../src/html.js';
import { ago, gaugeList, number, panel, plural, renderPage, shortDay } from '../src/page.js';
import { SITE_SCRIPT, THEME_BOOT } from '../src/site-client.js';
import { SITE_STYLE, THEMES } from '../src/site-style.js';

const ATTACK = '"><script>alert(1)</script>&\'';
const page = (fields = {}) => renderPage({ title: 'Telemetry', here: 'overview', nonce: 'abc123', body: html`<h1>Hi</h1>`, ...fields });
const scripts = (text) => [...text.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script\s*>/gi)]
  .map(([, attributes, source]) => ({ attributes: attributes.trim(), source }));

test('the only code on a page is the two scripts this project wrote, under the response\'s nonce', () => {
  const text = page({ title: ATTACK, body: html`<p>${ATTACK}</p>` });
  assert.ok(text.startsWith('<!doctype html>'));
  assert.deepEqual(scripts(text), [
    { attributes: 'nonce="abc123"', source: THEME_BOOT },
    { attributes: 'nonce="abc123"', source: SITE_SCRIPT },
  ]);
  for (const { source } of scripts(text)) assert.doesNotThrow(() => new Script(source));
  assert.ok(!text.includes(ATTACK));
  assert.doesNotMatch(text, / on[a-z]+=/i, 'no inline handler, which the policy would refuse');
});

test('everything a page needs comes from this site', () => {
  const text = page();
  assert.doesNotMatch(text, /(?:src|href|action)="(?:https?:)?\/\//i);
  assert.doesNotMatch(SITE_STYLE, /@import|url\(\s*["']?(?:https?:)?\/\//i);
  for (const source of [THEME_BOOT, SITE_SCRIPT]) {
    assert.doesNotMatch(source, /\b(?:fetch|WebSocket|EventSource|XMLHttpRequest)\b|sendBeacon|innerHTML|insertAdjacent|document\.write|\beval\b/,
      'the script sends nothing and builds no markup out of text');
  }
});

test('a page keeps itself out of search engines and its address to itself', () => {
  const text = page();
  assert.match(text, /<meta name="robots" content="noindex, nofollow">/);
  // `no-referrer` would make a browser send `Origin: null` with a form, and
  // every change would be refused as coming from elsewhere.
  assert.match(text, /<meta name="referrer" content="same-origin">/);
  assert.match(text, /<html lang="en" data-theme="mocha">/, 'the look that was chosen is the one that loads');
});

test('the tabs say where you are, and every key hint is the thing it does', () => {
  const overview = page();
  assert.match(overview, /<a class="tab" href="\/" aria-current="page">Overview<\/a>/);
  assert.match(overview, /<a class="tab" href="\/announcements">Announcements<\/a>/);
  const keys = (text) => [...text.matchAll(/data-key="(.)"/g)].map(([, key]) => key);
  assert.deepEqual(keys(overview).sort(), ['a', 'n', 'o', 't']);
  const results = page({ here: 'announcements', keys: html`<a href="/x.csv" data-key="e"><kbd>e</kbd> export</a>` });
  assert.match(results, /<a class="tab" href="\/announcements" aria-current="page">/);
  assert.ok(keys(results).includes('e'));
  assert.equal(new Set(keys(results)).size, keys(results).length, 'a key does one thing');
});

test('signing out is offered to whoever signed in', () => {
  assert.match(page({ signedIn: true }), /<form method="post" action="\/signout">/);
  assert.doesNotMatch(page(), /signout/);
});

test('every theme is a complete set of colours', () => {
  const roles = ['page', 'bubble', 'line', 'faint', 'text', 'muted', 'dim', 'accent', 'link', 'good', 'bad', 'warn', 'on-accent'];
  for (const [id] of THEMES) {
    const block = id === 'mocha' ? /:root\{([^}]*)\}/ : id === 'system' ? /\[data-theme=system\]\{([^}]*)\}/ : new RegExp(`\\[data-theme=${id}\\]\\{([^}]*)\\}`);
    const values = block.exec(SITE_STYLE)?.[1] ?? '';
    for (const role of roles) assert.match(values, new RegExp(`--${role}:#[0-9a-f]{3,6}`), `${id} --${role}`);
  }
});

const luminance = (hex) => {
  const full = hex.length === 4 ? [...hex.slice(1)].map((digit) => digit + digit).join('') : hex.slice(1);
  const [r, g, b] = full.match(/../g).map((part) => Number.parseInt(part, 16) / 255)
    .map((value) => (value <= 0.03928 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const contrast = (a, b) => {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (light + 0.05) / (dark + 0.05);
};

test('text can be read in every theme', () => {
  for (const [id] of THEMES.filter(([name]) => name !== 'system')) {
    const values = (id === 'mocha' ? /:root\{([^}]*)\}/ : new RegExp(`\\[data-theme=${id}\\]\\{([^}]*)\\}`)).exec(SITE_STYLE)[1];
    const colour = (role) => new RegExp(`--${role}:(#[0-9a-f]{3,6})`).exec(values)[1];
    for (const role of ['text', 'muted', 'dim', 'accent', 'link', 'good', 'bad', 'warn']) {
      assert.ok(contrast(colour(role), colour('page')) >= 4.5, `${id}: ${role} on the page is ${contrast(colour(role), colour('page')).toFixed(2)}`);
    }
    assert.ok(contrast(colour('on-accent'), colour('accent')) >= 4.5, `${id}: a button's words`);
    assert.ok(contrast(colour('text'), colour('bubble')) >= 4.5, `${id}: a reply`);
  }
});

test('numbers, days and ages read the same everywhere', () => {
  assert.deepEqual([1648, '412', 0, -3, NaN, Infinity, null, 'x', 2.9].map(number), ['1,648', '412', '0', '0', '0', '0', '0', '0', '2']);
  assert.equal(shortDay('2027-01-02'), 'Jan 2');
  assert.equal(shortDay('2026-12-30T09:00:00.000Z'), 'Dec 30');
  assert.equal(shortDay('2026-12-30', '2027-01-02'), 'Dec 30, 2026', 'a day in another year says which');
  assert.equal(shortDay(ATTACK), ATTACK, 'a day nobody can read is printed as it is, and escaped where it lands');
  assert.equal(plural(1, 'answer'), '1 answer');
  assert.equal(plural(1204, 'answer'), '1,204 answers');
  assert.equal(plural(2, 'country', 'countries'), '2 countries');
  const now = '2027-01-02T12:00:00.000Z';
  assert.deepEqual(
    ['2027-01-02T11:59:40.000Z', '2027-01-02T11:20:00.000Z', '2027-01-02T09:00:00.000Z', '2027-01-01T09:00:00.000Z', '2026-12-28T09:00:00.000Z', '2026-11-02T09:00:00.000Z', 'x']
      .map((at) => ago(at, now)),
    ['just now', '40m ago', '3h ago', '1d ago', '5d ago', 'Nov 2, 2026', 'x'],
  );
});

test('a list draws each row against the largest, and folds its tail away', () => {
  const rows = Array.from({ length: 9 }, (_, i) => ({ name: `row ${i}`, n: 90 - i * 10 }));
  const text = String(gaugeList('Versions', rows, { limit: 6, cells: 10 }));
  assert.match(text, /<caption class="sr">Versions<\/caption>/);
  assert.match(text, /--cells:10;--on:10"/);
  assert.match(text, /<summary>… 3 more<\/summary>/);
  assert.equal((text.match(/<tr>/g) ?? []).length, 9);
  const tiny = String(gaugeList('x', [{ name: 'a', n: 1000 }, { name: 'b', n: 1 }, { name: 'c', n: 0 }], { cells: 10 }));
  assert.match(tiny, /--on:1"/, 'one is not none');
  assert.match(tiny, /--on:0"/);
  const shown = String(gaugeList('x', [{ name: ATTACK, sub: ATTACK, n: ATTACK, href: `/?a=${ATTACK}` }], {}));
  assert.ok(!shown.includes('<script>'));
  assert.doesNotMatch(shown, /NaN|Infinity/);
  assert.match(String(gaugeList('x', [], { empty: 'Nothing yet' })), /<p class="empty">Nothing yet<\/p>/);
});

test('one row past the limit is shown rather than folded', () => {
  const rows = Array.from({ length: 7 }, (_, i) => ({ name: `row ${i}`, n: 9 - i }));
  assert.doesNotMatch(String(gaugeList('x', rows, { limit: 6 })), /<summary>/, '"… 1 more" takes the row it hides');
});

test('a panel sets its title into its border', () => {
  const text = String(panel({ title: 'Answers', side: '412', body: html`<p>x</p>`, wide: true, id: 'answers' }));
  assert.match(text, /<section class="panel wide" id="answers"><h2>Answers<\/h2><div class="side">412<\/div><p>x<\/p><\/section>/);
  assert.doesNotMatch(String(panel({ title: 'x', body: '' })), /side|id=/);
});
