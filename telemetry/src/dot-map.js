// The world map (docs/distribution/telemetry.md *The website*): a dot for every
// bit of land, and the countries people are in lit whole. A lit country says
// how many, never where: there is no finer place to show.
import { html } from './html.js';
import { countryLabel } from './lib.js';
import { COUNTRY_RUNS, LONE_COUNTRIES, STEP } from './world-dots.js';

const WHOLE = new Intl.NumberFormat('en-US');
const people = (n) => `${WHOLE.format(n)} ${n === 1 ? 'person' : 'people'}`;

/** How bright: against the country with the most, in three steps one can tell apart. */
function level(users, most) {
  if (users * 3 > most) return 3;
  return users * 8 >= most ? 2 : 1;
}

/** The map for the stats document's `countries`: `[{ country, users }]`. */
export function renderDotMap(countries) {
  const lit = new Map();
  let elsewhere = 0;
  for (const row of Array.isArray(countries) ? countries : []) {
    const users = Number(row?.users);
    if (!Number.isSafeInteger(users) || users <= 0) continue;
    const code = typeof row.country === 'string' ? row.country.trim().toUpperCase() : '';
    if (Object.hasOwn(COUNTRY_RUNS, code) || Object.hasOwn(LONE_COUNTRIES, code)) lit.set(code, (lit.get(code) ?? 0) + users);
    else elsewhere += users;
  }
  const most = Math.max(...lit.values());
  const shape = (code) => COUNTRY_RUNS[code] ?? `M${LONE_COUNTRIES[code].join(' ')}h.5`;
  const land = Object.entries(COUNTRY_RUNS).filter(([code]) => !lit.has(code)).map(([, path]) => path).join('');
  return html`<svg class="map" viewBox="14 18 922 350" role="img" aria-label="World map: ${lit.size} ${lit.size === 1 ? 'country' : 'countries'} with people using Alter Zero">
<g fill="none" stroke-width="4.4" stroke-linecap="round" stroke-dasharray="0 ${STEP}"><path class="land" d="${land}"/>${
  [...lit].map(([code, users]) => html`<path class="lit l${level(users, most)}" data-country="${code}" d="${shape(code)}"><title>${countryLabel(code).name} · ${people(users)}</title></path>`)
}</g></svg>${elsewhere > 0 && html`<p class="dim">${people(elsewhere)} ${elsewhere === 1 ? 'is' : 'are'} somewhere the map doesn't show</p>`}`;
}
