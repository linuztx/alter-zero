// What the website keeps and asks of the announcements
// (docs/distribution/announcements.md *On the website*), over the real schema.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import {
  REPLIES_PER_PAGE,
  closeAnnouncement,
  createAnnouncement,
  deleteAnnouncement,
  deleteAnswer,
  exportAnswers,
  findAnnouncement,
  listAnnouncements,
  loadResults,
  reopenAnnouncement,
  updateAnnouncement,
} from '../src/announcement-store.js';
import { NEEDS_SQLITE, database } from '../scripts/local-d1.js';

const TODAY = '2027-01-02';
const AT = '2026-12-30T09:00:00.000Z';
const DRAFT = {
  kind: 'poll', title: 'What next?', body: 'Pick one.', link: 'https://example.com/', options: ['Voice', 'Vim'],
  multiple: false, other: true, comment: false, systems: ['linux', 'macos'], min_version: '0.26.0', max_version: '', closes_on: '2027-01-09',
};

const hex = (n) => n.toString(16).padStart(32, '0');
function answer(db, n, fields = {}) {
  const row = {
    announcement: 'pollpollpoll', response: hex(n), at: `2027-01-01T00:00:${String(n % 60).padStart(2, '0')}.000Z`,
    choices: 1, text: '', country: 'PH', version: '0.26.0', os: 'linux', arch: 'x86_64', distro: 'ubuntu', os_version: '24.04', ...fields,
  };
  const names = Object.keys(row);
  db.raw.prepare(`INSERT INTO answers (${names.join(', ')}) VALUES (${names.map(() => '?').join(', ')})`).run(...Object.values(row));
}
function ping(db, day, n, fields = {}) {
  const row = { day, id: hex(n), country: 'PH', version: '0.26.0', os: 'linux', arch: 'x86_64', terminal: 'kitty', ...fields };
  const names = Object.keys(row);
  db.raw.prepare(`INSERT INTO pings (${names.join(', ')}) VALUES (${names.map(() => '?').join(', ')})`).run(...Object.values(row));
}
async function published(fields = {}) {
  const db = database();
  await createAnnouncement(db, 'pollpollpoll', { ...DRAFT, ...fields }, AT);
  return { db, row: await findAnnouncement(db, 'pollpollpoll') };
}

test('what is published is what comes back', NEEDS_SQLITE, async () => {
  const { row } = await published();
  assert.deepEqual(row, {
    id: 'pollpollpoll', kind: 'poll', title: 'What next?', body: 'Pick one.', link: 'https://example.com/',
    options: '["Voice","Vim"]', multiple: 0, other: 1, comment: 0, systems: 'linux,macos', min_version: '0.26.0',
    max_version: '', created_at: AT, closes_on: '2027-01-09', closed_at: '',
  });
});

test('the words can be edited, and the question only until someone has answered it', NEEDS_SQLITE, async () => {
  const { db } = await published();
  const edited = { ...DRAFT, kind: 'yes_no', title: 'Better words', options: ['Yes', 'No'], other: false, comment: true, closes_on: '' };
  await updateAnnouncement(db, 'pollpollpoll', edited);
  let row = await findAnnouncement(db, 'pollpollpoll');
  assert.deepEqual([row.kind, row.options, row.title, row.created_at], ['yes_no', '["Yes","No"]', 'Better words', AT]);
  answer(db, 1);
  await updateAnnouncement(db, 'pollpollpoll', { ...DRAFT, title: 'Third try', systems: [] });
  row = await findAnnouncement(db, 'pollpollpoll');
  assert.deepEqual([row.kind, row.options, row.other, row.comment], ['yes_no', '["Yes","No"]', 0, 1], 'what was answered stands');
  assert.deepEqual([row.title, row.systems, row.closes_on], ['Third try', '', '2027-01-09'], 'the rest moves');
});

test('closing is undone by reopening, and a day already over is dropped with it', NEEDS_SQLITE, async () => {
  const { db } = await published({ closes_on: '2027-01-01' });
  await closeAnnouncement(db, 'pollpollpoll', '2027-01-02T10:00:00.000Z');
  await closeAnnouncement(db, 'pollpollpoll', '2027-01-03T10:00:00.000Z');
  assert.equal((await findAnnouncement(db, 'pollpollpoll')).closed_at, '2027-01-02T10:00:00.000Z', 'the first time is when it closed');
  await reopenAnnouncement(db, 'pollpollpoll', TODAY);
  const row = await findAnnouncement(db, 'pollpollpoll');
  assert.deepEqual([row.closed_at, row.closes_on], ['', ''], 'reopened, it is live');
  const later = await published();
  await closeAnnouncement(later.db, 'pollpollpoll', AT);
  await reopenAnnouncement(later.db, 'pollpollpoll', TODAY);
  assert.equal((await findAnnouncement(later.db, 'pollpollpoll')).closes_on, '2027-01-09', 'a day still to come stays');
});

test('deleting takes the answers too, and one reply can go alone', NEEDS_SQLITE, async () => {
  const { db } = await published();
  await createAnnouncement(db, 'otherotherot', DRAFT, AT);
  answer(db, 1);
  answer(db, 2);
  answer(db, 3, { announcement: 'otherotherot' });
  await deleteAnswer(db, 'pollpollpoll', hex(1));
  assert.deepEqual(db.rows('SELECT response FROM answers ORDER BY response').map(({ response }) => response), [hex(2), hex(3)]);
  await deleteAnnouncement(db, 'pollpollpoll');
  assert.deepEqual(db.rows('SELECT id FROM announcements'), [{ id: 'otherotherot' }]);
  assert.deepEqual(db.rows('SELECT response FROM answers'), [{ response: hex(3) }]);
});

