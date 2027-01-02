// The pure half of announcements (docs/distribution/announcements.md): what an
// author may publish, what an answer must look like, and how answers add up.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  KINDS,
  MAX_REPLY_CHARS,
  csvOf,
  feedItem,
  shapeResults,
  validateAnnouncement,
  validateAnswer,
} from '../src/announcements.js';

const TODAY = '2027-01-02';
const DRAFT = { kind: 'choice', title: 'What next?', body: '', options: 'Speed\nPlugins', ends: '2027-01-16' };
const ok = (fields) => {
  const verdict = validateAnnouncement({ ...DRAFT, ...fields }, TODAY);
  assert.ok(verdict.ok, verdict.error);
  return verdict.announcement;
};
const refused = (fields) => {
  const verdict = validateAnnouncement({ ...DRAFT, ...fields }, TODAY);
  assert.equal(verdict.ok, false, JSON.stringify(fields));
  return verdict.error;
};

test('a poll keeps its choices, one a line, trimmed and without blanks', () => {
  assert.deepEqual(ok({ options: ' Speed \r\n\n Plugins\n' }).options, ['Speed', 'Plugins']);
  assert.match(refused({ options: 'Only one' }), /2 to 8 choices/);
  assert.match(refused({ options: Array.from({ length: 9 }, (_, i) => `c${i}`).join('\n') }), /2 to 8 choices/);
  assert.match(refused({ options: 'Same\nSame' }), /twice/);
  assert.match(refused({ options: `${'x'.repeat(81)}\ny` }), /80 characters/);
});

test('every other kind has the choices its kind decides, whatever was typed', () => {
  assert.deepEqual(KINDS, ['notice', 'yes_no', 'choice', 'choices', 'rating', 'text']);
  assert.deepEqual(ok({ kind: 'yes_no' }).options, ['Yes', 'No']);
  assert.deepEqual(ok({ kind: 'rating' }).options, ['1', '2', '3', '4', '5']);
  assert.deepEqual(ok({ kind: 'text' }).options, []);
  assert.deepEqual(ok({ kind: 'notice' }).options, []);
});

test('a written reply is what text is, what a notice never takes, and a choice for the rest', () => {
  assert.equal(ok({ kind: 'text' }).reply, true);
  assert.equal(ok({ kind: 'notice', reply: 'on' }).reply, false);
  assert.equal(ok({ kind: 'yes_no', reply: 'on' }).reply, true);
  assert.equal(ok({ kind: 'yes_no' }).reply, false);
});

test('a question no terminal should be handed is refused with a reason', () => {
  assert.match(refused({ kind: 'quiz' }), /kind/);
  assert.match(refused({ title: '   ' }), /question/i);
  assert.match(refused({ title: 'x'.repeat(121) }), /120 characters/);
  assert.match(refused({ body: 'x'.repeat(601) }), /600 characters/);
  // An escape sequence would be run by the reader's terminal, and a
  // direction mark would reorder what they read.
  assert.match(refused({ title: 'Hi\u001b[2J' }), /control/);
  assert.match(refused({ body: 'safe \u202e not' }), /control/);
  assert.match(refused({ options: 'A\u0007\nB' }), /control/);
  assert.match(refused({ body: 'tagged \u{e0041}' }), /control/);
  assert.match(refused({ title: 'two\nlines' }), /one line/);
  assert.equal(ok({ body: 'two\r\nlines ' }).body, 'two\nlines');
});

test('who sees it and until when', () => {
  assert.deepEqual(ok({}).os, []);
  assert.deepEqual(ok({ os: ['linux', 'windows'] }).os, ['linux', 'windows']);
  assert.match(refused({ os: ['beos'] }), /system/);
  assert.equal(ok({ min_version: '0.26.0' }).min_version, '0.26.0');
  assert.match(refused({ min_version: 'latest' }), /version/);
  assert.match(refused({ ends: '2027-01-01' }), /today or later/);
  assert.match(refused({ ends: 'soon' }), /date/);
  assert.match(refused({ ends: '2027-02-31' }), /date/);
  assert.match(refused({ ends: '2027-12-31' }), /90 days/);
});

const ROW = {
  id: 'ab'.repeat(8), kind: 'choices', title: 'T', body: 'B', options: '["a","b","c"]', reply: 1,
  os: 'linux,macos', min_version: '', ends: '2027-01-16', status: 'live', created: 'x', published: '2027-01-02',
};

test('the feed says what the app needs and nothing about the author', () => {
  assert.deepEqual(feedItem(ROW), {
    id: 'ab'.repeat(8), kind: 'choices', title: 'T', body: 'B', options: ['a', 'b', 'c'],
    reply: true, os: ['linux', 'macos'], ends: '2027-01-16',
  });
  assert.equal(feedItem({ ...ROW, os: '', min_version: '0.27.0' }).min_version, '0.27.0');
  assert.ok(!('os' in feedItem({ ...ROW, os: '' })));
});

