// The collector's *routes* (docs/distribution/telemetry.md), over a fake D1 — the half
// `lib.test.js` cannot reach. The pure functions can all be right while the
// handler binds the INSERT in the wrong order, drops the edge's country, or
// answers a bad body with a 500; each of those produces a table that looks
// plausible and counts the wrong thing, so the request path gets its own
// tests. No network and no wrangler: `fetch` is called directly with a
// `Request` and a stub `env`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

import worker from '../src/worker.js';
import { NO_SQLITE, openEnv, realDb } from './d1.js';

// A real SQLite, when this Node has one (`node:sqlite`, unflagged since
// 22.13), so the statement the worker issues can be proved against the real
// `schema.sql` rather than only pattern-matched: an `ON CONFLICT` target that
// names no unique index is a runtime error no regex would catch.
const sqlite = await import('node:sqlite').then((m) => m, () => null);

// Existing route tests use an available limiter; denial/failure cases live in
// ping-protection.test.js and invoke the same Worker with explicit bindings.
const rateLimitEnv = {
  RATE_LIMIT_SECRET: '11'.repeat(32),
  PING_RATE_LIMITER: { async limit() { return { success: true }; } },
};

const ID = '6f1c2a4d9e0b7c3a5f8e1d2c4b6a7980';
const PING = {
  v: 3,
  id: ID,
  version: '0.1.0',
  os: 'linux',
  arch: 'x86_64',
  distro: 'ubuntu',
  os_version: '24.04',
  install: 'npm',
  terminal: 'ghostty',
  ssh: true,
  cores: 8,
  memory_gb: 16,
};

/** A D1 stand-in that records every statement and its bound arguments. */
function fakeDb(rows = {}) {
  const calls = [];
  const statement = (sql) => ({
    sql,
    args: [],
    bind(...args) {
      this.args = args;
      return this;
    },
    async run() {
      calls.push({ sql, args: this.args });
      return { success: true };
    },
    async first() {
      calls.push({ sql, args: this.args });
      return rows.first ?? null;
    },
  });
  return {
    calls,
    prepare: (sql) => statement(sql),
    // `batch` answers each statement with the canned result set the test
    // wants, in the order handleStats asks for them.
    async batch(statements) {
      for (const s of statements) calls.push({ sql: s.sql, args: s.args });
      return (rows.batch ?? []).map((results) => ({ results }));
    },
  };
}

/** A ping request carrying `body`, from `country` at the edge. */
function pingRequest(body, country = 'PH') {
  const request = new Request('https://c.example/v1/ping', {
    method: 'POST',
    headers: { 'content-type': 'application/json', 'cf-connecting-ip': '203.0.113.10' },
    body: typeof body === 'string' ? body : JSON.stringify(body),
  });
  // `request.cf` is Cloudflare's own property; Request has no setter for it.
  Object.defineProperty(request, 'cf', { value: country ? { country } : {} });
  return request;
}

const statsRows = () => [
  [{ day: '2026-09-06', users: 3 }],
  [{ day: '2026-09-06', installs: 1 }],
  [{ country: 'PH', users: 3 }],
  [{ version: '0.1.0', users: 3 }],
  [{ os: 'linux', users: 3 }],
  [{ platform: 'ubuntu', os_version: '24.04', users: 2 }],
  [{ n: 3 }],
  [{ n: 9 }],
  [{ n: 12 }],
  [{ name: 'npm', users: 2 }],
  [{ name: 'ghostty', users: 2 }],
  [{ size: 8, users: 2 }],
  [{ size: 16, users: 2 }],
  [{ reported: 2, wsl: 0, container: 1, ssh: 2 }],
];

