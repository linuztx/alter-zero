// The maintainer's pages (docs/distribution/announcements.md *On the
// website*): the list, the form with its preview, and the answers. The words
// on them came from strangers as often as from the maintainer.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { readDraft, shapeResults } from '../src/announcements.js';
import { renderForm } from '../src/announcement-form.js';
import { renderList, renderResults, renderSignIn, renderUnset } from '../src/announcement-views.js';
import { open } from './dom.js';

const ATTACK = '"><img src=x onerror=alert(1)></script><script>alert(2)</script>&';
const TODAY = '2027-01-02';
const NOW = '2027-01-02T12:00:00.000Z';
const ROW = {
  id: 'pollpollpoll', kind: 'poll', title: 'What next?', body: 'Pick one.', link: 'https://example.com/a', options: '["Voice input","Vim keys"]',
  multiple: 0, other: 1, comment: 0, systems: '', min_version: '', max_version: '', created_at: '2026-12-30T09:00:00.000Z', closes_on: '2027-01-09', closed_at: '',
};
const REPLY = { response: '5'.repeat(32), at: '2027-01-02T09:00:00.000Z', choices: 4, text: 'A web view', country: 'DE', version: '0.26.0', os: 'linux', arch: 'x86_64', distro: 'ubuntu', os_version: '24.04' };
const results = (fields = {}) => shapeResults({
  row: ROW, filters: {}, today: TODAY,
  tallies: [{ choices: 1, os: 'linux', n: 5 }, { choices: 2, os: 'linux', n: 1 }, { choices: 2, os: 'macos', n: 3 }, { choices: 4, os: 'macos', n: 1 }],
  countries: [{ country: 'DE', n: 6 }, { country: 'PH', n: 4 }], versions: [{ version: '0.26.0', n: 10 }],
  replies: [REPLY], repliesTotal: 1, answersTotal: 10, people: 40, ...fields,
});
const resultsPage = (fields = {}, row = ROW, more = {}) => renderResults({ results: results({ row, ...fields }), row, now: NOW, nonce: 'n', page: 1, ...more });
const form = (fields = {}) => renderForm({ values: readDraft(new URLSearchParams(), TODAY).values, errors: {}, today: TODAY, nonce: 'n', ...fields });
const section = (page, title) => page.all('.panel').find((panel) => panel.querySelector('h2')?.textContent === title);
const list = (panel) => panel.querySelectorAll('tr').map((row) => [row.querySelector('th').textContent, row.querySelector('.n').textContent]);
const hrefs = (node) => node.querySelectorAll('a').map((link) => link.getAttribute('href'));

test('the list puts what is live first, each with what leads', () => {
  const shares = [{ label: 'Yes', count: 1, percent: 25 }, { label: 'No', count: 3, percent: 75 }];
  const page = open(renderList({
    today: TODAY, nonce: 'n',
    rows: [
      { ...ROW, answers: 4, live: true, shares },
      { ...ROW, id: 'notenotenote', kind: 'note', title: 'Hello', options: '[]', answers: 0, live: false, shares: [], closed_at: '2026-12-31T00:00:00.000Z' },
    ],
  }));
  const live = section(page, 'Live');
  assert.deepEqual(hrefs(live), ['/announcements/pollpollpoll']);
  assert.match(live.textContent, /What next\?.*poll · 4 answers · since Dec 30, 2026 · closes Jan 9/s);
  assert.match(live.querySelector('.lead').textContent, /^No.*75%$/s);
  const over = section(page, 'Over');
  assert.match(over.textContent, /Hello.*note · closed Dec 31, 2026/s);
  assert.doesNotMatch(over.textContent, /answers/, 'a note that asks nothing has none to count');
  assert.equal(page.find('.actions a').getAttribute('href'), '/announcements/new');
});

test('with nothing said yet the list says how to begin', () => {
  const page = open(renderList({ rows: [], today: TODAY, nonce: 'n' }));
  assert.match(page.find('main').textContent, /Nothing has been said yet/);
  assert.equal(page.all('.panel').length, 0);
});

