// The collector's pure half (docs/distribution/telemetry.md): what a ping must look like,
// what the edge's country becomes, the day arithmetic the window and the
// retention share, and the shape of the stats document. Nothing here touches
// a request, a database or a clock it wasn't handed, so `node --test` covers
// all of it with no network and no install.

/** The payload shape the current client sends (`telemetry::PAYLOAD_VERSION`). */
export const PAYLOAD_VERSION = 3;
/**
 * Every shape this collector still counts. `2` is `1` plus the optional
 * `distro` and `os_version`, `3` is `2` plus the machine
 * ([`readMachine`]); the older two stay on the list because refusing them
 * would answer every install that has not updated a `400` — which reads, in
 * the numbers, as everyone leaving at once.
 */
export const ACCEPTED_PAYLOAD_VERSIONS = [1, 2, 3];
/** A ping is a few dozen bytes; anything past this is not one. */
export const MAX_BODY_BYTES = 1024;
/** The dashboard's default window, and the widest it will compute. */
export const DEFAULT_WINDOW_DAYS = 30;
export const MAX_WINDOW_DAYS = 365;
/** How long a row lives when `RETENTION_DAYS` is unset. */
export const DEFAULT_RETENTION_DAYS = 400;
/** The country stored when the edge had none (ISO 3166's user-assigned "unknown"). */
export const UNKNOWN_COUNTRY = 'ZZ';

// The same shapes the app's `telemetry::is_valid_install_id` and the smoke
// suite's stub check, so client and collector can never disagree.
const ID_RE = /^[0-9a-f]{32}$/;
export const VERSION_RE = /^[0-9A-Za-z.+-]{1,32}$/;
/** An operating system or an architecture, as `std::env::consts` spells it. */
export const OS_RE = /^[a-z0-9_]{1,16}$/;
// The os-release spec's own charset for `ID`, which allows `.` and `-` that
// `os`/`arch` never need: `opensuse-leap`, `centos.stream`.
const DISTRO_RE = /^[a-z0-9._-]{1,32}$/;
// A version number as its own file writes it: `24.04`, `39`, `15.3.1`.
const OS_VERSION_RE = /^[a-z0-9][a-z0-9._-]{0,15}$/;
// A terminal's or an install method's name, from the client's own fixed list
// (`telemetry::terminal_name`, `telemetry::install_method`). Only the shape is
// checked, so a client that learns a new name needs no new collector.
const NAME_RE = /^[a-z0-9][a-z0-9-]{0,23}$/;
/** The largest sizes a ping may name, each a power of two. */
const CPUS_MAX = 256;
const MEMORY_GB_MAX = 1024;
/** What the app can run inside, and the most of them one ping names. */
const RUNS_IN_MAX = 4;
const COUNTRY_RE = /^[A-Z]{2}$/;

/**
 * Validate a decoded ping. `{ ok: true, ping }` carries exactly the stored
 * fields — extra keys are dropped, so the table can never grow a column by
 * accident — else `{ ok: false, error }` with a one-line reason.
 */
export function validatePing(body) {
  if (body === null || typeof body !== 'object' || Array.isArray(body)) {
    return refuse('body must be a JSON object');
  }
  if (!ACCEPTED_PAYLOAD_VERSIONS.includes(body.v)) {
    return refuse(`v must be one of ${ACCEPTED_PAYLOAD_VERSIONS.join(', ')}`);
  }
  if (typeof body.id !== 'string' || !ID_RE.test(body.id)) {
    return refuse('id must be 32 lowercase hex characters');
  }
  const platform = readPlatform(body);
  if (platform.error) return refuse(platform.error);
  const machine = readMachine(body);
  if (machine.error) return refuse(machine.error);
  return { ok: true, ping: { id: body.id, ...platform.fields, ...machine.fields } };
}

const absent = (value) => value === undefined || value === null;

/**
 * What a v3 ping says about the machine, all of it optional: the terminal, how
 * the app was installed, its cores and memory as round sizes, and whether it
 * runs in WSL, a container or over SSH. An older client leaves every one of
 * them blank.
 *
 * The sizes must be powers of two. The client rounds them, and refusing any
 * other number here is what keeps that a promise: an exact size could single
 * a machine out, so the table can't hold one.
 */
