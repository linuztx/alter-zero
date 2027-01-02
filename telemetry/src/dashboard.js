// The overview page. Server-rendered telemetry: enhancements read escaped DOM
// attributes, never interpolate telemetry or authentication values into
// executable JavaScript. See docs/distribution/telemetry.md *The dashboard*.
import { countryLabel, dashboardHref, windowDays } from './lib.js';
import { renderWorldMap } from './world-map.js';
import { DASHBOARD_SCRIPT } from './dashboard-client.js';
import { count, icon, number, plural, renderShell, safe, shortDay } from './shell.js';

const WINDOWS = [7, 30, 90, 365];
const rows = (value) => Array.isArray(value) ? value.filter((row) => row && typeof row === 'object') : [];
const share = (part, total) => total > 0 ? Math.min(100, count(part) / total * 100).toFixed(2) : '0';
const SYSTEMS = { linux: 'Linux', macos: 'macOS', windows: 'Windows' };
const METHODS = { script: 'Install script', npm: 'npm', pnpm: 'pnpm', yarn: 'Yarn', bun: 'Bun', cargo: 'Cargo', aur: 'AUR', docker: 'Docker', source: 'Built from source', other: 'Another way' };
const TERMINALS = { other: 'Another terminal', vscode: 'VS Code', iterm2: 'iTerm2', 'apple-terminal': 'Apple Terminal', 'windows-terminal': 'Windows Terminal', ghostty: 'Ghostty', kitty: 'kitty', wezterm: 'WezTerm', alacritty: 'Alacritty', jetbrains: 'JetBrains', warp: 'Warp', zed: 'Zed', konsole: 'Konsole', vte: 'GNOME and VTE', foot: 'foot', hyper: 'Hyper', tabby: 'Tabby', rio: 'Rio', herdr: 'Herdr', neovim: 'Neovim', vim: 'Vim', emacs: 'Emacs', zellij: 'Zellij', screen: 'GNU Screen', 'linux-console': 'Linux console' };
const named = (names, raw) => Object.hasOwn(names, raw) ? names[raw] : raw;

function instant(raw) {
  const match = /^(\d{4}-\d{2}-\d{2})T(\d{2}:\d{2})/.exec(String(raw ?? ''));
  return match ? `${match[1]} ${match[2]} UTC` : String(raw ?? 'Unknown');
}
const heading = (title, description, extra = '') =>
  `<div class="card-heading"><div><h2>${title}</h2>${description ? `<p>${description}</p>` : ''}</div>${extra}</div>`;

function activityChart(daily, view) {
  const peak = daily.reduce((max, day) => Math.max(max, count(day.users), count(day.new_installs)), 0);
  if (!peak) return '<div class="chart-empty">' + icon('activity') + '<strong>No pings in this window yet.</strong><span>Activity appears after an install checks in.</span></div>';
  const ceiling = Math.max(1, Math.ceil(peak / 4) * 4);
  const bars = daily.map((day, index) => {
    const users = count(day.users), fresh = count(day.new_installs);
    const description = `${day.day ?? ''} · ${number(users)} users · ${number(fresh)} new installs`;
    return `<li class="bar-slot" style="--h:${share(users, ceiling)}%;--n:${share(fresh, ceiling)}%" data-day="${safe(day.day)}" data-users="${users}" data-new="${fresh}"><span class="bar-users"></span><span class="bar-new"></span><button class="chart-hit" type="button" tabindex="${index === daily.length - 1 ? 0 : -1}" aria-label="${safe(description)}" title="${safe(description)}"></button></li>`;
  }).join('');
  const x = (index) => ((index + .5) / daily.length * 1000).toFixed(2);
  const points = (field) => daily.map((day, index) => `${x(index)},${(200 - count(day[field]) / ceiling * 200).toFixed(2)}`).join(' ');
  const line = (field, type) => `<g class="line-${type}"><polygon class="line-area" points="${x(0)},200 ${points(field)} ${x(daily.length - 1)},200"/><polyline points="${points(field)}"/>${daily.length === 1 ? `<circle cx="500" cy="${200 - count(daily[0][field]) / ceiling * 200}" r="4"/>` : ''}</g>`;
  const latest = daily[daily.length - 1];
  return `<div id="activity-chart" data-view="bars" data-metric="users" style="--day-count:${daily.length}">
    <div class="chart-meta"><span class="metric-label">Daily active users</span><output id="chart-readout" aria-live="polite">${safe(shortDay(latest.day))} · ${number(latest.users)} users · ${number(latest.new_installs)} new</output></div>
    <div class="chart-plot"><div class="chart-scale" aria-hidden="true">${[4, 3, 2, 1, 0].map((n) => `<span>${number(ceiling * n / 4)}</span>`).join('')}</div><div class="plot-inner">
      <div class="chart-grid" aria-hidden="true">${'<span></span>'.repeat(5)}</div>
      <svg class="line-chart" viewBox="0 0 1000 200" preserveAspectRatio="none" aria-hidden="true">${line('users', 'users')}${line('new_installs', 'new')}</svg>
      <ol class="bars" aria-label="Daily activity from ${safe(view.since)} to ${safe(view.until)}">${bars}</ol>
    </div></div>
    <div class="chart-axis"><span>${safe(shortDay(daily[0].day))}</span><span>${daily.length > 4 ? safe(shortDay(daily[Math.floor((daily.length - 1) / 2)].day)) : ''}</span><span>${daily.length > 1 ? safe(shortDay(latest.day)) : ''}</span></div>
  </div>`;
}

