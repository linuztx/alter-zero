// Announcements over a real SQLite (docs/distribution/announcements.md): what
// the app is handed, what an answer writes, and who may publish to everyone's
// terminal.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import worker from '../src/worker.js';
import { daysBefore, utcDay } from '../src/lib.js';
import { NO_SQLITE, openEnv, realDb } from './d1.js';

const options = { skip: NO_SQLITE };
const IP = { 'cf-connecting-ip': '203.0.113.10' };
const ENDS = daysBefore(utcDay(), -14);
const FORM = { kind: 'yes_no', title: 'Ship it?', body: 'Say so.', options: '', reply: 'on', ends: ENDS, action: 'publish' };

const at = (path, init = {}) => new Request(`https://c.example${path}`, { redirect: 'manual', ...init });
const post = (path, fields) => {
  const body = new URLSearchParams();
  for (const [key, value] of Object.entries(fields)) for (const one of [value].flat()) body.append(key, one);
  return at(path, { method: 'POST', body });
};
const answerTo = (announcement, fields = {}, country = 'PH') => {
  const request = at('/v1/answers', {
    method: 'POST',
    headers: { ...IP, 'content-type': 'application/json' },
    body: JSON.stringify({ v: 1, announcement, id: 'ab'.repeat(16), picks: [0], text: '', version: '0.26.0', os: 'linux', arch: 'x86_64', distro: 'arch', ...fields }),
  });
  Object.defineProperty(request, 'cf', { value: { country } });
  return request;
};
/** Publish `fields` as the author and hand back its id. */
async function publish(env, fields = {}) {
  const response = await worker.fetch(post('/announcements?token=s3cret', { ...FORM, ...fields }), env);
  assert.equal(response.status, 303, await response.clone().text());
  return /\/announcements\/([0-9a-f]{16})/.exec(response.headers.get('location'))[1];
}
const feed = async (env) => (await (await worker.fetch(at('/v1/announcements', { headers: IP }), env)).json()).announcements;

test('what is published reaches the app, newest first, until it ends', options, async () => {
  const db = realDb(), env = openEnv(db);
  assert.deepEqual(await feed(env), []);
  const first = await publish(env);
  const second = await publish(env, { kind: 'notice', title: 'News', os: ['linux', 'macos'], min_version: '0.27.0' });
  await publish(env, { title: 'Not yet', action: 'draft' });
  assert.deepEqual(await feed(env), [
    { id: second, kind: 'notice', title: 'News', body: 'Say so.', options: [], reply: false, os: ['linux', 'macos'], min_version: '0.27.0', ends: ENDS },
    { id: first, kind: 'yes_no', title: 'Ship it?', body: 'Say so.', options: ['Yes', 'No'], reply: true, ends: ENDS },
  ]);
  await worker.fetch(post(`/announcements/${second}?token=s3cret`, { action: 'end' }), env);
  assert.deepEqual((await feed(env)).map((item) => item.id), [first]);
  db.db.prepare('UPDATE announcements SET ends = ?').run(daysBefore(utcDay(), 1));
  assert.deepEqual(await feed(env), [], 'a date that has passed ends it with nobody pressing anything');
});

test('an answer is stored once with its country and system, and changing it replaces it', options, async () => {
  const db = realDb(), env = openEnv(db);
  const id = await publish(env);
  assert.equal((await worker.fetch(answerTo(id, { text: 'yes please' }), env)).status, 204);
  assert.equal((await worker.fetch(answerTo(id, { picks: [1], text: 'on reflection' }, 'DE'), env)).status, 204);
  assert.deepEqual(db.rows('SELECT * FROM answers'), [{
    announcement: id, id: 'ab'.repeat(16), day: utcDay(), picks: '[1]', text: 'on reflection', country: 'DE',
    version: '0.26.0', os: 'linux', arch: 'x86_64', distro: 'arch', os_version: '',
  }]);
});

