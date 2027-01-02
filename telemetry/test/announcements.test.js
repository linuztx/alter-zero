// The announcements' pure half (docs/distribution/announcements.md): what the
// form may say, what the app is served, what an answer must look like, and how
// answers become numbers. No request, no database, no clock.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import {
  ANSWER_TEXT_MAX,
  OPTIONS_MAX,
  TITLE_MAX,
  answerFits,
  answersCsv,
  choiceLabels,
  choicesToMask,
  cleanText,
  feedItem,
  isLive,
  maskToChoices,
  newAnnouncementId,
  percents,
  readDraft,
  shapeResults,
  validateAnswer,
} from '../src/announcements.js';

const TODAY = '2027-01-02';
const form = (fields) => {
  const params = new URLSearchParams();
  for (const [name, value] of Object.entries(fields)) {
    for (const one of [value].flat()) params.append(name, one);
  }
  return params;
};
const POLL = {
  kind: 'poll',
  title: 'What should we build next?',
  options: 'Voice input\nVim keys\nShared sessions',
};

/** A row as the table holds it. */
const row = (overrides = {}) => ({
  id: 'k3v9q2m7x1pd',
  kind: 'poll',
  title: 'What should we build next?',
  body: '',
  link: '',
  options: JSON.stringify(['Voice input', 'Vim keys', 'Shared sessions']),
  multiple: 0,
  other: 0,
  comment: 0,
  systems: '',
  min_version: '',
  max_version: '',
  created_at: '2026-12-30T09:00:00.000Z',
  closes_on: '',
  closed_at: '',
  ...overrides,
});

const ANSWER = {
  v: 1,
  announcement: 'k3v9q2m7x1pd',
  response: '5b0e1c2a4d9e0b7c3a5f8e1d2c4b6a79',
  choices: [1],
  text: '',
  version: '0.13.0',
  os: 'linux',
  arch: 'x86_64',
  distro: 'ubuntu',
  os_version: '24.04',
};

test('a poll is read from the form with its answers, one per line', () => {
  const read = readDraft(form({ ...POLL, options: ' Voice input \n\nVim keys\r\nShared sessions\n' }), TODAY);
  assert.deepEqual(read.errors, {});
  assert.deepEqual(read.draft, {
    kind: 'poll',
    title: 'What should we build next?',
    body: '',
    link: '',
    options: ['Voice input', 'Vim keys', 'Shared sessions'],
    multiple: false,
    other: false,
    comment: false,
    systems: [],
    min_version: '',
    max_version: '',
    closes_on: '',
  });
});

test('each kind keeps only the fields it can use', () => {
  const extras = { options: 'a\nb', multiple: 'on', other: 'on', comment: 'on' };
  const kinds = {
    note: { options: [], multiple: false, other: false, comment: true },
    yes_no: { options: ['Yes', 'No'], multiple: false, other: false, comment: true },
    poll: { options: ['a', 'b'], multiple: true, other: true, comment: true },
    text: { options: [], multiple: false, other: false, comment: false },
  };
  for (const [kind, want] of Object.entries(kinds)) {
    const { draft, errors } = readDraft(form({ kind, title: 'Hello', ...extras }), TODAY);
    assert.deepEqual(errors, {}, kind);
    const { options, multiple, other, comment } = draft;
    assert.deepEqual({ options, multiple, other, comment }, want, kind);
  }
});

