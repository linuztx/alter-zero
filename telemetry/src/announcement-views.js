// The maintainer's pages: what has been said, what came back, and the door
// (docs/distribution/announcements.md *On the website*). The form to write one
// with is announcement-form.js.
import { REPLIES_PER_PAGE } from './announcement-store.js';
import { allChoices, feedItem } from './announcements.js';
import { html } from './html.js';
import { countryLabel } from './lib.js';
import { ago, count, gauge, gaugeList, number, panel, plural, renderPage, shortDay } from './page.js';

/** What each kind is called in a sentence. */
export const KIND_NAMES = { note: 'note', yes_no: 'yes or no', poll: 'poll', text: 'reply' };

/** The bars of `[{ label, count, percent, href }]`, the leading answer lit. */
export function answerBars(shares) {
  const most = Math.max(...shares.map((row) => count(row.count)));
  const top = most > 0 ? shares.findIndex((row) => count(row.count) === most) : -1;
  return html`<ul class="choices">${shares.map(({ label, count: n, percent, href }, index) => {
    const words = html`<span>${label}</span><span><strong>${number(percent)}%</strong> <span class="dim">${number(n)}</span></span>`;
    const cells = count(n) ? Math.max(1, Math.round(count(percent) / 2)) : 0;
    return html`<li${index === top && html` class="top"`}>${href ? html`<a class="words" href="${href}">${words}</a>` : html`<div class="words">${words}</div>`}<span class="cells" style="--on:${cells}" aria-hidden="true"></span></li>`;
  })}</ul>`;
}

const asksSomething = (row) => row.kind !== 'note' || Boolean(row.comment);
/** Whether an answer can hold words: then there are replies to read. */
const takesWords = (row) => row.kind === 'text' || Boolean(row.other) || Boolean(row.comment);

function audience({ systems, min_version: min, max_version: max }) {
  const who = systems ? systems.split(',').join(' and ') : 'everyone';
  if (min && max) return `${who} on ${min} to ${max}`;
  if (min) return `${who} on ${min} or later`;
  return max ? `${who} on ${max} or earlier` : who;
}

/** The day it stopped, by hand or by its own last day. */
const closedOn = (row, today) => shortDay(row.closed_at || row.closes_on, today);

/** Every announcement: `rows` as the store lists them. */
export function renderList({ rows, today, nonce }) {
  const item = (row) => {
    const facts = [
      KIND_NAMES[row.kind],
      asksSomething(row) && plural(row.answers, 'answer'),
      row.live ? `since ${shortDay(row.created_at, today)}` : `closed ${closedOn(row, today)}`,
      row.live && row.closes_on && `closes ${shortDay(row.closes_on, today)}`,
    ];
    const most = Math.max(0, ...row.shares.map((share) => share.count));
    const lead = most > 0 && row.shares.find((share) => share.count === most);
    return html`<li><div><a class="name" href="/announcements/${row.id}">${row.title}</a><p class="dim">${facts.filter(Boolean).join(' · ')}</p></div>${
      lead && html`<div class="lead"><span>${lead.label}</span>${gauge(lead.percent, 100)}<strong class="n">${number(lead.percent)}%</strong></div>`}</li>`;
  };
  const group = (title, own) => own.length > 0 && panel({ title, side: number(own.length), body: html`<ul class="live">${own.map(item)}</ul>` });
  return renderPage({
    title: 'Announcements', here: 'announcements', nonce, signedIn: true,
    body: html`<div class="heading"><div><h1><span class="title">Announcements</span></h1><p class="dim">What you say shows above the text box of every install with telemetry on</p></div>
<div class="actions"><a class="button main" href="/announcements/new">New announcement</a></div></div>
${group('Live', rows.filter((row) => row.live))}
${group('Over', rows.filter((row) => !row.live))}
${!rows.length && html`<p class="empty">Nothing has been said yet. Write a note, or ask something with a yes or no, a poll or a reply</p>`}`,
  });
}

const FILTERS = ['country', 'os', 'version', 'choice'];

/** An address under this announcement with `filters`, `change` laid over them. */
function address(row, filters, change = {}, { file = '', page = 1, hash = '' } = {}) {
  const wanted = { ...filters, ...change };
  const query = FILTERS.filter((name) => wanted[name] !== undefined).map((name) => `${name}=${encodeURIComponent(wanted[name])}`);
  if (page > 1) query.push(`page=${page}`);
  return `/announcements/${row.id}${file}${query.length ? `?${query.join('&')}` : ''}${hash}`;
}

const where = (country) => countryLabel(country).name;

