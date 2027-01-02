// The collector's pure half (docs/distribution/telemetry.md), tested with Node's built-in
// runner: `node --test test/` from `telemetry/`. No framework, no install.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import {
  DEFAULT_WINDOW_DAYS,
  MAX_BODY_BYTES,
  MAX_WINDOW_DAYS,
  PAYLOAD_VERSION,
  UNKNOWN_COUNTRY,
  ACCEPTED_PAYLOAD_VERSIONS,
  byteLength,
  countryLabel,
  daysBefore,
  normalizeCountry,
  shapeStats,
  utcDay,
  validatePing,
  windowDays,
} from '../src/lib.js';

const GOOD = {
  v: 3,
  id: '6f1c2a4d9e0b7c3a5f8e1d2c4b6a7980',
  version: '0.1.0',
  os: 'linux',
  arch: 'x86_64',
  distro: 'ubuntu',
  os_version: '24.04',
  terminal: 'kitty',
  install: 'npm',
  cpus: 8,
  memory_gb: 16,
  runs_in: ['ssh', 'container'],
};

test('a well-formed ping validates to exactly its eleven stored fields', () => {
  const result = validatePing(GOOD);
  assert.equal(result.ok, true);
  assert.deepEqual(result.ping, {
    id: GOOD.id,
    version: '0.1.0',
    os: 'linux',
    arch: 'x86_64',
    distro: 'ubuntu',
    os_version: '24.04',
    terminal: 'kitty',
    install: 'npm',
    cpus: 8,
    memory_gb: 16,
    runs_in: 'container+ssh',
  });
  assert.equal(PAYLOAD_VERSION, 3);
  assert.equal(MAX_BODY_BYTES, 1024);
});

test('a v1 client is still counted, and simply reports no distribution', () => {
  // Bumping the payload version must not stop counting everyone who has not
  // updated: a collector that only spoke the newest shape would answer every
  // older install a 400 and read as "our users all left".
  assert.deepEqual(ACCEPTED_PAYLOAD_VERSIONS, [1, 2, 3]);
  const v1 = validatePing({ v: 1, id: GOOD.id, version: '0.1.0', os: 'linux', arch: 'x86_64' });
  assert.equal(v1.ok, true);
  assert.equal(v1.ping.distro, '', 'nothing to file it under, not a guess');
  assert.equal(v1.ping.os_version, '');
});

test('a v2 client is still counted, and says nothing about its machine', () => {
  const v2 = validatePing({
    v: 2, id: GOOD.id, version: '0.1.0', os: 'linux', arch: 'x86_64', distro: 'ubuntu', os_version: '24.04',
  });
  assert.equal(v2.ok, true);
  const { terminal, install, cpus, memory_gb: memory, runs_in: runsIn } = v2.ping;
  assert.deepEqual([terminal, install, cpus, memory, runsIn], ['', '', 0, 0, '']);
});

test('a machine is a few names and round sizes, never an exact one', () => {
  // The client rounds (`telemetry::size_class`). Refusing anything else here
  // is what makes that a promise: an exact size could single a machine out,
  // so this table can't hold one.
  for (const [field, good, bad] of [
    ['cpus', [1, 2, 8, 64, 256], [0, 3, 6, 12, 512, -8, 8.5, '8', true]],
    ['memory_gb', [1, 16, 64, 1024], [0, 15, 24, 2048, -16, 15.6, '16', {}]],
    ['terminal', ['kitty', 'windows-terminal', 'iterm2', 'other'], ['', 'Kitty', 'my terminal', 'x'.repeat(25), '<b>', 7]],
    ['install', ['npm', 'script', 'aur', 'source'], ['', 'NPM', '/usr/bin', 'x'.repeat(25), 7]],
  ]) {
    for (const value of good) assert.equal(validatePing({ ...GOOD, [field]: value }).ping?.[field], value, `${field} ${value}`);
    for (const value of bad) assert.equal(validatePing({ ...GOOD, [field]: value }).ok, false, `${field} ${JSON.stringify(value)}`);
  }
});

