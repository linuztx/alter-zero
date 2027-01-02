// The website's routes (docs/distribution/announcements.md *Routes*), through
// the worker's own `fetch` and over a real SQLite: who gets in, what a change
// needs before it is taken, and that each one does what it says.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import worker from '../src/worker.js';
import { createSession } from '../src/session.js';
import { NEEDS_SQLITE, database } from '../scripts/local-d1.js';
import { open } from './dom.js';

const SITE = 'https://c.example';
const TOKEN = 'correct horse battery staple';
const hex = (n) => n.toString(16).padStart(32, '0');

function site({ token = TOKEN, limited = false } = {}) {
  const db = database();
  const spent = [];
  const env = {
    DB: db,
    RATE_LIMIT_SECRET: '11'.repeat(32),
    PING_RATE_LIMITER: { limit: async () => ({ success: true }) },
    ANSWER_RATE_LIMITER: { limit: async ({ key }) => { spent.push(key); return { success: !limited }; } },
    ...(token ? { DASHBOARD_TOKEN: token } : {}),
  };
  const fetch = (path, { headers = {}, ...init } = {}) => worker.fetch(
    new Request(SITE + path, { redirect: 'manual', ...init, headers: { 'cf-connecting-ip': '203.0.113.10', ...headers } }), env,
  );
  return { db, env, spent, fetch };
}

/** The same site, as a browser that has signed in sees it. */
async function signedIn(options) {
  const made = site(options);
  const cookie = `az_session=${await createSession(TOKEN)}`;
  const get = (path, headers = {}) => made.fetch(path, { headers: { cookie, ...headers } });
  const post = (path, form = {}, headers = {}) => made.fetch(path, {
    method: 'POST', body: form instanceof URLSearchParams ? form : new URLSearchParams(form), headers: { cookie, origin: SITE, ...headers },
  });
  const publish = async (form) => (await post('/announcements', { kind: 'note', title: 'Hello', ...form })).headers.get('location').split('/').at(-1);
  return { ...made, cookie, get, post, publish };
}
function answer(db, announcement, n, fields = {}) {
  const row = {
    announcement, response: hex(n), at: `2027-01-01T00:00:0${n}.000Z`, choices: 1, text: '', country: 'PH',
    version: '0.26.0', os: 'linux', arch: 'x86_64', distro: 'ubuntu', os_version: '24.04', ...fields,
  };
  const names = Object.keys(row);
  db.raw.prepare(`INSERT INTO answers (${names.join(', ')}) VALUES (${names.map(() => '?').join(', ')})`).run(...Object.values(row));
}

test('a visitor without the token gets the door, and keeps where they were going', NEEDS_SQLITE, async () => {
  const { fetch, db } = site();
  for (const path of ['/', '/?days=7', '/announcements', '/announcements/new', '/announcements/abcdefghjkmn', '/announcements/abcdefghjkmn.csv']) {
    const response = await fetch(path);
    assert.equal(response.status, 401, path);
    assert.match(response.headers.get('www-authenticate'), /^Bearer/);
    const page = open(await response.text());
    assert.equal(page.find('main form').elements.next.value, path);
  }
  assert.equal((await fetch('/announcements', { method: 'POST', body: new URLSearchParams({ kind: 'note', title: 'x' }), headers: { origin: SITE } })).status, 401);
  assert.deepEqual(db.rows('SELECT id FROM announcements'), []);
  const stats = await fetch('/v1/stats');
  assert.deepEqual([stats.status, await stats.json()], [401, { error: 'unauthorized' }]);
});

