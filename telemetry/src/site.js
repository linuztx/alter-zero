// The website: who may see it, and what each address does
// (docs/distribution/announcements.md *Routes*, *Signing in*). The overview
// is as public as its token makes it. The announcements never are: what is
// written there shows on every install's screen, and what comes back was
// written to the maintainer.
import { renderForm } from './announcement-form.js';
import {
  closeAnnouncement,
  countAnswers,
  createAnnouncement,
  deleteAnnouncement,
  deleteAnswer,
  exportAnswers,
  findAnnouncement,
  listAnnouncements,
  loadResults,
  reopenAnnouncement,
  updateAnnouncement,
} from './announcement-store.js';
import { renderList, renderMessage, renderResults, renderSignIn, renderUnset } from './announcement-views.js';
import { ID_RE, RESPONSE_RE, allChoices, answersCsv, choiceLabels, newAnnouncementId, optionsOf, readDraft } from './announcements.js';
import { json, page, plain, readForm, refuse, refuseLimited, seeOther } from './http.js';
import { OS_RE, VERSION_RE, utcDay, windowDays } from './lib.js';
import { renderOverview } from './overview.js';
import { limitRequest } from './rate-limit.js';
import { clearedCookie, createSession, isSameOrigin, sameSecret, safeReturnPath, sessionCookie, verifySession } from './session.js';
import { loadStats } from './stats.js';

/** The forms' sizes: a token, and an announcement at its longest, encoded. */
const SIGN_IN_BYTES = 4 * 1024;
const ANNOUNCEMENT_BYTES = 32 * 1024;
const BEARER = { 'www-authenticate': 'Bearer realm="alter-zero-telemetry"' };
const REALLY_FAR = 10000;

/**
 * How a request shows it holds the token: in the address (a bookmark), in a
 * header (a script) or by the cookie signing in gave it. `null` when it
 * doesn't, and always while there is no token to hold.
 */
async function proofOf(request, url, token) {
  if (!token) return null;
  if (await sameSecret(url.searchParams.get('token'), token)) return 'address';
  const bearer = /^bearer\s+(.+)$/i.exec((request.headers.get('authorization') ?? '').trim());
  if (bearer && await sameSecret(bearer[1], token)) return 'header';
  return (await verifySession(token, request.headers.get('cookie'))) ? 'cookie' : null;
}

const secure = (url) => url.protocol === 'https:';
const reads = (request) => request.method === 'GET' || request.method === 'HEAD';
const wrongMethod = (allow) => plain(405, 'method not allowed', { allow });

/** `GET /v1/stats`: read by scripts, so it refuses in JSON too. */
export async function handleStats(request, env, url) {
  if (!reads(request)) return refuse(405, 'method not allowed', { allow: 'GET, HEAD' });
  if (env.DASHBOARD_TOKEN && !(await proofOf(request, url, env.DASHBOARD_TOKEN))) return refuse(401, 'unauthorized', BEARER);
  return json(200, JSON.stringify(await statsFor(env, url), null, 2));
}

function statsFor(env, url) {
  const now = new Date().toISOString();
  return loadStats(env.DB, { days: windowDays(url.searchParams.get('days')), today: now.slice(0, 10), now });
}

/** Every address that is a page. */
export async function handleSite(request, env, url) {
  const token = env.DASHBOARD_TOKEN;
  if (url.pathname === '/signin') return signIn(request, env, url);
  const proof = await proofOf(request, url, token);
  const site = { request, env, url, proof, signedIn: proof !== null };

  if (url.pathname === '/signout') return signOut(site);
  const isOverview = url.pathname === '/';
  if (!isOverview && url.pathname !== '/announcements' && !url.pathname.startsWith('/announcements/')) return missing(site);

  if (!token && !isOverview) return page(403, (nonce) => renderUnset({ nonce }));
  if (proof === 'address' && reads(request)) return forgetToken(url, token);
  const open = isOverview && !token;
  // An address can be a link someone else wrote, so it changes nothing.
  if (!open && (!proof || (proof === 'address' && !reads(request)))) {
    return page(401, (nonce) => renderSignIn({ nonce, next: reads(request) ? url.pathname + url.search : '/announcements' }), BEARER);
  }
  if (isOverview) return reads(request) ? overview(site) : wrongMethod('GET, HEAD');
  if (!reads(request) && proof !== 'header' && !isSameOrigin(request)) return plain(403, 'this has to come from a page of this site');
  return announcements(site);
}

