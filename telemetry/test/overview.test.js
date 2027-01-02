// The overview page (docs/distribution/telemetry.md *The website*): every
// number in the stats document, drawn, and nothing that isn't in it.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { shapeStats } from '../src/lib.js';
import { renderOverview } from '../src/overview.js';
import { open } from './dom.js';

const ATTACK = '"><img src=x onerror=alert(1)></script><script>alert(2)</script>&';
const TODAY = '2027-01-02';

const stats = (fields = {}, days = 3) => shapeStats({
  today: TODAY, days,
  daily: [{ day: '2027-01-01', users: 8 }, { day: TODAY, users: 6 }],
  newInstalls: [{ day: TODAY, installs: 2 }],
  countries: [{ country: 'DE', users: 5 }, { country: 'PH', users: 3 }, { country: 'ZZ', users: 1 }],
  versions: [{ version: '0.26.0', users: 7 }, { version: '0.25.0', users: 2 }],
  oses: [{ os: 'linux', users: 6 }, { os: 'macos', users: 3 }, { os: 'windows', users: 1 }],
  platforms: [{ platform: 'ubuntu', os_version: '24.04', users: 6 }, { platform: 'macos', os_version: '15.3.1', users: 3 }, { platform: 'windows', os_version: '', users: 1 }],
  totals: { users_7d: 9, users_30d: 1648, installs: 2039 },
  machines: [
    { fact: 'terminal', value: 'kitty', users: 5 }, { fact: 'install', value: 'npm', users: 4 }, { fact: 'install', value: 'aur', users: 1 },
    { fact: 'cpus', value: '8', users: 3 }, { fact: 'memory_gb', value: '16', users: 5 }, { fact: 'runs_in', value: 'container+ssh', users: 1 },
  ],
  generatedAt: '2027-01-02T12:00:00.000Z',
  ...fields,
});
const LIVE = [{
  id: 'pollpollpoll', kind: 'poll', title: 'What next?', created_at: '2026-12-30T09:00:00.000Z', closes_on: '2027-01-09', closed_at: '',
  answers: 3, live: true, shares: [{ label: 'Voice', count: 2, percent: 67 }, { label: 'Vim', count: 1, percent: 33 }],
}];
const render = (fields, more = {}) => renderOverview(stats(fields, more.days), { nonce: 'n', ...more });
const section = (page, title) => page.all('.panel').find((panel) => panel.querySelector('h2')?.textContent === title);
const list = (panel) => panel.querySelectorAll('tr').map((row) => [row.querySelector('th').textContent, row.querySelector('.n').textContent]);

test('the four numbers lead, and today says how it compares', () => {
  const page = open(render());
  const numbers = page.all('.numbers div').map((one) => [one.querySelector('dt').textContent, ...one.querySelectorAll('dd').map((value) => value.textContent)]);
  assert.deepEqual(numbers, [
    ['people today', '6', '↓ 2 since yesterday'], ['last 7 days', '9'], ['last 30 days', '1,648'], ['every install seen', '2,039'],
  ]);
  const up = open(render({ daily: [{ day: '2027-01-01', users: 4 }, { day: TODAY, users: 6 }] }));
  assert.equal(up.find('.numbers .good').textContent, '↑ 2');
  const same = open(render({ daily: [{ day: '2027-01-01', users: 6 }, { day: TODAY, users: 6 }] }));
  assert.match(same.find('.numbers').textContent, /same as yesterday/);
  assert.doesNotMatch(open(render({}, { days: 1 })).find('.numbers').textContent, /yesterday/, 'one day has nothing to compare with');
});

