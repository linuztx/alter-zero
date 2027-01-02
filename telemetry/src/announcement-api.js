// The two routes the app itself calls for announcements
// (docs/distribution/announcements.md *Routes*): what is being said, and one
// answer to it. Both speak JSON whatever happens, and neither is told who is
// asking: the feed is the same for everyone, and an answer names no install.
import { FEED_MAX, MAX_ANSWER_BYTES, WIRE_VERSION, answerFits, feedItem, isLive, validateAnswer } from './announcements.js';
import { findAnnouncement, liveAnnouncements, saveAnswer } from './announcement-store.js';
import { edgeCountry, json, noContent, readJson, refuse, refuseLimited } from './http.js';
import { utcDay } from './lib.js';
import { limitRequest } from './rate-limit.js';

/** `GET /v1/announcements`. */
export async function handleFeed(request, env) {
  if (request.method !== 'GET' && request.method !== 'HEAD') {
    return refuse(405, 'method not allowed', { allow: 'GET, HEAD' });
  }
  const verdict = await limitRequest('feed', request, env);
  if (verdict !== 'allowed') return refuseLimited(verdict, 'requests');
  const rows = await liveAnnouncements(env.DB, utcDay(), FEED_MAX);
  return json(200, { v: WIRE_VERSION, announcements: rows.map(feedItem) });
}

/** `POST /v1/answers`. */
export async function handleAnswer(request, env) {
  if (request.method !== 'POST') return refuse(405, 'method not allowed', { allow: 'POST' });
  const verdict = await limitRequest('answer', request, env);
  if (verdict !== 'allowed') return refuseLimited(verdict, 'answers');
  const read = await readJson(request, MAX_ANSWER_BYTES);
  if (read.refusal) return read.refusal;
  const { ok, error, answer } = validateAnswer(read.body);
  if (!ok) return refuse(400, error);
  const row = await findAnnouncement(env.DB, answer.announcement);
  if (!row) return refuse(404, 'there is no such announcement');
  if (!isLive(row, utcDay())) return refuse(410, 'this announcement is closed');
  const misfit = answerFits(row, answer);
  if (misfit) return refuse(400, misfit);
  await saveAnswer(env.DB, answer, { country: edgeCountry(request), at: new Date().toISOString() });
  return noContent();
}
