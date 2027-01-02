// The overview: the stats document `/v1/stats` answers, drawn
// (docs/distribution/telemetry.md *The website*). Nothing on it is counted
// here, so the page and the JSON can't disagree.
import { KIND_NAMES, answerBars } from './announcement-views.js';
import { renderDotMap } from './dot-map.js';
import { html, raw } from './html.js';
import { countryLabel } from './lib.js';
import { count, gaugeList, number, panel, plural, renderPage, shortDay } from './page.js';

const WINDOWS = [7, 30, 90, 365];
const people = (n) => plural(n, 'person', 'people');

/** A round number of at least `peak` that four gridlines divide evenly. */
function ceiling(peak) {
  const step = Math.max(1, peak / 4);
  const unit = 10 ** Math.floor(Math.log10(step));
  return Math.ceil(step / unit) * unit * 4;
}

const share = (part, whole) => `${((count(part) / whole) * 100).toFixed(2)}%`;

function numbers(stats) {
  const [today, yesterday] = [stats.today.users, stats.daily.at(-2)?.users];
  const moved = count(today) - count(yesterday);
  const trend = moved === 0 ? html`<span class="dim">same as yesterday</span>`
    : html`<span class="${moved > 0 ? 'good' : 'bad'}">${moved > 0 ? '↑' : '↓'} ${number(Math.abs(moved))}</span> <span class="dim">since yesterday</span>`;
  const one = (n, label, note) => html`<div><dt>${label}</dt><dd>${number(n)}</dd>${note && html`<dd>${note}</dd>`}</div>`;
  return html`<dl class="numbers">${one(today, 'people today', yesterday !== undefined && trend)}${
    one(stats.totals.users_7d, 'last 7 days')}${one(stats.totals.users_30d, 'last 30 days')}${
    one(stats.totals.installs, 'every install seen')}</dl>`;
}

/** The days to name under the chart: all of a few, or five along the way. */
function axisDays(daily) {
  const last = daily.length - 1;
  const at = daily.length <= 5 ? daily.keys() : [0, 1, 2, 3, 4].map((i) => Math.round((last * i) / 4));
  return [...at].map((i) => shortDay(daily[i].day));
}

function activity({ daily, window }) {
  const peak = (field) => Math.max(0, ...daily.map((day) => count(day[field])));
  if (!peak('users') && !peak('new_installs')) {
    return panel({ title: 'Activity', wide: true, body: html`<p class="empty">No pings in these days yet</p>` });
  }
  const tops = { users: ceiling(peak('users')), new: ceiling(peak('new_installs')) };
  const scale = (series) => html`<div class="scale ${series}" aria-hidden="true">${
    [4, 3, 2, 1, 0].map((n) => html`<span>${number((tops[series] * n) / 4)}</span>`)}</div>`;
  const words = (day) => `${shortDay(day.day, window.until)} · ${people(day.users)} · ${number(day.new_installs)} new`;
  const body = html`<div class="chart" data-series="users">${scale('users')}${scale('new')}<div class="plot"><ol class="bars${daily.length > 120 && ' many'}" aria-label="People and new installs on each day">${
    daily.map((day) => html`<li style="--users:${share(day.users, tops.users)};--new:${share(day.new_installs, tops.new)}"><button type="button" aria-label="${words(day)}"></button><i></i></li>`)
  }</ol></div><div class="axis" aria-hidden="true">${axisDays(daily).map((day) => html`<span>${day}</span>`)}</div><output class="readout dim">${words(daily.at(-1))}</output></div>`;
  const pick = (series, label) => html`<button type="button" class="plain" data-series-button="${series}" aria-pressed="${series === 'users' ? 'true' : 'false'}">${label}</button>`;
  return panel({
    title: 'Activity', wide: true, body,
    side: html`<span class="js-only">${pick('users', 'people a day')} · ${pick('new', 'new installs')}</span><span class="no-js">people a day</span>`,
  });
}

function systems({ os, platforms }) {
  const names = new Set(os.map((row) => row.os));
  // `windows` with no version says what the list above it just said.
  const more = platforms.filter(({ platform, version }) => version || !names.has(platform));
  return panel({
    title: 'Systems',
    body: html`${gaugeList('Systems', os.map((row) => ({ name: row.os, n: row.users })))}${
      more.length > 0 && html`<hr class="rule">${gaugeList('Distributions and versions', more.map(({ platform, version, users }) => ({ name: platform, sub: version, n: users })), { limit: 6 })}`}`,
  });
}

