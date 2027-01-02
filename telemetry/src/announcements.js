// Announcements, the pure half (docs/distribution/announcements.md): what an
// author may publish, what an answer must look like against the question it
// answers, how answers add up, and the CSV. Nothing here touches a request, a
// database or a clock it wasn't handed.
import { daysBefore, isDay, isRandomId, validateMachine } from './lib.js';

/** What an announcement asks for, in the order the author picks from. */
export const KINDS = ['notice', 'yes_no', 'choice', 'choices', 'rating', 'text'];
export const SYSTEMS = ['linux', 'macos', 'windows'];
/** The shape of an answer's body this collector takes. */
export const ANSWER_VERSION = 1;
export const MAX_TITLE_CHARS = 120;
export const MAX_BODY_CHARS = 600;
export const MAX_OPTION_CHARS = 80;
export const MIN_OPTIONS = 2;
export const MAX_OPTIONS = 8;
export const MAX_REPLY_CHARS = 2000;
/** A reply of CJK text is three bytes a character, and JSON escapes add more. */
export const MAX_ANSWER_BYTES = 16 * 1024;
export const MAX_DAYS = 90;
/** How many live ones the app is handed at once. */
export const MAX_LIVE = 5;

const VERSION_RE = /^\d{1,5}\.\d{1,5}\.\d{1,5}$/;
// What a terminal acts on or a reader can't see: control characters, and the
// marks that reorder or hide the text around them. `\n` is judged apart.
const UNSEEN = /[\u0000-\u0009\u000b-\u001f\u007f-\u009f\u00ad\u061c\u180e\u200b\u200e\u200f\u2028-\u202e\u2060-\u206f\ufeff\u{e0000}-\u{e0fff}]/u;
const UNSEEN_ALL = new RegExp(UNSEEN.source, 'gu');

const chars = (text) => [...text].length;
const lines = (text) => String(text ?? '').replace(/\r\n?/g, '\n');
const refuse = (error) => ({ ok: false, error });

/** The choices of a kind that decides them itself. */
function fixedOptions(kind) {
  if (kind === 'yes_no') return ['Yes', 'No'];
  if (kind === 'rating') return ['1', '2', '3', '4', '5'];
  return [];
}

/**
 * What the author's form becomes, or the one reason it can't be published.
 * `today` bounds how long it runs.
 */
export function validateAnnouncement(form, today) {
  const { kind } = form;
  if (!KINDS.includes(kind)) return refuse('Pick a kind of announcement');
  const title = lines(form.title).trim();
  const body = lines(form.body).split('\n').map((line) => line.trimEnd()).join('\n').trim();
  if (!title) return refuse('Write the question or the headline');
  if (title.includes('\n')) return refuse('The question goes on one line');
  if (chars(title) > MAX_TITLE_CHARS) return refuse(`Keep the question to ${MAX_TITLE_CHARS} characters`);
  if (chars(body) > MAX_BODY_CHARS) return refuse(`Keep the details to ${MAX_BODY_CHARS} characters`);
  let options = fixedOptions(kind);
  if (kind === 'choice' || kind === 'choices') {
    options = lines(form.options).split('\n').map((line) => line.trim()).filter(Boolean);
    if (options.length < MIN_OPTIONS || options.length > MAX_OPTIONS) {
      return refuse(`Give it ${MIN_OPTIONS} to ${MAX_OPTIONS} choices, one a line`);
    }
    if (options.some((option) => chars(option) > MAX_OPTION_CHARS)) {
      return refuse(`Keep each choice to ${MAX_OPTION_CHARS} characters`);
    }
    if (new Set(options).size !== options.length) return refuse('The same choice is there twice');
  }
  if ([title, body, ...options].some((text) => UNSEEN.test(text))) {
    return refuse('It holds a control or invisible character');
  }
  const os = [form.os ?? []].flat().filter(Boolean);
  if (os.some((name) => !SYSTEMS.includes(name))) return refuse('Pick a system from the list');
  const minVersion = String(form.min_version ?? '').trim();
  if (minVersion && !VERSION_RE.test(minVersion)) return refuse('Write the version as 0.26.0');
  const ends = String(form.ends ?? '');
  if (!isDay(ends)) return refuse('Pick the date it ends');
  if (ends < today) return refuse('Pick an end date that is today or later');
  if (ends > daysBefore(today, -MAX_DAYS)) return refuse(`End it within ${MAX_DAYS} days`);
  return {
    ok: true,
    announcement: {
      kind,
      title,
      body,
      options,
      reply: kind === 'text' || (kind !== 'notice' && Boolean(form.reply)),
      os,
      min_version: minVersion,
      ends,
    },
  };
}

/** A stored row's choices; a row edited by hand into something else has none. */
export function optionsOf(row) {
  try {
    const options = JSON.parse(row.options);
    return Array.isArray(options) ? options.map(String) : [];
  } catch {
    return [];
  }
}

const systemsOf = (row) => String(row.os ?? '').split(',').filter(Boolean);

