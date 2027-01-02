// The website's two scripts (docs/distribution/telemetry.md *The website*).
// They are this project's own text and nothing else: a value reaches them as
// an escaped attribute and leaves as `textContent`, never as markup, and
// neither of them talks to a server.
import { THEMES } from './site-style.js';

const STORED = 'alter-zero-telemetry-theme';

/** Runs before the first paint, so no page flashes another theme's colours. */
export const THEME_BOOT = `(() => {
  const root = document.documentElement;
  root.classList.add('js');
  try {
    const saved = localStorage.getItem('${STORED}');
    if (${JSON.stringify(THEMES.map(([id]) => id))}.includes(saved)) root.dataset.theme = saved;
  } catch {}
})();`;

export const SITE_SCRIPT = `(() => {
  const root = document.documentElement;
  const one = (selector) => document.querySelector(selector);
  const every = (selector) => [...document.querySelectorAll(selector)];

  // The theme: t walks them.
  const themes = ${JSON.stringify(THEMES)};
  const at = () => themes.findIndex(([id]) => id === root.dataset.theme);
  const named = one('[data-theme-button] span');
  named.textContent = themes[at()][1];
  one('[data-theme-button]').addEventListener('click', () => {
    const [id, name] = themes[(at() + 1) % themes.length];
    root.dataset.theme = id;
    named.textContent = name;
    try { localStorage.setItem('${STORED}', id); } catch {}
  });

  // A key presses whatever on the page says it.
  addEventListener('keydown', (event) => {
    if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey || event.repeat) return;
    if (event.target.closest('input, textarea, select')) return;
    const target = every('[data-key]').find((node) => node.dataset.key === event.key);
    if (!target) return;
    event.preventDefault();
    target.click();
  });

  // The chart: one tab stop, arrows along it, and a day's numbers in words.
  const chart = one('.chart');
  const days = every('.bars button');
  if (chart && days.length) {
    const last = days.length - 1;
    let chosen = last;
    const show = (day, marked) => {
      days.forEach((button, i) => {
        button.tabIndex = i === chosen ? 0 : -1;
        button.closest('li').classList.toggle('here', marked && i === day);
      });
      one('.readout').textContent = days[day].getAttribute('aria-label');
    };
    const choose = (day) => { chosen = day; show(day, true); };
    days.forEach((button, i) => {
      button.addEventListener('mouseenter', () => show(i, true));
      button.addEventListener('click', () => choose(i));
      button.addEventListener('focus', () => choose(i));
      button.addEventListener('keydown', (event) => {
        const to = { ArrowLeft: i - 1, ArrowRight: i + 1, Home: 0, End: last }[event.key];
        if (to === undefined) return;
        event.preventDefault();
        days[Math.min(Math.max(to, 0), last)].focus();
      });
    });
    one('.bars').addEventListener('mouseleave', () => show(chosen, chosen !== last));
    show(last, false);
  }
  const series = every('[data-series-button]');
  for (const button of series) {
    button.addEventListener('click', () => {
      chart.dataset.series = button.dataset.seriesButton;
      for (const other of series) other.setAttribute('aria-pressed', String(other === button));
    });
  }

  // A country in the list and the same one on the map light up together.
  const places = every('[data-country]');
  for (const place of places) {
    const light = (on) => () => {
      for (const other of places) {
        if (other.dataset.country === place.dataset.country) other.classList.toggle('here', on);
      }
    };
    place.addEventListener('mouseenter', light(true));
    place.addEventListener('mouseleave', light(false));
  }

  // The terminal: an announcement as the app draws it. Its words are the
  // app's own (src/ui/theme.rs, ANNOUNCE_*), so change both together.
  const node = (tag, name, ...children) => {
    const made = document.createElement(tag);
    if (name) made.className = name;
    made.append(...children);
    return made;
  };
  const dim = (text) => node('span', 'dim', text);
  const long = (text) => [...text].length;
  const day = (date) => {
    const [, month, number] = date.split('-').map(Number);
    return 'JanFebMarAprMayJunJulAugSepOctNovDec'.slice(month * 3 - 3, month * 3) + ' ' + number;
  };

  // One row above the box: too narrow, it gives up who asks, then the verb,
  // then the end of the title.
  const line = (title, asks, columns) => {
    const parts = ['● ', 'Alter Zero ' + (asks ? 'asks: ' : 'says: '), title, '  /announcements', asks ? ' to answer' : ' to read'];
    const over = () => parts.reduce((sum, part) => sum + long(part), 4) - columns;
    if (over() > 0) parts[1] = '';
    if (over() > 0) parts[4] = '';
    if (over() > 0) parts[2] = [...title].slice(0, Math.max(0, long(title) - over() - 1)).join('').trimEnd() + '…';
    return node('div', 'block line', node('span', 'accent', parts[0]), dim(parts[1]), node('b', '', parts[2]), node('span', 'accent', parts[3]), dim(parts[4]));
  };

  // The keys on one row: too narrow, whole clauses go, the highest numbers
  // first and a 0 never.
  const hint = ({ kind, multiple, comment, link }, columns) => {
    const extras = [comment && [kind === 'note' ? 'Tab to reply' : 'Tab to comment', 3], link && ['c to copy link', 5]];
    const skip = ['Esc to skip', 0];
    let clauses = ({
      note: [['Enter to close', 0], ...extras],
      yes_no: [['y or n to answer', 1], ...extras, skip],
      poll: [multiple ? ['Space to choose', 2] : ['↑/↓ to choose', 1], ...extras, skip],
      text: [['Enter to send', 1], ['Shift+Enter for a new line', 2], skip],
    })[kind].filter(Boolean);
    const said = () => clauses.map(([words]) => words).join(' · ');
    while (long(said()) + 4 > columns && clauses.length > 1) {
      const first = Math.max(...clauses.map(([, rank]) => rank));
      clauses = clauses.filter(([, rank]) => rank !== first);
    }
    return said();
  };

  const draw = (target, said) => {
    const asks = said.kind !== 'note';
    const title = said.title || 'Your title';
    const ruler = node('span', '', '0'.repeat(10));
    target.replaceChildren(ruler);
    const cell = ruler.getBoundingClientRect ? ruler.getBoundingClientRect().width / 10 : 0;
    const columns = cell ? Math.floor(target.clientWidth / cell) : 100;

    const choices = { yes_no: [['y', 'Yes'], ['n', 'No']], poll: said.options.map((option, i) => [i + 1 + '.', option]) }[said.kind] || [];
    if (said.kind === 'poll' && said.other) choices.push([choices.length + 1 + '.', 'Something else, in my own words']);
    // As it opens: nothing is chosen for them, and only boxes have a row that
    // Space would tick.
    const boxes = said.kind === 'poll' && said.multiple;
    const picks = choices.map(([key, label], i) => node('div', boxes && !i ? 'pick here' : 'pick',
      node('span', '', boxes && !i ? '❯' : ' '), dim(key), node('b', '', (boxes ? '[ ] ' : '') + label)));
    const from = (asks ? 'A question from the' : 'From the') + ' Alter Zero team' + (said.closes_on ? ' · closes ' + day(said.closes_on) : '');
    target.replaceChildren(
      line(title, asks, columns),
      node('hr'),
      node('div', 'block', node('b', 'title', title), node('div', '', dim(from))),
      ...(said.body ? [node('div', 'block', said.body)] : []),
      ...(said.link ? [node('div', 'block', node('span', 'address', said.link))] : []),
      ...(picks.length ? [node('div', 'block', ...picks)] : []),
      ...(said.kind === 'text' ? [node('div', 'block', node('span', 'accent', '❯ '), node('span', 'caret', ' '))] : []),
      ...(asks ? [node('div', 'block', dim('Sent with your answer: your country, Linux (Ubuntu 24.04), x86_64 and version 0.26.0. No name, no install id.'))] : []),
      node('div', 'block', dim(hint(said, columns))),
      node('hr'),
    );
  };

  const form = one('form[data-compose]');
  const written = () => {
    const { elements } = form;
    const words = (name) => elements[name].value.trim();
    return {
      kind: words('kind'), title: words('title'), body: words('body'), link: words('link'), closes_on: words('closes_on'),
      options: words('options').split('\\n').map((option) => option.trim()).filter(Boolean),
      multiple: elements.multiple.checked, other: elements.other.checked, comment: elements.comment.checked && words('kind') !== 'text',
    };
  };
  const preview = one('[data-preview]');
  if (preview) {
    const redraw = () => draw(preview, form ? written() : JSON.parse(preview.dataset.preview));
    const counted = () => {
      for (const counter of every('[data-count]')) {
        const { value } = form.elements[counter.dataset.count];
        const n = 'lines' in counter.dataset ? value.split('\\n').filter((text) => text.trim()).length : long(value.trim());
        counter.textContent = n + '/' + counter.dataset.max;
        counter.classList.toggle('bad', n > Number(counter.dataset.max));
      }
    };
    if (form) form.addEventListener('input', () => { redraw(); counted(); });
    addEventListener('resize', redraw);
    redraw();
    if (form) counted();
  }
})();`;
