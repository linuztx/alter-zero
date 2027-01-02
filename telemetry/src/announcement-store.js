// Every statement that touches `announcements` and `answers`
// (docs/distribution/announcements.md). The values always arrive through
// `bind`; the only text built here is which of a fixed set of conditions a
// filter adds.
import { choicesToMask } from './announcements.js';

const LIVE = "closed_at = '' AND (closes_on = '' OR closes_on >= ?1)";

/** The live announcements, newest first. */
export async function liveAnnouncements(db, today, limit) {
  const { results } = await db
    .prepare(`SELECT * FROM announcements WHERE ${LIVE} ORDER BY created_at DESC, id LIMIT ?2`)
    .bind(today, limit)
    .all();
  return results;
}

export function findAnnouncement(db, id) {
  return db.prepare('SELECT * FROM announcements WHERE id = ?1').bind(id).first();
}

/** File an answer, or change the one this response already gave. */
export async function saveAnswer(db, answer, { country, at }) {
  await db.prepare(
    'INSERT INTO answers (announcement, response, at, choices, text, country, version, os, arch, distro, os_version) ' +
      'VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) ' +
      'ON CONFLICT(announcement, response) DO UPDATE SET at = excluded.at, choices = excluded.choices, text = excluded.text, ' +
      'country = excluded.country, version = excluded.version, os = excluded.os, arch = excluded.arch, ' +
      'distro = excluded.distro, os_version = excluded.os_version',
  ).bind(
    answer.announcement, answer.response, at, choicesToMask(answer.choices), answer.text, country,
    answer.version, answer.os, answer.arch, answer.distro, answer.os_version,
  ).run();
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