test('the form starts as a note and posts to the list', () => {
  const page = open(form());
  const posted = page.find('form[data-compose]');
  assert.deepEqual([posted.getAttribute('method'), posted.getAttribute('action')], ['post', '/announcements']);
  assert.equal(posted.elements.kind.value, 'note');
  assert.deepEqual(posted.querySelectorAll('[type="radio"]').map((radio) => radio.value), ['note', 'yes_no', 'poll', 'text']);
  for (const input of posted.querySelectorAll('input, textarea')) {
    const id = input.getAttribute('id');
    assert.ok(input.closest('label') || page.all('label').some((label) => label.getAttribute('for') === id), `${input.getAttribute('name')} has a label`);
  }
});

test('a form that came back keeps every word and says what is wrong beside it', () => {
  const typed = new URLSearchParams({ kind: 'poll', title: '', body: ATTACK, link: 'http://x', options: 'one\n', comment: 'on', min_version: 'x' });
  typed.append('systems', 'linux');
  const { values, errors } = readDraft(typed, TODAY);
  const text = form({ values, errors });
  const page = open(text);
  const { elements } = page.find('form[data-compose]');
  assert.deepEqual([elements.kind.value, elements.body.value, elements.link.value, elements.options.value], ['poll', ATTACK, 'http://x', 'one\n']);
  assert.ok(elements.comment.checked && !elements.multiple.checked);
  assert.deepEqual(page.all('[name="systems"]').filter((box) => box.checked).map((box) => box.value), ['linux']);
  for (const field of ['title', 'link', 'options', 'min_version']) {
    assert.equal(elements[field].getAttribute('aria-invalid'), 'true', field);
    assert.equal(page.find(`[id="${elements[field].getAttribute('aria-describedby')}"]`).textContent, errors[field]);
  }
  assert.equal(elements.body.getAttribute('aria-invalid'), null);
  assert.match(page.find('[role="alert"]').textContent, /Not published yet/);
  assert.ok(!text.includes(ATTACK));
});