test('a good ping is stored once, keyed on the day and id, with the edge country', async () => {
  const db = fakeDb();
  const response = await worker.fetch(pingRequest(PING), { ...rateLimitEnv, DB: db });
  assert.equal(response.status, 204);
  assert.equal(db.calls.length, 1);
  const { sql, args } = db.calls[0];
  // One row per install per day is the primary key's job; a second ping that
  // day must UPDATE the row it collides with, never be dropped — the day an
  // install runs `alter-zero update` it pings once more, carrying the new
  // version, and `INSERT OR IGNORE` threw exactly that ping away, leaving
  // the day's row (and the dashboard's Versions panel) on the old one.
  assert.match(sql, /^INSERT INTO pings/);
  assert.doesNotMatch(sql, /OR IGNORE/);
  assert.match(sql, /ON CONFLICT\s*\(day, id\) DO UPDATE SET/);
  for (const column of ['country', 'version', 'os', 'arch', 'distro', 'os_version', 'install', 'terminal', 'wsl', 'container', 'ssh', 'cores', 'memory_gb']) {
    assert.match(sql, new RegExp(`\\b${column} = excluded\\.${column}\\b`), `${column} is refreshed`);
  }
  // The binding ORDER is the thing worth pinning: a swap here would file
  // every install under the wrong column and no test of the pure half
  // would notice.
  const [day, id, country, version, os, arch, distro, osVersion, ...machine] = args;
  assert.match(day, /^\d{4}-\d{2}-\d{2}$/, 'the server dates the row, not the client');
  assert.equal(id, ID);
  assert.equal(country, 'PH', "the edge's country reached the row");
  assert.equal(version, '0.1.0');
  assert.equal(os, 'linux');
  assert.equal(arch, 'x86_64');
  assert.equal(distro, 'ubuntu');
  assert.equal(osVersion, '24.04');
  // D1 has no boolean: where it runs is 0 or 1.
  assert.deepEqual(machine, ['npm', 'ghostty', 0, 0, 1, 8, 16]);
});

test(
  "the day's second ping — an update — moves the row to the new version, in a real SQLite",
  { skip: sqlite === null && 'node:sqlite is not available on this Node' },
  async () => {
    // The statement the worker ISSUES, replayed against the table
    // `schema.sql` CREATES: 0.1.0 pings, the install updates, 0.1.1 pings the
    // same day. One row, and it says 0.1.1 — the version the install is on.
    const real = new sqlite.DatabaseSync(':memory:');
    real.exec(readFileSync(new URL('../schema.sql', import.meta.url), 'utf8'));
    for (const version of ['0.1.0', '0.1.1']) {
      const db = fakeDb();
      const response = await worker.fetch(pingRequest({ ...PING, version }), { ...rateLimitEnv, DB: db });
      assert.equal(response.status, 204);
      const { sql, args } = db.calls[0];
      real.prepare(sql).run(...args);
    }
    // `node:sqlite` hands back null-prototype rows; spread them so a strict
    // deep-equal compares the fields and not the prototype.
    const rows = real
      .prepare('SELECT day, id, country, version, os, arch, distro, os_version FROM pings')
      .all()
      .map((row) => ({ ...row }));
    assert.equal(rows.length, 1, 'one row per install per day, whatever the client does');
    assert.equal(rows[0].id, ID);
    assert.equal(rows[0].version, '0.1.1', 'the row follows the install onto its new version');
    assert.equal(rows[0].country, 'PH');
    assert.equal(rows[0].distro, 'ubuntu');
    assert.equal(rows[0].os_version, '24.04');
    // And the same table the migration builds up from a v1-era one, so a
    // deployment that predates payload v2 takes the statement too.
    const migrated = new sqlite.DatabaseSync(':memory:');
    migrated.exec(
      'CREATE TABLE pings (day TEXT NOT NULL, id TEXT NOT NULL, country TEXT NOT NULL, version TEXT NOT NULL, os TEXT NOT NULL, arch TEXT NOT NULL, PRIMARY KEY (day, id))',
    );
    for (const file of ['0001_platform.sql', '0002_announcements.sql']) {
      migrated.exec(readFileSync(new URL(`../migrations/${file}`, import.meta.url), 'utf8'));
    }
    const shape = (database) => database.prepare("SELECT m.name AS tbl, c.name, c.type, c.\"notnull\", c.dflt_value FROM sqlite_master m, pragma_table_info(m.name) c WHERE m.type = 'table' ORDER BY 1, c.cid").all().map((row) => ({ ...row }));
    assert.deepEqual(shape(migrated), shape(real), 'the migrations end where schema.sql starts');
    for (const version of ['0.1.0', '0.1.1']) {
      const db = fakeDb();
      await worker.fetch(pingRequest({ ...PING, version }), { ...rateLimitEnv, DB: db });
      migrated.prepare(db.calls[0].sql).run(...db.calls[0].args);
    }
    assert.deepEqual(
      migrated.prepare('SELECT version, COUNT(*) AS n FROM pings').all().map((row) => ({ ...row })),
      [{ version: '0.1.1', n: 1 }],
    );
  },
);