test('what an app runs inside is filed in one order, whatever order it came in', () => {
  const runsIn = (value) => validatePing({ ...GOOD, runs_in: value });
  assert.equal(runsIn(['wsl']).ping.runs_in, 'wsl');
  assert.equal(runsIn(['wsl', 'ssh', 'wsl']).ping.runs_in, 'ssh+wsl');
  assert.equal(runsIn([]).ping.runs_in, '');
  const { runs_in: _none, ...plain } = GOOD;
  assert.equal(validatePing(plain).ping.runs_in, '', 'an ordinary machine sends nothing');
  for (const bad of ['ssh', [7], ['a b'], ['x+y'], Array(9).fill('ssh')]) {
    assert.equal(runsIn(bad).ok, false, JSON.stringify(bad));
  }
});

test('the platform version is a version number, or nothing at all', () => {
  for (const v of ['24.04', '39', '15.3.1', '12', '3.20.3', '24.11pre']) {
    assert.equal(validatePing({ ...GOOD, os_version: v }).ping?.os_version, v, v);
  }
  // A rolling release names none, and neither does a platform this client
  // cannot ask: absent is a blank column, not a 400.
  const { os_version: _none, ...rolling } = GOOD;
  assert.equal(validatePing({ ...rolling, distro: 'arch' }).ping.os_version, '');
  assert.equal(validatePing({ ...GOOD, os_version: null }).ping.os_version, '');
  for (const bad of ['', '24 04', '.24', '9'.repeat(17), '<b>', 24.04, {}]) {
    assert.equal(validatePing({ ...GOOD, os_version: bad }).ok, false, JSON.stringify(bad));
  }
});

test('the distribution is one os-release ID, or nothing at all', () => {
  for (const distro of ['ubuntu', 'arch', 'nixos', 'opensuse-leap', 'sles_sap', 'centos.stream', 'debian11']) {
    assert.equal(validatePing({ ...GOOD, distro }).ping?.distro, distro, distro);
  }
  // macOS and Windows send no such key; absent is a blank column, not a 400.
  const { distro: _dropped, ...noDistro } = GOOD;
  assert.equal(validatePing(noDistro).ping.distro, '');
  assert.equal(validatePing({ ...GOOD, distro: null }).ping.distro, '', 'null reads as absent');
  // Anything that is not one is refused rather than stored: this column is
  // grouped on, and one machine's junk would be a row of its own forever.
  for (const bad of ['Ubuntu', 'ubuntu 22.04', '', 'x'.repeat(33), '<script>', 42, {}]) {
    assert.equal(validatePing({ ...GOOD, distro: bad }).ok, false, JSON.stringify(bad));
  }
});

test('extra fields are dropped, never stored', () => {
  // A future client — or anyone — sending more is answered with the shape we
  // keep, so the table can never grow a column by accident.
  const result = validatePing({ ...GOOD, hostname: 'laptop', ip: '1.2.3.4' });
  assert.equal(result.ok, true);
  assert.deepEqual(Object.keys(result.ping).sort(), [
    'arch',
    'cpus',
    'distro',
    'id',
    'install',
    'memory_gb',
    'os',
    'os_version',
    'runs_in',
    'terminal',
    'version',
  ]);
});

