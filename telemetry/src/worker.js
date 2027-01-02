// The Alter Zero telemetry collector (docs/distribution/telemetry.md): a Cloudflare Worker
// over a D1 database. The app's three routes, the maintainer's pages, a cron:
//
//   POST /v1/ping           the app's daily ping → one row keyed on the
//                           server's UTC date and the install id, with the
//                           country the edge saw — an upsert, so the day's
//                           second ping from an install (the one `alter-zero
//                           update` sends) moves the row rather than adding
//                           one or being dropped. 204 on success.
//   GET  /v1/announcements  what the maintainer is saying, for the app to show
//   POST /v1/answers        one answer to it (docs/distribution/announcements.md)
//   GET  /v1/stats          the numbers as JSON (`?days=`, 1–365, default 30)
//   GET  /                  the numbers as a page
//   GET  /healthz           `ok`
//   scheduled               delete rows older than RETENTION_DAYS
//
// `/` and `/v1/stats` require DASHBOARD_TOKEN when that secret is set; the
// app's routes need no token, but have an anonymous per-network rate limit.
// Every decision that can be made without a
// request or a database lives in lib.js, where `node --test` reaches it.

import { handleAnswer, handleFeed } from './announcement-api.js';
import { purgeStatements } from './announcement-store.js';
import { NO_STORE, edgeCountry, noContent, plain, readJson, refuse, refuseLimited } from './http.js';
import {
  DEFAULT_RETENTION_DAYS,
  MAX_BODY_BYTES,
  authorized,
  daysBefore,
  renderDashboard,
  shapeStats,
  utcDay,
  validatePing,
  windowDays,
} from './lib.js';
import { limitPing } from './rate-limit.js';

const TEXT = { 'content-type': 'text/plain; charset=utf-8' };
const JSON_TYPE = { 'content-type': 'application/json; charset=utf-8' };
const HTML = { 'content-type': 'text/html; charset=utf-8' };

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    switch (url.pathname) {
      case '/v1/ping':
        return handlePing(request, env);
      case '/v1/announcements':
        return handleFeed(request, env);
      case '/v1/answers':
        return handleAnswer(request, env);
      case '/v1/stats':
        // A refusal on this route answers JSON too: it is read by scripts, and
        // the one response a caller is likeliest to meet should not be the one
        // shape it cannot parse.
        return guarded(request, env, url, JSON_TYPE, () =>
          handleStats(env, url, JSON_TYPE, (s) => JSON.stringify(s, null, 2)),
        );
      case '/':
        return guarded(request, env, url, TEXT, () =>
          handleStats(env, url, HTML, (s) =>
            // The `?token=` the reader arrived with, so the page's own links
            // keep working — never a token it was not given.
            renderDashboard(s, { token: url.searchParams.get('token') }),
          ),
        );
      case '/healthz':
        return plain(200, 'ok');
      default:
        return plain(404, 'not found');
    }
  },

  async scheduled(_event, env, ctx) {
    ctx.waitUntil(purge(env));
  },
};

/** The columns a ping's upsert fills, in the order it binds them. */
const PING_COLUMNS = [
  'day', 'id', 'country', 'version', 'os', 'arch', 'distro', 'os_version', 'terminal', 'install', 'cpus', 'memory_gb', 'runs_in',
];
// One row per install per day, keyed on the server's date and the id — and
// an install's SECOND ping that day refreshes the row rather than being
// dropped. The app pings again the day it is updated, carrying the new
// version (`telemetry::should_ping`), and `INSERT OR IGNORE` threw that
// ping away with a 204, so the row — and the dashboard's Versions panel —
// stayed on the old version until midnight UTC. `excluded` is the row that
// would have been inserted: the newer facts, every describing column.
const PING_UPSERT = `INSERT INTO pings (${PING_COLUMNS.join(', ')}) VALUES (${PING_COLUMNS.map((_, i) => `?${i + 1}`).join(', ')}) ` +
  `ON CONFLICT(day, id) DO UPDATE SET ${PING_COLUMNS.slice(2).map((column) => `${column} = excluded.${column}`).join(', ')}`;

