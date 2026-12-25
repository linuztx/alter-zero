import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { exists, read, table } from '../testkit/repo.js';
import { parse } from '../testkit/html.js';
import { AGENTS, COMMANDS, DOMAIN } from '../public/js/facts.js';
import { FINDS } from '../public/js/dungeon/map.js';
import { OILS } from '../public/js/dungeon/oils.js';
import { BUGS, CHESTS, FLOORS } from '../public/js/dungeon/run.js';

const PUBLIC = new URL('../public/', import.meta.url);
const file = (path) => readFileSync(new URL(path, PUBLIC), 'utf8');
const words = (element) => element.textContent.replace(/\s+/g, ' ').trim();

const PAGES = ['index.html', '404.html'].map((name) => ({ name, page: parse(file(name)) }));
const { page } = PAGES[0];
const README = read('README.md');

for (const { name, page: html } of PAGES) {
  test(`${name}: nothing in it would be stopped by the site's own security policy`, () => {
    for (const element of html.all()) {
      assert.equal(element.getAttribute('style'), null, `<${element.tag} style>`);
      for (const attribute of Object.keys(element.attributes)) assert.doesNotMatch(attribute, /^on/, element.tag);
      assert.notEqual(element.tag, 'style');
      if (element.tag === 'script') assert.equal(element.textContent, '');
    }
  });

  test(`${name}: everything it loads is a file of ours`, () => {
    const loads = [...html.querySelectorAll('[src]')].map((element) => element.getAttribute('src'));
    for (const link of html.querySelectorAll('link')) {
      if (link.getAttribute('rel') !== 'canonical') loads.push(link.getAttribute('href'));
    }
    assert.ok(loads.length > 3);
    for (const path of loads) {
      // From the root, since the 404 page answers at any depth
      assert.match(path, /^\/[\w./-]+$/);
      assert.ok(existsSync(new URL(path.slice(1), PUBLIC)), path);
    }
  });

  test(`${name}: it says what it is, in one heading, before anything is drawn`, () => {
    assert.equal(html.querySelectorAll('h1').length, 1);
    assert.equal(html.querySelector('html').getAttribute('lang'), 'en');
    assert.ok(html.querySelector('title').textContent.includes('Alter Zero'));
    assert.match(html.querySelector('meta[name=viewport]').getAttribute('content'), /width=device-width/);
  });

  test(`${name}: every control has a name and every picture is described or left out`, () => {
    for (const button of html.querySelectorAll('button')) {
      assert.equal(button.getAttribute('type'), 'button', words(button));
      assert.ok(words(button) || button.getAttribute('aria-label'), 'a button with no name');
    }
    for (const link of html.querySelectorAll('a')) assert.ok(words(link), link.getAttribute('href'));
    for (const canvas of html.querySelectorAll('canvas')) {
      const described = canvas.getAttribute('role') === 'img' && canvas.getAttribute('aria-label');
      assert.ok(described || canvas.closest('[aria-hidden=true]'), canvas.parentNode.getAttribute('class'));
    }
    for (const image of html.querySelectorAll('img')) {
      assert.ok(image.getAttribute('alt'));
      assert.ok(Number(image.getAttribute('width')) && Number(image.getAttribute('height')));
    }
  });

  test(`${name}: its links go somewhere`, () => {
    const ids = [...html.querySelectorAll('[id]')].map((element) => element.id);
    assert.equal(new Set(ids).size, ids.length, 'an id is used twice');
    for (const link of html.querySelectorAll('a')) {
      const href = link.getAttribute('href');
      if (href.startsWith('#')) assert.ok(ids.includes(href.slice(1)), href);
      else if (href !== '/') assert.match(href, /^https:\/\/(github\.com\/linuztx\/alter-zero($|\/)|discord\.gg\/)/);
      const [, path] = href.match(/alter-zero\/(?:blob|tree)\/main\/(.+)$/) || [];
      if (path) assert.ok(exists(path), path);
      if (href.includes('discord.gg')) assert.ok(README.includes(href), href);
    }
  });

  test(`${name}: every module it needs is fetched at once, and no other`, () => {
    const entry = html.querySelector('script').getAttribute('src');
    const needed = new Set();
    const follow = (path) => {
      if (needed.has(path)) return;
      needed.add(path);
      for (const [, from] of file(path).matchAll(/^import .*from '([^']+)';$/gm)) {
        follow(new URL(from, new URL(path, 'http://site/')).pathname.slice(1));
      }
    };
    follow(entry.slice(1));
    needed.delete(entry.slice(1));
    const preloaded = [...html.querySelectorAll('link[rel=modulepreload]')].map((link) => link.getAttribute('href').slice(1));
    assert.deepEqual(preloaded.toSorted(), [...needed].toSorted());
  });
}