function places(countries) {
  const rows = countries.map(({ country, users }) => {
    const { code, name } = countryLabel(country);
    return { name, n: users, title: code, country: code };
  });
  return panel({
    title: 'Countries',
    side: plural(countries.length, 'place'),
    body: html`<div class="world"><div>${renderDotMap(countries)}</div><div>${gaugeList('Countries', rows, { limit: 9, cells: 10, empty: 'Nobody yet' })}</div></div>`,
  });
}

/** What is being said right now, for whoever is signed in to read it. */
function saying(live, today) {
  const [first, ...others] = live;
  const facts = [KIND_NAMES[first.kind], plural(first.answers, 'answer'), first.closes_on && `closes ${shortDay(first.closes_on, today)}`];
  return panel({
    title: 'Live announcement',
    side: others.length > 0 && html`<a href="/announcements">${number(others.length)} more</a>`,
    body: html`<ul class="live"><li><div><a class="name" href="/announcements/${first.id}">${first.title}</a><p class="dim">${facts.filter(Boolean).join(' · ')}</p></div>${
      first.answers > 0 && first.shares.length > 0 && html`<div class="grow">${answerBars(first.shares)}</div>`}</li></ul>`,
  });
}

const INSIDE = { container: 'inside a container', ssh: 'over ssh', wsl: 'inside wsl' };
const size = (gb) => (gb >= 1024 ? `${gb / 1024} TB` : `${gb} GB`);

function machinery({ installs, terminals, methods, cpus, memory_gb: memory, runs_in: inside }) {
  if (!installs) return panel({ title: 'Machines', body: html`<p class="empty">Nothing yet. Versions after 0.26.0 send what they run in, how they were installed and a rough size</p>` });
  const named = (rows) => rows.map(({ name, users }) => ({ name, n: users }));
  return html`${panel({
    title: 'Installed with',
    body: html`${gaugeList('Installed with', named(methods), { cells: 14 })}${inside.length > 0 && html`<hr class="rule">${
      gaugeList('Running in', inside.map(({ name, users }) => ({ name: INSIDE[name] ?? name, n: users })), { cells: 14 })}`}`,
  })}${panel({ title: 'Terminals', body: gaugeList('Terminals', named(terminals), { cells: 14 }) })}${
    panel({
      title: 'Machines', side: plural(installs, 'machine'),
      body: html`${gaugeList('Cores', cpus.map((row) => ({ name: plural(row.cpus, 'core'), n: row.users })), { cells: 14 })}<hr class="rule">${
        gaugeList('Memory', memory.map((row) => ({ name: size(row.memory_gb), n: row.users })), { cells: 14 })}`,
    })}`;
}

function everyDay(daily) {
  return panel({
    title: 'Day by day',
    side: plural(daily.length, 'day'),
    body: html`<details><summary>Show the table</summary><div class="scroll"><table class="grid"><thead><tr><th scope="col">day, in UTC</th><th scope="col" class="n">people</th><th scope="col" class="n">new installs</th></tr></thead><tbody>${
      daily.toReversed().map((day) => html`<tr><th scope="row">${day.day}</th><td class="n">${number(day.users)}</td><td class="n">${number(day.new_installs)}</td></tr>`)}</tbody></table></div></details>`,
  });
}

/** `live` is what the signed-in viewer's announcements are saying now. */
export function renderOverview(stats, { nonce, signedIn, live = [] }) {
  const { days, until } = stats.window;
  const chip = (n) => {
    const at = WINDOWS.indexOf(n);
    return html`<a class="chip" href="/?days=${n}"${at >= 0 && html` data-key="${at + 1}"`}${n === days && raw(' aria-current="page"')}>${n === 365 ? '1y' : `${n}d`}</a>`;
  };
  const windows = [...new Set([...WINDOWS, days])].sort((a, b) => a - b);
  return renderPage({
    title: 'Telemetry', here: 'overview', nonce, signedIn,
    tools: html`<nav class="chips push" aria-label="Window">${windows.map(chip)}</nav>`,
    body: html`<h1><span class="title">Telemetry</span></h1>
${numbers(stats)}
<div class="row">${activity(stats)}${systems(stats)}</div>
${places(stats.countries)}
${live.length > 0 && saying(live, until)}
<div class="halves">${panel({ title: 'Versions', body: gaugeList('Versions', stats.versions.map(({ version, users }) => ({ name: version, n: users })), { cells: 14 }) })}${machinery(stats.machines)}</div>
${everyDay(stats.daily)}`,
    keys: html`<span class="keys-only"><kbd>1-4</kbd> window</span><a href="/v1/stats?days=${days}">json</a>`,
    about: html`A person is one install, known by a random id it made for itself, and a new install is an id not seen before. Days are UTC days. No address is stored, or turned into anything finer than the country. The map is Natural Earth's. Counted ${stats.generated_at.slice(0, 16).replace('T', ' ')} UTC.`,
  });
}
