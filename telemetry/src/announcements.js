// Announcements and the answers to them: the pure half
// (docs/distribution/announcements.md). What the form on the website may say,
// what the app is served, what an answer must look like, and how answers
// become numbers. Nothing here touches a request, a database or a clock it
// wasn't handed: `announcement-store.js` has the queries, and
// `announcement-api.js` and `site.js` the routes.
import { readPlatform } from './lib.js';

/** What an announcement can be. A client skips a kind it doesn't know. */
export const KINDS = ['note', 'yes_no', 'poll', 'text'];
/** The systems one can be aimed at, as `std::env::consts::OS` names them. */
export const SYSTEMS = ['linux', 'macos', 'windows'];

// The caps the app enforces too (`src/announcements.rs`): what doesn't fit a
// terminal page isn't written in the first place.
export const TITLE_MAX = 120;
export const BODY_MAX = 1000;
export const LINK_MAX = 300;
export const OPTION_MAX = 80;
export const OPTIONS_MIN = 2;
export const OPTIONS_MAX = 8;
/** The longest reply, in characters, and the body that carries one. */
export const ANSWER_TEXT_MAX = 2000;
export const MAX_ANSWER_BYTES = 16 * 1024;
/** The shape of the two bodies the app and the collector exchange. */
export const WIRE_VERSION = 1;
/** The most announcements one feed carries, newest first. */
export const FEED_MAX = 10;

/** What a poll's extra row is called on the website. */
export const OTHER_LABEL = 'Something else';

