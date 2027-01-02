// The shell around every page of the website, and the pieces they share
// (docs/distribution/telemetry.md *The website*). Pages are plain documents:
// each works with scripting off, and the script only adds keys, the chart's
// readout and the preview.
import { html, raw } from './html.js';
import { SITE_SCRIPT, THEME_BOOT } from './site-client.js';
import { SITE_STYLE } from './site-style.js';

const WHOLE = new Intl.NumberFormat('en-US');
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
// The `◆` the app's footer marks its model with.
const ICON = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Cpath d='M8 1l7 7-7 7-7-7z' fill='%2389dceb'/%3E%3C/svg%3E";

/** A count as it is kept: whole, and never negative or not a number. */
export function count(value) {
  const n = Math.trunc(Number(value));
  return Number.isSafeInteger(n) && n > 0 ? n : 0;
}

/** A count as it is read. */
export const number = (value) => WHOLE.format(count(value));

/** A count and its noun: `1 answer`, `1,204 answers`. */
export const plural = (n, one, many = `${one}s`) => `${number(n)} ${count(n) === 1 ? one : many}`;

/** `2027-01-02`, or an instant, as `Jan 2`; with its year when it isn't `today`'s. */
export function shortDay(at, today) {
  const match = /^(\d{4})-(\d{2})-(\d{2})(?:$|T)/.exec(String(at));
  const month = match && MONTHS[Number(match[2]) - 1];
  if (!month) return String(at ?? '');
  const day = `${month} ${Number(match[3])}`;
  return today && !today.startsWith(match[1]) ? `${day}, ${match[1]}` : day;
}

/** How long ago an instant was, and past a week the day it was. */
export function ago(at, now) {
  const seconds = (Date.parse(now) - Date.parse(at)) / 1000;
  if (!Number.isFinite(seconds)) return String(at ?? '');
  if (seconds < 60) return 'just now';
  if (seconds < 3600) return `${Math.floor(seconds / 60)}m ago`;
  if (seconds < 86400) return `${Math.floor(seconds / 3600)}h ago`;
  return seconds < 7 * 86400 ? `${Math.floor(seconds / 86400)}d ago` : shortDay(at, now);
}

/** A bordered box with its title set into the border. */
export function panel({ title, side, body, wide, id }) {
  return html`<section class="panel${wide && ' wide'}"${id && html` id="${id}"`}><h2>${title}</h2>${
    side !== undefined && html`<div class="side">${side}</div>`}${body}</section>`;
}

/** The app's own slanted gauge: `on` of `cells` lit, and one is never none. */
export function gauge(part, whole, cells = 12) {
  const share = count(whole) ? Math.min(1, count(part) / count(whole)) : 0;
  return html`<span class="gauge" style="--cells:${cells};--on:${share ? Math.max(1, Math.round(share * cells)) : 0}"></span>`;
}

/**
 * Names and counts, each beside its share of the largest. Past `limit` rows
 * the tail folds away, unless it is a single row: `… 1 more` would take the
 * line it hides.
 */
export function gaugeList(caption, rows, { limit = 8, cells = 12, empty = 'Nothing yet' } = {}) {
  if (!rows.length) return html`<p class="empty">${empty}</p>`;
  const peak = Math.max(...rows.map(({ n }) => count(n)));
  const row = ({ name, sub, n, href, title, country }) => {
    const label = html`${name}${sub && html` <span class="dim">${sub}</span>`}`;
    return html`<tr${country && html` data-country="${country}"`}><th scope="row"${title && html` title="${title}"`}>${
      href ? html`<a href="${href}">${label}</a>` : label}</th><td aria-hidden="true">${gauge(n, peak, cells)}</td><td class="n">${number(n)}</td></tr>`;
  };
  const table = (part, name) => html`<table class="list"><caption class="sr">${name}</caption><tbody>${part.map(row)}</tbody></table>`;
  if (rows.length <= limit + 1) return table(rows, caption);
  return html`${table(rows.slice(0, limit), caption)}<details><summary>… ${number(rows.length - limit)} more</summary>${
    table(rows.slice(limit), `${caption}, the rest`)}</details>`;
}

/** One key and what it does. Every one is a link or a button that works without the key. */
const link = (key, href, label) => html`<a href="${href}" data-key="${key}"><kbd>${key}</kbd> ${label}</a>`;

/**
 * The whole document. `here` is the tab it sits under, `tools` what the
 * header's right side holds, `keys` its own entries among the footer's, and
 * `about` the small print.
 */
export function renderPage({ title, here, nonce, signedIn, tools, body, keys, about }) {
  const tab = (id, href, label) => html`<a class="tab" href="${href}"${here === id && raw(' aria-current="page"')}>${label}</a>`;
  return String(html`<!doctype html>
<html lang="en" data-theme="mocha">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex, nofollow">
<meta name="referrer" content="same-origin">
<title>${title} · Alter Zero</title>
<link rel="icon" href="${raw(ICON)}">
<link rel="preload" href="/fonts/jetbrains-mono-regular.woff2" as="font" type="font/woff2" crossorigin>
<script nonce="${nonce}">${raw(THEME_BOOT)}</script>
<style>${raw(SITE_STYLE)}</style>
</head>
<body>
<a class="skip" href="#main">Skip to the page</a>
<div class="wrap">
<header class="top"><a class="brand" href="/"><span class="accent" aria-hidden="true">◆</span> Alter Zero</a>
<nav aria-label="Pages">${tab('overview', '/', 'Overview')}${tab('announcements', '/announcements', 'Announcements')}</nav>${tools}</header>
<main id="main">
${body}
</main>
<footer>${link('o', '/', 'overview')}${link('a', '/announcements', 'announcements')}${link('n', '/announcements/new', 'new announcement')}${keys}
<button type="button" class="plain js-only" data-key="t" data-theme-button><kbd>t</kbd> theme: <span>mocha</span></button>
${signedIn && html`<form method="post" action="/signout"><button type="submit" class="plain">sign out</button></form>`}</footer>
${about && html`<p class="about">${about}</p>`}
</div>
<script nonce="${nonce}">${raw(SITE_SCRIPT)}</script>
</body>
</html>
`);
}
