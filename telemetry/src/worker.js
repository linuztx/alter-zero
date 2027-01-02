// The Alter Zero telemetry collector (docs/distribution/telemetry.md): a Cloudflare Worker
// over D1. Its routes and a cron:
//
//   POST /v1/ping        the app's daily ping → one row keyed on the server's
//                        UTC date and the install id, with the country the
//                        edge saw — an upsert, so the day's second ping from
//                        an install (the one `alter-zero update` sends) moves
//                        the row rather than adding one or being dropped.
//                        204 on success.
//   GET  /v1/stats       the numbers as JSON (`?days=`, 1–365, default 30)
//   GET  /               the numbers as a page
//   GET  /v1/announcements  what the author has live, for the app
//   POST /v1/answers     one answer to one of them (docs/distribution/announcements.md)
//        /announcements  the author's pages, with /v1/announcements/{id} and
//                        {id}.csv for the results as JSON and CSV
//   GET  /healthz        `ok`
//   scheduled            delete rows older than RETENTION_DAYS
//
// `/` and `/v1/stats` require DASHBOARD_TOKEN when that secret is set; the
// author's pages require it always, and don't exist without one. The app's
// three routes need no token, but each has an anonymous per-network rate limit.
// Every decision that can be made without a
// request or a database lives in lib.js, where `node --test` reaches it.

import {
  DEFAULT_RETENTION_DAYS,
  MAX_BODY_BYTES,
  authorized,
  daysBefore,
  normalizeCountry,
  renderDashboard,
  shapeStats,
  utcDay,
  validatePing,
  windowDays,
} from './lib.js';
import { authorRoute, liveAnnouncements, purgeAnnouncements, storeAnswer } from './announcement-routes.js';
import { renderNotice } from './shell.js';
import { limitPing, limitRequest, RATE_LIMIT_RETRY_SECONDS } from './rate-limit.js';
import { readBoundedText } from './request-body.js';

const TEXT = { 'content-type': 'text/plain; charset=utf-8' };
const JSON_TYPE = { 'content-type': 'application/json; charset=utf-8' };
const HTML = { 'content-type': 'text/html; charset=utf-8' };
// This worker is a private counter with a maintainer's dashboard on it:
// nothing it serves should be indexed or held in a cache, so every response
// carries these rather than only the two that happen to print numbers.
const NO_STORE = { 'cache-control': 'no-store', 'x-robots-tag': 'noindex' };

/** A plain-text response — the shape every non-JSON reply here takes. */
function plain(status, message, extra) {
  return new Response(`${message}\n`, { status, headers: { ...TEXT, ...NO_STORE, ...extra } });
}

/** A JSON `{ error }` — what the ping route and `/v1/stats` refuse with. */
function refuse(status, error, extra) {
  return new Response(JSON.stringify({ error }), {
    status,
    headers: { ...JSON_TYPE, ...NO_STORE, ...extra },
  });
}

/**
 * A page. Its scripts run by the nonce this response alone carries, and the
 * policy forbids everything else a page can load or be put inside: the
 * written replies on it are text from anyone.
 */
function page(render, status = 200, extra) {
  const nonce = crypto.randomUUID().replaceAll('-', '');
  const policy = [
    "default-src 'none'",
    `script-src 'nonce-${nonce}'`,
    "style-src 'unsafe-inline'",
    'img-src data:',
    "form-action 'self'",
    "base-uri 'none'",
    "frame-ancestors 'none'",
  ].join('; ');
  return new Response(render(nonce), {
    status,
    headers: { ...HTML, ...NO_STORE, 'content-security-policy': policy, ...extra },
  });
}

/** How the author's routes answer (`authorRoute`). */
const REPLY = {
  page,
  text: (message, status = 200) => plain(status, message),
  json: (value, status = 200) =>
    new Response(JSON.stringify(value, null, 2), { status, headers: { ...JSON_TYPE, ...NO_STORE } }),
  csv: (text, name) =>
    new Response(text, {
      headers: { 'content-type': 'text/csv; charset=utf-8', 'content-disposition': `attachment; filename="${name}"`, ...NO_STORE },
    }),
  redirect: (location) => new Response(null, { status: 303, headers: { location, ...NO_STORE } }),
};

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    switch (url.pathname) {
      case '/v1/ping':
        return handlePing(request, env);
      case '/v1/stats':
        // A refusal on this route answers JSON too: it is read by scripts, and
        // the one response a caller is likeliest to meet should not be the one
        // shape it cannot parse.
        return guarded(request, env, url, JSON_TYPE, () =>
          readStats(env, url).then((stats) => REPLY.json(stats)),
        );
      case '/':
        return guarded(request, env, url, TEXT, async () => {
          const stats = await readStats(env, url);
          // The `?token=` the reader arrived with, so the page's own links
          // keep working — never a token it was not given.
          return page((nonce) => renderDashboard(stats, { token: url.searchParams.get('token'), nonce }));
        });
      case '/v1/announcements':
        return handleFeed(request, env);
      case '/v1/answers':
        return handleAnswer(request, env);
      case '/healthz':
        return plain(200, 'ok');
      default:
        if (/^\/(?:v1\/)?announcements(?:\/|$)/.test(url.pathname)) return handleAuthor(request, env, url);
        return plain(404, 'not found');
    }
  },

  async scheduled(_event, env, ctx) {
    ctx.waitUntil(purge(env));
  },
};