/** One live announcement as `GET /v1/announcements` hands it to the app. */
export function feedItem(row) {
  const os = systemsOf(row);
  return {
    id: row.id,
    kind: row.kind,
    title: row.title,
    body: row.body,
    options: optionsOf(row),
    reply: Boolean(row.reply),
    ...(os.length ? { os } : {}),
    ...(row.min_version ? { min_version: row.min_version } : {}),
    ends: row.ends,
  };
}

/** Validate the app's answer against the announcement `row` it answers. */
export function validateAnswer(body, row) {
  if (body === null || typeof body !== 'object' || Array.isArray(body)) return refuse('body must be a JSON object');
  if (body.v !== ANSWER_VERSION) return refuse(`v must be ${ANSWER_VERSION}`);
  if (!isRandomId(body.id)) return refuse('id must be 32 lowercase hex characters');
  if (row.kind === 'notice') return refuse('this announcement takes no answer');
  const count = optionsOf(row).length;
  const picks = body.picks ?? [];
  if (!Array.isArray(picks) || picks.some((pick) => !Number.isInteger(pick) || pick < 0 || pick >= count)) {
    return refuse('picks must name choices by their place');
  }
  if (new Set(picks).size !== picks.length) return refuse('a choice is picked twice');
  if (row.kind !== 'choices' && picks.length > 1) return refuse('this announcement takes one choice');
  const raw = body.text ?? '';
  if (typeof raw !== 'string') return refuse('text must be a string');
  const text = lines(raw).replace(UNSEEN_ALL, '').trim();
  if (chars(text) > MAX_REPLY_CHARS) return refuse(`text must be at most ${MAX_REPLY_CHARS} characters`);
  if (text && !row.reply) return refuse('this announcement takes no written reply');
  if (!picks.length && !text) return refuse('the answer is empty');
  const machine = validateMachine(body);
  if (!machine.ok) return machine;
  return { ok: true, answer: { id: body.id, picks: [...picks].sort((a, b) => a - b), text, ...machine.facts } };
}

const percent = (part, whole) => (whole > 0 ? Math.round((part / whole) * 100) : 0);

function picksOf(row, options) {
  try {
    return JSON.parse(row.picks).map((pick) => options[pick]).filter((label) => label !== undefined);
  } catch {
    return [];
  }
}

/** Rows of `{ [by], pick, n }` as one line a group, most answers first. */
function grouped(rows, by, width) {
  const groups = new Map();
  for (const row of rows) {
    const counts = groups.get(row[by]) ?? Array(width).fill(0);
    if (row.pick in counts) counts[row.pick] += Number(row.n);
    groups.set(row[by], counts);
  }
  return [...groups]
    .map(([name, counts]) => ({ name, answers: counts.reduce((sum, n) => sum + n, 0), counts }))
    .sort((a, b) => b.answers - a.answers || (a.name < b.name ? -1 : 1));
}

/**
 * Shape the result queries into what the page and the JSON say. `pickers` is
 * how many people picked anything; picking several makes that fewer than the
 * picks, and each choice's share is of people.
 */
export function shapeResults({ announcement: row, total, active, picks, pickers, systems, countries, replies }) {
  const options = optionsOf(row);
  const counts = Array(options.length).fill(0);
  for (const { pick, n } of picks) if (pick in counts) counts[pick] += Number(n);
  const sum = counts.reduce((a, b) => a + b, 0);
  const picked = Number(pickers ?? sum);
  const answers = Number(total ?? 0);
  return {
    announcement: { ...feedItem(row), status: row.status, published: row.published },
    answers,
    picked,
    active_share: active > 0 ? Math.min(100, percent(answers, active)) : null,
    choices: options.map((label, i) => ({ label, answers: counts[i], share: percent(counts[i], picked) })),
    ...(row.kind === 'rating' && sum > 0
      ? { average: Math.round((counts.reduce((all, n, i) => all + n * (i + 1), 0) / sum) * 10) / 10 }
      : {}),
    systems: grouped(systems, 'os', options.length),
    countries: grouped(countries, 'country', options.length),
    replies: replies.map(({ picks: given, ...reply }) => ({ ...reply, choices: picksOf({ picks: given }, options) })),
  };
}

/** A cell a spreadsheet reads as text: quoted where it must be, never a formula. */
function cell(value) {
  let text = String(value ?? '');
  if (/^[=+\-@\t\r]/.test(text)) text = `'${text}`;
  return /[",\r\n]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text;
}

/** Every answer to `row`, a line each. */
export function csvOf(row, answers) {
  const options = optionsOf(row);
  const head = ['day', 'choice', 'reply', 'country', 'version', 'os', 'distro', 'os_version', 'arch'];
  const body = answers.map((answer) => [
    answer.day, picksOf(answer, options).join('; '), answer.text, answer.country, answer.version,
    answer.os, answer.distro, answer.os_version, answer.arch,
  ]);
  return `${[head, ...body].map((line) => line.map(cell).join(',')).join('\r\n')}\r\n`;
}
