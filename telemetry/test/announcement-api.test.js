// The app's two announcement routes (docs/distribution/announcements.md
// *Routes*), over the real schema: what the feed serves, and how an answer is
// taken, changed and refused.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import worker from '../src/worker.js';
import { daysBefore, utcDay } from '../src/lib.js';
import { NEEDS_SQLITE, database, sql as sqlText } from '../scripts/local-d1.js';

const TODAY = utcDay();
const RESPONSE = '5b0e1c2a4d9e0b7c3a5f8e1d2c4b6a79';
const ANSWER = {
  v: 1, announcement: 'pollpollpoll', response: RESPONSE, choices: [1], text: 'hjkl please',
  version: '0.26.0', os: 'linux', arch: 'x86_64', distro: 'ubuntu', os_version: '24.04',
};

function environment(overrides = {}) {
  const env = {
    DB: database(),
    RATE_LIMIT_SECRET: 'ab'.repeat(32),
    keys: [],
    allowed: true,
    ...overrides,
  };
  const limiter = (binding) => ({ async limit({ key }) { env.keys.push(`${binding} ${key}`); return { success: env.allowed }; } });
  env.PING_RATE_LIMITER ??= limiter('ping');
  env.ANSWER_RATE_LIMITER ??= limiter('answer');
  return env;
}

function announce(env, fields = {}) {
  const row = {
    id: 'pollpollpoll', kind: 'poll', title: 'What next?', body: '', link: '',
    options: JSON.stringify(['Voice', 'Vim']), multiple: 0, other: 0, comment: 0, systems: '',
    min_version: '', max_version: '', created_at: `${daysBefore(TODAY, 2)}T09:00:00.000Z`, closes_on: '', closed_at: '',
    ...fields,
  };
  const names = Object.keys(row);
  env.DB.raw.prepare(`INSERT INTO announcements (${names.join(', ')}) VALUES (${names.map(() => '?').join(', ')})`).run(...Object.values(row));
  return row;
}

function request(path, { body, country = 'PH', method = body === undefined ? 'GET' : 'POST' } = {}) {
  const made = new Request(`https://c.example${path}`, {
    method,
    headers: { 'cf-connecting-ip': '203.0.113.10' },
    ...(body === undefined ? {} : { body: typeof body === 'string' ? body : JSON.stringify(body) }),
  });
  Object.defineProperty(made, 'cf', { value: country ? { country } : {} });
  return made;
}

test('the feed is every live announcement, newest first, the same for everyone', NEEDS_SQLITE, async () => {
  const env = environment();
  announce(env, { id: 'aaaaaaaaaaaa', title: 'Older' });
  announce(env, { id: 'bbbbbbbbbbbb', title: 'Newer', created_at: `${TODAY}T00:00:00.000Z`, closes_on: TODAY, comment: 1 });
  announce(env, { id: 'cccccccccccc', title: 'Closed', closed_at: `${TODAY}T00:00:00.000Z` });
  announce(env, { id: 'dddddddddddd', title: 'Over', closes_on: daysBefore(TODAY, 1) });
  const response = await worker.fetch(request('/v1/announcements'), env);
  assert.equal(response.status, 200);
  assert.match(response.headers.get('content-type'), /application\/json/);
  assert.equal(response.headers.get('cache-control'), 'no-store');
  const feed = await response.json();
  assert.equal(feed.v, 1);
  assert.deepEqual(feed.announcements.map(({ title }) => title), ['Newer', 'Older']);
  assert.deepEqual(feed.announcements[0], {
    id: 'bbbbbbbbbbbb', kind: 'poll', title: 'Newer', options: ['Voice', 'Vim'], comment: true, closes_on: TODAY,
  });
});

test('an empty feed is a feed, and only GET reads it', NEEDS_SQLITE, async () => {
  const env = environment();
  assert.deepEqual(await (await worker.fetch(request('/v1/announcements'), env)).json(), { v: 1, announcements: [] });
  const post = await worker.fetch(request('/v1/announcements', { body: '{}' }), env);
  assert.equal(post.status, 405);
  assert.equal(post.headers.get('allow'), 'GET, HEAD');
});

