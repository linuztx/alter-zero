import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { exists, read, table } from '../testkit/repo.js';
import { parse } from '../testkit/html.js';
import { BENCH, COMMANDS, DOMAIN } from '../public/js/facts.js';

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
    const loads = html.querySelectorAll('[src]').map((element) => element.getAttribute('src'));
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
      assert.ok(described || canvas.getAttribute('aria-hidden') === 'true');
    }
    for (const image of html.querySelectorAll('img')) {
      assert.ok(image.getAttribute('alt'));
      assert.ok(Number(image.getAttribute('width')) && Number(image.getAttribute('height')));
    }
  });

  test(`${name}: its links go somewhere`, () => {
    const ids = html.querySelectorAll('[id]').map((element) => element.id);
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
    const preloaded = html.querySelectorAll('link[rel=modulepreload]').map((link) => link.getAttribute('href').slice(1));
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

test('each ticket carries both install commands, and shows one', () => {
  const tickets = page.querySelectorAll('.ticket');
  assert.equal(tickets.length, 2);
  for (const ticket of tickets) {
    const codes = ticket.querySelectorAll('code');
    assert.deepEqual(Object.fromEntries(codes.map((code) => [code.dataset.os, words(code)])), COMMANDS.repository);
    assert.deepEqual(codes.map((code) => code.hidden), [false, true]);
    const pressed = ticket.querySelectorAll('button[data-os]').map((button) => [button.dataset.os, button.getAttribute('aria-pressed')]);
    assert.deepEqual(pressed, [['unix', 'true'], ['windows', 'false']]);
  }
});

test('the results are the README\'s table, version for version', () => {
  const rows = page.querySelectorAll('.results tbody tr').map((row) => row.children.map(words));
  assert.deepEqual(rows, table(README, 'Coding agent').map(([name, version, ...figures]) => [`${name} ${version}`, ...figures]));
});

test('the race says its result to somebody who can\'t see it', () => {
  const label = page.querySelector('#derby canvas').getAttribute('aria-label');
  for (const time of BENCH.startup.values) assert.ok(label.includes(String(time)), String(time));
});

test('it says when and on what the agents were measured, as the benchmark\'s own pages do', () => {
  const measured = words(page.querySelector('.measured'));
  assert.match(measured, /21 December 2026/);
  for (const name of ['startup', 'idle-cpu', 'input-latency', 'memory']) assert.match(read(`docs/performance/${name}.md`), /2026-12-21/, name);
  assert.match(measured, /Intel Core i5-13420H/);
  assert.match(read('docs/performance/startup.md'), /Intel Core i5-13420H/);
});

// The coin's name where the page calls a provider by the plan somebody has rather than by the app's name for it
const CALLED = { 'Agent Zero API': 'Agent Zero', 'ChatGPT Codex': 'ChatGPT', 'Anthropic Console': 'Claude Console', 'xAI Grok': 'SuperGrok' };

test('there is a coin for every provider the app ships with, in the row for how you connect to it', () => {
  const providers = read('providers.toml').split(/^\[providers\.(?=\w+\]$)/m).slice(1);
  const expected = providers.map((text) => {
    const own = text.split(/^\[/m)[0];
    const value = (key) => own.match(new RegExp(`^${key} = "([^"]*)"`, 'm'))?.[1];
    const auth = value('auth');
    const way = !auth ? 'key' : auth === 'optional_key' ? 'own' : /unofficial/.test(value('description')) ? 'odd' : 'sign';
    return `${way}: ${CALLED[value('name')] || value('name')}`;
  });
  const coins = page.querySelectorAll('[data-way]').map((coin) => `${coin.dataset.way}: ${words(coin)}`);
  assert.deepEqual(coins.filter((coin) => !coin.startsWith('junk')).toSorted(), expected.toSorted());
});

test('the height chart has the app\'s permission modes, most trusting first, on its default', () => {
  const source = read('src/permission.rs').match(/pub enum PermissionMode \{([\s\S]*?)\n\}/)[1];
  const modes = [...source.matchAll(/^ {4}(\w+),$/gm)].map(([, mode]) => mode);
  const levels = page.querySelectorAll('[data-mode]');
  assert.deepEqual(levels.map((level) => words(level.querySelector('.name'))), modes.toReversed());
  const [, usual] = source.match(/#\[default\]\n\s+(\w+),/);
  const pressed = levels.filter((level) => level.getAttribute('aria-pressed') === 'true');
  assert.deepEqual(pressed.map((level) => level.dataset.mode), [usual.toLowerCase()]);
  assert.match(words(pressed[0]), /The default\./);
});

test('the cron line is the one in the guide, and its flags are the app\'s', () => {
  const listing = page.querySelector('#closing code.listing');
  const line = words(listing);
  assert.ok(read('docs/guides/scripting-and-ci.md').includes(line), line);
  const cli = read('src/cli.rs');
  for (const [flag] of line.matchAll(/--[a-z-]+/g)) assert.ok(cli.includes(flag), flag);
  // It runs the tests, and with nobody there to ask, `edit` refuses every command
  assert.match(line, / --permission-mode auto /);
  // However narrow the window, a flag isn't broken at its hyphens or torn from its value
  const kept = listing.querySelectorAll('.keep').map(words);
  for (const [flag] of line.matchAll(/(?<= )--?[a-z][a-z-]*( [^-"\s]\S*)?/gi)) assert.ok(kept.includes(flag), `${flag} may break`);
  assert.match(file('style.css'), /^\.keep \{ white-space: nowrap; \}$/m);
});

test('the slash commands and keys it mentions are the app\'s', () => {
  const guide = read('docs/guides/commands-and-keys.md');
  const scripts = readdirSync(new URL('js/stalls/', PUBLIC)).filter((name) => name.endsWith('.js')).map((name) => file(`js/stalls/${name}`)).join('\n');
  const said = `${words(page.querySelector('body'))}\n${scripts}`;
  const commands = new Set([...said.matchAll(/(?<=[\s>])\/(login|model|mascot)\b/g)].map(([command]) => command));
  assert.deepEqual([...commands].toSorted(), ['/login', '/mascot', '/model']);
  for (const command of commands) assert.ok(guide.includes(`\`${command}\``) || guide.includes(`\`${command} `), command);
  for (const key of ['Shift+Tab', 'Ctrl+O', 'Ctrl+D']) {
    assert.ok(said.includes(key), key);
    assert.ok(guide.includes(key), key);
  }
});
