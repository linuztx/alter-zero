// Made-up installs and answers for `npm run preview`. The same numbers every
// time, so two looks at a page differ only by what was changed on it.
import { daysBefore, utcDay } from '../src/lib.js';

/** A small seeded generator (mulberry32): nothing here needs better. */
function seeded(seed) {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const COUNTRIES = [['US', 448], ['DE', 224], ['PH', 183], ['GB', 146], ['IN', 128], ['CA', 94], ['JP', 79], ['BR', 63], ['FR', 54], ['AU', 41], ['NL', 37], ['SG', 30], ['SE', 28], ['KR', 24], ['ZA', 18], ['MX', 12], ['NZ', 9], ['ZZ', 5]];
const SYSTEMS = [[['linux', 'ubuntu', '24.04'], 480], [['linux', 'arch', ''], 385], [['macos', '', '15.3.1'], 260], [['linux', 'fedora', '42'], 164], [['macos', '', '14.7'], 152], [['linux', 'debian', '12'], 96], [['windows', '', ''], 65], [['linux', 'ubuntu', '22.04'], 46]];
const TERMINALS = {
  linux: [['kitty', 30], ['ghostty', 22], ['tmux', 20], ['gnome-terminal', 12], ['alacritty', 10], ['konsole', 8], ['other', 6]],
  macos: [['iterm2', 34], ['ghostty', 30], ['apple-terminal', 16], ['tmux', 14], ['vscode', 10]],
  windows: [['windows-terminal', 80], ['vscode', 20]],
};
const METHODS = { linux: [['npm', 40], ['script', 34], ['aur', 14], ['source', 6], ['docker', 4]], macos: [['npm', 52], ['script', 42], ['source', 6]], windows: [['npm', 100]] };
const WORDS = [
  ['Voice would save my wrists. Even push to talk is enough.', 1], ['hjkl in the text box and I never leave this app.', 2],
  ['I pair with a teammate every day, so sharing a session comes first for me.', 4], ['All good here. Thank you for the instant rewind.', 1],
  ['A picture of the diff I can send to a reviewer.', 16], ['Please keep it in the terminal. That is the whole point.', 2],
  ['On a train most days, so anything that works offline.', 16], ['Does vim mean visual mode too? I would use that most.', 2],
];
const SLOW = [
  'Opening a large repository takes a few seconds before I can type.\nEverything after that is quick.', 'Mostly my own code, honestly.',
  'Waiting for the tests. Could it run only the ones a change touches?', 'Long file names wrap in the tool rows on my small screen.',
];

const hex = (random) => Array.from({ length: 32 }, () => Math.floor(random() * 16).toString(16)).join('');

/** Fill `db` with a year of installs, and four announcements with answers. */
export function fillWithSamples(db, now) {
  const today = utcDay(now);
  const random = seeded(20270102);
  const pick = (weighted) => {
    let at = random() * weighted.reduce((sum, [, weight]) => sum + weight, 0);
    return weighted.find(([, weight]) => (at -= weight) < 0)?.[0] ?? weighted[0][0];
  };
  const someone = () => {
    const [os, distro, osVersion] = pick(SYSTEMS);
    return { os, distro, osVersion, country: pick(COUNTRIES), arch: os === 'macos' && random() < 0.8 ? 'aarch64' : 'x86_64', version: pick([['0.26.0', 70], ['0.25.0', 20], ['0.24.1', 10]]) };
  };
  const insert = (table, row) => db.raw.prepare(
    `INSERT OR REPLACE INTO ${table} (${Object.keys(row).join(', ')}) VALUES (${Object.keys(row).map(() => '?').join(', ')})`,
  ).run(...Object.values(row));

  db.raw.exec('BEGIN');
  for (let i = 0; i < 2039; i += 1) {
    const { os, distro, osVersion, ...who } = someone();
    const id = hex(random);
    // More people every month, and most of them stay a while.
    const first = Math.floor(365 * random() ** 1.7);
    const stays = Math.ceil(-Math.log(1 - random()) * 90);
    const often = 0.06 + 0.3 * random() ** 2;
    const machine = {
      terminal: pick(TERMINALS[os]), install: pick(METHODS[os]), cpus: pick([[4, 14], [8, 44], [16, 34], [32, 8]]),
      memory_gb: pick([[8, 16], [16, 44], [32, 30], [64, 10]]), runs_in: pick([['', 78], ['ssh', 11], ['container', 7], [os === 'linux' ? 'wsl' : '', 6]]),
    };
    for (let ago = first; ago >= Math.max(0, first - stays); ago -= 1) {
      if (ago !== first && random() > often) continue;
      const silent = ago > 40 || random() < 0.15 ? { terminal: '', install: '', cpus: 0, memory_gb: 0, runs_in: '' } : {};
      insert('pings', { day: daysBefore(today, ago), id, ...who, os, distro, os_version: osVersion, ...machine, ...silent });
    }
  }

  const say = (row) => insert('announcements', { body: '', link: '', options: '[]', ...row });
  const reply = (announcement, ago, choices, text) => {
    const { os, distro, osVersion, ...who } = someone();
    const at = new Date(now.getTime() - (ago + random()) * 86400000).toISOString();
    insert('answers', { announcement, response: hex(random), at, choices, text, ...who, os, distro, os_version: osVersion });
  };
  say({ id: 'samplepoll01', kind: 'poll', title: 'What should we build next?', body: 'One of these comes first in the new year. Pick the one you would use every day.', options: '["Voice input","Vim keys","Shared sessions","A web view"]', other: 1, comment: 1, min_version: '0.24.0', created_at: `${daysBefore(today, 3)}T09:00:00.000Z`, closes_on: daysBefore(today, -4) });
  for (let i = 0; i < 118; i += 1) reply('samplepoll01', Math.floor(random() * 3), pick([[1, 38], [2, 29], [4, 19], [8, 11]]), '');
  for (let i = 0; i < 29; i += 1) { const [text, choice] = WORDS[i % WORDS.length]; reply('samplepoll01', Math.floor(random() * 3), choice, text); }
  say({ id: 'samplenote01', kind: 'note', title: 'Sessions now rewind instantly', body: 'Press Esc twice to go back to any message.', link: 'https://github.com/linuztx/alter-zero/blob/main/CHANGELOG.md', created_at: `${daysBefore(today, 21)}T09:00:00.000Z`, closed_at: `${daysBefore(today, 14)}T09:00:00.000Z` });
  say({ id: 'sampleyesno1', kind: 'yes_no', title: 'Is the new footer easier to read?', options: '["Yes","No"]', comment: 1, created_at: `${daysBefore(today, 11)}T09:00:00.000Z`, closes_on: daysBefore(today, 5) });
  for (let i = 0; i < 164; i += 1) reply('sampleyesno1', 5 + Math.floor(random() * 6), random() < 0.71 ? 1 : 2, i % 40 ? '' : 'The branch is much easier to find now.');
  say({ id: 'samplereply1', kind: 'text', title: 'What slowed you down this week?', created_at: `${daysBefore(today, 18)}T09:00:00.000Z`, closes_on: daysBefore(today, 11) });
  for (let i = 0; i < 58; i += 1) reply('samplereply1', 11 + Math.floor(random() * 7), 0, SLOW[i % SLOW.length]);
  db.raw.exec('COMMIT');
}