test('signing in takes the token once and gives a cookie that holds none of it', NEEDS_SQLITE, async () => {
  const { fetch } = site();
  const send = (form, headers = { origin: SITE }) => fetch('/signin', { method: 'POST', body: new URLSearchParams(form), headers });
  const welcome = await send({ token: TOKEN, next: '/announcements/new' });
  assert.deepEqual([welcome.status, welcome.headers.get('location')], [303, '/announcements/new']);
  const cookie = welcome.headers.get('set-cookie');
  assert.match(cookie, /^az_session=\d+\.[0-9a-f]{64}; .*HttpOnly.*SameSite=Lax.*Secure/);
  assert.doesNotMatch(cookie, /horse/);
  assert.equal((await fetch('/announcements', { headers: { cookie: cookie.split(';')[0] } })).status, 200);

  const wrong = await send({ token: 'guess', next: '/?days=7' });
  assert.equal(wrong.status, 401);
  assert.equal(wrong.headers.get('set-cookie'), null);
  const page = open(await wrong.text());
  assert.equal(page.find('.wrong').textContent, 'That isn\'t the token');
  assert.equal(page.find('main form').elements.next.value, '/?days=7');

  assert.equal((await send({ token: TOKEN, next: 'https://evil.example/' })).headers.get('location'), '/announcements', 'it never sends anyone away from here');
  assert.equal((await send({ token: TOKEN }, { origin: 'https://evil.example' })).status, 403);
  assert.equal((await send({ token: TOKEN }, {})).status, 403);
  assert.equal((await send({ token: 'x'.repeat(5000) })).status, 413);
});

test('guessing at the token is rate limited', NEEDS_SQLITE, async () => {
  const { fetch, spent } = site({ limited: true });
  const response = await fetch('/signin', { method: 'POST', body: new URLSearchParams({ token: TOKEN }), headers: { origin: SITE } });
  assert.equal(response.status, 429);
  assert.equal(response.headers.get('retry-after'), '60');
  assert.match(spent[0], /^signin:v1:/);
});

test('signing out forgets the browser', NEEDS_SQLITE, async () => {
  const { post, get } = await signedIn();
  const bye = await post('/signout');
  assert.deepEqual([bye.status, bye.headers.get('location')], [303, '/']);
  assert.match(bye.headers.get('set-cookie'), /^az_session=; .*Max-Age=0/);
  assert.equal((await get('/signout')).status, 405);
});

test('a bookmark that carries the token signs in, and the address forgets it', NEEDS_SQLITE, async () => {
  const { fetch } = site();
  const response = await fetch(`/?days=7&token=${encodeURIComponent(TOKEN)}`);
  assert.deepEqual([response.status, response.headers.get('location')], [303, '/?days=7']);
  assert.match(response.headers.get('set-cookie'), /^az_session=/);
  const other = await fetch(`/announcements?token=${encodeURIComponent(TOKEN)}`);
  assert.equal(other.headers.get('location'), '/announcements');
  assert.equal((await fetch('/?token=guess')).status, 401);
  // A script reads its answer where it asked.
  assert.equal((await fetch(`/v1/stats?token=${encodeURIComponent(TOKEN)}`)).status, 200);
  assert.equal((await fetch('/', { headers: { authorization: `Bearer ${TOKEN}` } })).status, 200);
  assert.equal((await fetch('/', { headers: { authorization: `Basic ${TOKEN}` } })).status, 401);
});

test('with no token the numbers are public and the announcements are shut', NEEDS_SQLITE, async () => {
  const { fetch, db } = site({ token: '' });
  assert.equal((await fetch('/')).status, 200);
  assert.equal((await fetch('/v1/stats')).status, 200);
  for (const path of ['/announcements', '/announcements/new', '/signin']) {
    const response = await fetch(path);
    assert.equal(response.status, 403, path);
    assert.match(await response.text(), /secret:token/);
  }
  for (const headers of [{ origin: SITE }, { origin: SITE, authorization: 'Bearer ' }, { origin: SITE, authorization: 'Bearer undefined' }]) {
    assert.equal((await fetch('/announcements', { method: 'POST', body: new URLSearchParams({ kind: 'note', title: 'x' }), headers })).status, 403);
  }
  assert.deepEqual(db.rows('SELECT id FROM announcements'), []);
});