test('every module in js/ is used by a page', () => {
  const files = readdirSync(new URL('js/', PUBLIC), { recursive: true }).filter((name) => name.endsWith('.js'));
  const used = new Set(PAGES.flatMap(({ page: html }) => [...html.querySelectorAll('script'), ...html.querySelectorAll('link[rel=modulepreload]')])
    .map((element) => (element.getAttribute('src') || element.getAttribute('href')).slice('/js/'.length)));
  assert.deepEqual(files.map((name) => name.replaceAll('\\', '/')).toSorted(), [...used].toSorted());
});

test('the style sheet asks for nothing but our own files', () => {
  for (const sheet of ['style.css', 'no-script.css']) {
    const css = file(sheet);
    assert.doesNotMatch(css, /@import|https?:/);
    for (const [, path] of css.matchAll(/url\(["']?([^"')]+)["']?\)/g)) assert.ok(existsSync(new URL(path.replace(/^\//, ''), PUBLIC)), path);
  }
});

test('the menu lies over the headline, whose box reaches up across it', () => {
  const [, nav] = file('style.css').match(/^nav \{([^}]*)\}/m);
  assert.match(nav, /position: relative;/);
  assert.match(nav, /z-index: [1-9]/);
});

/** The width and height written in a PNG's header. */
const size = (path) => {
  const png = readFileSync(new URL(path, PUBLIC));
  return [png.readUInt32BE(16), png.readUInt32BE(20)];
};

test('the page and its picture for link previews name the address it is served from', () => {
  const address = `https://${DOMAIN}/`;
  assert.equal(page.querySelector('link[rel=canonical]').getAttribute('href'), address);
  const meta = (name) => page.querySelector(`meta[property="${name}"]`).getAttribute('content');
  assert.equal(meta('og:url'), address);
  const picture = meta('og:image');
  assert.ok(picture.startsWith(address));
  assert.deepEqual(size(picture.slice(address.length)), [Number(meta('og:image:width')), Number(meta('og:image:height'))]);
});

test('its icons are the app\'s own mark', () => {
  assert.equal(file('favicon.svg'), read('assets/crest.svg'));
  assert.deepEqual(size('touch-icon.png'), [180, 180]);
});

test('each install board carries both commands, and shows one', () => {
  const boards = [...page.querySelectorAll('[data-install]')];
  assert.equal(boards.length, 2);
  for (const board of boards) {
    const codes = [...board.querySelectorAll('code')];
    assert.deepEqual(Object.fromEntries(codes.map((code) => [code.dataset.os, words(code)])), COMMANDS.repository);
    assert.deepEqual(codes.map((code) => code.hidden), [false, true]);
    const pressed = [...board.querySelectorAll('button[data-os]')].map((button) => [button.dataset.os, button.getAttribute('aria-pressed')]);
    assert.deepEqual(pressed, [['unix', 'true'], ['windows', 'false']]);
  }
});

test('the results are the README\'s table, version for version', () => {
  const rows = [...page.querySelectorAll('.results tbody tr')].map((row) => row.children.map(words));
  assert.deepEqual(rows, table(README, 'Coding agent').map(([name, version, ...figures]) => [`${name} ${version}`, ...figures]));
});

test('the four doors say what they show to somebody who can\'t see them, and where to read it', () => {
  const label = page.querySelector('#doors .stage[role=img]').getAttribute('aria-label');
  for (const agent of AGENTS) assert.ok(label.includes(agent), label);
  assert.match(label, /The table below lists every value/);
});

test('it says when and on what the agents were measured, as the benchmark\'s own pages do', () => {
  const measured = words(page.querySelector('.measured'));
  assert.match(measured, /21 December 2026/);
  for (const name of ['startup', 'idle-cpu', 'input-latency', 'memory']) assert.match(read(`docs/performance/${name}.md`), /2026-12-21/, name);
  assert.match(measured, /Intel Core i5-13420H/);
  assert.match(read('docs/performance/startup.md'), /Intel Core i5-13420H/);
});

test('every chest has a card that says what came out of it, and one is open to begin with', () => {
  const chests = [...page.querySelectorAll('[data-chest]')];
  assert.equal(chests.length, CHESTS);
  assert.deepEqual([...page.querySelectorAll('[data-card]')].map((card) => card.dataset.card), chests.map((chest) => chest.dataset.chest));
  const pressed = chests.filter((chest) => chest.getAttribute('aria-pressed') === 'true').map((chest) => chest.dataset.chest);
  assert.deepEqual(pressed, ['map']);
  assert.deepEqual([...page.querySelectorAll('[data-card][data-on=true]')].map((card) => card.dataset.card), pressed);
  // The words over them count too: two of the fourteen aren't features
  assert.match(words(page.querySelector('#chests .head')), /Fourteen chests, twelve real features\. One of the others bites\./);
});

test('the bar at the foot opens on the entrance, with as much done as a run begins with', () => {
  assert.equal(words(page.querySelector('.says')), FLOORS[0]);
  assert.equal(words(page.querySelector('.tallies')), `Bugs 0/${BUGS} Chests 1/${CHESTS}`);
  assert.equal(page.querySelectorAll('.slab').length, FLOORS.length - 1);
});

test('the places that parse a date are on the map, as many as it says', () => {
  const listed = Object.fromEntries([...page.querySelectorAll('.finds [data-find]')].map((place) => [place.dataset.find, words(place)]));
  assert.deepEqual(listed, FINDS);
  assert.equal(Object.keys(listed).length, 8);
  assert.match(words(page.querySelector('#party .verdict')), /^Eight places in here/);
});

// The app's name for a provider, where the page calls it by the name on the bill
const CALLED = { 'Agent Zero API': 'Agent Zero', 'ChatGPT Codex': 'ChatGPT' };

test('there is oil for every provider the app ships with, on the shelf for how you connect to it', () => {
  const providers = read('providers.toml').split(/^\[providers\.(?=\w+\]$)/m).slice(1);
  const expected = providers.map((text) => {
    const own = text.split(/^\[/m)[0];
    const value = (key) => own.match(new RegExp(`^${key} = "([^"]*)"`, 'm'))?.[1];
    const auth = value('auth');
    const way = !auth ? 'key' : auth === 'optional_key' ? 'own' : /unofficial/.test(value('description')) ? 'odd' : 'sign';
    return `${way}: ${CALLED[value('name')] || value('name')}`;
  });
  const shelves = [...page.querySelectorAll('[data-way]')];
  const bottles = shelves.flatMap((shelf) => [...shelf.querySelectorAll('[data-oil]')].map((bottle) => `${shelf.dataset.way}: ${words(bottle)}`));
  assert.deepEqual(bottles.toSorted(), expected.toSorted());
  assert.deepEqual(shelves.flatMap((shelf) => [...shelf.querySelectorAll('[data-oil]')].map((bottle) => bottle.dataset.oil)).toSorted(), Object.keys(OILS).toSorted());
});

test('the keys can be tried in each of the app\'s permission modes, most careful first, and its default is on', () => {
  const source = read('src/permission.rs').match(/pub enum PermissionMode \{([\s\S]*?)\n\}/)[1];
  const modes = [...source.matchAll(/^ {4}(\w+),$/gm)].map(([, mode]) => mode);
  const choices = [...page.querySelectorAll('[data-mode]')];
  assert.deepEqual(choices.map(words), modes);
  const [, usual] = source.match(/#\[default\]\n\s+(\w+),/);
  const pressed = choices.filter((choice) => choice.getAttribute('aria-pressed') === 'true');
  assert.deepEqual(pressed.map((choice) => choice.dataset.mode), [usual.toLowerCase()]);
  assert.match(words(page.querySelector('.rule [data-note]')), /^You start with this one\./);
});

test('the prompt asks, and a refusal answers, in the app\'s own words', () => {
  // As the app writes them, with a gap for the name
  const app = read('src/permission.rs').replaceAll('{}', '§');
  const says = (text) => assert.ok(app.includes(`"${text}"`), text);
  const prompts = Object.fromEntries([...page.querySelectorAll('.guard .ask')].map((prompt) => [prompt.dataset.show, prompt]));
  const options = (prompt) => [...prompt.querySelectorAll('.opt')].map((option) => words(option).replace(/^\d\. /, ''));
  for (const [name, target] of [['askRun', 'python3 *'], ['askRm', 'rm *']]) {
    assert.ok(words(prompts[name]).includes('This command requires approval Do you want to proceed?'));
    assert.deepEqual(options(prompts[name]), ['Yes', `Yes, and don't ask again for: ${target}`, 'No']);
    assert.match(words(prompts[name]), /Esc to cancel · Tab to amend · ctrl\+e to explain$/);
  }
  says('Do you want to proceed?');
  says("Yes, and don't ask again for: §");
  assert.ok(words(prompts.askChange).includes('Do you want to make this edit to pages.py?'));
  says('Do you want to make this edit to §?');
  assert.deepEqual(options(prompts.askChange), ['Yes', 'Yes, allow all edits during this session (shift+tab)', 'No']);
  says('Yes, allow all edits during this session (shift+tab)');
  assert.match(words(prompts.askChange), /Esc to cancel · Tab to amend$/);

  const guard = words(page.querySelector('.guard'));
  for (const [shown, said] of [['User rejected edit to pages.py', 'User rejected edit to §'], ['User rejected command', 'User rejected command']]) {
    assert.ok(guard.includes(shown));
    says(said);
  }
  assert.match(guard, /Denied by auto mode classifier ?Reason: It would delete everything/);
  assert.ok(read('src/llm/agent.rs').includes('"Denied by auto mode classifier"'));
});

test('the cron line is the one in the guide, and its flags are the app\'s', () => {
  const listing = page.querySelector('#keys .listing');
  const line = words(listing);
  assert.ok(read('docs/guides/scripting-and-ci.md').includes(line), line);
  const cli = read('src/cli.rs');
  for (const [flag] of line.matchAll(/--[a-z-]+/g)) assert.ok(cli.includes(flag), flag);
  // It runs the tests, and with nobody there to ask, `edit` refuses every command
  assert.match(line, / --permission-mode auto /);
  // However narrow the window, a flag isn't broken at its hyphens or torn from its value
  const kept = [...listing.querySelectorAll('.keep')].map(words);
  for (const [flag] of line.matchAll(/(?<= )--?[a-z][a-z-]*( [^-"\s]\S*)?/gi)) assert.ok(kept.includes(flag), `${flag} may break`);
  assert.match(file('style.css'), /^\.keep \{ white-space: nowrap; \}$/m);
});

test('the slash commands and keys it mentions are the app\'s', () => {
  const guide = read('docs/guides/commands-and-keys.md');
  const commands = [...page.querySelectorAll('code.chip')].map(words).filter((text) => text.startsWith('/'));
  assert.deepEqual(commands, ['/goal', '/mcp', '/skills', '/resume', '/secrets', '/hooks', '/mascot', '/login', '/model']);
  for (const command of commands) assert.ok(guide.includes(`\`${command}\``) || guide.includes(`\`${command} `), command);
  const keys = [...page.querySelectorAll('kbd.chip')].map(words);
  assert.deepEqual(keys, ['Esc Esc', 'Ctrl+O', 'Ctrl+D', 'Ctrl+B', 'Shift+Tab']);
  for (const key of keys) assert.ok(guide.includes(key), key);
});

test('how to leave is what the guide says, for either system', () => {
  const guide = read('docs/guides/installation.md');
  const [unix, windows] = page.querySelectorAll('.bye [data-os]');
  assert.deepEqual([unix, windows].map((way) => [way.dataset.os, way.hidden]), [['unix', false], ['windows', true]]);
  const steps = [unix, windows].map((way) => [...way.querySelectorAll('code')].map(words));
  assert.deepEqual(steps, [
    ['rm ~/.local/bin/alter-zero ~/.local/bin/az', '~/.alter-zero/'],
    ['alter-zero.exe', 'az.exe', '%LOCALAPPDATA%\\AlterZero\\bin', '.alter-zero'],
  ]);
  for (const step of steps.flat()) assert.ok(guide.includes(step), step);
});

/** A style sheet's rule for exactly this selector, as its properties. */
const rule = (selector, css = file('style.css')) => {
  const [, body] = css.match(new RegExp(`(?:^|\\n)${selector.replace(/[.]/g, '\\.')} \\{([^}]*)\\}`)) || [];
  assert.ok(body, `no rule for ${selector}`);
  return Object.fromEntries([...body.matchAll(/([\w-]+):\s*([^;]+);/g)].map(([, name, value]) => [name, value.trim()]));
};

/** What the style sheet says for windows like these, as a sheet of its own. */
const media = (query) => {
  const [, body] = file('style.css').match(new RegExp(`\\n@media ${query.replace(/[()]/g, '\\$&')} \\{\\n([\\s\\S]*?)\\n\\}`)) || [];
  assert.ok(body, `nothing for ${query}`);
  return body.replace(/^ {2}/gm, '');
};

test('the styles and the scenes agree about what a phone is', () => {
  // A scene asks for less than 760 pixels, and a zoomed window can be a fraction of one wide
  const widths = [...file('style.css').matchAll(/\(max-width: (7[56][\d.]+)px\)/g)].map(([, width]) => width);
  assert.deepEqual(widths, ['759.98', '759.98']);
});

test('with everything in one column, what a button changes is still in sight when it is pressed', () => {
  // What came out of a chest and what is in a bottle stay at the top of the window while their buttons go by
  for (const [query, panel] of [['(max-width: 1080px)', '.found'], ['(max-width: 759.98px)', '.label']]) {
    const { position, top } = rule(panel, media(query));
    assert.deepEqual([position, top], ['sticky', '8px'], panel);
  }
  // On top of the shelf, where it would be under it otherwise
  assert.equal(rule('.label', media('(max-width: 759.98px)')).order, '-1');
  // Nobody who goes through the page with a keyboard ends up under the bar at the foot
  assert.match(rule('a, button, .map')['scroll-margin'], / 96px$/);
  // With JavaScript off there is nothing to press, and every card is out at once
  const plain = file('no-script.css');
  assert.equal(rule('.found', plain).position, 'static');
  assert.equal(rule('.card', plain).display, 'block');
});

/** What the app paints with a role of its default theme. */
const role = (name) => {
  const [, theme] = read('src/ui/palette.rs').match(/const MOCHA: Palette = Palette \{([\s\S]*?)\n\};/);
  return `#${theme.match(new RegExp(`\\b${name}: Color::Rgb\\(0x(..), 0x(..), 0x(..)\\)`)).slice(1).join('')}`.toLowerCase();
};

test('the screens are painted in the app\'s own colours', () => {
  const screen = rule('.screen');
  // The app's dim is under 4.5 to 1 on this ground, so the page's is a shade lighter
  const roles = ['text', 'text_muted', 'accent', 'link', 'success', 'error', 'warning', 'purple', 'user_fg', 'user_bg', 'diff_add_bg', 'diff_del_bg'];
  for (const name of roles) assert.equal(screen[`--${name.replaceAll('_', '-')}`], role(name), name);
  assert.equal(screen.color, 'var(--text)');
});

test('the agent speaks behind a bullet of its text\'s colour, and only a finished tool has the green one', () => {
  const theme = read('src/ui/theme.rs');
  const paints = (accessor) => theme.match(new RegExp(`fn ${accessor}\\(\\) -> Color \\{\\s*palette\\(\\)\\.(\\w+)`))[1];
  assert.match(read('src/ui/message.rs'), /Role::Assistant => \(AI_BULLET, ai_color\(\)\)/);
  assert.deepEqual([paints('ai_color'), paints('tool_ok_color'), paints('error_color')], ['text', 'success', 'error']);
  assert.equal(rule('.screen .ok, .screen .plus').color, 'var(--success)');
  assert.equal(rule('.screen .minus').color, 'var(--error)');

  const bullet = (line) => {
    const [first] = line.children;
    assert.equal(first.textContent, '●');
    return first.classes();
  };
  const screens = [...page.querySelectorAll('.screen')];
  assert.equal(screens.length, 2);
  for (const screen of screens) {
    const said = [...screen.querySelectorAll('.said')], tools = [...screen.querySelectorAll('.tool')];
    for (const line of said) assert.deepEqual(bullet(line), [], words(line));
    for (const line of tools) {
      const [, result] = words(line).split(/ ?⎿ /);
      const colour = /^Waiting…$/.test(result) ? 'dim' : /rejected|Denied/.test(result) ? 'minus' : 'ok';
      assert.deepEqual(bullet(line), [colour], words(line));
      if (colour === 'ok') assert.match(words(line), /^● Edit\((\w+\.py)\) ?⎿ Updated \1 \(\+\d+ -\d+\)$/);
    }
    // Nothing else on the screen wears a bullet
    assert.equal([...screen.textContent].filter((c) => c === '●').length, said.length + tools.length);
  }
  for (const tale of page.querySelectorAll('.tale')) assert.equal(tale.querySelectorAll('.said').length, 2, 'the agent says what it found, and what it did');
});

test('a diff adds up to what its header says', () => {
  const edits = [...page.querySelectorAll('.diff')].filter((diff) => !diff.classes().includes('dash'));
  assert.equal(edits.length, 4);
  for (const diff of edits) {
    const lines = diff.parentNode.children;
    const [, added, removed] = words(lines[lines.indexOf(diff) - 1]).match(/\(\+(\d+) -(\d+)\)$/).map(Number);
    assert.deepEqual([diff.querySelectorAll('.add').length, diff.querySelectorAll('.del').length], [added, removed]);
  }
});