test('the list is newest first, each with its count and its shares', NEEDS_SQLITE, async () => {
  const { db } = await published();
  await createAnnouncement(db, 'notenotenote', { ...DRAFT, kind: 'note', options: [], other: false }, '2027-01-01T00:00:00.000Z');
  answer(db, 1);
  answer(db, 2, { choices: 2 });
  answer(db, 3, { choices: 2 });
  const list = await listAnnouncements(db, TODAY);
  assert.deepEqual(list.map(({ id, answers, live, shares }) => ({ id, answers, live, shares })), [
    { id: 'notenotenote', answers: 0, live: true, shares: [] },
    {
      id: 'pollpollpoll', answers: 3, live: true,
      shares: [{ label: 'Voice', count: 1, percent: 33 }, { label: 'Vim', count: 2, percent: 67 }, { label: 'Something else', count: 0, percent: 0 }],
    },
  ]);
  assert.equal(list[1].title, 'What next?');
});

test('results count every answer once, and a filter narrows all of them', NEEDS_SQLITE, async () => {
  const { db, row } = await published();
  answer(db, 1, { text: 'first', choices: 4 });
  answer(db, 2, { country: 'DE', os: 'macos', distro: '', os_version: '15.3.1', choices: 2 });
  answer(db, 3, { country: 'DE', choices: 2, text: 'latest', version: '0.27.0' });
  const all = await loadResults(db, row, {}, TODAY);
  assert.equal(all.total, 3);
  assert.deepEqual(all.options.map(({ label, count }) => [label, count]), [['Voice', 0], ['Vim', 2], ['Something else', 1]]);
  assert.deepEqual(all.countries, [{ country: 'DE', answers: 2 }, { country: 'PH', answers: 1 }]);
  assert.deepEqual(all.versions, [{ version: '0.26.0', answers: 2 }, { version: '0.27.0', answers: 1 }]);
  assert.deepEqual(all.replies.map(({ text, choices }) => [text, choices]), [['latest', ['Vim']], ['first', ['Something else']]]);
  assert.equal(all.replies_total, 2);

  const germans = await loadResults(db, row, { country: 'DE' }, TODAY);
  assert.equal(germans.total, 2);
  assert.equal(germans.answers, 3, 'and still says how many there are in all');
  assert.deepEqual(germans.filters, { country: 'DE' });
  assert.deepEqual(germans.replies.map(({ text }) => text), ['latest']);
  const narrow = await loadResults(db, row, { country: 'DE', os: 'macos', choice: 1 }, TODAY);
  assert.deepEqual([narrow.total, narrow.replies_total], [1, 0]);
  assert.equal((await loadResults(db, row, { version: '0.27.0' }, TODAY)).total, 1);
  assert.equal((await loadResults(db, row, { choice: 0 }, TODAY)).total, 0);
});

test('people are the installs that could have seen it', NEEDS_SQLITE, async () => {
  const { db, row } = await published();
  ping(db, '2026-12-29', 1); // before it went out
  ping(db, '2026-12-31', 2);
  ping(db, TODAY, 2); // the same install again
  ping(db, TODAY, 3, { os: 'windows' }); // not one of its systems
  ping(db, TODAY, 4, { version: '0.25.0' }); // too old for its first version
  ping(db, TODAY, 5, { terminal: '' }); // a client from before announcements
  ping(db, TODAY, 6, { os: 'macos', version: '0.27.0-rc.1' });
  assert.equal((await loadResults(db, row, {}, TODAY)).people, 2);
  const everyone = await published({ systems: [], min_version: '' });
  for (const n of [2, 3, 4]) ping(everyone.db, TODAY, n, { version: `0.2${n}.0`, os: n === 3 ? 'windows' : 'linux' });
  assert.equal((await loadResults(everyone.db, everyone.row, {}, TODAY)).people, 3);
  await closeAnnouncement(everyone.db, 'pollpollpoll', '2027-01-01T00:00:00.000Z');
  assert.equal((await loadResults(everyone.db, await findAnnouncement(everyone.db, 'pollpollpoll'), {}, TODAY)).people, 0,
    'nobody after it closed');
});

test('replies come a page at a time, newest first', NEEDS_SQLITE, async () => {
  const { db, row } = await published({ kind: 'text', options: [], other: false });
  for (let n = 1; n <= REPLIES_PER_PAGE + 5; n += 1) {
    answer(db, n, { choices: 0, text: `reply ${n}`, at: `2027-01-01T00:${String(n).padStart(2, '0')}:00.000Z` });
  }
  const first = await loadResults(db, row, {}, TODAY);
  assert.equal(first.replies.length, REPLIES_PER_PAGE);
  assert.equal(first.replies[0].text, `reply ${REPLIES_PER_PAGE + 5}`);
  assert.equal(first.replies_total, REPLIES_PER_PAGE + 5);
  const second = await loadResults(db, row, {}, TODAY, 2);
  assert.deepEqual(second.replies.map(({ text }) => text), ['reply 5', 'reply 4', 'reply 3', 'reply 2', 'reply 1']);
});

test('an export is every answer the filters leave, oldest first', NEEDS_SQLITE, async () => {
  const { db, row } = await published();
  answer(db, 2, { country: 'DE' });
  answer(db, 1);
  const rows = await exportAnswers(db, row, {});
  assert.deepEqual(rows.map(({ at }) => at), ['2027-01-01T00:00:01.000Z', '2027-01-01T00:00:02.000Z']);
  assert.equal((await exportAnswers(db, row, { country: 'DE' })).length, 1);
  assert.ok(!('announcement' in rows[0]), 'the file is about one announcement already');
});