test('the chart is a list of days, read a day at a time', () => {
  const page = open(render());
  const days = page.all('.bars button');
  assert.deepEqual(days.map((day) => day.getAttribute('aria-label')), [
    'Dec 31, 2026 · 0 people · 0 new', 'Jan 1 · 8 people · 0 new', 'Jan 2 · 6 people · 2 new',
  ]);
  const readout = page.find('.readout');
  assert.equal(readout.textContent, 'Jan 2 · 6 people · 2 new', 'today, until one is pointed at');
  days[1].fire('mouseenter');
  assert.equal(readout.textContent, 'Jan 1 · 8 people · 0 new');
  page.find('.bars').fire('mouseleave');
  assert.equal(readout.textContent, 'Jan 2 · 6 people · 2 new');
  const stops = () => days.filter((day) => day.tabIndex === 0);
  assert.deepEqual(stops(), [days[2]]);
  assert.equal(days[2].fire('keydown', { key: 'Home' }).defaultPrevented, true);
  assert.deepEqual([stops(), page.document.activeElement], [[days[0]], days[0]]);
  days[0].fire('keydown', { key: 'ArrowLeft' });
  assert.equal(page.document.activeElement, days[0], 'it stops at its ends');
  days[0].fire('keydown', { key: 'ArrowRight' });
  days[1].fire('keydown', { key: 'End' });
  assert.equal(page.document.activeElement, days[2]);
  assert.equal(days[2].fire('keydown', { key: 'Tab' }).defaultPrevented, false);
});

test('new installs have a scale of their own, since they are a fraction of people', () => {
  const text = render({ daily: [{ day: TODAY, users: 400 }], newInstalls: [{ day: TODAY, installs: 4 }] });
  assert.match(text, /--users:100\.00%;--new:100\.00%/);
  const page = open(text);
  assert.deepEqual(page.all('.scale').map((scale) => scale.textContent), ['4003002001000', '43210']);
  const [people, fresh] = page.all('[data-series-button]');
  assert.equal(page.find('.chart').dataset.series, 'users');
  fresh.click();
  assert.equal(page.find('.chart').dataset.series, 'new');
  assert.deepEqual([people, fresh].map((button) => button.getAttribute('aria-pressed')), ['false', 'true']);
});

test('the axis names a few days, whatever the window', () => {
  const axis = (days) => open(render({}, { days })).all('.axis span').map((label) => label.textContent);
  assert.deepEqual(axis(1), ['Jan 2']);
  assert.deepEqual(axis(3), ['Dec 31', 'Jan 1', 'Jan 2']);
  assert.deepEqual(axis(30), ['Dec 4', 'Dec 11', 'Dec 19', 'Dec 26', 'Jan 2']);
  assert.equal(axis(365).length, 5);
});

test('the lists say what runs it and where', () => {
  const page = open(render());
  assert.deepEqual(list(section(page, 'Systems')), [
    ['linux', '6'], ['macos', '3'], ['windows', '1'], ['ubuntu 24.04', '6'], ['macos 15.3.1', '3'],
  ], 'a system with no version of its own is not listed twice');
  assert.deepEqual(list(section(page, 'Countries')), [['Germany', '5'], ['Philippines', '3'], ['Unknown', '1']]);
  assert.deepEqual(list(section(page, 'Versions')), [['0.26.0', '7'], ['0.25.0', '2']]);
  assert.deepEqual(list(section(page, 'Terminals')), [['kitty', '5']]);
  assert.deepEqual(list(section(page, 'Installed with')), [['npm', '4'], ['aur', '1'], ['inside a container', '1'], ['over ssh', '1']]);
  assert.deepEqual(list(section(page, 'Machines')), [['8 cores', '3'], ['16 GB', '5']]);
});

test('a country in the list lights up on the map', () => {
  const page = open(render());
  const row = section(page, 'Countries').querySelector('tr[data-country="DE"]');
  const lit = page.find('.lit[data-country="DE"]');
  row.fire('mouseenter');
  assert.ok(lit.classList.contains('here'));
  assert.ok(!page.find('.lit[data-country="PH"]').classList.contains('here'));
  row.fire('mouseleave');
  assert.ok(!lit.classList.contains('here'));
  lit.fire('mouseenter');
  assert.ok(row.classList.contains('here'));
});