/** The refusal of a request over its budget, or that no budget could be found for. */
function refuseLimited(verdict, message) {
  if (verdict === 'allowed') return null;
  return refuse(verdict === 'limited' ? 429 : 503,
    verdict === 'limited' ? message : 'telemetry temporarily unavailable',
    { 'retry-after': String(RATE_LIMIT_RETRY_SECONDS) });
}

/** `GET /v1/announcements`: what is live, the same for everyone who asks. */
async function handleFeed(request, env) {
  if (request.method !== 'GET' && request.method !== 'HEAD') {
    return refuse(405, 'method not allowed', { allow: 'GET, HEAD' });
  }
  const limited = refuseLimited(await limitRequest('feed', request, env), 'too many requests');
  return limited ?? REPLY.json({ announcements: await liveAnnouncements(env.DB) });
}

/** `POST /v1/answers`: rate limit, validate against the question, store. */
async function handleAnswer(request, env) {
  if (request.method !== 'POST') return refuse(405, 'method not allowed', { allow: 'POST' });
  const limited = refuseLimited(await limitRequest('answer', request, env), 'too many answers');
  if (limited) return limited;
  const { status, error } = await storeAnswer(request, env);
  return status === 204 ? new Response(null, { status, headers: NO_STORE }) : refuse(status, error);
}

/**
 * The author's pages. What is published here is shown in everyone's terminal
 * and what is read here is people's own words, so a collector with no
 * DASHBOARD_TOKEN has no author, whatever its overview shows the public.
 */
function handleAuthor(request, env, url) {
  const json = url.pathname.startsWith('/v1/');
  if (!env.DASHBOARD_TOKEN) {
    return json
      ? refuse(403, 'set DASHBOARD_TOKEN to use announcements')
      : page((nonce) => renderNotice({
        nonce, title: 'Announcements need a token',
        text: 'Anything published here is shown in every terminal, so it stays closed until the collector has a DASHBOARD_TOKEN. Set one with “npm run secret:token”, then open this page with ?token=.',
      }), 403);
  }
  return guarded(request, env, url, json ? JSON_TYPE : TEXT, () => authorRoute(request, env, url, REPLY), json ? 'GET, HEAD' : 'GET, HEAD, POST');
}

/** `POST /v1/ping`: rate limit, validate, then record one row for (today, id). */
async function handlePing(request, env) {
  // The route answers JSON throughout: the app ignores the body, but a person
  // holding curl should not get three shapes from one endpoint.
  if (request.method !== 'POST') {
    return refuse(405, 'method not allowed', { allow: 'POST' });
  }
  const limited = refuseLimited(await limitPing(request, env), 'too many ping requests');
  if (limited) return limited;
  const declared = Number.parseInt(request.headers.get('content-length') ?? '0', 10);
  if (declared > MAX_BODY_BYTES) {
    return refuse(413, `body must be at most ${MAX_BODY_BYTES} bytes`);
  }
  const read = await readBoundedText(request, MAX_BODY_BYTES);
  if (!read.ok && read.reason === 'too-large') {
    return refuse(413, `body must be at most ${MAX_BODY_BYTES} bytes`);
  }
  if (!read.ok) return refuse(400, 'body could not be read');
  let body;
  try {
    body = JSON.parse(read.text);
  } catch {
    return refuse(400, 'body is not JSON');
  }
  const verdict = validatePing(body);
  if (!verdict.ok) {
    return refuse(400, verdict.error);
  }
  const { id, version, os, arch, distro, os_version: osVersion, install, terminal, wsl, container, ssh, cores, memory_gb: memoryGb } = verdict.ping;
  // The edge's country, never the address: `request.cf` is Cloudflare's own
  // lookup on the peer; the header is the same fact for a request that
  // arrived through a custom-domain proxy.
  const country = normalizeCountry(request.cf?.country ?? request.headers.get('cf-ipcountry'));
  // One row per install per day, keyed on the server's date and the id — and
  // an install's SECOND ping that day refreshes the row rather than being
  // dropped. The app pings again the day it is updated, carrying the new
  // version (`telemetry::should_ping`), and `INSERT OR IGNORE` threw that
  // ping away with a 204, so the row — and the dashboard's Versions panel —
  // stayed on the old version until midnight UTC. `excluded` is the row that
  // would have been inserted: the newer facts, every describing column.
  await env.DB.prepare(
    'INSERT INTO pings (day, id, country, version, os, arch, distro, os_version, install, terminal, wsl, container, ssh, cores, memory_gb) ' +
      'VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15) ' +
      'ON CONFLICT(day, id) DO UPDATE SET country = excluded.country, version = excluded.version, os = excluded.os, arch = excluded.arch, distro = excluded.distro, os_version = excluded.os_version, ' +
      'install = excluded.install, terminal = excluded.terminal, wsl = excluded.wsl, container = excluded.container, ssh = excluded.ssh, cores = excluded.cores, memory_gb = excluded.memory_gb',
  )
    .bind(utcDay(), id, country, version, os, arch, distro, osVersion, install, terminal, Number(wsl), Number(container), Number(ssh), cores, memoryGb)
    .run();
  return new Response(null, { status: 204, headers: NO_STORE });
}