const ANSWER = {
  v: 1, announcement: 'ab'.repeat(8), id: 'cd'.repeat(16), picks: [0, 2], text: 'because',
  version: '0.26.0', os: 'linux', arch: 'x86_64', distro: 'arch', os_version: null,
};
const answer = (fields, row = {}) => validateAnswer({ ...ANSWER, ...fields }, { ...ROW, ...row });

test('an answer keeps its picks, its reply and the facts that came with it', () => {
  assert.deepEqual(answer({}).answer, {
    id: 'cd'.repeat(16), picks: [0, 2], text: 'because', version: '0.26.0',
    os: 'linux', arch: 'x86_64', distro: 'arch', os_version: '',
  });
  assert.equal(answer({ text: undefined }).answer.text, '');
});

test('an answer its question could not have produced is refused', () => {
  for (const fields of [
    { v: 2 }, { id: 'nope' }, { picks: [3] }, { picks: [-1] }, { picks: [0, 0] }, { picks: ['0'] }, { picks: 'x' },
    { picks: [1.5] }, { picks: [], text: '  ' }, { text: 7 }, { os: 'Linux!' }, { version: '' },
  ]) assert.equal(answer(fields).ok, false, JSON.stringify(fields));
  for (const kind of ['yes_no', 'choice', 'rating']) {
    assert.equal(answer({}, { kind }).ok, false, `${kind} takes one`);
    assert.equal(answer({ picks: [1] }, { kind }).ok, true, kind);
  }
  assert.equal(answer({ picks: [1], text: 'hi' }, { reply: 0 }).ok, false, 'no reply was asked for');
  assert.equal(answer({ picks: [0] }, { kind: 'text', options: '[]' }).ok, false);
  assert.equal(answer({ picks: [], text: 'hi' }, { kind: 'text', options: '[]' }).ok, true);
  assert.equal(answer({ picks: [] }, { kind: 'notice', options: '[]' }).ok, false);
});

test('a reply is bounded in characters and loses what a page or terminal would act on', () => {
  assert.equal(answer({ text: '日'.repeat(MAX_REPLY_CHARS) }).ok, true);
  assert.equal(answer({ text: 'x'.repeat(MAX_REPLY_CHARS + 1) }).ok, false);
  assert.equal(answer({ text: ' a\u001b[31mb\r\nc\u202e ' }).answer.text, 'a[31mb\nc');
});

test('answers add up by choice, and by each choice within a system or a country', () => {
  const results = shapeResults({
    announcement: { ...ROW, kind: 'yes_no', options: '["Yes","No"]' },
    total: 5,
    active: 10,
    picks: [{ pick: 1, n: 1 }, { pick: 0, n: 3 }],
    systems: [{ os: 'linux', pick: 0, n: 2 }, { os: 'linux', pick: 1, n: 1 }, { os: 'macos', pick: 0, n: 1 }],
    countries: [{ country: 'PH', pick: 0, n: 3 }],
    replies: [{ picks: '[0]', text: 'yes please', country: 'PH', version: '0.26.0', os: 'linux', arch: 'x86_64', distro: 'arch', os_version: '', day: '2027-01-02' }],
  });
  assert.deepEqual(results.choices, [
    { label: 'Yes', answers: 3, share: 75 },
    { label: 'No', answers: 1, share: 25 },
  ]);
  assert.equal(results.answers, 5);
  assert.equal(results.picked, 4, 'one answered in words alone');
  assert.equal(results.active_share, 50);
  assert.deepEqual(results.systems, [
    { name: 'linux', answers: 3, counts: [2, 1] },
    { name: 'macos', answers: 1, counts: [1, 0] },
  ]);
  assert.deepEqual(results.countries, [{ name: 'PH', answers: 3, counts: [3, 0] }]);
  assert.deepEqual(results.replies[0].choices, ['Yes']);
});

test('a rating has an average, and picking several shares out of the people who did', () => {
  const rating = shapeResults({
    announcement: { ...ROW, kind: 'rating', options: '["1","2","3","4","5"]' }, total: 2, active: 0,
    picks: [{ pick: 3, n: 1 }, { pick: 4, n: 1 }], systems: [], countries: [], replies: [], pickers: 2,
  });
  assert.equal(rating.average, 4.5);
  assert.equal(rating.active_share, null, 'no one was active, so there is no share to give');
  const several = shapeResults({
    announcement: ROW, total: 2, active: 4, pickers: 2,
    picks: [{ pick: 0, n: 2 }, { pick: 1, n: 1 }], systems: [], countries: [], replies: [],
  });
  assert.deepEqual(several.choices.map((c) => c.share), [100, 50, 0]);
});

test('the CSV quotes what needs it and hands a spreadsheet no formula', () => {
  const csv = csvOf(ROW, [
    { day: '2027-01-02', picks: '[0,2]', text: '=HYPERLINK("x"), "hi"\nthere', country: 'PH', version: '0.26.0', os: 'linux', arch: 'x86_64', distro: 'arch', os_version: '' },
  ]);
  assert.equal(csv, [
    'day,choice,reply,country,version,os,distro,os_version,arch',
    '2027-01-02,a; c,"\'=HYPERLINK(""x""), ""hi""\nthere",PH,0.26.0,linux,arch,,x86_64',
    '',
  ].join('\r\n'));
});
