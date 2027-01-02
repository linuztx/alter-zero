// The overview's numbers, asked of a real SQLite built from `schema.sql`
// (docs/distribution/telemetry.md *Routes*).
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { loadStats } from '../src/stats.js';
import { NEEDS_SQLITE, database } from '../scripts/local-d1.js';

const TODAY = '2027-01-02';
const id = (n) => n.toString(16).padStart(32, '0');

function ping(db, day, n, fields = {}) {
  const row = {
    day, id: id(n), country: 'PH', version: '0.26.0', os: 'linux', arch: 'x86_64', distro: 'ubuntu', os_version: '24.04',
    terminal: '', install: '', cpus: 0, memory_gb: 0, runs_in: '', ...fields,
  };
  const names = Object.keys(row);
  db.raw.prepare(`INSERT INTO pings (${names.join(', ')}) VALUES (${names.map(() => '?').join(', ')})`).run(...Object.values(row));
}

test('people are distinct installs, by day, country, version and system', NEEDS_SQLITE, async () => {
  const db = database();
  ping(db, TODAY, 1);
  ping(db, '2027-01-01', 1, { version: '0.25.0' });
  ping(db, TODAY, 2, { country: 'DE', os: 'macos', distro: '', os_version: '15.3.1' });
  ping(db, '2026-12-20', 3);
  const stats = await loadStats(db, { days: 7, today: TODAY, now: '2027-01-02T05:00:00.000Z' });
  assert.deepEqual(stats.today, { day: TODAY, users: 2 });
  assert.deepEqual(stats.totals, { users_7d: 2, users_30d: 3, installs: 3 });
  assert.equal(stats.daily.length, 7);
  assert.deepEqual(stats.daily.at(-2), { day: '2027-01-01', users: 1, new_installs: 1 });
  assert.deepEqual(stats.daily.at(-1), { day: TODAY, users: 2, new_installs: 1 });
  assert.deepEqual(stats.countries, [{ country: 'DE', users: 1 }, { country: 'PH', users: 1 }]);
  assert.deepEqual(stats.versions, [{ version: '0.26.0', users: 2 }, { version: '0.25.0', users: 1 }]);
  assert.deepEqual(stats.platforms, [
    { platform: 'macos', version: '15.3.1', users: 1 }, { platform: 'ubuntu', version: '24.04', users: 1 },
  ]);
  assert.equal(stats.generated_at, '2027-01-02T05:00:00.000Z');
});

test('a machine is counted once, as it was last seen', NEEDS_SQLITE, async () => {
  const db = database();
  ping(db, '2026-12-31', 1, { terminal: 'kitty', install: 'npm', cpus: 8, memory_gb: 16 });
  ping(db, TODAY, 1, { terminal: 'ghostty', install: 'npm', cpus: 8, memory_gb: 16, runs_in: 'ssh' });
  ping(db, TODAY, 2, { terminal: 'kitty', install: 'aur', cpus: 16, memory_gb: 32 });
  ping(db, TODAY, 3, { terminal: 'kitty', install: 'script', cpus: 8, memory_gb: 0, runs_in: 'container+ssh' });
  ping(db, TODAY, 4);
  const { machines } = await loadStats(db, { days: 30, today: TODAY, now: 'now' });
  assert.deepEqual(machines, {
    installs: 3,
    terminals: [{ name: 'kitty', users: 2 }, { name: 'ghostty', users: 1 }],
    methods: [{ name: 'aur', users: 1 }, { name: 'npm', users: 1 }, { name: 'script', users: 1 }],
    cpus: [{ cpus: 8, users: 2 }, { cpus: 16, users: 1 }],
    memory_gb: [{ memory_gb: 16, users: 1 }, { memory_gb: 32, users: 1 }],
    runs_in: [{ name: 'ssh', users: 2 }, { name: 'container', users: 1 }],
  }, 'an older client says nothing about its machine, so it is not in the count');
});

test('an empty database answers zeros', NEEDS_SQLITE, async () => {
  const stats = await loadStats(database(), { days: 2, today: TODAY, now: 'now' });
  assert.deepEqual(stats.totals, { users_7d: 0, users_30d: 0, installs: 0 });
  assert.deepEqual(stats.daily.map(({ users }) => users), [0, 0]);
  assert.deepEqual(stats.machines, { installs: 0, terminals: [], methods: [], cpus: [], memory_gb: [], runs_in: [] });
});