test('windows are links, with a key each, and an odd one joins them', () => {
  const chips = (days) => open(render({}, { days })).all('.chip')
    .map((chip) => [chip.textContent, chip.getAttribute('href'), chip.dataset.key, chip.getAttribute('aria-current')]);
  assert.deepEqual(chips(30), [
    ['7d', '/?days=7', '1', null], ['30d', '/?days=30', '2', 'page'], ['90d', '/?days=90', '3', null], ['1y', '/?days=365', '4', null],
  ]);
  assert.deepEqual(chips(14)[1], ['14d', '/?days=14', undefined, 'page']);
  assert.match(render({}, { days: 90 }), /href="\/v1\/stats\?days=90"/, 'the same numbers as JSON');
});

test('every day is in a table too', () => {
  const page = open(render());
  const rows = section(page, 'Day by day').querySelectorAll('tbody tr').map((row) => row.querySelectorAll('th, td').map((cell) => cell.textContent));
  assert.deepEqual(rows, [['2027-01-02', '6', '2'], ['2027-01-01', '8', '0'], ['2026-12-31', '0', '0']]);
});

test('what is being said shows to whoever may read it, and to nobody else', () => {
  const page = open(render({}, { live: LIVE, signedIn: true }));
  const panel = section(page, 'Live announcement');
  assert.equal(panel.querySelector('a').getAttribute('href'), '/announcements/pollpollpoll');
  assert.match(panel.textContent, /What next\?.*poll · 3 answers · closes Jan 9/s);
  assert.deepEqual(panel.querySelectorAll('.choices li').map((row) => row.textContent.trim()), ['Voice67% 2', 'Vim33% 1']);
  assert.equal(section(open(render()), 'Live announcement'), undefined);
  assert.equal(section(open(render({}, { live: [], signedIn: true })), 'Live announcement'), undefined);
});

test('a database with nothing in it says so', () => {
  const empty = render({ daily: [], newInstalls: [], countries: [], versions: [], oses: [], platforms: [], totals: {}, machines: [] });
  const page = open(empty);
  assert.match(page.find('.chart, .empty').textContent, /No pings in these days yet/);
  assert.match(section(page, 'Machines').textContent, /send what they run in/);
  assert.equal(page.all('.lit').length, 0);
  assert.doesNotMatch(empty.replace(/<script[\s\S]*?<\/script>/g, ''), /NaN|Infinity|undefined/);
});

test('hostile rows are printed, never run', () => {
  const hostile = { countries: [{ country: ATTACK, users: 4 }], versions: [{ version: ATTACK, users: 4 }], oses: [{ os: ATTACK, users: 4 }], platforms: [{ platform: ATTACK, os_version: ATTACK, users: 4 }], machines: [{ fact: 'terminal', value: ATTACK, users: 4 }, { fact: 'runs_in', value: ATTACK, users: 1 }] };
  const text = render(hostile, { live: [{ ...LIVE[0], title: ATTACK, shares: [{ label: ATTACK, count: 1, percent: 100 }] }], signedIn: true });
  assert.ok(!text.includes(ATTACK));
  assert.ok(text.includes('&lt;img'));
  assert.equal((text.match(/<script\b/g) ?? []).length, 2);
  open(text);
  const junk = open(render({ daily: [{ day: TODAY, users: '<b>7</b>' }, { day: '2027-01-01', users: 3 }], versions: [{ version: 'x', users: '<i>4</i>' }], totals: { users_7d: 'x', users_30d: -5, installs: Infinity } }));
  assert.deepEqual(junk.all('.numbers dd').map((value) => value.textContent), ['0', '↓ 3 since yesterday', '0', '0', '0'], 'a number that isn\'t one reads as none');
  assert.equal(junk.all('b, i[onclick]').length, 0);
});
