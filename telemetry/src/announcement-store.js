// Every statement that touches `announcements` and `answers`
// (docs/distribution/announcements.md). The values always arrive through
// `bind`; the only text built here is which of a fixed set of columns and
// conditions a statement names.
import { choicesToMask, isLive, shapeResults, tallyShares, versionInRange } from './announcements.js';

/** How many replies one page of results shows. */
export const REPLIES_PER_PAGE = 20;
/** The most announcements the list shows, and answers one export holds. */
const LIST_MAX = 200;
const EXPORT_MAX = 50000;
/** D1 takes a hundred bound values; no range names anywhere near as many. */
const VERSIONS_MAX = 90;

// What can change while people are reading it, and what they are answering.
const WORDS = ['title', 'body', 'link', 'systems', 'min_version', 'max_version', 'closes_on'];
const QUESTION = ['kind', 'options', 'multiple', 'other', 'comment'];

/** A draft as the table's columns hold it. */
function columnsOf(draft) {
  return {
    ...draft,
    options: JSON.stringify(draft.options),
    systems: draft.systems.join(','),
    multiple: Number(draft.multiple),
    other: Number(draft.other),
    comment: Number(draft.comment),
  };
}

const placeholders = (names) => names.map((_, index) => `?${index + 1}`).join(', ');

/** The live announcements, newest first. */
export async function liveAnnouncements(db, today, limit) {
  const { results } = await db
    .prepare("SELECT * FROM announcements WHERE closed_at = '' AND (closes_on = '' OR closes_on >= ?1) ORDER BY created_at DESC, id LIMIT ?2")
    .bind(today, limit)
    .all();
  return results;
}

export function findAnnouncement(db, id) {
  return db.prepare('SELECT * FROM announcements WHERE id = ?1').bind(id).first();
}

/** Publish a draft: it is live from this moment. */
export async function createAnnouncement(db, id, draft, at) {
  const row = { id, created_at: at, ...columnsOf(draft) };
  const names = ['id', 'created_at', ...WORDS, ...QUESTION];
  await db.prepare(`INSERT INTO announcements (${names.join(', ')}) VALUES (${placeholders(names)})`)
    .bind(...names.map((name) => row[name]))
    .run();
}

export async function countAnswers(db, id) {
  return Number((await db.prepare('SELECT COUNT(*) AS n FROM answers WHERE announcement = ?1').bind(id).first()).n);
}

/**
 * Save an edit. Once someone has answered, the question itself stays as they
 * read it: moving an answer under their choice would change what they said.
 */
export async function updateAnnouncement(db, id, draft) {
  const row = columnsOf(draft);
  const names = (await countAnswers(db, id)) ? WORDS : [...WORDS, ...QUESTION];
  await db.prepare(`UPDATE announcements SET ${names.map((name, index) => `${name} = ?${index + 2}`).join(', ')} WHERE id = ?1`)
    .bind(id, ...names.map((name) => row[name]))
    .run();
}

/** Close it now. Closing it twice leaves the first time. */
export async function closeAnnouncement(db, id, at) {
  await db.prepare("UPDATE announcements SET closed_at = ?2 WHERE id = ?1 AND closed_at = ''").bind(id, at).run();
}

/** Undo that. A closing day that has passed goes too, or it would stay closed. */
export async function reopenAnnouncement(db, id, today) {
  await db.prepare("UPDATE announcements SET closed_at = '', closes_on = CASE WHEN closes_on < ?2 THEN '' ELSE closes_on END WHERE id = ?1")
    .bind(id, today)
    .run();
}

export async function deleteAnnouncement(db, id) {
  await db.batch([
    db.prepare('DELETE FROM announcements WHERE id = ?1').bind(id),
    db.prepare('DELETE FROM answers WHERE announcement = ?1').bind(id),
  ]);
}

export async function deleteAnswer(db, id, response) {
  await db.prepare('DELETE FROM answers WHERE announcement = ?1 AND response = ?2').bind(id, response).run();
}

/** File an answer, or change the one this response already gave. */
export async function saveAnswer(db, answer, { country, at }) {
  const row = { ...answer, choices: choicesToMask(answer.choices), country, at };
  const names = ['announcement', 'response', 'at', 'choices', 'text', 'country', 'version', 'os', 'arch', 'distro', 'os_version'];
  await db.prepare(
    `INSERT INTO answers (${names.join(', ')}) VALUES (${placeholders(names)}) ` +
      `ON CONFLICT(announcement, response) DO UPDATE SET ${names.slice(2).map((name) => `${name} = excluded.${name}`).join(', ')}`,
  ).bind(...names.map((name) => row[name])).run();
}