test('a client with no distribution files a blank one, never a placeholder', async () => {
  const db = fakeDb();
  const { distro: _none, os_version: _also, ...v1 } = { ...PING, v: 1 };
  const response = await worker.fetch(pingRequest(v1), { ...rateLimitEnv, DB: db });
  assert.equal(response.status, 204, 'and is still counted');
  assert.equal(db.calls[0].args[6], '');
  assert.equal(db.calls[0].args[7], '');
});

test('an edge with no country files the row under ZZ, never blank', async () => {
  const db = fakeDb();
  const response = await worker.fetch(pingRequest(PING, null), { ...rateLimitEnv, DB: db });
  assert.equal(response.status, 204);
  assert.equal(db.calls[0].args[2], 'ZZ');
});

test('a malformed ping is a 400 and writes nothing', async () => {
  for (const body of [{ ...PING, id: 'nope' }, { ...PING, v: 4 }, { ...PING, distro: 'Ubuntu' }, 'not json', {}]) {
    const db = fakeDb();
    const response = await worker.fetch(pingRequest(body), { ...rateLimitEnv, DB: db });
    assert.equal(response.status, 400, JSON.stringify(body));
    assert.equal(db.calls.length, 0, 'nothing reached the database');
    assert.match((await response.json()).error, /\S/);
  }
});

test('an oversized body is refused before it is parsed', async () => {
  const db = fakeDb();
  const request = pingRequest({ ...PING, pad: 'x'.repeat(2000) });
  const response = await worker.fetch(request, { ...rateLimitEnv, DB: db });
  assert.equal(response.status, 413);
  assert.equal(db.calls.length, 0);
});

test('the ping route takes POST only', async () => {
  const db = fakeDb();
  const response = await worker.fetch(new Request('https://c.example/v1/ping'), { ...rateLimitEnv, DB: db });
  assert.equal(response.status, 405);
  assert.equal(response.headers.get('allow'), 'POST');
  assert.equal(db.calls.length, 0);
});

test('an unknown path is a 404 and healthz answers ok', async () => {
  const db = fakeDb();
  assert.equal((await worker.fetch(new Request('https://c.example/nope'), { ...rateLimitEnv, DB: db })).status, 404);
  const health = await worker.fetch(new Request('https://c.example/healthz'), { ...rateLimitEnv, DB: db });
  assert.equal(health.status, 200);
  assert.equal((await health.text()).trim(), 'ok');
});

test('stats answer JSON over the window the query asked for', async () => {
  const db = fakeDb({ batch: statsRows() });
  const response = await worker.fetch(
    new Request('https://c.example/v1/stats?days=7'),
    { ...rateLimitEnv, DB: db },
  );
  assert.equal(response.status, 200);
  assert.match(response.headers.get('content-type'), /application\/json/);
  const stats = await response.json();
  assert.equal(stats.window.days, 7);
  assert.equal(stats.daily.length, 7, 'every day of the window, zero-filled');
  assert.deepEqual(stats.totals, { users_7d: 3, users_30d: 9, installs: 12 });
  assert.deepEqual(stats.countries, [{ country: 'PH', users: 3 }]);
  assert.deepEqual(stats.platforms, [{ platform: 'ubuntu', version: '24.04', users: 2 }]);
  assert.deepEqual(stats.install_methods, [{ method: 'npm', users: 2 }]);
  assert.deepEqual(stats.terminals, [{ terminal: 'ghostty', users: 2 }]);
  assert.deepEqual(stats.cores, [{ cores: 8, users: 2 }]);
  assert.deepEqual(stats.memory_gb, [{ memory_gb: 16, users: 2 }]);
  assert.deepEqual(stats.places, { reported: 2, wsl: 0, container: 1, ssh: 2 });
});

