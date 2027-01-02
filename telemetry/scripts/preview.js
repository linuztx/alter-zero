// A local design preview, never a collector: no database, requests or writes.
// It serves the site's own pages over sample numbers; the forms go nowhere.
// See docs/distribution/telemetry.md *The dashboard*.
import { createServer } from 'node:http';
import { renderDashboard, shapeStats, daysBefore, utcDay, windowDays } from '../src/lib.js';
import { shapeResults } from '../src/announcements.js';
import { renderAnnouncementForm, renderAnnouncements } from '../src/announcements-page.js';

const people = (field, pairs) => pairs.map(([value, users]) => ({ [field]: value, users }));

export function sampleStats(days, empty) {
  const today = utcDay();
  const daily = [], newInstalls = [];
  for (let back = days - 1; back >= 0 && !empty; back -= 1) {
    const day = daysBefore(today, back);
    const wave = Math.sin(back * 1.71) * 32 + Math.cos(back * .49) * 23;
    const users = Math.max(12, Math.round(214 - Math.min(back, 180) * .8 + wave));
    daily.push({ day, users });
    newInstalls.push({ day, installs: Math.max(1, Math.round(users * (.12 + (back % 5) * .015))) });
  }
  const unless = (rows) => empty ? [] : rows;
  return shapeStats({
    today, days, daily, newInstalls,
    countries: unless(people('country', [['US',448],['DE',224],['PH',183],['GB',146],['IN',128],['CA',94],['JP',79],['BR',63],['FR',54],['AU',41],['NL',37],['SG',30],['SE',28],['KR',24],['ZA',18],['MX',12],['NZ',9],['ZZ',5]])),
    versions: unless(people('version', [['0.26.0',921],['0.25.1',412],['0.25.0',198],['0.24.2',117]])),
    oses: unless(people('os', [['linux',1171],['macos',412],['windows',65]])),
    platforms: unless([['ubuntu','24.04',526],['macos','15.3.1',412],['arch','',385],['fedora','42',164],['debian','12',96],['windows','',65]].map(([platform, os_version, users]) => ({ platform, os_version, users }))),
    methods: unless(people('name', [['script',803],['npm',511],['cargo',208],['aur',126]])),
    terminals: unless(people('name', [['ghostty',402],['tmux',377],['iterm2',246],['kitty',211],['vscode',198],['windows-terminal',65],['other',149]])),
    cores: unless(people('size', [[4,188],[8,702],[16,611],[32,147]])),
    memory: unless(people('size', [[8,214],[16,688],[32,574],[64,172]])),
    places: empty ? {} : { reported: 1648, wsl: 141, container: 206, ssh: 318 },
    totals: empty ? {} : { users_7d: 682, users_30d: 1648, installs: 2039 },
    generatedAt: new Date().toISOString(),
  });
}

const row = (id, fields) => ({
  id: id.repeat(16), body: '', options: '[]', reply: 1, os: '', min_version: '',
  ends: daysBefore(utcDay(), -14), status: 'live', published: daysBefore(utcDay(), 3), answers: 0, ...fields,
});
const SAMPLES = [
  row('a', { kind: 'yes_no', title: 'Should Alter Zero ship a VS Code extension?', body: 'The terminal stays first either way.', options: '["Yes","No"]', answers: 231 }),
  row('b', { kind: 'choice', title: 'What should 0.27 focus on?', options: '["Speed","More providers","Windows polish","Plugins"]', answers: 391, ends: daysBefore(utcDay(), 13) }),
  row('c', { kind: 'rating', title: 'How is auto mode working for you?', options: '["1","2","3","4","5"]', answers: 268, ends: daysBefore(utcDay(), 22) }),
  row('d', { kind: 'text', title: 'What slows you down the most?', answers: 3, status: 'draft', ends: daysBefore(utcDay(), -10) }),
  row('e', { kind: 'notice', title: 'Windows builds are here', body: 'Alter Zero now runs natively on Windows, no WSL needed.\nRun az update to get it.', reply: 0, ends: daysBefore(utcDay(), 31) }),
];
const REPLIES = [
  { picks: '[0]', text: 'Only if it reuses my terminal session. I don’t want a second agent.', country: 'PH', version: '0.26.0', os: 'linux', distro: 'arch', os_version: '', back: 0 },
  { picks: '[1]', text: 'Please keep the focus on the terminal, that is why I switched.', country: 'DE', version: '0.26.0', os: 'linux', distro: 'ubuntu', os_version: '24.04', back: 1 },
  { picks: '[]', text: 'A Zed one would be nicer, honestly.', country: 'US', version: '0.25.1', os: 'macos', distro: '', os_version: '15.3.1', back: 2 },
].map(({ back, ...reply }) => ({ ...reply, arch: 'x86_64', day: daysBefore(utcDay(), back) }));