/** `POST /v1/ping`: rate limit, validate, then record one row for (today, id). */
async function handlePing(request, env) {
  // The route answers JSON throughout: the app ignores the body, but a person
  // holding curl should not get three shapes from one endpoint.
  if (request.method !== 'POST') return refuse(405, 'method not allowed', { allow: 'POST' });
  const limit = await limitPing(request, env);
  if (limit !== 'allowed') return refuseLimited(limit, 'ping requests');
  const read = await readJson(request, MAX_BODY_BYTES);
  if (read.refusal) return read.refusal;
  const verdict = validatePing(read.body);
  if (!verdict.ok) return refuse(400, verdict.error);
  const row = { day: utcDay(), country: edgeCountry(request), ...verdict.ping };
  await env.DB.prepare(PING_UPSERT).bind(...PING_COLUMNS.map((column) => row[column])).run();
  return noContent();
}

/**
 * The dashboard token, when configured, gates a route. `type` is the route's
 * own content type, so a refusal speaks whatever the route speaks.
 */
async function guarded(request, env, url, type, handler) {
  const deny = type === JSON_TYPE ? refuse : plain;
  if (request.method !== 'GET' && request.method !== 'HEAD') {
    return deny(405, 'method not allowed', { allow: 'GET, HEAD' });
  }
  if (!authorized(env.DASHBOARD_TOKEN, request.headers.get('authorization'), url.searchParams.get('token'))) {
    return deny(401, 'unauthorized', { 'www-authenticate': 'Bearer realm="alter-zero-telemetry"' });
  }
  return handler();
}

/** `GET /v1/stats` and `GET /`: the same queries, rendered by `render`. */
async function handleStats(env, url, headers, render) {
  const days = windowDays(url.searchParams.get('days'));
  const today = utcDay();
  const since = daysBefore(today, days - 1);
  const [daily, newInstalls, countries, versions, oses, platforms, users7, users30, installs] =
    await env.DB.batch([
    env.DB.prepare('SELECT day, COUNT(DISTINCT id) AS users FROM pings WHERE day >= ?1 GROUP BY day ORDER BY day').bind(since),
    env.DB.prepare(
      'SELECT first_day AS day, COUNT(*) AS installs FROM (SELECT id, MIN(day) AS first_day FROM pings GROUP BY id) WHERE first_day >= ?1 GROUP BY first_day ORDER BY first_day',
    ).bind(since),
    env.DB.prepare('SELECT country, COUNT(DISTINCT id) AS users FROM pings WHERE day >= ?1 GROUP BY country ORDER BY users DESC, country').bind(since),
    env.DB.prepare('SELECT version, COUNT(DISTINCT id) AS users FROM pings WHERE day >= ?1 GROUP BY version ORDER BY users DESC, version').bind(since),
    env.DB.prepare('SELECT os, COUNT(DISTINCT id) AS users FROM pings WHERE day >= ?1 GROUP BY os ORDER BY users DESC, os').bind(since),
    // What people actually run: the distribution where the row named one,
    // else the OS — `ubuntu 24.04` and `macos 15.3.1` answer the same
    // question, so they belong in one panel rather than two. A Linux row from
    // a client that named no distribution still counts, as plain `linux`.
    env.DB.prepare(
      "SELECT CASE WHEN distro != '' THEN distro ELSE os END AS platform, os_version, COUNT(DISTINCT id) AS users FROM pings WHERE day >= ?1 GROUP BY platform, os_version ORDER BY users DESC, platform, os_version",
    ).bind(since),
    env.DB.prepare('SELECT COUNT(DISTINCT id) AS n FROM pings WHERE day >= ?1').bind(daysBefore(today, 6)),
    env.DB.prepare('SELECT COUNT(DISTINCT id) AS n FROM pings WHERE day >= ?1').bind(daysBefore(today, 29)),
    env.DB.prepare('SELECT COUNT(DISTINCT id) AS n FROM pings'),
  ]);
  const stats = shapeStats({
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
    generatedAt: new Date().toISOString(),
  });
  return new Response(render(stats), { headers: { ...headers, ...NO_STORE } });
}

/** The retention cron: rows older than RETENTION_DAYS go, in one batch. */
async function purge(env) {
  const retention = Number.parseInt(env.RETENTION_DAYS ?? '', 10);
  const days = Number.isFinite(retention) && retention > 0 ? retention : DEFAULT_RETENTION_DAYS;
  const cutoff = daysBefore(utcDay(), days);
  await env.DB.batch([
    env.DB.prepare('DELETE FROM pings WHERE day < ?1').bind(cutoff),
    ...purgeStatements(env.DB, cutoff),
  ]);
}