test('a change is taken only from this site\'s own form, or a script holding the token', NEEDS_SQLITE, async () => {
  const { post, fetch, db } = await signedIn();
  const form = { kind: 'note', title: 'x' };
  for (const origin of ['https://evil.example', 'null', `${SITE}.evil.example`]) {
    assert.equal((await post('/announcements', form, { origin })).status, 403, origin);
  }
  assert.deepEqual(db.rows('SELECT id FROM announcements'), []);
  const script = await fetch('/announcements', { method: 'POST', body: new URLSearchParams(form), headers: { authorization: `Bearer ${TOKEN}` } });
  assert.equal(script.status, 303);
  const query = await fetch(`/announcements?token=${encodeURIComponent(TOKEN)}`, { method: 'POST', body: new URLSearchParams(form) });
  assert.equal(query.status, 401, 'an address is no way to prove a change');
});

test('publishing puts it in the feed at once', NEEDS_SQLITE, async () => {
  const { post, get, fetch } = await signedIn();
  const response = await post('/announcements', { kind: 'poll', title: ' What next? ', options: 'Voice\r\nVim', other: 'on', body: '', link: '' });
  assert.equal(response.status, 303);
  const at = response.headers.get('location');
  assert.match(at, /^\/announcements\/[a-z0-9]{12}$/);
  const feed = await (await fetch('/v1/announcements')).json();
  assert.deepEqual(feed.announcements, [{ id: at.split('/').at(-1), kind: 'poll', title: 'What next?', options: ['Voice', 'Vim'], other: true }]);
  const page = open(await (await get(at)).text());
  assert.equal(page.find('h1').textContent, 'What next?');
  assert.match(open(await (await get('/announcements')).text()).find('.live').textContent, /What next\?/);
});

test('a form with something wrong comes back with its words, and nothing is published', NEEDS_SQLITE, async () => {
  const { post, db } = await signedIn();
  const response = await post('/announcements', { kind: 'poll', title: 'What <next>?', options: 'one' });
  assert.equal(response.status, 400);
  const page = open(await response.text());
  assert.equal(page.find('[name="title"]').value, 'What <next>?');
  assert.match(page.find('.wrong').textContent, /at least 2 answers/);
  assert.deepEqual(db.rows('SELECT id FROM announcements'), []);
  assert.equal((await post('/announcements', { kind: 'note', title: 'x', body: 'y'.repeat(40000) })).status, 413);
});

test('an edit changes the words, and the question only while nobody has answered', NEEDS_SQLITE, async () => {
  const { post, get, publish, db } = await signedIn();
  const id = await publish({ kind: 'poll', title: 'First', options: 'a\nb', systems: 'linux' });
  const before = open(await (await get(`/announcements/${id}/edit`)).text()).find('form[data-compose]').elements;
  assert.deepEqual([before.kind.value, before.title.value, before.options.value], ['poll', 'First', 'a\nb']);
  assert.equal((await post(`/announcements/${id}`, { kind: 'yes_no', title: 'Second' })).headers.get('location'), `/announcements/${id}`);
  assert.deepEqual(db.rows('SELECT kind, title, systems FROM announcements'), [{ kind: 'yes_no', title: 'Second', systems: '' }]);
  answer(db, id, 1);
  const locked = open(await (await get(`/announcements/${id}/edit`)).text());
  assert.ok(locked.all('[name="kind"]').every((radio) => radio.disabled));
  // What a browser sends then: none of the locked fields.
  assert.equal((await post(`/announcements/${id}`, { title: 'Third' })).status, 303);
  // And what someone holding the form open sends.
  assert.equal((await post(`/announcements/${id}`, { kind: 'text', title: 'Fourth' })).status, 303);
  assert.deepEqual(db.rows('SELECT kind, title, options FROM announcements'), [{ kind: 'yes_no', title: 'Fourth', options: '["Yes","No"]' }]);
  const wrong = await post(`/announcements/${id}`, { title: '' });
  assert.equal(wrong.status, 400);
  assert.ok(open(await wrong.text()).all('[name="kind"]').every((radio) => radio.disabled), 'and it comes back still locked');
});

