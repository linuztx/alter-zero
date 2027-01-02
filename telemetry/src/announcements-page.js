// The author's pages (docs/distribution/announcements.md): what was said and
// asked with how people answered, and the form that writes a new one beside a
// preview of it in the terminal. Everything printed is escaped, the written
// replies above all: anyone can send one.
import { ANNOUNCEMENT_SCRIPT, DASHBOARD_SCRIPT } from './dashboard-client.js';
import { MAX_DAYS, MAX_OPTIONS, MAX_TITLE_CHARS } from './announcements.js';
import { countryLabel, daysBefore } from './lib.js';
import { count, icon, number, plural, renderShell, safe, shortDay, siteHref } from './shell.js';

const KIND_NAMES = { notice: 'Notice', yes_no: 'Yes or no', choice: 'Poll', choices: 'Poll, pick any', rating: 'Rating', text: 'Written reply' };
const SYSTEM_NAMES = { linux: 'Linux', macos: 'macOS', windows: 'Windows' };
/** A choice's colour, by its place; told apart by lightness as well as hue. */
const TONES = ['accent', 'peach', 'purple', 'good', 'blue', 'red', 'muted', 'text'];
const tone = (i) => `var(--${TONES[i % TONES.length]})`;
/** A rating is one scale, so it is one colour getting stronger. */
const step = (i) => `color-mix(in srgb,var(--accent) ${28 + i * 18}%,var(--surface-2))`;
const toneOf = (kind) => kind === 'rating' ? step : tone;
const DEFAULT_DAYS = 14;

/** Live until its last day is over, whoever pressed what. */
const state = (row, today) => row.status === 'live' && row.ends < today ? 'ended' : row.status;
const badge = (now) => `<span class="status ${now === 'live' ? 'live' : ''}">${{ draft: 'Draft', live: 'Live', ended: 'Ended' }[now] ?? safe(now)}</span>`;

function listPanel({ list, token, today, current }) {
  const items = list.map((row) => {
    const now = state(row, today);
    const facts = [
      KIND_NAMES[row.kind] ?? row.kind,
      now === 'draft' ? 'not published' : now === 'live' ? `until ${shortDay(row.ends)}` : 'over',
      row.kind === 'notice' || now === 'draft' ? '' : plural(row.answers, 'answer'),
    ].filter(Boolean).join(', ');
    return `<li><a href="${siteHref(`/announcements/${row.id}`, token)}"${row.id === current ? ' aria-current="page"' : ''}><b>${safe(row.title)}</b><small>${badge(now)}${safe(facts)}</small></a></li>`;
  }).join('');
  return `<section class="card w4"><div class="card-heading"><h2>All announcements</h2></div>${items ? `<ul class="list">${items}</ul>` : '<p class="muted">None yet.</p>'}</section>`;
}

/** Each choice, its share of the people who picked, and how many that is. */
function votes({ announcement, choices }) {
  const tone = toneOf(announcement.kind);
  return `<div class="votes">${choices.map((choice, i) => `<div class="vote" style="--tone:${tone(i)}"><b>${safe(choice.label)}</b><em>${number(choice.share)}%<small>${number(choice.answers)}</small></em><span class="track"><span style="width:${count(choice.share)}%"></span></span></div>`).join('')}</div>`;
}

/** One bar a group, cut by choice; the one most of them picked is said beside it. */
function splits(groups, choices, label, tone) {
  if (!groups.length) return '<p class="muted">No choices yet.</p>';
  return `<div class="split">${groups.slice(0, 12).map((group) => {
    const top = group.counts.indexOf(Math.max(...group.counts));
    const all = group.counts.map((n, i) => n ? `${choices[i].label}: ${number(n)}` : '').filter(Boolean).join(', ');
    return `<div><span>${safe(label(group.name))}</span><span class="segments" role="img" aria-label="${safe(all)}" title="${safe(all)}">${group.counts.map((n, i) => n ? `<i style="--tone:${tone(i)};flex:${count(n)}"></i>` : '').join('')}</span><small>${number(group.answers)}</small></div>`;
  }).join('')}</div>`;
}