test('an answer is filed with the country the edge saw, and nothing that names the install', NEEDS_SQLITE, async () => {
  const env = environment();
  announce(env);
  const response = await worker.fetch(request('/v1/answers', { body: { ...ANSWER, id: 'an install id' } }), env);
  assert.equal(response.status, 204);
  assert.equal(response.headers.get('cache-control'), 'no-store');
  const [row, ...others] = env.DB.rows('SELECT * FROM answers');
  assert.equal(others.length, 0);
  assert.match(row.at, /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/);
  delete row.at;
  assert.deepEqual(row, {
    announcement: 'pollpollpoll', response: RESPONSE, choices: 2, text: 'hjkl please', country: 'PH',
    version: '0.26.0', os: 'linux', arch: 'x86_64', distro: 'ubuntu', os_version: '24.04',
  });
});

test('answering again changes the answer instead of adding one', NEEDS_SQLITE, async () => {
  const env = environment();
  announce(env);
  await worker.fetch(request('/v1/answers', { body: ANSWER }), env);
  await worker.fetch(request('/v1/answers', { body: { ...ANSWER, choices: [0], text: '' }, country: null }), env);
  assert.deepEqual(env.DB.rows('SELECT choices, text, country FROM answers'), [{ choices: 1, text: '', country: 'ZZ' }]);
  await worker.fetch(request('/v1/answers', { body: { ...ANSWER, response: 'f'.repeat(32) } }), env);
  assert.equal(env.DB.rows('SELECT * FROM answers').length, 2, "another person's is another row");
});

test('an answer that answers nothing is refused, in JSON, and writes nothing', NEEDS_SQLITE, async () => {
  const env = environment();
  announce(env);
  announce(env, { id: 'closedclosed', closed_at: `${TODAY}T00:00:00.000Z` });
  announce(env, { id: 'overoverover', closes_on: daysBefore(TODAY, 1) });
  for (const [body, status] of [
    ['not json', 400], [{}, 400], [{ ...ANSWER, choices: [5] }, 400], [{ ...ANSWER, choices: [] }, 400],
    [{ ...ANSWER, announcement: 'zzzzzzzzzzzz' }, 404], [{ ...ANSWER, announcement: 'closedclosed' }, 410],
    [{ ...ANSWER, announcement: 'overoverover' }, 410], [{ ...ANSWER, pad: 'x'.repeat(20000) }, 413],
  ]) {
    const response = await worker.fetch(request('/v1/answers', { body }), env);
    assert.equal(response.status, status, JSON.stringify(body).slice(0, 80));
    assert.match((await response.json()).error, /\S/);
  }
  assert.equal((await worker.fetch(request('/v1/answers'), env)).status, 405);
  assert.deepEqual(env.DB.rows('SELECT * FROM answers'), []);
});

test('the longest reply fits, in any script', NEEDS_SQLITE, async () => {
  const env = environment();
  announce(env, { kind: 'text', options: '[]' });
  const text = '語'.repeat(2000);
  const response = await worker.fetch(request('/v1/answers', { body: { ...ANSWER, choices: [], text } }), env);
  assert.equal(response.status, 204);
  assert.equal(env.DB.rows('SELECT text FROM answers')[0].text, text);
});

test('both routes are rate limited, each under its own key, before the database is read', NEEDS_SQLITE, async () => {
  const env = environment({ allowed: false });
  env.DB = { prepare() { throw new Error('the database was read'); } };
  for (const made of [request('/v1/announcements'), request('/v1/answers', { body: ANSWER })]) {
    const response = await worker.fetch(made, env);
    assert.equal(response.status, 429);
    assert.equal(response.headers.get('retry-after'), '60');
    assert.match((await response.json()).error, /\S/);
  }
  assert.equal(env.keys.length, 2);
  assert.match(env.keys[0], /^ping feed:v1:[0-9a-f]{64}$/);
  assert.match(env.keys[1], /^answer answer:v1:[0-9a-f]{64}$/);
  assert.notEqual(env.keys[0].split(':').at(-1), env.keys[1].split(':').at(-1), 'one network, unlinkable digests');
  assert.doesNotMatch(env.keys.join(' '), /203\.0\.113/);
  const closed = environment({ RATE_LIMIT_SECRET: undefined });
  assert.equal((await worker.fetch(request('/v1/answers', { body: ANSWER }), closed)).status, 503);
});