test('closing, reopening and deleting do that and go back', NEEDS_SQLITE, async () => {
  const { post, publish, db, fetch } = await signedIn();
  const id = await publish({ kind: 'yes_no', title: 'x' });
  const said = async () => (await (await fetch('/v1/announcements')).json()).announcements.length;
  assert.equal((await post(`/announcements/${id}/close`)).headers.get('location'), `/announcements/${id}`);
  assert.equal(await said(), 0);
  await post(`/announcements/${id}/reopen`);
  assert.equal(await said(), 1);
  answer(db, id, 1, { text: 'spam' });
  answer(db, id, 2);
  const removed = await post(`/announcements/${id}/answers/${hex(1)}/delete`);
  assert.equal(removed.headers.get('location'), `/announcements/${id}#replies`);
  assert.deepEqual(db.rows('SELECT response FROM answers'), [{ response: hex(2) }]);
  assert.equal((await post(`/announcements/${id}/delete`)).headers.get('location'), '/announcements');
  assert.deepEqual([db.rows('SELECT id FROM announcements'), db.rows('SELECT response FROM answers')], [[], []]);
});

test('what isn\'t there is a page that says so', NEEDS_SQLITE, async () => {
  const { get, post, publish } = await signedIn();
  for (const path of ['/announcements/abcdefghjkmn', '/announcements/abcdefghjkmn/close', '/announcements/abcdefghjkmn/edit', '/announcements/abcdefghjkmn.csv', '/announcements/abcdefghjkmn.json', '/announcements/NOPE', '/announcements/new/x', '/nope']) {
    assert.equal((await get(path)).status, 404, path);
  }
  for (const act of ['close', 'reopen', 'delete', `answers/${hex(1)}/delete`, '']) {
    assert.equal((await post(`/announcements/abcdefghjkmn${act && `/${act}`}`, { kind: 'note', title: 'x' })).status, 404, act);
  }
  const id = await publish({});
  for (const path of ['edit/x', 'nope', 'answers', `answers/${hex(1)}`, 'answers/x/delete', `answers/${hex(1)}/delete/x`]) {
    assert.equal((await get(`/announcements/${id}/${path}`)).status, 404, path);
  }
  assert.equal((await get(`/announcements/${id}/close`)).status, 405);
  assert.equal((await post(`/announcements/${id}/edit`)).status, 405);
  assert.equal((await post('/announcements/new')).status, 405);
  assert.equal((await post('/')).status, 405);
});

test('the filters in an address narrow the page, and a bad one is ignored', NEEDS_SQLITE, async () => {
  const { get, publish, db } = await signedIn();
  const id = await publish({ kind: 'yes_no', title: 'x', comment: 'on' });
  answer(db, id, 1, { country: 'DE', text: 'ja' });
  answer(db, id, 2, { country: 'PH', choices: 2, text: 'hindi' });
  const shown = async (query) => {
    const page = open(await (await get(`/announcements/${id}${query}`)).text());
    return [page.find('.panel .side').textContent, page.all('.said').map((reply) => reply.textContent), page.all('.tag').length];
  };
  assert.deepEqual(await shown(''), ['2', ['hindi', 'ja'], 0]);
  assert.deepEqual(await shown('?country=DE'), ['1', ['ja'], 1]);
  assert.deepEqual(await shown('?choice=1&os=linux'), ['1', ['hindi'], 2]);
  assert.deepEqual(await shown('?country=Germany&os=%27%20OR%201=1&version=%3Cb%3E&choice=7&page=-3'), ['2', ['hindi', 'ja'], 0]);
  assert.deepEqual(await shown('?choice=x&page=9'), ['2', [], 0]);
});