test('an answer to nothing, to something over, or past its bounds writes no row', options, async () => {
  const db = realDb(), env = openEnv(db);
  const id = await publish(env), draft = await publish(env, { action: 'draft' });
  const status = async (request) => {
    const response = await worker.fetch(request, env);
    assert.match(response.headers.get('content-type'), /application\/json/);
    assert.match((await response.json()).error, /\S/);
    return response.status;
  };
  assert.equal(await status(answerTo('00'.repeat(8))), 404);
  assert.equal(await status(answerTo('nope')), 404);
  assert.equal(await status(answerTo(draft)), 404, 'a draft is nobody’s business yet');
  assert.equal(await status(answerTo(id, { picks: [9] })), 400);
  assert.equal(await status(answerTo(id, { pad: 'x'.repeat(20000) })), 413);
  assert.equal(await status(at('/v1/answers', { method: 'POST', headers: IP, body: 'not json' })), 400);
  assert.equal(await status(at('/v1/answers')), 405);
  await worker.fetch(post(`/announcements/${id}?token=s3cret`, { action: 'end' }), env);
  assert.equal(await status(answerTo(id)), 410);
  assert.deepEqual(db.rows('SELECT * FROM answers'), []);
});

test('the app’s two routes have a budget each, apart from the ping’s', options, async () => {
  const keys = [], db = realDb();
  const env = openEnv(db, { PING_RATE_LIMITER: { async limit({ key }) { keys.push(key); return { success: false }; } } });
  const list = await worker.fetch(at('/v1/announcements', { headers: IP }), env);
  assert.equal(list.status, 429);
  assert.equal(list.headers.get('retry-after'), '60');
  assert.equal((await worker.fetch(answerTo('ab'.repeat(8)), env)).status, 429);
  assert.deepEqual(keys.map((key) => key.split(':')[0]), ['feed', 'answer']);
  assert.notEqual(keys[0].split(':').pop(), keys[1].split(':').pop());
});

test('nobody publishes, or reads what people wrote, without the token', options, async () => {
  const db = realDb(), env = openEnv(db);
  const id = await publish(env);
  for (const path of ['/announcements', '/announcements/new', `/announcements/${id}`, `/v1/announcements/${id}`, `/v1/announcements/${id}.csv`]) {
    assert.equal((await worker.fetch(at(path), env)).status, 401, path);
    assert.equal((await worker.fetch(at(`${path}?token=nope`), env)).status, 401, path);
    assert.equal((await worker.fetch(at(`${path}?token=s3cret`), env)).status, 200, path);
  }
  for (const action of ['end', 'delete']) {
    assert.equal((await worker.fetch(post(`/announcements/${id}`, { action }), env)).status, 401);
  }
  assert.equal((await worker.fetch(post('/announcements', FORM), env)).status, 401);
  // The overview may be left public. This page never is: with no token set
  // there is no author, so there is nothing to do here but set one.
  const open = openEnv(db, { DASHBOARD_TOKEN: undefined });
  assert.equal((await worker.fetch(at('/announcements'), open)).status, 403);
  assert.equal((await worker.fetch(post('/announcements', FORM), open)).status, 403);
  assert.equal((await worker.fetch(at(`/v1/announcements/${id}`), open)).status, 403);
  assert.equal(db.rows('SELECT COUNT(*) AS n FROM announcements')[0].n, 1);
});

test('a form that can’t be published comes back with what was typed and the reason', options, async () => {
  const db = realDb(), env = openEnv(db);
  const response = await worker.fetch(post('/announcements?token=s3cret', { ...FORM, kind: 'choice', title: 'My <b>title', options: 'one' }), env);
  assert.equal(response.status, 400);
  const html = await response.text();
  assert.match(html, /2 to 8 choices/);
  assert.match(html, /My &lt;b&gt;title/);
  assert.ok(!html.includes('My <b>title'));
  assert.deepEqual(db.rows('SELECT * FROM announcements'), []);
});

test('a draft is edited in place, then published; a live question no longer changes', options, async () => {
  const db = realDb(), env = openEnv(db);
  const id = await publish(env, { action: 'draft' });
  assert.match(await (await worker.fetch(at(`/announcements/${id}?token=s3cret`), env)).text(), /value="Ship it\?"/);
  await worker.fetch(post(`/announcements/${id}?token=s3cret`, { ...FORM, title: 'Ship it now?' }), env);
  assert.deepEqual((await feed(env)).map((item) => item.title), ['Ship it now?']);
  const late = await worker.fetch(post(`/announcements/${id}?token=s3cret`, { ...FORM, title: 'Changed' }), env);
  assert.equal(late.status, 409);
  assert.deepEqual((await feed(env)).map((item) => item.title), ['Ship it now?']);
});