/**
 * The dashboard token, when configured, gates a route. `type` is the route's
 * own content type, so a refusal speaks whatever the route speaks.
 */
async function guarded(request, env, url, type, handler, allow = 'GET, HEAD') {
  const deny = type === JSON_TYPE ? refuse : plain;
  if (!allow.split(', ').includes(request.method)) {
    return deny(405, 'method not allowed', { allow });
  }
  if (!authorized(env.DASHBOARD_TOKEN, request.headers.get('authorization'), url.searchParams.get('token'))) {
    return deny(401, 'unauthorized', { 'www-authenticate': 'Bearer realm="alter-zero-telemetry"' });
  }
  return handler();
}

/** The numbers behind `GET /v1/stats` and `GET /`. */
async function readStats(env, url) {
  const days = windowDays(url.searchParams.get('days'));
  const today = utcDay();
  const since = daysBefore(today, days - 1);
  // What a machine said about itself. A client older than payload v3 said
  // nothing, which is a blank and not a group of its own.
  const named = (column) => env.DB.prepare(
    `SELECT ${column} AS name, COUNT(DISTINCT id) AS users FROM pings WHERE day >= ?1 AND ${column} != '' GROUP BY ${column} ORDER BY users DESC, name`,
  ).bind(since);
  const sized = (column) => env.DB.prepare(
    `SELECT ${column} AS size, COUNT(DISTINCT id) AS users FROM pings WHERE day >= ?1 AND ${column} > 0 GROUP BY ${column} ORDER BY size`,
  ).bind(since);
  const [daily, newInstalls, countries, versions, oses, platforms, users7, users30, installs, methods, terminals, cores, memory, places] =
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
    named('install'),
    named('terminal'),
    sized('cores'),
    sized('memory_gb'),
    env.DB.prepare(
      "SELECT COUNT(DISTINCT CASE WHEN wsl = 1 THEN id END) AS wsl, COUNT(DISTINCT CASE WHEN container = 1 THEN id END) AS container, COUNT(DISTINCT CASE WHEN ssh = 1 THEN id END) AS ssh, COUNT(DISTINCT id) AS reported FROM pings WHERE day >= ?1 AND install != ''",
    ).bind(since),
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
    methods: methods.results,
    terminals: terminals.results,
    cores: cores.results,
    memory: memory.results,
    places: places.results[0],
    totals: {
      users_7d: users7.results[0]?.n ?? 0,
      users_30d: users30.results[0]?.n ?? 0,
      installs: installs.results[0]?.n ?? 0,
    },
    generatedAt: new Date().toISOString(),
  });
}

/** The retention cron: rows older than RETENTION_DAYS go. */
async function purge(env) {
  const retention = Number.parseInt(env.RETENTION_DAYS ?? '', 10);
  const days = Number.isFinite(retention) && retention > 0 ? retention : DEFAULT_RETENTION_DAYS;
  const cutoff = daysBefore(utcDay(), days);
  await env.DB.prepare('DELETE FROM pings WHERE day < ?1').bind(cutoff).run();
  await purgeAnnouncements(env.DB, cutoff);
}