/** A bookmark with the token in it signs in, and its address is cleaned. */
async function forgetToken(url, token) {
  const clean = new URL(url);
  clean.searchParams.delete('token');
  return seeOther(clean.pathname + clean.search, { 'set-cookie': sessionCookie(await createSession(token), { secure: secure(url) }) });
}

async function signIn(request, env, url) {
  const token = env.DASHBOARD_TOKEN;
  if (!token) return page(403, (nonce) => renderUnset({ nonce }));
  if (reads(request)) {
    const next = safeReturnPath(url.searchParams.get('next'));
    if (await proofOf(request, url, token)) return seeOther(next);
    return page(200, (nonce) => renderSignIn({ nonce, next }));
  }
  if (request.method !== 'POST') return wrongMethod('GET, HEAD, POST');
  if (!isSameOrigin(request)) return plain(403, 'this has to come from a page of this site');
  const verdict = await limitRequest('signin', request, env);
  if (verdict !== 'allowed') return refuseLimited(verdict, 'attempts to sign in');
  const { form, refusal } = await readForm(request, SIGN_IN_BYTES);
  if (refusal) return refusal;
  const next = safeReturnPath(form.get('next'));
  if (!(await sameSecret(form.get('token'), token))) {
    return page(401, (nonce) => renderSignIn({ nonce, next, error: "That isn't the token" }));
  }
  return seeOther(next, { 'set-cookie': sessionCookie(await createSession(token), { secure: secure(url) }) });
}

function signOut({ request, url }) {
  if (request.method !== 'POST') return wrongMethod('POST');
  if (!isSameOrigin(request)) return plain(403, 'this has to come from a page of this site');
  return seeOther('/', { 'set-cookie': clearedCookie({ secure: secure(url) }) });
}

const missing = ({ signedIn }) => page(404, (nonce) => renderMessage({ nonce, signedIn, title: 'Not found', text: 'There is nothing at this address' }));

async function overview({ env, url, signedIn }) {
  const [stats, said] = await Promise.all([statsFor(env, url), signedIn ? listAnnouncements(env.DB, utcDay()) : []]);
  return page(200, (nonce) => renderOverview(stats, { nonce, signedIn, live: said.filter((row) => row.live) }));
}

/** `/announcements` and everything under it, for someone who may be here. */
async function announcements(site) {
  const { request, env, url } = site;
  const [name = '', act = '', ...rest] = url.pathname.split('/').slice(2);
  const today = utcDay();
  const post = request.method === 'POST';
  if (!post && !reads(request)) return wrongMethod('GET, HEAD, POST');

  if (!name) {
    if (post) return publish(site, today);
    const rows = await listAnnouncements(env.DB, today);
    return page(200, (nonce) => renderList({ rows, today, nonce }));
  }
  if (name === 'new' && !act) {
    if (post) return wrongMethod('GET, HEAD');
    const { values } = readDraft(new URLSearchParams(), today);
    return page(200, (nonce) => renderForm({ values, errors: {}, today, nonce }));
  }

  const [id, file] = name.split('.');
  const [response = '', does] = act === 'answers' ? rest : [];
  const known = act === 'answers' ? RESPONSE_RE.test(response) && does === 'delete' && rest.length === 2 : !rest.length;
  const row = known && ID_RE.test(id) ? await findAnnouncement(env.DB, id) : null;
  if (!row) return missing(site);
  if (file !== undefined) return act ? missing(site) : exported(site, row, file);
  const here = `/announcements/${id}`;
  switch (act) {
    case '':
      return post ? save(site, row, today) : results(site, row, today);
    case 'edit':
      return post ? wrongMethod('GET, HEAD') : edit(site, row, today);
    case 'close':
    case 'reopen':
    case 'delete':
    case 'answers':
      if (!post) return wrongMethod('POST');
      break;
    default:
      return missing(site);
  }
  if (act === 'answers') {
    await deleteAnswer(env.DB, id, response);
    return seeOther(`${here}#replies`);
  }
  if (act === 'delete') {
    await deleteAnnouncement(env.DB, id);
    return seeOther('/announcements');
  }
  if (act === 'close') await closeAnnouncement(env.DB, id, new Date().toISOString());
  else await reopenAnnouncement(env.DB, id, today);
  return seeOther(here);
}