test(
  'an older client that says nothing of its machine is in no share of it',
  { skip: NO_SQLITE },
  async () => {
    // Counted into `reported` it would read as "not in a container", which is
    // not what a client that never looked said.
    const db = realDb();
    const { install: _a, terminal: _b, ssh: _c, cores: _d, memory_gb: _e, ...v2 } = { ...PING, v: 2 };
    for (const body of [{ ...v2, id: '0'.repeat(32) }, PING, { ...PING, id: '1'.repeat(32), install: 'cargo', ssh: false, wsl: true }]) {
      assert.equal((await worker.fetch(pingRequest(body), openEnv(db))).status, 204);
    }
    const response = await worker.fetch(new Request('https://c.example/v1/stats?token=s3cret'), openEnv(db));
    const stats = await response.json();
    assert.equal(stats.totals.installs, 3, 'and is still counted everywhere else');
    assert.deepEqual(stats.places, { reported: 2, wsl: 1, container: 0, ssh: 1 });
    assert.deepEqual(stats.install_methods, [{ method: 'cargo', users: 1 }, { method: 'npm', users: 1 }]);
    assert.deepEqual(stats.cores, [{ cores: 8, users: 2 }]);
  },
);

test('the platform query names the distribution where there is one, else the OS', async () => {
  // `ubuntu 24.04` and `macos 15.3.1` answer the same question, so they
  // belong in one panel; a Linux row whose client never named a distribution
  // still counts, as plain `linux`.
  const db = fakeDb({ batch: statsRows() });
  await worker.fetch(new Request('https://c.example/v1/stats'), { ...rateLimitEnv, DB: db });
  const query = db.calls.find((c) => /AS platform/.test(c.sql));
  assert.ok(query, 'the batch asks for platforms');
  assert.match(query.sql, /CASE WHEN distro != '' THEN distro ELSE os END/);
  assert.match(query.sql, /GROUP BY platform, os_version/);
});

test('the dashboard answers HTML from the same numbers', async () => {
  const db = fakeDb({ batch: statsRows() });
  const response = await worker.fetch(new Request('https://c.example/'), { ...rateLimitEnv, DB: db });
  assert.equal(response.status, 200);
  assert.match(response.headers.get('content-type'), /text\/html/);
  const html = await response.text();
  assert.match(html, /Alter Zero telemetry/);
  assert.match(html, /PH/);
  // Neither route should ever be indexed or cached.
  assert.equal(response.headers.get('x-robots-tag'), 'noindex');
  assert.equal(response.headers.get('cache-control'), 'no-store');
});

test('DASHBOARD_TOKEN gates the dashboard and stats but never the ping', async () => {
  const env = () => ({ ...rateLimitEnv, DB: fakeDb({ batch: statsRows() }), DASHBOARD_TOKEN: 's3cret' });
  const bare = await worker.fetch(new Request('https://c.example/'), env());
  assert.equal(bare.status, 401);
  assert.match(bare.headers.get('www-authenticate'), /Bearer/);

  const withHeader = await worker.fetch(
    new Request('https://c.example/v1/stats', { headers: { authorization: 'Bearer s3cret' } }),
    env(),
  );
  assert.equal(withHeader.status, 200);

  const withQuery = await worker.fetch(new Request('https://c.example/?token=s3cret'), env());
  assert.equal(withQuery.status, 200);

  const wrong = await worker.fetch(new Request('https://c.example/?token=nope'), env());
  assert.equal(wrong.status, 401);

  // The app carries no dashboard token; the ping uses its separate rate limiter.
  const ping = await worker.fetch(pingRequest(PING), env());
  assert.equal(ping.status, 204);
});

test('the retention cron deletes only rows past the window', async () => {
  const db = fakeDb();
  await worker.scheduled(null, { ...rateLimitEnv, DB: db, RETENTION_DAYS: '30' }, { waitUntil: (p) => p });
  const purge = db.calls.find(({ sql }) => /DELETE FROM pings/.test(sql));
  assert.match(purge.sql, /DELETE FROM pings WHERE day < \?1/);
  const cutoff = purge.args[0];
  // The same cutoff for everything else it drops, so nothing outlives a ping.
  for (const { sql, args } of db.calls) {
    assert.match(sql, /^DELETE FROM (pings|announcements|answers) /);
    assert.ok(args.every((arg) => arg === cutoff), sql);
  }
  assert.match(cutoff, /^\d{4}-\d{2}-\d{2}$/);
  assert.ok(cutoff < new Date().toISOString().slice(0, 10), 'the cutoff is in the past');
});