test('deleting one takes its answers with it', options, async () => {
  const db = realDb(), env = openEnv(db);
  const id = await publish(env), other = await publish(env);
  await worker.fetch(answerTo(id), env);
  await worker.fetch(answerTo(other), env);
  const response = await worker.fetch(post(`/announcements/${id}?token=s3cret`, { action: 'delete' }), env);
  assert.equal(response.status, 303);
  assert.match(response.headers.get('location'), /^\/announcements\?token=s3cret$/);
  assert.deepEqual(db.rows('SELECT announcement FROM answers'), [{ announcement: other }]);
  assert.equal((await worker.fetch(at(`/announcements/${id}?token=s3cret`), env)).status, 404);
});

test('the results add up across systems and countries, with every written reply', options, async () => {
  const db = realDb(), env = openEnv(db);
  const id = await publish(env);
  const people = [['01', 'linux', 'PH', [0], 'do it'], ['02', 'linux', 'DE', [1], ''], ['03', 'macos', 'PH', [0], ''], ['04', 'macos', 'US', [], 'neither']];
  for (const [n, os, country, picks, text] of people) {
    assert.equal((await worker.fetch(answerTo(id, { id: n.repeat(16), os, picks, text }, country), env)).status, 204);
  }
  db.db.prepare("INSERT INTO pings (day, id, country, version, os, arch) VALUES (?, ?, 'PH', '1', 'linux', 'x')").run(utcDay(), 'aa');
  const results = await (await worker.fetch(at(`/v1/announcements/${id}?token=s3cret`), env)).json();
  assert.equal(results.answers, 4);
  assert.deepEqual(results.choices, [{ label: 'Yes', answers: 2, share: 67 }, { label: 'No', answers: 1, share: 33 }]);
  assert.deepEqual(results.systems, [{ name: 'linux', answers: 2, counts: [1, 1] }, { name: 'macos', answers: 1, counts: [1, 0] }]);
  assert.deepEqual(results.countries, [{ name: 'PH', answers: 2, counts: [2, 0] }, { name: 'DE', answers: 1, counts: [0, 1] }]);
  assert.deepEqual(results.replies.map((r) => [r.text, r.choices, r.country]), [['neither', [], 'US'], ['do it', ['Yes'], 'PH']]);
  const csv = await worker.fetch(at(`/v1/announcements/${id}.csv?token=s3cret`), env);
  assert.match(csv.headers.get('content-type'), /text\/csv/);
  assert.match(csv.headers.get('content-disposition'), /attachment/);
  assert.equal((await csv.text()).trim().split('\r\n').length, 5);
});

test('a reply is text on the page, whatever it holds', options, async () => {
  const db = realDb(), env = openEnv(db);
  const id = await publish(env);
  await worker.fetch(answerTo(id, { text: '<script>alert(1)</script><img src=x onerror=alert(2)>' }), env);
  const response = await worker.fetch(at(`/announcements/${id}?token=s3cret`), env);
  const html = await response.text();
  assert.ok(html.includes('&lt;script&gt;alert(1)'), 'shown');
  assert.ok(!html.includes('<script>alert') && !html.includes('<img src=x'), 'and never run');
  const policy = response.headers.get('content-security-policy');
  assert.match(policy, /default-src 'none'/);
  const nonce = /script-src 'nonce-([^']+)'/.exec(policy)[1];
  for (const [tag] of html.matchAll(/<script[^>]*>/g)) assert.ok(tag.includes(`nonce="${nonce}"`), tag);
});

test('the retention cron drops answers and long-ended announcements with the pings', options, async () => {
  const db = realDb(), env = openEnv(db, { RETENTION_DAYS: '30' });
  const old = await publish(env), current = await publish(env);
  await worker.fetch(answerTo(old), env);
  await worker.fetch(answerTo(current), env);
  db.db.prepare('UPDATE announcements SET ends = ? WHERE id = ?').run(daysBefore(utcDay(), 31), old);
  db.db.prepare('UPDATE answers SET day = ? WHERE announcement = ?').run(daysBefore(utcDay(), 31), old);
  let done;
  await worker.scheduled(null, env, { waitUntil: (promise) => { done = promise; } });
  await done;
  assert.deepEqual(db.rows('SELECT id FROM announcements'), [{ id: current }]);
  assert.deepEqual(db.rows('SELECT announcement FROM answers'), [{ announcement: current }]);
});