const ID_ALPHABET = '0123456789abcdefghjkmnpqrstvwxyz';
export const ID_RE = /^[a-z0-9]{12}$/;
export const RESPONSE_RE = /^[0-9a-f]{32}$/;
const DAY_RE = /^\d{4}-\d{2}-\d{2}$/;
const SEMVER_RE = /^(\d{1,9})\.(\d{1,9})\.(\d{1,9})(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$/;

const characters = (text) => [...text].length;

/**
 * Typed text, made safe to draw on a terminal: no control characters, no
 * bidirectional overrides (they can make a link read as another), no runs of
 * blank lines. `lines: false` folds it onto one line, as a title is.
 */
export function cleanText(raw, { lines = true } = {}) {
  if (typeof raw !== 'string') return '';
  const text = raw
    .replace(/\r\n?|[\u0085\u2028\u2029]/g, '\n')
    .replace(/\t/g, ' ')
    // eslint-disable-next-line no-control-regex
    .replace(/[\u0000-\u0009\u000b-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069\ufeff]/g, '');
  if (!lines) return text.replace(/\s*\n\s*/g, ' ').trim();
  return text
    .split('\n')
    .map((line) => line.trimEnd())
    .join('\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim();
}

/** A fresh announcement id from 12 random bytes: short enough for an address. */
export function newAnnouncementId(bytes) {
  return [...bytes].slice(0, 12).map((byte) => ID_ALPHABET[byte % ID_ALPHABET.length]).join('');
}

function parseVersion(text) {
  const match = SEMVER_RE.exec(text);
  return match && { core: match.slice(1, 4).map(Number), pre: match[4]?.split('.') ?? null };
}

/** Semver's order, as `update::Version` has it; `null` when either isn't one. */
export function compareVersions(a, b) {
  const left = parseVersion(a), right = parseVersion(b);
  if (!left || !right) return null;
  for (let i = 0; i < 3; i += 1) {
    if (left.core[i] !== right.core[i]) return Math.sign(left.core[i] - right.core[i]);
  }
  if (!left.pre || !right.pre) return left.pre ? -1 : right.pre ? 1 : 0;
  for (let i = 0; i < Math.max(left.pre.length, right.pre.length); i += 1) {
    const x = left.pre[i], y = right.pre[i];
    if (x === undefined || y === undefined) return x === undefined ? -1 : 1;
    if (x === y) continue;
    const numbers = [x, y].map((part) => /^\d+$/.test(part));
    if (numbers[0] && numbers[1]) return Math.sign(Number(x) - Number(y));
    if (numbers[0] !== numbers[1]) return numbers[0] ? -1 : 1;
    return x < y ? -1 : 1;
  }
  return 0;
}

/** Whether a version is one an announcement is for, by its own bounds. */
export function versionInRange(version, min, max) {
  if (min && !(compareVersions(version, min) >= 0 && parseVersion(version))) return false;
  if (max && !(compareVersions(version, max) <= 0 && parseVersion(version))) return false;
  return true;
}

function readLink(raw) {
  if (/\s/.test(raw) || characters(raw) > LINK_MAX) return null;
  try {
    const url = new URL(raw);
    // The address as it will be opened, so a look-alike host shows its
    // punycode; a name and password before the host only ever hide the host.
    return url.protocol === 'https:' && !url.username && !url.password ? url.href : null;
  } catch {
    return null;
  }
}

function readDay(raw) {
  if (!DAY_RE.test(raw)) return null;
  const date = new Date(`${raw}T00:00:00Z`);
  return !Number.isNaN(date.getTime()) && date.toISOString().slice(0, 10) === raw ? raw : null;
}

/**
 * Read the form on `/announcements/new`. `values` is what was typed, for
 * putting back into it; `errors` says what is wrong, by field; `draft` is the
 * announcement when nothing is. A field the kind can't use is dropped rather
 * than refused: switching a poll to a note shouldn't ask for its rows back.
 */
export function readDraft(params, today) {
  const one = (name) => params.get(name) ?? '';
  const values = {
    kind: one('kind'), title: one('title'), body: one('body'), link: one('link'), options: one('options'),
    multiple: params.has('multiple'), other: params.has('other'), comment: params.has('comment'),
    systems: params.getAll('systems'), min_version: one('min_version'), max_version: one('max_version'),
    closes_on: one('closes_on'),
  };
  const errors = {};
  const { kind } = values;
  if (!KINDS.includes(kind)) errors.kind = 'Pick one of the four kinds';

  const title = cleanText(values.title, { lines: false });
  if (!title) errors.title = 'Write a title';
  else if (characters(title) > TITLE_MAX) errors.title = `Keep the title to ${TITLE_MAX} characters; this is ${characters(title)}`;

  const body = cleanText(values.body);
  if (characters(body) > BODY_MAX) errors.body = `Keep the text to ${BODY_MAX} characters; this is ${characters(body)}`;

  const typedLink = values.link.trim();
  const link = typedLink ? readLink(typedLink) : '';
  if (link === null) errors.link = `Use one https:// link of up to ${LINK_MAX} characters`;

  let options = [];
  if (kind === 'yes_no') options = ['Yes', 'No'];
  if (kind === 'poll') {
    options = values.options.split(/\r\n?|\n/).map((line) => cleanText(line, { lines: false })).filter(Boolean);
    const long = options.find((option) => characters(option) > OPTION_MAX);
    if (options.length < OPTIONS_MIN) errors.options = `Write at least ${OPTIONS_MIN} answers, one on each line`;
    else if (options.length > OPTIONS_MAX) errors.options = `Keep it to ${OPTIONS_MAX} answers; there are ${options.length}`;
    else if (long) errors.options = `Keep each answer to ${OPTION_MAX} characters`;
    else if (new Set(options.map((option) => option.toLowerCase())).size < options.length) errors.options = 'Two of the answers are the same';
  }

  const picked = [...new Set(values.systems)].sort();
  if (picked.some((system) => !SYSTEMS.includes(system))) errors.systems = `Pick from ${SYSTEMS.join(', ')}`;
  // All three is everyone, including a system that isn't on this list yet.
  const systems = picked.length === SYSTEMS.length ? [] : picked;

  const [min, max] = [values.min_version, values.max_version].map((typed) => typed.trim().replace(/^v/, ''));
  for (const [field, version] of [['min_version', min], ['max_version', max]]) {
    if (version && !parseVersion(version)) errors[field] = 'Write a version like 0.13.0';
  }
  if (min && max && compareVersions(max, min) === -1) errors.max_version = 'This is older than the first version';

  const typedDay = values.closes_on.trim();
  const closesOn = typedDay ? readDay(typedDay) : '';
  if (closesOn === null) errors.closes_on = 'Write a day like 2027-01-31';
  else if (closesOn && closesOn < today) errors.closes_on = 'That day is over';

  const draft = Object.keys(errors).length ? null : {
    kind, title, body, link, options,
    multiple: kind === 'poll' && values.multiple,
    other: kind === 'poll' && values.other,
    // A reply is already words, so there is nothing to add to it.
    comment: kind !== 'text' && values.comment,
    systems, min_version: min, max_version: max, closes_on: closesOn,
  };
  return { values, errors, draft };
}

/** The answers a row's `options` column holds. */
export function optionsOf(row) {
  try {
    const options = JSON.parse(row.options || '[]');
    return Array.isArray(options) ? options.map(String) : [];
  } catch {
    return [];
  }
}

/** One announcement as `GET /v1/announcements` serves it: nothing empty. */
export function feedItem(row) {
  const options = optionsOf(row);
  return {
    id: row.id,
    kind: row.kind,
    title: row.title,
    ...(row.body ? { body: row.body } : {}),
    ...(row.link ? { link: row.link } : {}),
    ...(options.length ? { options } : {}),
    ...(row.multiple ? { multiple: true } : {}),
    ...(row.other ? { other: true } : {}),
    ...(row.comment ? { comment: true } : {}),
    ...(row.systems ? { systems: row.systems.split(',') } : {}),
    ...(row.min_version ? { min_version: row.min_version } : {}),
    ...(row.max_version ? { max_version: row.max_version } : {}),
    ...(row.closes_on ? { closes_on: row.closes_on } : {}),
  };
}

/** Whether the app should still show it: not closed, and its last day not over. */
export function isLive(row, today) {
  return !row.closed_at && (!row.closes_on || row.closes_on >= today);
}

const refuse = (error) => ({ ok: false, error });

/**
 * Validate the body of `POST /v1/answers` on its own; [`answerFits`] then
 * holds it against the announcement it names.
 */
export function validateAnswer(body) {
  if (body === null || typeof body !== 'object' || Array.isArray(body)) return refuse('body must be a JSON object');
  if (body.v !== WIRE_VERSION) return refuse(`v must be ${WIRE_VERSION}`);
  const { announcement, response, choices = [], text = '' } = body;
  if (typeof announcement !== 'string' || !ID_RE.test(announcement)) return refuse('announcement must be an id from the feed');
  if (typeof response !== 'string' || !RESPONSE_RE.test(response)) return refuse('response must be 32 lowercase hex characters');
  const sound = Array.isArray(choices) && choices.length <= OPTIONS_MAX + 1
    && choices.every((choice) => Number.isInteger(choice) && choice >= 0 && choice <= OPTIONS_MAX)
    && new Set(choices).size === choices.length;
  if (!sound) return refuse('choices must be different whole numbers, counted from 0');
  if (typeof text !== 'string') return refuse('text must be a string');
  const words = cleanText(text);
  if (characters(words) > ANSWER_TEXT_MAX) return refuse(`text must be at most ${ANSWER_TEXT_MAX} characters`);
  const platform = readPlatform(body);
  if (platform.error) return refuse(platform.error);
  return {
    ok: true,
    answer: { announcement, response, choices: [...choices].sort((a, b) => a - b), text: words, ...platform.fields },
  };
}

/** Why an answer doesn't answer `row`, or `null` when it does. */
export function answerFits(row, { choices, text }) {
  const options = optionsOf(row).length;
  if (row.kind === 'note' || row.kind === 'text') {
    if (choices.length) return 'this announcement has nothing to choose';
    return text ? null : 'the answer is empty';
  }
  if (!choices.length) return 'nothing was chosen';
  if (choices.length > 1 && !row.multiple) return 'only one answer can be chosen';
  const last = row.other ? options : options - 1;
  if (choices.some((choice) => choice > last)) return 'that answer is not one of them';
  if (row.other && choices.includes(options) && !text) return 'something else needs its own words';
  return null;
}

/** Choices as the one number the table holds: a bit for each answer. */
export function choicesToMask(choices) {
  return choices.reduce((mask, choice) => mask | (1 << choice), 0);
}

/** And back. */
export function maskToChoices(mask) {
  return Array.from({ length: OPTIONS_MAX + 1 }, (_, bit) => bit).filter((bit) => Number(mask) & (1 << bit));
}

/** Every answer one can choose, `Something else` last where it is offered. */
export function allChoices(row) {
  return [...optionsOf(row), ...(row.other ? [OTHER_LABEL] : [])];
}

/** The words for what was chosen. */
export function choiceLabels(row, mask) {
  const labels = allChoices(row);
  return maskToChoices(mask).filter((choice) => choice < labels.length).map((choice) => labels[choice]);
}

/**
 * Whole percents that add up to 100: the largest remainders round up. On a tie
 * the smaller counts go first, which keeps two equal counts on equal percents
 * (4, 1 and 1 read 66, 17 and 17). Remainders are counted in whole numbers,
 * since 2/3 and 1/6 don't tie as floating point.
 */
export function percents(counts) {
  const total = counts.reduce((sum, count) => sum + count, 0);
  if (!total) return counts.map(() => 0);
  const whole = counts.map((count) => Math.floor((count * 100) / total));
  const order = counts
    .map((count, index) => ({ index, count, left: (count * 100) % total }))
    .sort((a, b) => b.left - a.left || a.count - b.count || a.index - b.index);
  const missing = 100 - whole.reduce((sum, value) => sum + value, 0);
  for (let i = 0; i < missing; i += 1) whole[order[i].index] += 1;
  return whole;
}

const sum = (tallies) => tallies.reduce((total, tally) => total + Number(tally.n), 0);

/**
 * How `tallies` (`{ choices, n }`, a row for each combination sent) split over
 * the answers of `row`: `[{ label, count, percent }]`. Where one person could
 * pick several the percents are of people, and may add up to more than 100.
 */
export function tallyShares(row, tallies) {
  const labels = allChoices(row);
  const total = sum(tallies);
  const counts = labels.map((_, index) => sum(tallies.filter((tally) => Number(tally.choices) & (1 << index))));
  const shown = row.multiple ? counts.map((count) => (total ? Math.round((count / total) * 100) : 0)) : percents(counts);
  return labels.map((label, index) => ({ label, count: counts[index], percent: shown[index] }));
}

/**
 * One announcement's answers as its page shows them. `tallies` is the one
 * grouped query behind most of it: `{ choices, os, n }` for every combination
 * that was sent.
 */
export function shapeResults({
  row, filters, tallies, countries, versions, replies, repliesTotal, answersTotal, people, today,
}) {
  const systems = [...new Set(tallies.map((tally) => tally.os))].map((os) => {
    const own = tallies.filter((tally) => tally.os === os);
    return { os, total: sum(own), percents: tallyShares(row, own).map(({ percent }) => percent) };
  }).sort((a, b) => b.total - a.total || a.os.localeCompare(b.os));

  return {
    announcement: feedItem(row),
    created_at: row.created_at,
    closed_at: row.closed_at || null,
    live: isLive(row, today),
    filters,
    total: sum(tallies),
    answers: Number(answersTotal),
    people: Number(people),
    options: tallyShares(row, tallies).map((share, index) => ({ index, ...share })),
    systems,
    countries: countries.map(({ country, n }) => ({ country, answers: Number(n) })),
    versions: versions.map(({ version, n }) => ({ version, answers: Number(n) })),
    replies: replies.map((reply) => ({ ...reply, choices: choiceLabels(row, reply.choices) })),
    replies_total: Number(repliesTotal),
  };
}

const CSV_COLUMNS = ['at', 'answer', 'text', 'country', 'os', 'distro', 'os_version', 'arch', 'version'];

function csvCell(value) {
  let text = String(value ?? '');
  // A spreadsheet runs a cell that opens on one of these as a formula, and
  // this one holds whatever someone typed.
  if (/^[=+\-@\t\r]/.test(text)) text = `'${text}`;
  return /[",\r\n]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text;
}

/** Every answer as a spreadsheet opens it. */
export function answersCsv(row, answers) {
  const lines = answers.map((answer) => CSV_COLUMNS
    .map((column) => csvCell(column === 'answer' ? choiceLabels(row, answer.choices).join('; ') : answer[column]))
    .join(','));
  return [CSV_COLUMNS.join(','), ...lines].map((line) => `${line}\r\n`).join('');
}