function repliesPanel({ replies, announcement }) {
  const rows = replies.map((reply) => {
    const from = [countryLabel(reply.country).name, [reply.distro || (SYSTEM_NAMES[reply.os] ?? reply.os), reply.os_version].filter(Boolean).join(' '), reply.version, shortDay(reply.day)];
    const picked = announcement.kind === 'text' ? '' : reply.choices.map((choice) => `<span class="status">${safe(choice)}</span>`).join('');
    return `<li><p>${safe(reply.text)}</p><small>${picked}${safe(from.filter(Boolean).join(', '))}</small></li>`;
  }).join('');
  return `<section class="card"><div class="card-heading"><div><h2>Written replies</h2><p>${replies.length ? 'Newest first' : 'None yet'}</p></div></div>${rows ? `<ul class="replies">${rows}</ul>` : ''}</section>`;
}

function resultsPanels(results) {
  const { announcement: asked, choices } = results;
  const panels = [];
  if (asked.body) panels.push(`<section class="card"><p class="details">${safe(asked.body)}</p></section>`);
  if (choices.length) {
    panels.push(`<section class="card">${votes(results)}${results.average === undefined ? '' : `<p class="card-note">${results.average} out of 5 on average.</p>`}</section>`);
    panels.push(`<div class="grid"><section class="card w6"><div class="card-heading"><h2>By system</h2></div>${splits(results.systems, choices, (name) => SYSTEM_NAMES[name] ?? name, toneOf(asked.kind))}</section><section class="card w6"><div class="card-heading"><h2>By country</h2></div>${splits(results.countries, choices, (name) => countryLabel(name).name, toneOf(asked.kind))}</section></div>`);
  }
  if (asked.reply) panels.push(repliesPanel(results));
  return panels.join('');
}

const button = (action, label, kind = '') => `<button class="button ${kind}" name="action" value="${action}">${label}</button>`;

/** The list, and the one that is open with its results. */
export function renderAnnouncements({ token, nonce, today, list, results }) {
  const asked = results?.announcement;
  const now = asked && state(asked, today);
  const path = asked && `/announcements/${asked.id}`;
  const create = `<a class="button primary" href="${siteHref('/announcements/new', token)}">${icon('plus')}New announcement</a>`;
  const meta = asked && [
    KIND_NAMES[asked.kind],
    `${now === 'live' ? 'ends' : 'ended'} ${shortDay(asked.ends)}`,
    asked.os ? `for ${asked.os.map((name) => SYSTEM_NAMES[name]).join(' and ')}` : '',
    asked.min_version ? `version ${asked.min_version} or later` : '',
  ].filter(Boolean).join(', ');
  const tally = !asked || asked.kind === 'notice' ? '' : ` ${plural(results.answers, 'answer')}${results.active_share === null ? '' : `, ${number(results.active_share)}% of the people active this week`}.`;
  const head = asked
    ? `<div class="hero"><div><h1>${safe(asked.title)}</h1><p>${badge(now)}${safe(meta)}.${tally}</p></div><div class="actions">${asked.kind === 'notice' ? '' : `<a class="button" href="${siteHref(`/v1/announcements/${asked.id}.csv`, token)}">Download CSV</a>`}<form method="post" action="${siteHref(path, token)}">${now === 'live' ? button('end', 'End now') : ''}</form>${create}</div></div>`
    : `<div class="hero"><div><h1>Say something, or ask</h1><p>An announcement is a quiet line over everyone’s input box. They open it, and answer, when they like.</p></div><div class="actions">${create}</div></div>`;
  const remove = asked ? `<details class="card"><summary class="muted">Delete this announcement</summary><p>It goes for good, with its ${plural(results.answers, 'answer')}.</p><form method="post" action="${siteHref(path, token)}">${button('delete', 'Delete for good', 'danger')}</form></details>` : '';
  return renderShell({
    title: `${asked ? `${asked.title} · ` : ''}Announcements · Alter Zero`, current: 'announcements', token, nonce,
    tools: asked ? `<a class="tool" href="${siteHref(`/v1/announcements/${asked.id}`, token)}" aria-label="These results as JSON">${icon('code')}<span>JSON</span></a>` : '',
    main: `${head}<div class="grid">${listPanel({ list, token, today, current: asked?.id })}<div class="w8 stack">${asked ? resultsPanels(results) + remove : `<section class="card"><p class="details">Nothing has been published yet. A notice tells people something; a poll, a rating or an open question lets them answer, with their country and system beside each answer.</p></section>`}</div></div>`,
    scripts: [['dashboard-script', DASHBOARD_SCRIPT]],
  });
}