test('every malformed ping is refused with a reason', () => {
  const cases = [
    [null, 'not an object'],
    ['string', 'a string'],
    [[], 'an array'],
    [{ ...GOOD, v: 4 }, 'a future version'],
    [{ ...GOOD, v: '3' }, 'a stringly version'],
    [{ ...GOOD, id: GOOD.id.toUpperCase() }, 'an uppercase id'],
    [{ ...GOOD, id: GOOD.id.slice(1) }, 'a short id'],
    [{ ...GOOD, id: `${GOOD.id}0` }, 'a long id'],
    [{ ...GOOD, id: 'zz1c2a4d9e0b7c3a5f8e1d2c4b6a7980' }, 'a non-hex id'],
    [{ ...GOOD, id: 42 }, 'a numeric id'],
    [{ ...GOOD, version: '' }, 'an empty version'],
    [{ ...GOOD, version: '0.1.0 <script>' }, 'a version with markup'],
    [{ ...GOOD, version: 'x'.repeat(33) }, 'a 33-char version'],
    [{ ...GOOD, os: 'Linux' }, 'an uppercase os'],
    [{ ...GOOD, os: 'mac os' }, 'an os with a space'],
    [{ ...GOOD, arch: 'x'.repeat(17) }, 'a 17-char arch'],
    [{ v: 1 }, 'missing fields'],
  ];
  for (const [body, label] of cases) {
    const result = validatePing(body);
    assert.equal(result.ok, false, label);
    assert.equal(typeof result.error, 'string', label);
    assert.ok(result.error.length > 0, label);
  }
});

test('the country is the two-letter code the edge saw, else ZZ', () => {
  assert.equal(normalizeCountry('PH'), 'PH');
  assert.equal(normalizeCountry('de'), 'DE', 'upper-cased');
  assert.equal(normalizeCountry(' us '), 'US', 'trimmed');
  // Cloudflare's own "unknown" and Tor markers, an absent value, and junk.
  assert.equal(normalizeCountry('XX'), UNKNOWN_COUNTRY);
  assert.equal(normalizeCountry('T1'), UNKNOWN_COUNTRY);
  assert.equal(normalizeCountry(undefined), UNKNOWN_COUNTRY);
  assert.equal(normalizeCountry(null), UNKNOWN_COUNTRY);
  assert.equal(normalizeCountry(''), UNKNOWN_COUNTRY);
  assert.equal(normalizeCountry('USA'), UNKNOWN_COUNTRY);
  assert.equal(normalizeCountry('<b>'), UNKNOWN_COUNTRY);
  assert.equal(UNKNOWN_COUNTRY, 'ZZ');
});

test('days are UTC dates and arithmetic crosses month, year and leap boundaries', () => {
  assert.equal(utcDay(new Date('2026-09-06T23:59:59Z')), '2026-09-06');
  assert.equal(utcDay(new Date('2026-09-06T00:00:00Z')), '2026-09-06');
  assert.equal(daysBefore('2026-09-06', 0), '2026-09-06');
  assert.equal(daysBefore('2026-09-06', 6), '2026-08-31');
  assert.equal(daysBefore('2026-01-01', 1), '2025-12-31');
  assert.equal(daysBefore('2028-03-01', 1), '2028-02-29', 'leap day');
  assert.equal(daysBefore('2026-09-06', 29), '2026-08-08');
});

test('the ?days= window clamps to 1..365 and defaults when absent or junk', () => {
  assert.equal(windowDays(null), DEFAULT_WINDOW_DAYS);
  assert.equal(windowDays(undefined), DEFAULT_WINDOW_DAYS);
  assert.equal(windowDays('abc'), DEFAULT_WINDOW_DAYS);
  assert.equal(windowDays(''), DEFAULT_WINDOW_DAYS);
  assert.equal(windowDays('7'), 7);
  assert.equal(windowDays('0'), 1);
  assert.equal(windowDays('-4'), 1);
  assert.equal(windowDays('9999'), MAX_WINDOW_DAYS);
  assert.equal(DEFAULT_WINDOW_DAYS, 30);
  assert.equal(MAX_WINDOW_DAYS, 365);
});