test('an edit whose question was answered keeps the question as it is', () => {
  const values = { kind: 'poll', title: 'What next?', body: '', link: '', options: 'Voice\nVim', multiple: false, other: true, comment: false, systems: [], min_version: '', max_version: '', closes_on: '' };
  const page = open(form({ id: 'pollpollpoll', locked: true, values }));
  assert.equal(page.find('form[data-compose]').getAttribute('action'), '/announcements/pollpollpoll');
  const disabled = page.all('input, textarea').filter((input) => input.disabled).map((input) => input.getAttribute('name'));
  assert.deepEqual([...new Set(disabled)], ['kind', 'options', 'multiple', 'other', 'comment']);
  assert.match(page.find('main').textContent, /People have answered this, so what it asks can't change/);
  assert.match(page.find('[data-preview]').textContent, /1\.Voice/, 'and the preview still draws it');
  const open2 = open(form({ id: 'pollpollpoll', values }));
  assert.equal(open2.all('input, textarea').filter((input) => input.disabled).length, 0);
});

test('the preview follows what is typed, in the words the app uses', () => {
  const page = open(form());
  const preview = page.find('[data-preview]');
  const { elements } = page.find('form[data-compose]');
  const type = (name, value) => { elements[name].value = value; page.find(`[name="${name}"]`).fire('input'); };
  const kind = (value) => { elements.kind.radios.forEach((radio) => { radio.checked = radio.value === value; }); page.find('[name="title"]').fire('input'); };
  const blocks = () => preview.querySelectorAll('.block').map((block) => block.textContent);
  type('title', 'Hello <b>there</b>');
  assert.deepEqual(blocks(), [
    '● Alter Zero says: Hello <b>there</b>  /announcements to read', 'Hello <b>there</b>From the Alter Zero team', 'Enter to close',
  ]);
  type('title', 'Next?');
  type('body', 'Pick.');
  type('link', 'https://example.com/');
  type('closes_on', '2027-01-09');
  type('options', 'Voice\n\n Vim \n');
  kind('poll');
  elements.other.checked = true;
  type('title', 'Next?');
  assert.deepEqual(blocks(), [
    '● Alter Zero asks: Next?  /announcements to answer', 'Next?A question from the Alter Zero team · closes Jan 9', 'Pick.', 'https://example.com/',
    '❯1.Voice 2.Vim 3.Something else, in my own words',
    'Sent with your answer: your country, Linux (Ubuntu 24.04), x86_64 and version 0.26.0. No name, no install id.',
    'Enter to send · ↑/↓ to navigate · c to copy link · Esc to skip',
  ]);
  type('link', '');
  elements.multiple.checked = true;
  elements.comment.checked = true;
  type('title', 'Next?');
  assert.match(blocks()[3], /^❯1\.\[ \] Voice/);
  assert.equal(blocks().at(-1), 'Enter to send · Space to choose · Tab to comment · Esc to skip');
  kind('note');
  assert.equal(blocks().at(-1), 'Enter to close · Tab to reply');
  assert.ok(!preview.textContent.includes('Sent with'), 'a note sends nothing until a reply is written');
  type('link', 'https://example.com/');
  assert.equal(blocks().at(-1), 'Enter to close · Tab to reply · c to copy link');
  kind('yes_no');
  assert.equal(blocks()[4], '❯yYes nNo');
  assert.equal(blocks().at(-1), 'y or n to answer · Tab to comment · c to copy link · Esc to skip');
  kind('text');
  assert.equal(blocks()[4], '❯  ');
  assert.equal(blocks().at(-1), 'Enter to send · Shift+Enter for a new line · Esc to skip');
  assert.equal(preview.querySelectorAll('img, script, i').length, 0);
});

test('a preview too narrow for a row drops what the app would drop, and never wraps it', () => {
  const poll = { kind: 'poll', title: 'What should we build next?', options: 'Voice\nVim', comment: 'on', link: 'https://example.com/' };
  const { values } = readDraft(new URLSearchParams(poll), TODAY);
  const page = open(form({ values }));
  const preview = page.find('[data-preview]');
  const at = (columns) => {
    preview.clientWidth = columns;
    page.resize();
    const rows = preview.querySelectorAll('.block').map((block) => block.textContent);
    return [rows[0], rows.at(-1)];
  };
  const all = 'Enter to send · ↑/↓ to navigate · Tab to comment · c to copy link · Esc to skip';
  const line = '● What should we build next?  /announcements';
  assert.deepEqual(at(83), [`● Alter Zero asks: What should we build next?  /announcements to answer`, all]);
  assert.deepEqual(at(82), [`● Alter Zero asks: What should we build next?  /announcements to answer`, 'Enter to send · ↑/↓ to navigate · Tab to comment · Esc to skip']);
  assert.deepEqual(at(64), [`${line} to answer`, 'Enter to send · Tab to comment · Esc to skip']);
  assert.deepEqual(at(47), ['● What should we build nex…  /announcements', 'Enter to send · Esc to skip']);
  assert.deepEqual(at(20).at(-1), 'Esc to skip', 'how to leave is the last to go');
});

test('the counters count what the app will count', () => {
  const page = open(form());
  const counter = (name) => page.find(`[data-count="${name}"]`);
  assert.equal(counter('title').textContent, '0/120');
  const title = page.find('[name="title"]');
  title.value = '👋'.repeat(121);
  title.fire('input');
  assert.equal(counter('title').textContent, '121/120', 'a character is one, whatever its bytes');
  assert.ok(counter('title').classList.contains('bad'));
  const options = page.find('[name="options"]');
  options.value = 'a\n\nb\n';
  options.fire('input');
  assert.equal(counter('options').textContent, '2/8');
});

test('results lead with the answers, and how many could have given one', () => {
  const page = open(resultsPage());
  assert.equal(page.find('h1').textContent, 'What next?');
  assert.match(page.find('.heading').textContent, /live since Dec 30, 2026 · closes Jan 9 · everyone/);
  const answers = section(page, 'Answers');
  assert.equal(answers.querySelector('.side').textContent, '10');
  assert.deepEqual(answers.querySelectorAll('.choices li').map((row) => row.textContent.trim()), ['Voice input50% 5', 'Vim keys40% 4', 'Something else10% 1']);
  assert.deepEqual(answers.querySelectorAll('.top').map((row) => row.querySelector('.words').textContent), ['Voice input50% 5']);
  assert.match(answers.textContent, /25% of the 40 people active since it opened/);
  assert.match(open(resultsPage({ people: 4 })).find('main').textContent, /4 people active since it opened/, 'more answers than people is never more than all of them');
});

test('the same split by system, with each system\'s favourite marked', () => {
  const table = section(open(resultsPage()), 'By system').querySelector('table');
  const rows = table.querySelectorAll('tr').map((row) => row.querySelectorAll('th, td').map((cell) => cell.textContent));
  assert.deepEqual(rows, [['system', 'Voice input', 'Vim keys', 'Something else', 'all'], ['linux', '83%', '17%', '0%', '6'], ['macos', '0%', '75%', '25%', '4']]);
  assert.deepEqual(table.querySelectorAll('.best').map((cell) => cell.textContent), ['83%', '75%']);
});

test('every country, system, version and answer narrows the page to itself', () => {
  const page = open(resultsPage());
  const at = '/announcements/pollpollpoll?';
  assert.deepEqual(hrefs(section(page, 'Answers')), [`${at}choice=0`, `${at}choice=1`, `${at}choice=2`]);
  assert.deepEqual(hrefs(section(page, 'By system')), [`${at}os=linux`, `${at}os=macos`]);
  assert.deepEqual(hrefs(section(page, 'By country')), [`${at}country=DE`, `${at}country=PH`]);
  assert.deepEqual(hrefs(section(page, 'By version')), [`${at}version=0.26.0`]);
  assert.equal(page.find('.tags'), null);

  const narrowed = open(resultsPage({ filters: { country: 'DE', os: 'macos', choice: 1 } }));
  assert.deepEqual(narrowed.all('.tag').map((tag) => [tag.textContent, tag.getAttribute('href')]), [
    ['Germany ×, remove', `${at}os=macos&choice=1`], ['macos ×, remove', `${at}country=DE&choice=1`], ['Vim keys ×, remove', `${at}country=DE&os=macos`],
  ]);
  assert.deepEqual(hrefs(section(narrowed, 'By version')), [`${at}country=DE&os=macos&version=0.26.0&choice=1`]);
  assert.match(section(narrowed, 'Answers').textContent, /10 of 10 answers/);
  for (const file of ['csv', 'json']) {
    assert.ok(hrefs(narrowed.find('.wrap')).includes(`/announcements/pollpollpoll.${file}?country=DE&os=macos&choice=1`), `the ${file} is narrowed too`);
  }
});

test('a reply reads like a message, over what it came with, and can be removed', () => {
  const page = open(resultsPage({ replies: [{ ...REPLY, text: `first\nsecond ${ATTACK}` }] }));
  const reply = page.find('.replies li');
  assert.equal(reply.querySelector('.said').textContent, `first\nsecond ${ATTACK}`);
  assert.equal(reply.querySelector('.from span').textContent, 'Something else · Germany · ubuntu 24.04 · 0.26.0 · 3h ago');
  const remove = reply.querySelector('form');
  assert.deepEqual([remove.getAttribute('method'), remove.getAttribute('action')], ['post', `/announcements/pollpollpoll/answers/${REPLY.response}/delete`]);
  assert.equal(page.all('img').length, 0);
});

test('replies past a page are a link away', () => {
  const replies = Array.from({ length: 20 }, (_, i) => ({ ...REPLY, response: String(i).padStart(32, '0') }));
  const first = open(resultsPage({ replies, repliesTotal: 120, filters: { os: 'linux' } }));
  assert.deepEqual(first.all('.pages a').map((link) => [link.textContent, link.getAttribute('href')]), [['Older replies', '/announcements/pollpollpoll?os=linux&page=2#replies']]);
  const second = open(resultsPage({ replies, repliesTotal: 120 }, ROW, { page: 2 }));
  assert.deepEqual(hrefs(second.find('.pages')), ['/announcements/pollpollpoll#replies', '/announcements/pollpollpoll?page=3#replies']);
  assert.equal(open(resultsPage()).find('.pages'), null);
});

test('each kind shows only what it can have', () => {
  const titles = (row, fields) => open(resultsPage({ tallies: [], ...fields }, { ...ROW, ...row })).all('.panel h2').map((title) => title.textContent);
  assert.deepEqual(titles({ kind: 'note', options: '[]', other: 0 }), ['In the terminal']);
  assert.match(open(resultsPage({ tallies: [] }, { ...ROW, kind: 'note', options: '[]', other: 0 })).find('main').textContent, /40 people active since it opened/);
  assert.deepEqual(titles({ kind: 'text', options: '[]', other: 0 }), ['Answers', 'In the terminal', 'Replies', 'By system', 'By country', 'By version'], 'words first, where words are the answer');
  assert.deepEqual(titles({ kind: 'yes_no', options: '["Yes","No"]', other: 0 }), ['Answers', 'In the terminal', 'By system', 'By country', 'By version'], 'no comment was asked for');
  assert.deepEqual(titles({}), ['Answers', 'In the terminal', 'By system', 'By country', 'By version', 'Replies']);
});

test('what can be done to it depends on whether it is over', () => {
  const actions = (row) => open(resultsPage({ row }, row)).all('form[method="post"]').map((one) => one.getAttribute('action')).filter((action) => !/answers|signout/.test(action));
  assert.deepEqual(actions(ROW), ['/announcements/pollpollpoll/close', '/announcements/pollpollpoll/delete']);
  const closed = { ...ROW, closed_at: '2027-01-01T00:00:00.000Z' };
  assert.deepEqual(actions(closed), ['/announcements/pollpollpoll/reopen', '/announcements/pollpollpoll/delete']);
  assert.match(open(resultsPage({ row: closed }, closed)).find('.heading').textContent, /closed Jan 1 · opened Dec 30, 2026/);
  const over = { ...ROW, closes_on: '2027-01-01' };
  assert.match(open(resultsPage({ row: over }, over)).find('.heading').textContent, /closed Jan 1/);
});

test('who it is for is said in words', () => {
  const said = (fields) => open(resultsPage({}, { ...ROW, closes_on: '', ...fields })).find('.heading p').textContent.split(' · ').at(-1);
  assert.equal(said({}), 'everyone');
  assert.equal(said({ systems: 'linux,macos' }), 'linux and macos');
  assert.equal(said({ min_version: '0.26.0' }), 'everyone on 0.26.0 or later');
  assert.equal(said({ systems: 'windows', max_version: '0.27.0' }), 'windows on 0.27.0 or earlier');
  assert.equal(said({ min_version: '0.26.0', max_version: '0.27.0' }), 'everyone on 0.26.0 to 0.27.0');
});

test('the preview on the results page is the announcement as it went out', () => {
  const page = open(resultsPage({}, { ...ROW, title: ATTACK, body: ATTACK }));
  assert.ok(page.find('[data-preview]').textContent.includes(ATTACK));
  assert.equal(page.all('img').length, 0);
});

test('signing in asks for the one thing, and keeps where you were going', () => {
  const page = open(renderSignIn({ nonce: 'n', next: '/announcements/new' }));
  const asked = page.find('main form');
  assert.deepEqual([asked.getAttribute('method'), asked.getAttribute('action')], ['post', '/signin']);
  assert.equal(asked.elements.token.getAttribute('type'), 'password');
  assert.equal(asked.elements.next.value, '/announcements/new');
  assert.equal(page.find('.wrong'), null);
  const again = open(renderSignIn({ nonce: 'n', next: ATTACK, error: 'That isn\'t the token' }));
  assert.equal(again.find('.wrong').textContent, 'That isn\'t the token');
  assert.equal(again.find('main form').elements.next.value, ATTACK);
});

test('without a token the pages say how to set one', () => {
  assert.match(open(renderUnset({ nonce: 'n' })).find('main').textContent, /npm run secret:token/);
});
