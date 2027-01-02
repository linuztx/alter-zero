// What every page of the site shares (docs/distribution/telemetry.md *The
// dashboard*): the document, its background, the bar across the top, icons
// and the small formatters. Values are escaped here and by each page; scripts
// are static text, run by the response's nonce.
import { dashboardHref, escapeHtml } from './lib.js';
import { DASHBOARD_BOOT, DEFAULT_THEME, THEME_NAMES } from './dashboard-client.js';
import { DASHBOARD_STYLE } from './dashboard-style.js';
import { SCENES } from './scenes.js';

const LABELS = {
  system: 'System', aurora: 'Aurora', ridge: 'Ridge', tide: 'Tide', atlas: 'Atlas',
  mocha: 'Catppuccin Mocha', macchiato: 'Catppuccin Macchiato', frappe: 'Catppuccin Frappé', latte: 'Catppuccin Latte', nord: 'Nord', dracula: 'Dracula',
};

export const count = (value) => Number.isFinite(Number(value)) ? Math.max(0, Math.trunc(Number(value))) : 0;
export const number = (value) => count(value).toLocaleString('en-US');
export const safe = (value) => escapeHtml(value ?? '');
export const plural = (n, one, many = `${one}s`) => `${number(n)} ${count(n) === 1 ? one : many}`;

const ICONS = {
  terminal: '<path d="m5 7 5 5-5 5m8 0h6"/>',
  refresh: '<path d="M20 7v5h-5M4 17v-5h5"/><path d="M6 6a8 8 0 0 1 13 3M5 15a8 8 0 0 0 13 3"/>',
  code: '<path d="m8 7-5 5 5 5m8-10 5 5-5 5M14 4l-4 16"/>',
  chevron: '<path d="m9 5 7 7-7 7"/>',
  globe: '<circle cx="12" cy="12" r="9"/><ellipse cx="12" cy="12" rx="4" ry="9"/><path d="M3 12h18"/>',
  palette: '<circle cx="8" cy="9" r=".5"/><circle cx="12" cy="6" r=".5"/><circle cx="17" cy="9" r=".5"/><path d="M12 3a9 9 0 1 0 0 18h1a2 2 0 0 0 0-4h-1a2 2 0 0 1 0-4h6a3 3 0 0 0 3-3c0-4-5-7-9-7Z"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  activity: '<path d="M3 12h4l3-8 4 16 3-8h4"/>',
  megaphone: '<path d="M4 10v4l12 5V5L4 10Zm12-1a3 3 0 0 1 0 6M7 15v4h3v-3"/>',
};
export function icon(name) {
  return `<svg class="icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">${ICONS[name] ?? ICONS.terminal}</svg>`;
}

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
/** `Jan 16` from `2027-01-16`; anything else as it came. */
export function shortDay(raw) {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(String(raw ?? ''));
  return match ? `${MONTHS[Number(match[2]) - 1] ?? match[2]} ${Number(match[3])}` : String(raw ?? '');
}

/** A link inside the site, carrying the `?token=` the reader came with. */
export function siteHref(path, token) {
  return safe(token ? `${path}?token=${encodeURIComponent(token)}` : path);
}

const script = (id, source, nonce) => `<script${nonce ? ` nonce="${safe(nonce)}"` : ''} id="${id}">${source}</script>`;

/**
 * A whole page. `current` is the section the bar marks, `tools` what stands
 * at its right end, `scripts` the page's own `[id, source]` pairs.
 */
export function renderShell({ title, current, token, nonce, tools = '', main, footer = '', scripts = [] }) {
  const links = [['overview', 'Overview', token ? dashboardHref({ token }) : '/'], ['announcements', 'Announcements', null]]
    .map(([id, label, href]) => `<a href="${href === null ? siteHref('/announcements', token) : safe(href)}"${id === current ? ' aria-current="page"' : ''}>${label}</a>`).join('');
  return `<!doctype html>
<html lang="en" data-theme="${DEFAULT_THEME}">
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta name="robots" content="noindex, nofollow"><meta name="referrer" content="no-referrer">
<title>${safe(title)}</title><link rel="icon" href="data:,">${script('theme-init', DASHBOARD_BOOT, nonce)}<style>${DASHBOARD_STYLE}</style></head>
<body><a class="skip-link" href="#main">Skip to the page</a>${SCENES}
<header class="topbar"><a class="brand" href="${token ? safe(dashboardHref({ token })) : '/'}"><span class="brand-mark">${icon('terminal')}</span>Alter Zero</a><nav class="pages" aria-label="Pages">${links}</nav>
<div class="tools">${tools}<label class="theme-control enhanced">${icon('palette')}<span class="sr-only">Theme</span><select id="theme-picker"><option value="system">${LABELS.system}</option>${[['Scenes', THEME_NAMES.slice(1, 5)], ['Editor colours', THEME_NAMES.slice(5)]].map(([group, names]) => `<optgroup label="${group}">${names.map((name) => `<option value="${name}">${LABELS[name]}</option>`).join('')}</optgroup>`).join('')}</select></label></div></header>
<main id="main">${main}${footer ? `<footer class="card">${footer}</footer>` : ''}</main>${scripts.map(([id, source]) => script(id, source, nonce)).join('')}</body></html>`;
}

/** A page that only says something. */
export function renderNotice({ title, text, nonce }) {
  return renderShell({
    title: `${title} · Alter Zero`, current: 'announcements', nonce,
    main: `<section class="card notice"><h1>${safe(title)}</h1><p>${safe(text)}</p></section>`,
  });
}