test('a body over the cap in bytes is refused even when its .length is not', async () => {
  // 1024 three-byte characters: a UTF-16 `.length` of 1024 (under the cap)
  // but 3 KiB on the wire. The declared content-length catches it here; the
  // read check must agree rather than wave it through.
  const db = fakeDb();
  const request = pingRequest(JSON.stringify({ ...PING, pad: '日'.repeat(1024) }));
  const response = await worker.fetch(request, { ...rateLimitEnv, DB: db });
  assert.equal(response.status, 413);
  assert.equal(db.calls.length, 0);
});

test('a refused stats request answers JSON, like the route it guards', async () => {
  // `/v1/stats` is read by scripts; answering its 401 in text/plain made the
  // one response a caller cannot parse the only one it is likely to get.
  const env = { ...rateLimitEnv, DB: fakeDb({ batch: statsRows() }), DASHBOARD_TOKEN: 's3cret' };
  const denied = await worker.fetch(new Request('https://c.example/v1/stats'), env);
  assert.equal(denied.status, 401);
  assert.match(denied.headers.get('content-type'), /application\/json/);
  assert.match((await denied.json()).error, /\S/);

  // The page keeps its plain-text refusal — a browser is reading that one.
  const page = await worker.fetch(new Request('https://c.example/'), env);
  assert.equal(page.status, 401);
  assert.match(page.headers.get('content-type'), /text\/plain/);
});

test('the dashboard hands its window links the token the reader used', async () => {
  const env = { ...rateLimitEnv, DB: fakeDb({ batch: statsRows() }), DASHBOARD_TOKEN: 's3cret' };
  const html = await (await worker.fetch(new Request('https://c.example/?token=s3cret'), env)).text();
  assert.ok(html.includes('token=s3cret'), 'the window links keep working');

  // A reader who authenticated with the header gave the page no token to
  // spread, and the page must not invent one.
  const viaHeader = await worker.fetch(
    new Request('https://c.example/', { headers: { authorization: 'Bearer s3cret' } }),
    env,
  );
  assert.ok(!(await viaHeader.text()).includes('s3cret'), 'the secret is not printed into the page');
});

test('the ping route refuses in JSON whatever the reason', async () => {
  // One endpoint answered a bad body in JSON, a big one in text and a wrong
  // method in text. A caller holding curl should get one shape.
  const cases = [
    [new Request('https://c.example/v1/ping'), 405],
    [pingRequest({ ...PING, pad: 'x'.repeat(2000) }), 413],
    [pingRequest('not json'), 400],
  ];
  for (const [request, status] of cases) {
    const response = await worker.fetch(request, { ...rateLimitEnv, DB: fakeDb() });
    assert.equal(response.status, status);
    assert.match(response.headers.get('content-type'), /application\/json/, String(status));
    assert.match((await response.json()).error, /\S/, String(status));
  }
});

test('nothing this worker serves is cacheable or indexable', async () => {
  const env = () => ({ ...rateLimitEnv, DB: fakeDb({ batch: statsRows() }), DASHBOARD_TOKEN: 's3cret' });
  const responses = [
    await worker.fetch(pingRequest(PING), env()),
    await worker.fetch(pingRequest('not json'), env()),
    await worker.fetch(new Request('https://c.example/healthz'), env()),
    await worker.fetch(new Request('https://c.example/nope'), env()),
    await worker.fetch(new Request('https://c.example/'), env()),
    await worker.fetch(new Request('https://c.example/?token=s3cret'), env()),
    await worker.fetch(new Request('https://c.example/v1/stats?token=s3cret'), env()),
  ];
  for (const response of responses) {
    assert.equal(response.headers.get('cache-control'), 'no-store', String(response.status));
    assert.equal(response.headers.get('x-robots-tag'), 'noindex', String(response.status));
  }
});