/** Sample answers to `asked`, spread by weights that only have to look likely. */
function sampleResults(asked) {
  const width = JSON.parse(asked.options).length;
  const weights = { yes_no: [68, 32], choice: [41, 26, 12, 21], rating: [3, 6, 17, 43, 31] }[asked.kind] ?? [];
  const spread = (by, groups) => groups.flatMap(([name, n], g) => weights.map((w, pick) => ({ [by]: name, pick, n: Math.round(n * Math.max(4, w + (pick % 2 ? 1 : -1) * g * 5) / 100) })));
  const systems = spread('os', [['linux', 131], ['macos', 62], ['windows', 21]]);
  const picks = Array.from({ length: width }, (_, pick) => ({ pick, n: systems.filter((s) => s.pick === pick).reduce((sum, s) => sum + s.n, 0) }));
  return shapeResults({
    announcement: asked, total: asked.answers, active: 682, picks, systems,
    countries: spread('country', [['US', 52], ['DE', 31], ['PH', 27], ['GB', 19], ['IN', 18], ['BR', 9]]),
    replies: asked.reply ? REPLIES : [],
  });
}

/** The page at `url`, as the worker would render it over the samples. */
export function samplePage(url) {
  const today = utcDay(), empty = url.searchParams.get('empty') === '1';
  if (url.pathname === '/announcements/new') return renderAnnouncementForm({ today });
  const match = /^\/announcements(?:\/([0-9a-f]{16}))?$/.exec(url.pathname);
  if (match) {
    const asked = empty ? null : SAMPLES.find((sample) => sample.id === match[1]) ?? SAMPLES[0];
    if (asked?.status === 'draft') return renderAnnouncementForm({ today, id: asked.id, form: { ...asked, options: '', os: [] } });
    return renderAnnouncements({ today, list: empty ? [] : SAMPLES, results: asked && sampleResults(asked) });
  }
  return url.pathname === '/' ? renderDashboard(sampleStats(windowDays(url.searchParams.get('days')), empty)) : null;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const port = Number(process.env.TELEMETRY_PREVIEW_PORT || 8788);
  createServer((request, response) => {
    const url = new URL(request.url, 'http://localhost');
    const empty = url.searchParams.get('empty') === '1';
    if (url.pathname === '/v1/stats') {
      response.writeHead(200, { 'content-type': 'application/json', 'cache-control': 'no-store' })
        .end(JSON.stringify(sampleStats(windowDays(url.searchParams.get('days')), empty), null, 2));
      return;
    }
    const html = request.method === 'GET' ? samplePage(url) : null;
    if (html === null) {
      response.writeHead(404, { 'content-type': 'text/plain' }).end('The preview only shows pages');
      return;
    }
    const label = `<p class="card" style="margin:0;padding:10px 16px;font-size:14px;display:flex;justify-content:space-between">Local preview, sample data <a style="text-decoration:underline" href="${url.pathname}?empty=${empty ? '0' : '1'}">${empty ? 'Show the sample data' : 'Show it empty'}</a></p>`;
    response.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' })
      .end(html.replace('<main id="main">', `<main id="main">${label}`).replace('<title>', '<title>Sample preview · '));
  }).listen(port, '127.0.0.1', () => console.log(`Telemetry sample preview: http://127.0.0.1:${port}`));
}
