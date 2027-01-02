// Announcements over D1 (docs/distribution/announcements.md): the two routes
// the app calls, and the author's pages behind DASHBOARD_TOKEN. What may be
// published, and what an answer must look like, is decided in announcements.js.
import {
  MAX_ANSWER_BYTES,
  MAX_LIVE,
  csvOf,
  feedItem,
  optionsOf,
  shapeResults,
  validateAnnouncement,
  validateAnswer,
} from './announcements.js';
import { renderAnnouncementForm, renderAnnouncements } from './announcements-page.js';
import { daysBefore, isDay, normalizeCountry, utcDay } from './lib.js';
import { readBoundedText } from './request-body.js';

/** A form is the author's own, but its bound costs nothing. */
const MAX_FORM_BYTES = 32 * 1024;
const MAX_REPLIES_SHOWN = 200;
const LIVE = "status = 'live' AND ends >= ?1";

/** What is live on `today`, newest first, as the app is handed it. */
export async function liveAnnouncements(db, today = utcDay()) {
  const { results } = await db
    .prepare(`SELECT * FROM announcements WHERE ${LIVE} ORDER BY published DESC, rowid DESC LIMIT ${MAX_LIVE}`)
    .bind(today)
    .all();
  return results.map(feedItem);
}

/** Store one answer: `{ status, error? }`, 204 when it is written. */
export async function storeAnswer(request, env) {
  const read = await readBoundedText(request, MAX_ANSWER_BYTES);
  if (!read.ok && read.reason === 'too-large') return { status: 413, error: `body must be at most ${MAX_ANSWER_BYTES} bytes` };
  if (!read.ok) return { status: 400, error: 'body could not be read' };
  let body;
  try {
    body = JSON.parse(read.text);
  } catch {
    return { status: 400, error: 'body is not JSON' };
  }
  const row = typeof body?.announcement === 'string' ? await find(env.DB, body.announcement) : null;
  if (!row || row.status === 'draft') return { status: 404, error: 'no such announcement' };
  const today = utcDay();
  if (row.status !== 'live' || row.ends < today) return { status: 410, error: 'this announcement is over' };
  const verdict = validateAnswer(body, row);
  if (!verdict.ok) return { status: 400, error: verdict.error };
  const { id, picks, text, version, os, arch, distro, os_version: osVersion } = verdict.answer;
  const country = normalizeCountry(request.cf?.country ?? request.headers.get('cf-ipcountry'));
  // The id is the app's for this one announcement, so a second answer under
  // it is someone changing their mind: it replaces the first.
  await env.DB.prepare(
    'INSERT INTO answers (announcement, id, day, picks, text, country, version, os, arch, distro, os_version) ' +
      'VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) ' +
      'ON CONFLICT(announcement, id) DO UPDATE SET day = excluded.day, picks = excluded.picks, text = excluded.text, country = excluded.country, version = excluded.version, os = excluded.os, arch = excluded.arch, distro = excluded.distro, os_version = excluded.os_version',
  )
    .bind(row.id, id, today, JSON.stringify(picks), text, country, version, os, arch, distro, osVersion)
    .run();
  return { status: 204 };
}

const find = (db, id) => db.prepare('SELECT * FROM announcements WHERE id = ?1').bind(id).first();

/**
 * The author's side: pages, the results as JSON and CSV, and the forms' posts.
 * The caller has checked the token. `reply` makes the responses, so headers
 * are decided in one place.
 */
export async function authorRoute(request, env, url, reply) {
  const token = url.searchParams.get('token');
  const query = token ? `?token=${encodeURIComponent(token)}` : '';
  const api = /^\/v1\/announcements\/([0-9a-f]{16})(\.csv)?$/.exec(url.pathname);
  if (api) {
    const row = await find(env.DB, api[1]);
    if (!row) return reply.json({ error: 'no such announcement' }, 404);
    if (!api[2]) return reply.json(await resultsOf(env.DB, row));
    const { results } = await env.DB.prepare('SELECT * FROM answers WHERE announcement = ?1 ORDER BY day, rowid').bind(row.id).all();
    return reply.csv(csvOf(row, results), `alter-zero-${row.id}.csv`);
  }
  if (url.pathname === '/announcements/new') {
    return reply.page((nonce) => renderAnnouncementForm({ token, nonce, today: utcDay() }));
  }
  const match = /^\/announcements(?:\/([0-9a-f]{16}))?$/.exec(url.pathname);
  if (!match) return reply.text('not found', 404);
  const row = match[1] ? await find(env.DB, match[1]) : null;
  if (match[1] && !row) return reply.text('no such announcement', 404);
  if (request.method === 'POST') return act(request, env, row, { token, query, reply });
  if (row?.status === 'draft') {
    return reply.page((nonce) => renderAnnouncementForm({ token, nonce, today: utcDay(), id: row.id, form: formOf(row) }));
  }
  const list = await listed(env.DB);
  // The bare page opens on the newest that has results to show.
  const shown = row ?? (await find(env.DB, list.find((item) => item.status !== 'draft')?.id ?? ''));
  const results = shown ? await resultsOf(env.DB, shown) : null;
  return reply.page((nonce) => renderAnnouncements({ token, nonce, today: utcDay(), list, results }));
}