/** The form for a new one, a draft opened again, or one sent back with `error`. */
export function renderAnnouncementForm({ token, nonce, today, id, form = {}, error }) {
  const { kind = 'yes_no', title = '', body = '', options = '', os = [], min_version: minVersion = '' } = form;
  const ends = form.ends || daysBefore(today, -DEFAULT_DAYS);
  const reply = form.kind === undefined || Boolean(form.reply);
  const pill = (type, name, value, label, on) => `<label class="pill"><input type="${type}" name="${name}" value="${value}"${on ? ' checked' : ''}>${label}</label>`;
  const fields = `<form class="card w7 form" id="announcement-form" method="post" action="${siteHref(id ? `/announcements/${id}` : '/announcements', token)}">${error ? `<p class="error" role="alert">${safe(error)}</p>` : ''}
<fieldset><legend>What people are asked for</legend><div class="chips">${Object.entries(KIND_NAMES).map(([value, label]) => pill('radio', 'kind', value, label, value === kind)).join('')}</div></fieldset>
<div><label for="title">Question or headline</label><input id="title" name="title" required maxlength="${MAX_TITLE_CHARS}" value="${safe(title)}" autocomplete="off"></div>
<div><label for="body">Details, if it needs any</label><textarea id="body" name="body" rows="3">${safe(body)}</textarea></div>
<div class="for-choices"><label for="options">Choices, one a line, up to ${MAX_OPTIONS}</label><textarea id="options" name="options" rows="5">${safe(options)}</textarea></div>
<div class="for-reply">${pill('checkbox', 'reply', 'on', 'Let people add a written reply', reply)}</div>
<fieldset><legend>Who sees it. None picked means everyone</legend><div class="chips">${Object.entries(SYSTEM_NAMES).map(([value, label]) => pill('checkbox', 'os', value, label, os.includes(value))).join('')}</div></fieldset>
<div class="pair"><div><label for="ends">Last day it shows (UTC)</label><input id="ends" name="ends" type="date" required min="${safe(today)}" max="${daysBefore(today, -MAX_DAYS)}" value="${safe(ends)}"></div><div><label for="min_version">Oldest app version, if it matters</label><input id="min_version" name="min_version" value="${safe(minVersion)}" placeholder="0.27.0" autocomplete="off"></div></div>
<div class="actions">${button('publish', 'Publish', 'primary')}${button('draft', 'Save draft')}${id ? `<button class="button danger" name="action" value="delete" formnovalidate>Delete draft</button>` : ''}</div>
<p class="card-note">Once published the question can’t be changed, only ended. Each app asks for news once a day.</p></form>`;
  return renderShell({
    title: 'New announcement · Alter Zero', current: 'announcements', token, nonce,
    main: `<div class="hero"><div><h1>${id ? 'Finish the draft' : 'New announcement'}</h1></div></div><div class="grid">${fields}<section class="card w5 preview"><div class="card-heading"><div><h2>In the terminal</h2><p>As it opens over the input box</p></div></div><pre id="announcement-preview" aria-live="off">The preview needs JavaScript. Everything else here works without it.</pre></section></div>`,
    scripts: [['dashboard-script', DASHBOARD_SCRIPT], ['announcement-script', ANNOUNCEMENT_SCRIPT]],
  });
}