test('stats are shaped with every day of the window present, zero-filled and ordered', () => {
  const stats = shapeStats({
    today: '2026-09-06',
    days: 3,
    daily: [
      { day: '2026-09-06', users: 4 },
      { day: '2026-09-04', users: 1 },
    ],
    newInstalls: [{ day: '2026-09-06', installs: 2 }],
    countries: [
      { country: 'PH', users: 3 },
      { country: 'ZZ', users: 1 },
    ],
    versions: [{ version: '0.1.0', users: 4 }],
    oses: [{ os: 'linux', users: 4 }],
    totals: { users_7d: 5, users_30d: 9, installs: 12 },
    generatedAt: '2026-09-06T12:00:00.000Z',
  });
  assert.deepEqual(stats.window, { days: 3, since: '2026-09-04', until: '2026-09-06' });
  assert.deepEqual(stats.today, { day: '2026-09-06', users: 4 });
  assert.deepEqual(stats.totals, { users_7d: 5, users_30d: 9, installs: 12 });
  assert.deepEqual(stats.daily, [
    { day: '2026-09-04', users: 1, new_installs: 0 },
    { day: '2026-09-05', users: 0, new_installs: 0 },
    { day: '2026-09-06', users: 4, new_installs: 2 },
  ]);
  assert.deepEqual(stats.countries, [
    { country: 'PH', users: 3 },
    { country: 'ZZ', users: 1 },
  ]);
  assert.deepEqual(stats.versions, [{ version: '0.1.0', users: 4 }]);
  assert.deepEqual(stats.os, [{ os: 'linux', users: 4 }]);
  assert.equal(stats.generated_at, '2026-09-06T12:00:00.000Z');
});

test('an empty table shapes to zeros, not to an error', () => {
  const stats = shapeStats({
    today: '2026-09-06',
    days: 2,
    daily: [],
    newInstalls: [],
    countries: [],
    versions: [],
    oses: [],
    totals: { users_7d: 0, users_30d: 0, installs: 0 },
    generatedAt: 'now',
  });
  assert.deepEqual(stats.today, { day: '2026-09-06', users: 0 });
  assert.equal(stats.daily.length, 2);
  assert.ok(stats.daily.every((d) => d.users === 0 && d.new_installs === 0));
});

test('a body is measured in UTF-8 bytes, not UTF-16 code units', () => {
  // The cap is stated in bytes (`MAX_BODY_BYTES`), and `String.length` is not
  // bytes: 1024 three-byte characters are 3 KiB of body that a `.length`
  // check waves through as "1024".
  assert.equal(byteLength('abc'), 3);
  assert.equal(byteLength(''), 0);
  assert.equal(byteLength('é'), 2);
  assert.equal(byteLength('日'), 3);
  assert.equal(byteLength('😀'), 4);
  const cjk = '日'.repeat(1024);
  assert.equal(cjk.length, 1024, 'a .length check would call this 1 KiB');
  assert.ok(byteLength(cjk) > MAX_BODY_BYTES, 'and it is really 3 KiB');
});

test('a country code becomes a flag and a name, and ZZ reads as unknown', () => {
  const ph = countryLabel('PH');
  assert.equal(ph.code, 'PH');
  assert.equal(ph.name, 'Philippines');
  assert.equal(ph.flag, '\u{1F1F5}\u{1F1ED}', 'the regional-indicator pair');

  const zz = countryLabel(UNKNOWN_COUNTRY);
  assert.equal(zz.name, 'Unknown', 'ZZ is not a country, and its flag is not one either');
  assert.notEqual(zz.flag, '\u{1F1FF}\u{1F1FF}');

  // A code `Intl` cannot name reads as itself rather than as nothing — and
  // gets no flag: the regional-indicator pair for a region that does not
  // exist renders as a tofu box, which says less than a globe does.
  assert.equal(countryLabel('QQ').name, 'QQ');
  assert.equal(countryLabel('QQ').flag, countryLabel(UNKNOWN_COUNTRY).flag);
  assert.notEqual(countryLabel('DE').flag, countryLabel(UNKNOWN_COUNTRY).flag);
  // Junk can only get in by hand, and the page shows it rather than hiding it.
  assert.equal(countryLabel('USA').code, 'USA');
  assert.equal(countryLabel('USA').name, 'Unknown');

  // A hand-edited or future row must never throw or inject.
  for (const junk of ['QQ', 'ph', 'USA', '', '<b>', null, 42]) {
    const label = countryLabel(junk);
    assert.equal(typeof label.name, 'string', String(junk));
    assert.equal(typeof label.flag, 'string', String(junk));
    assert.ok(label.name.length > 0, String(junk));
  }
});