async function publish({ request, env }, today) {
  const { form, refusal } = await readForm(request, ANNOUNCEMENT_BYTES);
  if (refusal) return refusal;
  const { values, errors, draft } = readDraft(form, today);
  if (!draft) return page(400, (nonce) => renderForm({ values, errors, today, nonce }));
  const id = newAnnouncementId(crypto.getRandomValues(new Uint8Array(12)));
  await createAnnouncement(env.DB, id, draft, new Date().toISOString());
  return seeOther(`/announcements/${id}`);
}

/** What the row says, as the form would have sent it. */
function asForm(row) {
  const form = new URLSearchParams({
    kind: row.kind, title: row.title, body: row.body, link: row.link, options: row.kind === 'poll' ? optionsOf(row).join('\n') : '',
    min_version: row.min_version, max_version: row.max_version, closes_on: row.closes_on,
  });
  for (const name of ['multiple', 'other', 'comment']) if (row[name]) form.set(name, 'on');
  for (const system of row.systems ? row.systems.split(',') : []) form.append('systems', system);
  return form;
}

async function edit({ env }, row, today) {
  const locked = (await countAnswers(env.DB, row.id)) > 0;
  const { values } = readDraft(asForm(row), today);
  return page(200, (nonce) => renderForm({ values, errors: {}, id: row.id, locked, today, nonce }));
}

async function save({ request, env }, row, today) {
  const { form, refusal } = await readForm(request, ANNOUNCEMENT_BYTES);
  if (refusal) return refusal;
  const locked = (await countAnswers(env.DB, row.id)) > 0;
  if (locked) {
    // A browser leaves a disabled field out, and nobody else may change it.
    const kept = asForm(row);
    for (const name of ['kind', 'options', 'multiple', 'other', 'comment']) {
      form.delete(name);
      if (kept.has(name)) form.set(name, kept.get(name));
    }
  }
  // A last day that was already over stays sayable: it was fine when written.
  const from = row.closes_on && row.closes_on < today && form.get('closes_on') === row.closes_on ? row.closes_on : today;
  const { values, errors, draft } = readDraft(form, from);
  if (!draft) return page(400, (nonce) => renderForm({ values, errors, id: row.id, locked, today, nonce }));
  await updateAnnouncement(env.DB, row.id, draft);
  return seeOther(`/announcements/${row.id}`);
}

/** The filters an address asks for, leaving out any that can't be one. */
function filtersOf(params, row) {
  const filters = {};
  const take = (name, pattern) => {
    const value = params.get(name);
    if (value !== null && pattern.test(value)) filters[name] = value;
  };
  take('country', /^[A-Z]{2}$/);
  take('os', OS_RE);
  take('version', VERSION_RE);
  const choice = params.get('choice');
  if (/^\d$/.test(choice ?? '') && Number(choice) < allChoices(row).length) filters.choice = Number(choice);
  return filters;
}

async function results({ env, url }, row, today) {
  const asked = Number.parseInt(url.searchParams.get('page') ?? '1', 10);
  const at = asked >= 1 && asked <= REALLY_FAR ? asked : 1;
  const shown = await loadResults(env.DB, row, filtersOf(url.searchParams, row), today, at);
  return page(200, (nonce) => renderResults({ results: shown, row, now: new Date().toISOString(), page: at, nonce }));
}

async function exported(site, row, file) {
  const { request, env, url } = site;
  if (file !== 'csv' && file !== 'json') return missing(site);
  if (!reads(request)) return wrongMethod('GET, HEAD');
  const filters = filtersOf(url.searchParams, row);
  const answers = await exportAnswers(env.DB, row, filters);
  if (file === 'csv') {
    return plain(200, answersCsv(row, answers), {
      'content-type': 'text/csv; charset=utf-8', 'content-disposition': `attachment; filename="alter-zero-${row.id}.csv"`,
    });
  }
  const { replies: _shown, ...summary } = await loadResults(env.DB, row, filters, utcDay());
  const rows = answers.map(({ at, choices, ...answer }) => ({ at, answer: choiceLabels(row, choices), ...answer }));
  return json(200, JSON.stringify({ ...summary, rows }, null, 2));
}