test('a ping files the machine, and an older client leaves it blank', NEEDS_SQLITE, async () => {
  const env = environment();
  const ping = { v: 3, id: '6f1c2a4d9e0b7c3a5f8e1d2c4b6a7980', version: '0.26.0', os: 'linux', arch: 'x86_64', distro: 'arch', terminal: 'kitty', install: 'aur', cpus: 8, memory_gb: 16, runs_in: ['ssh'] };
  assert.equal((await worker.fetch(request('/v1/ping', { body: ping }), env)).status, 204);
  assert.deepEqual(env.DB.rows('SELECT terminal, install, cpus, memory_gb, runs_in FROM pings'),
    [{ terminal: 'kitty', install: 'aur', cpus: 8, memory_gb: 16, runs_in: 'ssh' }]);
  await worker.fetch(request('/v1/ping', { body: { ...ping, terminal: 'foot', runs_in: undefined } }), env);
  assert.deepEqual(env.DB.rows('SELECT terminal, runs_in FROM pings'), [{ terminal: 'foot', runs_in: '' }],
    "the day's second ping refreshes the machine too");
  await worker.fetch(request('/v1/ping', { body: { v: 1, id: 'f'.repeat(32), version: '0.1.0', os: 'macos', arch: 'aarch64' } }), env);
  assert.deepEqual(env.DB.rows("SELECT terminal, install, cpus, memory_gb, runs_in FROM pings WHERE os = 'macos'"),
    [{ terminal: '', install: '', cpus: 0, memory_gb: 0, runs_in: '' }]);
});

test('the retention cron takes old answers, and announcements that closed as long ago', NEEDS_SQLITE, async () => {
  const env = environment({ RETENTION_DAYS: '30' });
  const old = `${daysBefore(TODAY, 40)}T00:00:00.000Z`;
  announce(env, { id: 'closedlongag', created_at: old, closed_at: old });
  announce(env, { id: 'endedlongago', created_at: old, closes_on: daysBefore(TODAY, 35) });
  announce(env, { id: 'stillrunning', created_at: old });
  announce(env, { id: 'closedlately', created_at: old, closed_at: `${daysBefore(TODAY, 2)}T00:00:00.000Z` });
  const answer = env.DB.raw.prepare("INSERT INTO answers (announcement, response, at, country, version, os, arch) VALUES (?, ?, ?, 'PH', '1.0.0', 'linux', 'x86_64')");
  answer.run('stillrunning', '1'.repeat(32), old);
  answer.run('stillrunning', '2'.repeat(32), `${TODAY}T00:00:00.000Z`);
  answer.run('closedlongag', '3'.repeat(32), `${daysBefore(TODAY, 29)}T00:00:00.000Z`);
  const jobs = [];
  await worker.scheduled(null, env, { waitUntil: (job) => jobs.push(job) });
  await Promise.all(jobs);
  assert.deepEqual(env.DB.rows('SELECT id FROM announcements ORDER BY id').map(({ id }) => id), ['closedlately', 'stillrunning']);
  assert.deepEqual(env.DB.rows('SELECT response FROM answers').map(({ response }) => response[0]), ['2'],
    'no answer outlives the question it answers');
});

test('a deployment that ran every migration has the same tables as a new one', NEEDS_SQLITE, () => {
  const describe = (db) => Object.fromEntries(['pings', 'announcements', 'answers'].map((table) => [
    table, db.rows(`PRAGMA table_info(${table})`).map(({ name, type, notnull, dflt_value: value, pk }) => [name, type, notnull, value, pk]),
  ]));
  const fresh = database('schema.sql');
  const migrated = database();
  migrated.raw.exec('DROP TABLE pings; DROP TABLE announcements; DROP TABLE answers;');
  migrated.raw.exec('CREATE TABLE pings (day TEXT NOT NULL, id TEXT NOT NULL, country TEXT NOT NULL, version TEXT NOT NULL, os TEXT NOT NULL, arch TEXT NOT NULL, PRIMARY KEY (day, id))');
  for (const file of ['migrations/0001_platform.sql', 'migrations/0002_announcements.sql']) migrated.raw.exec(sqlText(file));
  assert.deepEqual(describe(migrated), describe(fresh));
});
