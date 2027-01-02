// The markup helper every page is built with: escaping is what happens when
// nobody thinks about it (docs/distribution/telemetry.md *The website*).
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { html, raw } from '../src/html.js';

const ATTACK = '"><script>alert(1)</script>&\'';

test('every value is escaped unless it is markup already', () => {
  assert.equal(String(html`<p title="${ATTACK}">${ATTACK}</p>`),
    '<p title="&quot;&gt;&lt;script&gt;alert(1)&lt;/script&gt;&amp;&#39;">&quot;&gt;&lt;script&gt;alert(1)&lt;/script&gt;&amp;&#39;</p>');
  assert.equal(String(html`<b>${html`<i>${'<'}</i>`}</b>`), '<b><i>&lt;</i></b>');
  assert.equal(String(html`${raw('<hr>')}`), '<hr>');
});

test('lists join, and nothing prints as nothing', () => {
  assert.equal(String(html`<ul>${['a', '<b'].map((item) => html`<li>${item}</li>`)}</ul>`), '<ul><li>a</li><li>&lt;b</li></ul>');
  assert.equal(String(html`${null}${undefined}${false}${true}${0}${''}`), '0');
  assert.equal(String(html`${['<', html`<br>`, [1, '&']]}`), '&lt;<br>1&amp;');
});

test('a look-alike of markup is still escaped', () => {
  for (const fake of [{ toString: () => '<b>' }, { html: '<b>' }, { value: '<b>' }]) {
    assert.doesNotMatch(String(html`${fake}`), /<b>/);
  }
});