test('what is wrong is said beside the field it is wrong in, and the words come back', () => {
  const cases = [
    [{ kind: 'quiz', title: 'x' }, 'kind'],
    [{ kind: 'note', title: '   ' }, 'title'],
    [{ kind: 'note', title: 'x'.repeat(TITLE_MAX + 1) }, 'title'],
    [{ kind: 'note', title: 'x', body: 'y'.repeat(1001) }, 'body'],
    [{ kind: 'note', title: 'x', link: 'http://example.com' }, 'link'],
    [{ kind: 'note', title: 'x', link: 'javascript:alert(1)' }, 'link'],
    [{ kind: 'note', title: 'x', link: 'https://user:pass@example.com/' }, 'link'],
    [{ kind: 'note', title: 'x', link: 'https://exa mple.com/' }, 'link'],
    [{ ...POLL, options: 'only one' }, 'options'],
    [{ ...POLL, options: Array.from({ length: OPTIONS_MAX + 1 }, (_, i) => `n${i}`).join('\n') }, 'options'],
    [{ ...POLL, options: 'Yes\nyes' }, 'options'],
    [{ ...POLL, options: `ok\n${'z'.repeat(81)}` }, 'options'],
    [{ ...POLL, closes_on: '2027-01-01' }, 'closes_on'],
    [{ ...POLL, closes_on: '2027-02-31' }, 'closes_on'],
    [{ ...POLL, closes_on: 'soon' }, 'closes_on'],
    [{ ...POLL, min_version: 'latest' }, 'min_version'],
    [{ ...POLL, min_version: '0.13.0', max_version: '0.12.0' }, 'max_version'],
    [{ ...POLL, systems: 'beos' }, 'systems'],
  ];
  for (const [fields, field] of cases) {
    const read = readDraft(form(fields), TODAY);
    assert.equal(read.draft, null, JSON.stringify(fields));
    assert.deepEqual(Object.keys(read.errors), [field], JSON.stringify(fields));
    assert.match(read.errors[field], /\S/);
    assert.equal(read.values.title, fields.title, 'nothing typed is lost');
  }
});

test('an audience and a closing day are kept as the app compares them', () => {
  const { draft } = readDraft(form({
    ...POLL, systems: ['macos', 'linux', 'linux'], min_version: 'v0.12.0', max_version: '0.13.0', closes_on: TODAY,
  }), TODAY);
  assert.deepEqual(draft.systems, ['linux', 'macos']);
  assert.equal(draft.min_version, '0.12.0');
  assert.equal(draft.max_version, '0.13.0');
  assert.equal(draft.closes_on, TODAY, 'the closing day itself still counts');
  const everyone = readDraft(form({ ...POLL, systems: ['windows', 'macos', 'linux'] }), TODAY);
  assert.deepEqual(everyone.draft.systems, [], 'all of them is everyone');
});

test('text loses what a terminal would act on and keeps what a person typed', () => {
  assert.equal(cleanText('a\u001b[31mred\u0007\u009b0m'), 'a[31mred0m');
  assert.equal(cleanText('safe\u202Etxt.exe\u2066x\u2069'), 'safetxt.exex');
  assert.equal(cleanText(' line one \r\nline\ttwo\n\n\n\nthree '), 'line one\nline two\n\nthree');
  assert.equal(cleanText('日本語 👩‍👩‍👧 é'), '日本語 👩‍👩‍👧 é', 'scripts and joined emoji stay whole');
  assert.equal(cleanText('one\ntwo', { lines: false }), 'one two');
  assert.equal(cleanText(7), '');
});

test('the app is served what it draws and nothing it does not need', () => {
  assert.deepEqual(feedItem(row()), {
    id: 'k3v9q2m7x1pd',
    kind: 'poll',
    title: 'What should we build next?',
    options: ['Voice input', 'Vim keys', 'Shared sessions'],
  });
  assert.deepEqual(
    feedItem(row({
      kind: 'note', options: '[]', body: 'Updating takes one command.', link: 'https://example.com/',
      comment: 1, systems: 'linux,macos', min_version: '0.12.0', max_version: '0.13.0', closes_on: '2027-01-09',
    })),
    {
      id: 'k3v9q2m7x1pd', kind: 'note', title: 'What should we build next?', body: 'Updating takes one command.',
      link: 'https://example.com/', comment: true, systems: ['linux', 'macos'], min_version: '0.12.0',
      max_version: '0.13.0', closes_on: '2027-01-09',
    },
  );
  assert.equal(feedItem(row({ multiple: 1, other: 1 })).multiple, true);
  assert.equal(feedItem(row({ multiple: 1, other: 1 })).other, true);
});

test('an announcement is live until it is closed or its last day is over', () => {
  assert.equal(isLive(row(), TODAY), true);
  assert.equal(isLive(row({ closes_on: TODAY }), TODAY), true);
  assert.equal(isLive(row({ closes_on: '2027-01-01' }), TODAY), false);
  assert.equal(isLive(row({ closed_at: '2027-01-01T00:00:00.000Z' }), TODAY), false);
});

test('ids are short, unguessable from one another and safe in an address', () => {
  assert.match(newAnnouncementId(Uint8Array.from({ length: 12 }, (_, i) => i * 21)), /^[a-z0-9]{12}$/);
  assert.notEqual(newAnnouncementId(new Uint8Array(12)), newAnnouncementId(new Uint8Array(12).fill(1)));
});