/** A stored row as the form's own fields, for a draft opened again. */
const formOf = (row) => ({ ...row, options: optionsOf(row).join('\n'), os: row.os.split(',').filter(Boolean) });

async function listed(db) {
  const { results } = await db
    .prepare('SELECT id, kind, title, status, ends, published, (SELECT COUNT(*) FROM answers WHERE announcement = announcements.id) AS answers FROM announcements ORDER BY created DESC, rowid DESC LIMIT 100')
    .all();
  return results;
}

async function resultsOf(db, row) {
  const picked = 'FROM answers, json_each(answers.picks) WHERE announcement = ?1';
  const [totals, active, picks, systems, countries, replies] = await db.batch([
    db.prepare("SELECT COUNT(*) AS n, SUM(picks != '[]') AS pickers FROM answers WHERE announcement = ?1").bind(row.id),
    db.prepare('SELECT COUNT(DISTINCT id) AS n FROM pings WHERE day >= ?1').bind(daysBefore(utcDay(), 6)),
    db.prepare(`SELECT json_each.value AS pick, COUNT(*) AS n ${picked} GROUP BY pick`).bind(row.id),
    db.prepare(`SELECT os, json_each.value AS pick, COUNT(*) AS n ${picked} GROUP BY os, pick`).bind(row.id),
    db.prepare(`SELECT country, json_each.value AS pick, COUNT(*) AS n ${picked} GROUP BY country, pick`).bind(row.id),
    db.prepare(`SELECT day, picks, text, country, version, os, arch, distro, os_version FROM answers WHERE announcement = ?1 AND text != '' ORDER BY day DESC, rowid DESC LIMIT ${MAX_REPLIES_SHOWN}`).bind(row.id),
  ]);
  return shapeResults({
    announcement: row,
    total: totals.results[0]?.n,
    pickers: totals.results[0]?.pickers ?? 0,
    active: Number(active.results[0]?.n ?? 0),
    picks: picks.results,
    systems: systems.results,
    countries: countries.results,
    replies: replies.results,
  });
}

/** What a form's button asks for. Every one ends on a redirect, so a reload repeats nothing. */
async function act(request, env, row, { token, query, reply }) {
  const read = await readBoundedText(request, MAX_FORM_BYTES);
  if (!read.ok) return reply.text('the form could not be read', read.reason === 'too-large' ? 413 : 400);
  const sent = new URLSearchParams(read.text);
  const action = sent.get('action');
  const db = env.DB, today = utcDay();
  if (row && action === 'end') {
    await db.prepare("UPDATE announcements SET status = 'ended' WHERE id = ?1 AND status = 'live'").bind(row.id).run();
    return reply.redirect(`/announcements/${row.id}${query}`);
  }
  if (row && action === 'delete') {
    await db.prepare('DELETE FROM answers WHERE announcement = ?1').bind(row.id).run();
    await db.prepare('DELETE FROM announcements WHERE id = ?1').bind(row.id).run();
    return reply.redirect(`/announcements${query}`);
  }
  if (action !== 'publish' && action !== 'draft') return reply.text('no such action', 400);
  // People have answered the question as it stands; another one is another
  // announcement.
  if (row && row.status !== 'draft') return reply.text('a published announcement can’t be changed', 409);
  const form = { ...Object.fromEntries(sent), os: sent.getAll('os') };
  const verdict = validateAnnouncement(form, today);
  if (!verdict.ok) {
    return reply.page((nonce) => renderAnnouncementForm({
      token, nonce, today, id: row?.id, error: verdict.error,
      form: { ...form, ends: isDay(form.ends) ? form.ends : '' },
    }), 400);
  }
  const { kind, title, body, options, reply: takesReply, os, min_version: minVersion, ends } = verdict.announcement;
  const id = row?.id ?? [...crypto.getRandomValues(new Uint8Array(8))].map((byte) => byte.toString(16).padStart(2, '0')).join('');
  const live = action === 'publish';
  await db.prepare(
    'INSERT INTO announcements (id, kind, title, body, options, reply, os, min_version, ends, status, created, published) ' +
      'VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12) ' +
      'ON CONFLICT(id) DO UPDATE SET kind = excluded.kind, title = excluded.title, body = excluded.body, options = excluded.options, reply = excluded.reply, os = excluded.os, min_version = excluded.min_version, ends = excluded.ends, status = excluded.status, published = excluded.published',
  )
    .bind(id, kind, title, body, JSON.stringify(options), Number(takesReply), os.join(','), minVersion, ends, live ? 'live' : 'draft', new Date().toISOString(), live ? today : '')
    .run();
  return reply.redirect(`/announcements/${id}${query}`);
}

/** The retention cron's share: answers, and announcements long over. */
export async function purgeAnnouncements(db, cutoff) {
  await db.prepare('DELETE FROM answers WHERE day < ?1').bind(cutoff).run();
  await db.prepare('DELETE FROM announcements WHERE ends < ?1').bind(cutoff).run();
}