test('the answers leave as a spreadsheet or as JSON, narrowed the same way', NEEDS_SQLITE, async () => {
  const { get, publish, db, fetch } = await signedIn();
  const id = await publish({ kind: 'yes_no', title: 'x', comment: 'on' });
  answer(db, id, 1, { text: '=1+1, "quoted"' });
  answer(db, id, 2, { country: 'DE', choices: 2 });
  const csv = await get(`/announcements/${id}.csv`);
  assert.match(csv.headers.get('content-type'), /^text\/csv/);
  assert.match(csv.headers.get('content-disposition'), new RegExp(`^attachment; filename="alter-zero-${id}\\.csv"$`));
  const lines = (await csv.text()).split('\r\n');
  assert.equal(lines[0], 'at,answer,text,country,os,distro,os_version,arch,version');
  assert.equal(lines[1], '2027-01-01T00:00:01.000Z,Yes,"\'=1+1, ""quoted""",PH,linux,ubuntu,24.04,x86_64,0.26.0');
  assert.equal(lines.length, 4);
  const json = await (await fetch(`/announcements/${id}.json?country=DE`, { headers: { authorization: `Bearer ${TOKEN}` } })).json();
  assert.equal(json.total, 1);
  assert.deepEqual(json.rows, [{
    at: '2027-01-01T00:00:02.000Z', answer: ['No'], text: '', country: 'DE', os: 'linux', distro: 'ubuntu', os_version: '24.04', arch: 'x86_64', version: '0.26.0',
  }]);
});

test('the overview shows what is live to whoever is signed in', NEEDS_SQLITE, async () => {
  const { get, publish } = await signedIn();
  await publish({ kind: 'note', title: 'A private word' });
  assert.match(await (await get('/')).text(), /A private word/);
  const open2 = site({ token: '' });
  await open2.db.prepare("INSERT INTO announcements (id, kind, title, created_at) VALUES ('abcdefghjkmn', 'note', 'A private word', '2027-01-01T00:00:00.000Z')").run();
  assert.doesNotMatch(await (await open2.fetch('/')).text(), /A private word/);
});

test('every page is kept out of caches, frames and search, and runs only its own scripts', NEEDS_SQLITE, async () => {
  const { get, fetch, publish } = await signedIn();
  const id = await publish({});
  const nonces = new Set();
  for (const response of [await get('/'), await get('/announcements'), await get('/announcements/new'), await get(`/announcements/${id}`), await fetch('/'), await get('/nope')]) {
    const policy = response.headers.get('content-security-policy');
    const nonce = /script-src 'nonce-([\w+/=-]{20,})'/.exec(policy)[1];
    assert.match(policy, /default-src 'none'.*frame-ancestors 'none'/);
    const text = await response.text();
    assert.equal(text.split(`<script nonce="${nonce}">`).length, 3, 'both scripts carry the response\'s own nonce');
    nonces.add(nonce);
    assert.equal(response.headers.get('cache-control'), 'no-store');
    assert.equal(response.headers.get('x-robots-tag'), 'noindex');
    assert.equal(response.headers.get('referrer-policy'), 'same-origin');
    assert.equal(response.headers.get('x-content-type-options'), 'nosniff');
    assert.match(response.headers.get('content-type'), /^text\/html/);
  }
  assert.equal(nonces.size, 6, 'never the same one twice');
});

test('on a laptop the cookie works without https', NEEDS_SQLITE, async () => {
  const { env } = site();
  const local = 'http://localhost:8787';
  const response = await worker.fetch(new Request(`${local}/signin`, {
    method: 'POST', redirect: 'manual', body: new URLSearchParams({ token: TOKEN }), headers: { origin: local, 'cf-connecting-ip': '127.0.0.1' },
  }), env);
  assert.equal(response.status, 303);
  assert.doesNotMatch(response.headers.get('set-cookie'), /Secure/);
});