test('a well-formed answer keeps its nine fields and no others', () => {
  const verdict = validateAnswer({ ...ANSWER, text: ' hjkl\u001b in the box ', hostname: 'mine' });
  assert.deepEqual(verdict, { ok: true, answer: {
    announcement: ANSWER.announcement, response: ANSWER.response, choices: [1], text: 'hjkl in the box',
    version: '0.13.0', os: 'linux', arch: 'x86_64', distro: 'ubuntu', os_version: '24.04',
  } });
  const { distro: _d, os_version: _v, text: _t, choices: _c, ...least } = ANSWER;
  const plain = validateAnswer(least);
  assert.equal(plain.ok, true, 'a Mac names no distribution and a note has no choice');
  assert.deepEqual(
    [plain.answer.distro, plain.answer.os_version, plain.answer.text, plain.answer.choices],
    ['', '', '', []],
  );
});

test('a malformed answer is refused with the reason', () => {
  const bad = [
    null, [], 'x', { ...ANSWER, v: 2 }, { ...ANSWER, announcement: '../x' }, { ...ANSWER, response: 'abc' },
    { ...ANSWER, choices: 1 }, { ...ANSWER, choices: [1, 1] }, { ...ANSWER, choices: [-1] },
    { ...ANSWER, choices: [0.5] }, { ...ANSWER, choices: ['1'] }, { ...ANSWER, choices: [OPTIONS_MAX + 1] },
    { ...ANSWER, text: 5 }, { ...ANSWER, text: 'x'.repeat(ANSWER_TEXT_MAX + 1) },
    { ...ANSWER, os: 'Linux' }, { ...ANSWER, version: '' }, { ...ANSWER, arch: undefined }, { ...ANSWER, distro: 'Ubuntu' },
  ];
  for (const body of bad) {
    const verdict = validateAnswer(body);
    assert.equal(verdict.ok, false, JSON.stringify(body));
    assert.match(verdict.error, /\S/);
  }
  assert.equal(validateAnswer({ ...ANSWER, text: '👋'.repeat(ANSWER_TEXT_MAX) }).ok, true,
    'the limit counts characters, not UTF-16 units');
});

test('an answer has to answer the question it names', () => {
  const answer = (fields) => validateAnswer({ ...ANSWER, ...fields }).answer;
  const note = row({ kind: 'note', options: '[]' });
  const yesNo = row({ kind: 'yes_no', options: '["Yes","No"]' });
  const text = row({ kind: 'text', options: '[]' });
  const several = row({ multiple: 1 });
  const open = row({ other: 1 });
  const fits = [
    [row(), { choices: [2] }], [row(), { choices: [0], text: 'because' }],
    [several, { choices: [0, 2] }], [open, { choices: [3], text: 'A web view' }],
    [row({ other: 1, multiple: 1 }), { choices: [0, 3], text: 'and a web view' }],
    [yesNo, { choices: [0] }], [yesNo, { choices: [1], text: 'too small' }],
    [text, { choices: [], text: 'The first build' }], [note, { choices: [], text: 'Thank you' }],
  ];
  for (const [announcement, fields] of fits) {
    assert.equal(answerFits(announcement, answer(fields)), null, JSON.stringify(fields));
  }
  const misses = [
    [row(), { choices: [] }], [row(), { choices: [0, 1] }], [row(), { choices: [3], text: 'x' }],
    [open, { choices: [3] }], [open, { choices: [4], text: 'x' }],
    [yesNo, { choices: [2] }], [yesNo, { choices: [] }],
    [text, { choices: [] }], [text, { choices: [0], text: 'x' }],
    [note, { choices: [] }], [note, { choices: [0], text: 'x' }],
  ];
  for (const [announcement, fields] of misses) {
    assert.match(answerFits(announcement, answer(fields)) ?? '', /\S/, `${announcement.kind} ${JSON.stringify(fields)}`);
  }
});

test('choices are stored as one number and come back as they went', () => {
  for (const choices of [[], [0], [7], [0, 2, 8]]) {
    assert.deepEqual(maskToChoices(choicesToMask(choices)), choices);
  }
  assert.equal(choicesToMask([0, 2]), 5);
  assert.deepEqual(choiceLabels(row({ other: 1 }), choicesToMask([1, 3])), ['Vim keys', 'Something else']);
  assert.deepEqual(choiceLabels(row(), 0), []);
});