function readMachine(body) {
  const { terminal, install, cpus, memory_gb: memory, runs_in: runsIn } = body;
  for (const [field, value] of Object.entries({ terminal, install })) {
    if (!absent(value) && (typeof value !== 'string' || !NAME_RE.test(value))) {
      return { error: `${field} must be 1-24 characters of [a-z0-9-] opening on a letter or digit` };
    }
  }
  for (const [field, value, max] of [['cpus', cpus, CPUS_MAX], ['memory_gb', memory, MEMORY_GB_MAX]]) {
    if (!absent(value) && !(Number.isInteger(value) && value >= 1 && value <= max && Number.isInteger(Math.log2(value)))) {
      return { error: `${field} must be a power of two up to ${max}` };
    }
  }
  const inside = absent(runsIn) ? [] : runsIn;
  if (!Array.isArray(inside) || inside.length > RUNS_IN_MAX
    || !inside.every((name) => typeof name === 'string' && NAME_RE.test(name))) {
    return { error: `runs_in must be a list of up to ${RUNS_IN_MAX} names` };
  }
  return {
    fields: {
      terminal: terminal ?? '',
      install: install ?? '',
      cpus: cpus ?? 0,
      memory_gb: memory ?? 0,
      runs_in: [...new Set(inside)].sort().join('+'),
    },
  };
}

/**
 * The app version and the system it runs on, which a ping and an answer to an
 * announcement both carry: `{ fields }`, or `{ error }` with the reason.
 *
 * `distro` and `os_version` are the optional two: a v1 client has never heard
 * of either, macOS and Windows have no distribution, and a rolling release
 * has no version. Absent is a blank column rather than a refusal.
 */
export function readPlatform(body) {
  const { version, os, arch, distro, os_version: osVersion } = body;
  if (typeof version !== 'string' || !VERSION_RE.test(version)) {
    return { error: 'version must be 1-32 characters of [0-9A-Za-z.+-]' };
  }
  if (typeof os !== 'string' || !OS_RE.test(os)) {
    return { error: 'os must be 1-16 characters of [a-z0-9_]' };
  }
  if (typeof arch !== 'string' || !OS_RE.test(arch)) {
    return { error: 'arch must be 1-16 characters of [a-z0-9_]' };
  }
  // Absent and `null` both mean "did not say"; anything else present is
  // checked, because these columns are grouped on and one machine's junk
  // would be a row of its own for as long as the window holds it.
  const hasDistro = distro !== undefined && distro !== null;
  if (hasDistro && (typeof distro !== 'string' || !DISTRO_RE.test(distro))) {
    return { error: 'distro must be 1-32 characters of [a-z0-9._-]' };
  }
  const hasVersion = osVersion !== undefined && osVersion !== null;
  if (hasVersion && (typeof osVersion !== 'string' || !OS_VERSION_RE.test(osVersion))) {
    return { error: 'os_version must be 1-16 characters of [a-z0-9._-] opening on a letter or digit' };
  }
  return {
    fields: {
      version,
      os,
      arch,
      distro: hasDistro ? distro : '',
      os_version: hasVersion ? osVersion : '',
    },
  };
}

function refuse(error) {
  return { ok: false, error };
}

/**
 * The two-letter country the edge saw, upper-cased, or `ZZ`. Cloudflare's
 * `request.cf.country` is undefined for some requests, `XX` when unknown and
 * `T1` for Tor; none of those is a country, and neither is anything longer
 * than two letters.
 */
export function normalizeCountry(raw) {
  if (typeof raw !== 'string') return UNKNOWN_COUNTRY;
  const code = raw.trim().toUpperCase();
  if (!COUNTRY_RE.test(code) || code === 'XX') return UNKNOWN_COUNTRY;
  return code;
}

/** `YYYY-MM-DD` in UTC — the day a row is keyed on, by the server's clock. */
export function utcDay(date = new Date()) {
  return date.toISOString().slice(0, 10);
}

/** The UTC date `days` before `day` (`YYYY-MM-DD` both ways). */
export function daysBefore(day, days) {
  const date = new Date(`${day}T00:00:00Z`);
  date.setUTCDate(date.getUTCDate() - days);
  return utcDay(date);
}

/** The `?days=` window: an integer clamped to 1..MAX, the default for junk. */
export function windowDays(raw) {
  const n = Number.parseInt(raw ?? '', 10);
  if (!Number.isFinite(n)) return DEFAULT_WINDOW_DAYS;
  return Math.min(Math.max(n, 1), MAX_WINDOW_DAYS);
}

/**
 * Shape the query results into the stats document `/v1/stats` answers and
 * the dashboard renders. Every day of the window is present, oldest first,
 * zero-filled where the table had no row; the per-country/version/os lists
 * come through in the query's order (users descending).
 */