/** What the page is narrowed to, each a link that lets go of it. */
function narrowedTo(row, filters) {
  const names = { country: where, os: String, version: String, choice: (choice) => allChoices(row)[choice] ?? `answer ${choice + 1}` };
  const own = FILTERS.filter((name) => filters[name] !== undefined);
  return own.length > 0 && html`<div class="tags"><span class="dim">Only</span>${own.map((name) => html`<a class="tag" href="${address(row, filters, { [name]: undefined })}">${
    names[name](filters[name])} ×<span class="sr">, remove</span></a>`)}<a href="${address(row, {})}">Show everyone</a></div>`;
}

/** How many answered, of how many who could have. */
function reach({ total, answers, people, filters }) {
  if (Object.keys(filters).length) return `${number(total)} of ${plural(answers, 'answer')}`;
  const active = `${plural(people, 'person', 'people')} active since it opened`;
  // Answers are taken from anyone, so there can be more of them than installs.
  return total > 0 && people >= total ? `${Math.max(1, Math.round((total / people) * 100))}% of the ${active}` : active;
}

function answersPanel(row, results) {
  const { options, total, filters } = results;
  const note = html`<p class="note">${reach(results)}</p>`;
  if (!options.length) return panel({ title: 'Answers', body: html`<dl class="numbers"><div><dt>${plural(total, 'answer').split(' ')[1]}</dt><dd>${number(total)}</dd></div></dl>${note}` });
  const shares = options.map((option) => ({ ...option, href: address(row, filters, { choice: option.index }) }));
  return panel({ title: 'Answers', side: number(total), body: html`${answerBars(shares)}${note}` });
}

function terminalPanel(row) {
  const said = { options: [], ...feedItem(row) };
  return panel({
    title: 'In the terminal',
    body: html`<div class="term js-only" data-preview="${JSON.stringify(said)}"></div><div class="no-js"><p>${row.title}</p><p class="dim">${row.body}</p></div>`,
  });
}

function systemsPanel(row, { systems, options, filters }) {
  const to = (os) => address(row, filters, { os });
  if (!options.length || !systems.length) {
    return panel({ title: 'By system', body: gaugeList('By system', systems.map(({ os, total }) => ({ name: os, n: total, href: to(os) })), { empty: 'Nobody yet' }) });
  }
  const cell = (percent, all) => html`<td class="n${percent > 0 && percent === Math.max(...all) ? ' best' : percent < 15 && ' low'}">${number(percent)}%</td>`;
  return panel({
    title: 'By system',
    body: html`<div class="scroll"><table class="grid"><thead><tr><th scope="col">system</th>${options.map(({ label }) => html`<th scope="col" class="n" title="${label}"><span>${label}</span></th>`)}<th scope="col" class="n">all</th></tr></thead><tbody>${
      systems.map(({ os, total, percents }) => html`<tr><th scope="row"><a href="${to(os)}">${os}</a></th>${percents.map((percent) => cell(percent, percents))}<td class="n dim">${number(total)}</td></tr>`)
    }</tbody></table></div>`,
  });
}

function repliesPanel(row, { replies, replies_total: total, filters }, now, page) {
  const one = (reply) => {
    const facts = [where(reply.country), `${reply.distro || reply.os}${reply.os_version && ` ${reply.os_version}`}`, reply.version, ago(reply.at, now)];
    return html`<li><p class="said"><span>${reply.text}</span></p><div class="from"><span>${reply.choices.length > 0 && html`<b>${reply.choices.join(', ')}</b> · `}${
      facts.join(' · ')}</span><form method="post" action="/announcements/${row.id}/answers/${reply.response}/delete"><button type="submit" class="plain">remove</button></form></div></li>`;
  };
  const shownTo = (page - 1) * REPLIES_PER_PAGE + replies.length;
  const pages = [
    page > 1 && html`<a href="${address(row, filters, {}, { page: page - 1, hash: '#replies' })}">Newer replies</a>`,
    shownTo < total && html`<a href="${address(row, filters, {}, { page: page + 1, hash: '#replies' })}">Older replies</a>`,
  ].filter(Boolean);
  return panel({
    title: 'Replies', side: number(total), id: 'replies',
    body: html`${replies.length ? html`<ol class="replies">${replies.map(one)}</ol>` : html`<p class="empty">Nobody has written anything yet</p>`}${pages.length > 0 && html`<p class="pages">${pages}</p>`}`,
  });
}

