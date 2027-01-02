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
//   *    /announcements…    writing one and reading the answers (site.js)
//   *    /signin, /signout  the cookie those take
//   GET  /healthz           `ok`
//   scheduled               delete rows older than RETENTION_DAYS
//
// `/` and `/v1/stats` require DASHBOARD_TOKEN when that secret is set, and the
// announcement pages always do; the app's routes need no token, but have an
// anonymous per-network rate limit. Every decision that can be made without a
// request or a database lives in lib.js and announcements.js, where
// `node --test` reaches it.

import { handleAnswer, handleFeed } from './announcement-api.js';
import { purgeStatements } from './announcement-store.js';
import { edgeCountry, noContent, plain, readJson, refuse, refuseLimited } from './http.js';
import { DEFAULT_RETENTION_DAYS, MAX_BODY_BYTES, daysBefore, utcDay, validatePing } from './lib.js';
import { limitPing } from './rate-limit.js';
import { handleSite, handleStats } from './site.js';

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
        return handleStats(request, env, url);
      case '/healthz':
        return plain(200, 'ok');
      default:
        return handleSite(request, env, url);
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