export function shapeStats({
  today,
  days,
  daily,
  newInstalls,
  countries,
  versions,
  oses,
  platforms,
  totals,
  machines,
  generatedAt,
}) {
  const usersByDay = new Map(daily.map((row) => [row.day, Number(row.users)]));
  const newByDay = new Map(newInstalls.map((row) => [row.day, Number(row.installs)]));
  const series = [];
  for (let back = days - 1; back >= 0; back -= 1) {
    const day = daysBefore(today, back);
    series.push({
      day,
      users: usersByDay.get(day) ?? 0,
      new_installs: newByDay.get(day) ?? 0,
    });
  }
  return {
    generated_at: generatedAt,
    window: { days, since: daysBefore(today, days - 1), until: today },
    today: { day: today, users: usersByDay.get(today) ?? 0 },
    totals: {
      users_7d: Number(totals.users_7d ?? 0),
      users_30d: Number(totals.users_30d ?? 0),
      installs: Number(totals.installs ?? 0),
    },
    daily: series,
    countries: countries.map((row) => ({ country: row.country, users: Number(row.users) })),
    versions: versions.map((row) => ({ version: row.version, users: Number(row.users) })),
    os: oses.map((row) => ({ os: row.os, users: Number(row.users) })),
    platforms: (platforms ?? []).map((row) => ({
      platform: row.platform,
      version: row.os_version ?? '',
      users: Number(row.users),
    })),
    machines: shapeMachines(machines ?? []),
  };
}

/**
 * The machine panel's lists, from rows of `{ fact, value, users }`. A blank
 * value is an install that left that one fact out, and sizes come back in
 * order of size rather than of popularity, since that is how one reads them.
 * An install can run in a container *and* over SSH, so `runs_in` is taken
 * apart and its parts may add up to more than the installs.
 */
function shapeMachines(rows) {
  const of = (fact) => rows
    .filter((row) => row.fact === fact && row.value !== '' && row.value !== '0')
    .map((row) => ({ value: row.value, users: Number(row.users) }));
  const sizes = (fact) => of(fact)
    .map(({ value, users }) => ({ [fact]: Number(value), users }))
    .sort((a, b) => a[fact] - b[fact]);
  const names = (list) => list.map(({ value, users }) => ({ name: value, users }));
  const inside = new Map();
  for (const { value, users } of of('runs_in')) {
    for (const name of value.split('+')) inside.set(name, (inside.get(name) ?? 0) + users);
  }
  return {
    installs: of('terminal').reduce((sum, { users }) => sum + users, 0),
    terminals: names(of('terminal')),
    methods: names(of('install')),
    cpus: sizes('cpus'),
    memory_gb: sizes('memory_gb'),
    runs_in: [...inside].map(([name, users]) => ({ name, users }))
      .sort((a, b) => b.users - a.users || a.name.localeCompare(b.name)),
  };
}

/**
 * The UTF-8 size of a string — what [`MAX_BODY_BYTES`] is measured in.
 * `String.length` counts UTF-16 code units, which is a different number for
 * everything outside ASCII: 1024 CJK characters are 3 KiB on the wire and a
 * `.length` check calls them 1 KiB.
 */
export function byteLength(text) {
  return ENCODER.encode(String(text)).length;
}

const ENCODER = new TextEncoder();

/**
 * A country code as something a person reads: the flag emoji derived from
 * the code's own letters (no image, no table) and the region's English name
 * from `Intl`, falling back to the code itself where the runtime or the code
 * has nothing better. `ZZ` is not a country: it reads `Unknown` under a globe,
 * and so does anything else that is not a code at all.
 */
export function countryLabel(raw) {
  const stored = typeof raw === 'string' ? raw.trim() : '';
  const code = stored.toUpperCase();
  if (COUNTRY_RE.test(code) && code !== UNKNOWN_COUNTRY) {
    const name = regionName(code);
    // Regional indicator symbols: 'P','H' → U+1F1F5 U+1F1ED → 🇵🇭. A pair for
    // a region that does not exist renders as a tofu box, so a code `Intl`
    // could not name gets the globe instead — but only when `Intl` was there
    // to be asked, since without it *every* code looks unnamed.
    const flag =
      REGIONS !== null && name === code
        ? GLOBE
        : String.fromCodePoint(...[...code].map((letter) => 0x1f1e6 + letter.charCodeAt(0) - 65));
    return { code, flag, name };
  }
  // Not a country. Keep whatever the row actually held rather than hiding it:
  // the only way junk gets in is by hand, and that is worth seeing.
  return { code: stored || UNKNOWN_COUNTRY, flag: GLOBE, name: 'Unknown' };
}

/** What stands in for a flag when the code is not a country. */
const GLOBE = '\u{1F310}';

const REGIONS = (() => {
  try {
    return new Intl.DisplayNames(['en'], { type: 'region' });
  } catch {
    return null;
  }
})();

function regionName(code) {
  try {
    return REGIONS?.of(code) || code;
  } catch {
    return code;
  }
}