function countryCell(row) {
  const label = countryLabel(row.country);
  return `<button type="button" class="country-select" data-country="${safe(label.code)}" data-name="${safe(label.name)}" data-users="${count(row.users)}" aria-pressed="false"><span class="flag" aria-hidden="true">${safe(label.flag)}</span><span class="country-name">${safe(label.name)}</span><span class="code">${safe(label.code)}</span></button>`;
}
const plainCell = (value) => `<span class="txt">${safe(String(value ?? '').trim()) || '<span class="muted">(blank)</span>'}</span>`;
const platformCell = (row) => `${plainCell(row.platform)}${row.version ? `<span class="code">${safe(row.version)}</span>` : ''}`;

function tableRows(values, decorate, peak) {
  return values.map((row) => `<tr><th scope="row"><span class="name">${decorate(row)}</span></th><td class="n">${number(row.users)}</td><td class="share"><span class="meter" aria-hidden="true"><span style="width:${share(row.users, peak)}%"></span></span></td></tr>`).join('');
}
function breakdownTable(values, head, decorate, { limit = 6, empty = 'No activity recorded yet.' } = {}) {
  const peak = values.reduce((max, row) => Math.max(max, count(row.users)), 0);
  const top = `<thead><tr><th scope="col">${head}</th><th scope="col" class="n">Users</th><th scope="col" class="share"><span class="sr-only">Relative count</span></th></tr></thead>`;
  const table = (content) => `<table>${top}<tbody>${content}</tbody></table>`;
  return table(values.length ? tableRows(values.slice(0, limit), decorate, peak) : `<tr><td colspan="3" class="empty-cell">${empty}</td></tr>`) + (values.length > limit ? `<details class="more-rows"><summary>${number(values.length - limit)} more ${icon('chevron')}</summary>${table(tableRows(values.slice(limit), decorate, peak))}</details>` : '');
}
const panel = (width, tone, title, description, body) => `<section class="card ${width}" style="--tone:var(--${tone})">${heading(title, description)}${body}</section>`;

/** Sizes in order, a column each: what the machines are, smallest first. */
function sizeColumns(values, field, unit) {
  const peak = values.reduce((max, row) => Math.max(max, count(row.users)), 0);
  if (!peak) return '<p class="empty-cell">Nobody is on a version that says this yet.</p>';
  return `<div class="columns">${values.map((row) => `<div><b>${number(row.users)}</b><i style="height:${share(row.users, peak * 1.35)}%"></i>${number(row[field])}${unit}</div>`).join('')}</div>`;
}

function places(value) {
  const reported = count(value?.reported);
  if (!reported) return '<p class="empty-cell">Nobody is on a version that says this yet.</p>';
  return `<div class="places">${[['wsl', 'WSL'], ['container', 'A container'], ['ssh', 'Over SSH']].map(([key, label]) => `<div><span>${label}</span><b>${number(value[key])}</b><span class="track"><span style="width:${share(value[key], reported)}%"></span></span></div>`).join('')}</div><p class="card-note">Out of ${plural(reported, 'install')} that said. One can be in two of these.</p>`;
}

function headline(today) {
  const users = count(today.users);
  if (!users) return 'Nobody has opened Alter Zero today yet';
  return `${plural(users, 'person', 'people')} opened Alter Zero today`;
}