/** Every announcement, newest first, with how many answered and how they split. */
export async function listAnnouncements(db, today) {
  const [rows, tallies] = await db.batch([
    db.prepare('SELECT * FROM announcements ORDER BY created_at DESC, id LIMIT ?1').bind(LIST_MAX),
    db.prepare('SELECT announcement, choices, COUNT(*) AS n FROM answers GROUP BY announcement, choices'),
  ]);
  return rows.results.map((row) => {
    const own = tallies.results.filter((tally) => tally.announcement === row.id);
    return {
      ...row,
      answers: own.reduce((sum, { n }) => sum + Number(n), 0),
      live: isLive(row, today),
      shares: tallyShares(row, own),
    };
  });
}

/** The `WHERE` of one announcement's answers under the page's filters. */
function matching(row, { country, os, version, choice } = {}) {
  const conditions = ['announcement = ?1'];
  const values = [row.id];
  const add = (condition, value) => {
    values.push(value);
    conditions.push(condition.replace('?', `?${values.length}`));
  };
  if (country) add('country = ?', country);
  if (os) add('os = ?', os);
  if (version) add('version = ?', version);
  if (choice !== undefined) add('(choices & ?) != 0', 1 << choice);
  return { where: conditions.join(' AND '), values };
}

/**
 * How many installs could have seen it: those that pinged while it was live,
 * on a system and a version it is for. It is counted from pings the collector
 * already has, so nothing has to report that it was merely shown. A client
 * that names no terminal is older than announcements and can't show one.
 */
async function peopleReached(db, row, today) {
  const over = row.closed_at ? row.closed_at.slice(0, 10) : row.closes_on;
  const values = [row.created_at.slice(0, 10), over && over < today ? over : today];
  let where = "day >= ?1 AND day <= ?2 AND terminal != ''";
  const only = (column, allowed) => {
    where += ` AND ${column} IN (${allowed.map((value) => `?${values.push(value)}`).join(', ')})`;
  };
  if (row.systems) only('os', row.systems.split(','));
  if (row.min_version || row.max_version) {
    const { results } = await db.prepare(`SELECT DISTINCT version FROM pings WHERE ${where}`).bind(...values).all();
    const versions = results.map(({ version }) => version).filter((version) => versionInRange(version, row.min_version, row.max_version));
    if (!versions.length) return 0;
    only('version', versions.slice(0, VERSIONS_MAX));
  }
  return Number((await db.prepare(`SELECT COUNT(DISTINCT id) AS n FROM pings WHERE ${where}`).bind(...values).first()).n);
}

const REPLY_COLUMNS = 'response, at, choices, text, country, version, os, arch, distro, os_version';

/** One announcement's results page, narrowed by `filters`. */
export async function loadResults(db, row, filters, today, page = 1) {
  const { where, values } = matching(row, filters);
  const from = `FROM answers WHERE ${where}`;
  const limits = [REPLIES_PER_PAGE, (page - 1) * REPLIES_PER_PAGE];
  const [tallies, countries, versions, replies, repliesTotal] = await db.batch([
    db.prepare(`SELECT choices, os, COUNT(*) AS n ${from} GROUP BY choices, os`).bind(...values),
    db.prepare(`SELECT country, COUNT(*) AS n ${from} GROUP BY country ORDER BY n DESC, country`).bind(...values),
    db.prepare(`SELECT version, COUNT(*) AS n ${from} GROUP BY version ORDER BY n DESC, version`).bind(...values),
    db.prepare(
      `SELECT ${REPLY_COLUMNS} ${from} AND text != '' ORDER BY at DESC, response LIMIT ?${values.length + 1} OFFSET ?${values.length + 2}`,
    ).bind(...values, ...limits),
    db.prepare(`SELECT COUNT(*) AS n ${from} AND text != ''`).bind(...values),
  ]);
  return shapeResults({
    row,
    filters,
    tallies: tallies.results,
    countries: countries.results,
    versions: versions.results,
    replies: replies.results,
    repliesTotal: repliesTotal.results[0].n,
    answersTotal: await countAnswers(db, row.id),
    people: await peopleReached(db, row, today),
    today,
  });
}

/** The answers themselves, oldest first, for a file. */
export async function exportAnswers(db, row, filters) {
  const { where, values } = matching(row, filters);
  const { results } = await db.prepare(
    `SELECT at, choices, text, country, os, distro, os_version, arch, version FROM answers WHERE ${where} ORDER BY at, response LIMIT ${EXPORT_MAX}`,
  ).bind(...values).all();
  return results;
}

/**
 * The retention cron's share: answers past the window go, and an announcement
 * goes with all of its answers once it has been over for as long. One that is
 * still running stays, however old it is.
 */
export function purgeStatements(db, cutoff) {
  return [
    db.prepare(
      "DELETE FROM announcements WHERE (closed_at != '' AND closed_at < ?1) OR (closed_at = '' AND closes_on != '' AND closes_on < ?1)",
    ).bind(cutoff),
    db.prepare('DELETE FROM answers WHERE at < ?1 OR announcement NOT IN (SELECT id FROM announcements)').bind(cutoff),
  ];
}