test('shares are whole and add up to a hundred', () => {
  assert.deepEqual(percents([165, 119, 82, 46]), [40, 29, 20, 11]);
  assert.deepEqual(percents([1, 1, 1]), [34, 33, 33]);
  assert.deepEqual(percents([4, 1, 0, 1]), [66, 17, 0, 17], 'equal counts read the same');
  assert.deepEqual(percents([0, 0]), [0, 0], 'nobody answered yet');
  assert.deepEqual(percents([5]), [100]);
  assert.equal(percents([1, 2, 3, 4, 5, 6, 7]).reduce((a, b) => a + b), 100);
});

test('answers become one result: the options, the systems and the countries', () => {
  const results = shapeResults({
    row: row({ other: 1 }),
    filters: {},
    tallies: [
      { choices: 1, os: 'linux', n: 3 }, { choices: 2, os: 'linux', n: 1 },
      { choices: 1, os: 'macos', n: 1 }, { choices: 8, os: 'macos', n: 1 },
    ],
    countries: [{ country: 'PH', n: 4 }, { country: 'DE', n: 2 }],
    versions: [{ version: '0.13.0', n: 6 }],
    replies: [{ response: ANSWER.response, at: '2027-01-02T01:00:00.000Z', choices: 8, text: 'A web view', country: 'PH', version: '0.13.0', os: 'macos', arch: 'aarch64', distro: '', os_version: '15.3.1' }],
    repliesTotal: 1,
    answersTotal: 6,
    people: 120,
    today: TODAY,
  });
  assert.equal(results.total, 6);
  assert.deepEqual(results.options, [
    { index: 0, label: 'Voice input', count: 4, percent: 66 },
    { index: 1, label: 'Vim keys', count: 1, percent: 17 },
    { index: 2, label: 'Shared sessions', count: 0, percent: 0 },
    { index: 3, label: 'Something else', count: 1, percent: 17 },
  ]);
  assert.deepEqual(results.systems, [
    { os: 'linux', total: 4, percents: [75, 25, 0, 0] },
    { os: 'macos', total: 2, percents: [50, 0, 0, 50] },
  ]);
  assert.deepEqual(results.countries, [{ country: 'PH', answers: 4 }, { country: 'DE', answers: 2 }]);
  assert.deepEqual(results.versions, [{ version: '0.13.0', answers: 6 }]);
  assert.deepEqual(results.replies[0].choices, ['Something else']);
  assert.equal(results.people, 120);
  assert.equal(results.live, true);
});

test('with more than one choice a share is of the people who answered', () => {
  const { options, total, systems } = shapeResults({
    row: row({ multiple: 1 }), filters: {}, today: TODAY,
    tallies: [{ choices: 3, os: 'linux', n: 2 }, { choices: 2, os: 'linux', n: 2 }],
    countries: [], versions: [], replies: [], repliesTotal: 0, answersTotal: 4, people: 0,
  });
  assert.equal(total, 4, 'four people, six ticks');
  assert.deepEqual(options.map(({ count, percent }) => [count, percent]), [[2, 50], [4, 100], [0, 0]]);
  assert.deepEqual(systems[0].percents, [50, 100, 0]);
});

test('the export quotes its cells and hands a spreadsheet no formula', () => {
  const csv = answersCsv(row({ other: 1, title: 'Next?' }), [
    { at: '2027-01-02T01:00:00.000Z', choices: 10, text: '=HYPERLINK("http://x","y"), and\na second line', country: 'PH', os: 'linux', distro: 'ubuntu', os_version: '24.04', arch: 'x86_64', version: '0.13.0' },
    { at: '2027-01-02T02:00:00.000Z', choices: 1, text: '', country: 'ZZ', os: 'macos', distro: '', os_version: '15.3.1', arch: 'aarch64', version: '0.13.0' },
  ]);
  assert.equal(csv,
    'at,answer,text,country,os,distro,os_version,arch,version\r\n'
    + `2027-01-02T01:00:00.000Z,Vim keys; Something else,"'=HYPERLINK(""http://x"",""y""), and\na second line",PH,linux,ubuntu,24.04,x86_64,0.13.0\r\n`
    + '2027-01-02T02:00:00.000Z,Voice input,,ZZ,macos,,15.3.1,aarch64,0.13.0\r\n');
});
