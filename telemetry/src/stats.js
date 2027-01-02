// The overview's queries (docs/distribution/telemetry.md *Routes*): what
// `/v1/stats` answers and `/` draws. "People" is always distinct install ids;
// a new install is an id whose earliest day is the day in question.
import { daysBefore, shapeStats } from './lib.js';

// What an install last said about its machine, in one pass over the window:
// every install counts once, under its newest answers, so each list adds up
// to the installs that said anything. Only a payload-v3 client names a
// terminal, and it always does.
const MACHINES = `WITH latest AS (
  SELECT terminal, install, cpus, memory_gb, runs_in, ROW_NUMBER() OVER (PARTITION BY id ORDER BY day DESC) AS age
  FROM pings WHERE day >= ?1 AND terminal != ''
)
${[['terminal', 'terminal'], ['install', 'install'], ['cpus', 'CAST(cpus AS TEXT)'], ['memory_gb', 'CAST(memory_gb AS TEXT)'], ['runs_in', 'runs_in']]
    .map(([fact, value]) => `SELECT '${fact}' AS fact, ${value} AS value, COUNT(*) AS users FROM latest WHERE age = 1 GROUP BY ${fact}`)
    .join('\nUNION ALL ')}
ORDER BY users DESC, value`;

/** The stats document for the `days` ending `today`. */
export async function loadStats(db, { days, today, now }) {
  const since = daysBefore(today, days - 1);
  const [daily, newInstalls, countries, versions, oses, platforms, users7, users30, installs, machines] = await db.batch([
    db.prepare('SELECT day, COUNT(DISTINCT id) AS users FROM pings WHERE day >= ?1 GROUP BY day ORDER BY day').bind(since),
    db.prepare(
      'SELECT first_day AS day, COUNT(*) AS installs FROM (SELECT id, MIN(day) AS first_day FROM pings GROUP BY id) WHERE first_day >= ?1 GROUP BY first_day ORDER BY first_day',
    ).bind(since),
    db.prepare('SELECT country, COUNT(DISTINCT id) AS users FROM pings WHERE day >= ?1 GROUP BY country ORDER BY users DESC, country').bind(since),
    db.prepare('SELECT version, COUNT(DISTINCT id) AS users FROM pings WHERE day >= ?1 GROUP BY version ORDER BY users DESC, version').bind(since),
    db.prepare('SELECT os, COUNT(DISTINCT id) AS users FROM pings WHERE day >= ?1 GROUP BY os ORDER BY users DESC, os').bind(since),
    // What people actually run: the distribution where the row named one,
    // else the OS — `ubuntu 24.04` and `macos 15.3.1` answer the same
    // question, so they belong in one panel rather than two. A Linux row from
    // a client that named no distribution still counts, as plain `linux`.
    db.prepare(
      "SELECT CASE WHEN distro != '' THEN distro ELSE os END AS platform, os_version, COUNT(DISTINCT id) AS users FROM pings WHERE day >= ?1 GROUP BY platform, os_version ORDER BY users DESC, platform, os_version",
    ).bind(since),
    db.prepare('SELECT COUNT(DISTINCT id) AS n FROM pings WHERE day >= ?1').bind(daysBefore(today, 6)),
    db.prepare('SELECT COUNT(DISTINCT id) AS n FROM pings WHERE day >= ?1').bind(daysBefore(today, 29)),
    db.prepare('SELECT COUNT(DISTINCT id) AS n FROM pings'),
    db.prepare(MACHINES).bind(since),
  ]);
  return shapeStats({
    today,
    days,
    daily: daily.results,
    newInstalls: newInstalls.results,
    countries: countries.results,
    versions: versions.results,
    oses: oses.results,
    platforms: platforms.results,
    totals: {
      users_7d: users7.results[0]?.n ?? 0,
      users_30d: users30.results[0]?.n ?? 0,
      installs: installs.results[0]?.n ?? 0,
    },
    machines: machines.results,
    generatedAt: now,
  });
}