/** Pure renderer, including graceful fallbacks for a partial stats document. */
export function renderDashboard(stats = {}, options = {}) {
  const token = typeof options.token === 'string' && options.token ? options.token : null;
  const view = stats.window ?? {}, days = windowDays(view.days);
  const daily = rows(stats.daily), countries = rows(stats.countries), totals = stats.totals ?? {}, today = stats.today ?? {};
  const hasActivity = daily.some((day) => count(day.users) > 0 || count(day.new_installs) > 0);
  const delta = daily.length >= 2 ? count(today.users) - count(daily[daily.length - 2].users) : null;
  const fresh = count(daily[daily.length - 1]?.new_installs);
  const trend = [
    delta === null || !hasActivity ? '' : delta === 0 ? 'As many as yesterday' : `${number(Math.abs(delta))} ${delta > 0 ? 'more' : 'fewer'} than yesterday`,
    hasActivity ? `${number(fresh)} of them for the first time` : '',
  ].filter(Boolean).join(', ');
  const windows = [...new Set([...WINDOWS, days])].sort((a, b) => a - b).map((n) => `<a href="${safe(dashboardHref({ days: n, token }))}"${n === days ? ' aria-current="page"' : ''}>${n}d</a>`).join('');
  const json = safe(dashboardHref({ days, token, path: '/v1/stats' }));
  const datedRows = daily.slice().reverse().map((day) => `<tr><th scope="row">${safe(day.day)}</th><td class="n">${number(day.users)}</td><td class="n">${number(day.new_installs)}</td></tr>`).join('');
  const countryCount = countries.filter((row) => count(row.users) > 0 && countryLabel(row.country).name !== 'Unknown' && countryLabel(row.country).flag !== countryLabel('ZZ').flag).length;
  const kpi = (value, label) => `<article class="kpi"><b>${number(value)}</b><span>${label}</span></article>`;
  const main = `<div class="hero"><div><h1>${headline(today)}</h1><p>${trend ? `${trend}.` : 'Counted by the UTC day.'}</p></div><nav class="window-picker" aria-label="Window">${windows}</nav></div>
<div class="grid"><section class="card w8 activity-card" id="activity">${heading('Every day', `${safe(shortDay(view.since))}${view.since ? ' to ' : ''}${safe(shortDay(view.until))}, by UTC day`, `<div class="chart-tools enhanced"${hasActivity ? '' : ' hidden'}><div class="seg" role="group" aria-label="Activity metric"><button type="button" data-series="users" aria-pressed="true">Users</button><button type="button" data-series="new" aria-pressed="false">New</button></div><div class="seg" role="group" aria-label="Chart style"><button type="button" data-chart-view="bars" aria-pressed="true">Bars</button><button type="button" data-chart-view="line" aria-pressed="false">Line</button></div></div>`)}${activityChart(daily, view)}</section>
<div class="kpis w4">${kpi(totals.users_7d, 'people in the last 7 days')}${kpi(totals.users_30d, 'people in the last 30 days')}${kpi(totals.installs, 'installs seen in all')}</div></div>
<section class="card" id="geography">${heading('Around the world', `${plural(countryCount, 'country', 'countries')} in this window`)}<div class="geography"><div><div class="map-toolbar"><span>Each marker is a whole country</span><div class="seg enhanced" role="group" aria-label="Map zoom"><button id="map-zoom-out" type="button" aria-label="Zoom out">−</button><button id="map-zoom-reset" type="button" aria-label="Reset map zoom">1×</button><button id="map-zoom-in" type="button" aria-label="Zoom in">+</button></div></div>${renderWorldMap(countries)}<div class="country-inspector"><output id="country-readout" aria-live="polite">${countryCount ? 'Select a country to see its activity.' : 'No mapped country activity in this window.'}</output><button class="text-button enhanced" id="clear-country" type="button" hidden>Clear</button></div></div><div>${breakdownTable(countries, 'Country', countryCell, { limit: 9 })}</div></div></section>
<div class="grid" id="environment">${panel('w4', 'accent', 'Systems', 'What it runs on', breakdownTable(rows(stats.os), 'System', (row) => plainCell(named(SYSTEMS, row.os))))}${panel('w4', 'purple', 'Platforms', 'Distributions and system versions', breakdownTable(rows(stats.platforms), 'Platform', platformCell))}${panel('w4', 'peach', 'Versions', 'Releases still in use', breakdownTable(rows(stats.versions), 'Version', (row) => plainCell(row.version)))}
${panel('w6', 'blue', 'Installed with', '', breakdownTable(rows(stats.install_methods), 'Method', (row) => plainCell(named(METHODS, row.method)), { empty: 'Nobody is on a version that says this yet.' }))}${panel('w6', 'good', 'Terminals', '', breakdownTable(rows(stats.terminals), 'Terminal', (row) => plainCell(named(TERMINALS, row.terminal)), { empty: 'Nobody is on a version that says this yet.' }))}
${panel('w4', 'accent', 'Runs in', '', places(stats.places))}${panel('w4', 'purple', 'Processor cores', 'Rounded down to a power of two', sizeColumns(rows(stats.cores), 'cores', ''))}${panel('w4', 'peach', 'Memory', 'Rounded to a power of two', sizeColumns(rows(stats.memory_gb), 'memory_gb', ' GB'))}</div>
<details class="card daily-data" id="daily-data"><summary><h2>Daily data</h2><span>${plural(daily.length, 'day')} ${icon('chevron')}</span></summary><div class="daily-scroll"><table><thead><tr><th scope="col">Day (UTC)</th><th scope="col" class="n">Users</th><th scope="col" class="n">New installs</th></tr></thead><tbody>${datedRows || '<tr><td colspan="3" class="empty-cell">No daily data yet.</td></tr>'}</tbody></table></div></details>`;
  return renderShell({
    title: 'Alter Zero telemetry', current: 'overview', token, nonce: options.nonce,
    tools: `<a class="tool" href="${json}" aria-label="These numbers as JSON">${icon('code')}<span>JSON</span></a><button class="tool enhanced" id="refresh-dashboard" type="button" aria-label="Refresh">${icon('refresh')}</button>`,
    main,
    footer: `<p>A person here is an anonymous install id. New means first seen within the history kept. An install can appear in more than one country, system or version. No address is stored, logged, or turned into anything finer than a country.</p><span>Counted ${safe(instant(stats.generated_at))}</span>`,
    scripts: [['dashboard-script', DASHBOARD_SCRIPT]],
  });
}