/** One announcement and everything that came back. */
export function renderResults({ results, row, now, page, nonce }) {
  const { filters, live } = results;
  const today = now.slice(0, 10);
  const post = (to, label, { key, main } = {}) => html`<form method="post" action="/announcements/${row.id}/${to}"><button type="submit" class="button${main && ' main'}"${key && html` data-key="${key}"`}>${label}</button></form>`;
  const state = live
    ? ['live since ' + shortDay(row.created_at, today), row.closes_on && `closes ${shortDay(row.closes_on, today)}`]
    : [`closed ${closedOn(row, today)}`, `opened ${shortDay(row.created_at, today)}`];
  const to = (file) => address(row, filters, {}, { file });
  const asks = asksSomething(row);
  const list = (title, rows) => panel({ title, body: gaugeList(title, rows, { empty: 'Nobody yet' }) });
  const replies = takesWords(row) && repliesPanel(row, results, now, page);
  const others = html`${
    list('By country', results.countries.map(({ country, answers }) => ({ name: where(country), n: answers, href: address(row, filters, { country }) })))}${
    list('By version', results.versions.map(({ version, answers }) => ({ name: version, n: answers, href: address(row, filters, { version }) })))}`;
  // With answers to choose from the systems are a table, which wants the width.
  const splits = asks && (results.options.length
    ? html`${systemsPanel(row, results)}<div class="halves">${others}</div>`
    : html`<div class="thirds">${systemsPanel(row, results)}${others}</div>`);
  return renderPage({
    title: row.title, here: 'announcements', nonce, signedIn: true,
    body: html`<div class="heading"><div><h1><span class="title">${row.title}</span></h1><p class="dim"><span class="state${live && ' on'}"></span>${[...state, audience(row)].filter(Boolean).join(' · ')}</p></div>
<div class="actions">${asks && html`<a class="button" href="${to('.csv')}" data-key="e">Export csv</a>`}<a class="button" href="/announcements/${row.id}/edit">Edit</a>${
  live ? post('close', 'Close', { key: 'c', main: true }) : post('reopen', 'Reopen', { main: true })}</div></div>
${narrowedTo(row, filters)}
<div class="halves">${asks && answersPanel(row, results)}${terminalPanel(row)}</div>
${!asks && html`<p class="dim">A note asks nothing, so nothing comes back. ${plural(results.people, 'person', 'people')} active since it opened</p>`}
${row.kind === 'text' ? html`${replies}${splits}` : html`${splits}${replies}`}
<details class="away"><summary>Delete this announcement</summary><p class="dim">It and ${results.answers ? `its ${plural(results.answers, 'answer')}` : 'everything about it'} go for good. Closing keeps them</p>${
  html`<form method="post" action="/announcements/${row.id}/delete"><button type="submit" class="button danger">Delete for good</button></form>`}</details>`,
    keys: html`${asks && html`<span class="keys-only"><kbd>e</kbd> export</span>`}${live && html`<span class="keys-only"><kbd>c</kbd> close</span>`}${asks && html`<a href="${to('.json')}">json</a>`}`,
    about: asks && html`Answers come in without an account, so anyone who wants to can send several. Read them as what people who like to answer think, never as an election.`,
  });
}

/** The door. `next` is where to go once through it. */
export function renderSignIn({ nonce, next, error }) {
  return renderPage({
    title: 'Sign in', nonce,
    body: html`<div class="narrow">${panel({
      title: 'Sign in',
      body: html`<form method="post" action="/signin"><input type="hidden" name="next" value="${next}"><label class="field"><span class="label">Dashboard token</span><input class="input" type="password" name="token" autocomplete="current-password" required autofocus${
        error && html` aria-invalid="true" aria-describedby="token-error"`}></label>${error && html`<span class="wrong" id="token-error" role="alert">${error}</span>`}<div class="actions field"><button type="submit" class="button main">Sign in</button></div></form>`,
    })}</div>`,
  });
}

/** What the announcement pages are until there is a token to sign in with. */
export function renderUnset({ nonce }) {
  return renderPage({
    title: 'Announcements', here: 'announcements', nonce,
    body: html`<div class="narrow">${panel({
      title: 'Set a token first',
      body: html`<p>This page decides what every install shows, so it stays shut until there is a token to open it with. From the telemetry directory:</p><code class="command">npm run secret:token</code><p class="dim">Then sign in here with the same words</p>`,
    })}</div>`,
  });
}

/** A page that says one thing, such as that there is nothing here. */
export function renderMessage({ nonce, title, text, signedIn }) {
  return renderPage({ title, nonce, signedIn, body: html`<div class="narrow">${panel({ title, body: html`<p>${text}</p>` })}</div>` });
}
