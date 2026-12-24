import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { exists, read, table } from '../testkit/repo.js';
import { parse } from '../testkit/html.js';
import { COMMANDS, DOMAIN } from '../public/js/facts.js';
import { CAST } from '../public/js/mascots.js';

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

test('each box carries both install commands, and shows one', () => {
  const boxes = page.querySelectorAll('[data-install]');
  assert.equal(boxes.length, 2);
  for (const box of boxes) {
    const codes = box.querySelectorAll('code');
    assert.deepEqual(Object.fromEntries(codes.map((code) => [code.dataset.os, words(code)])), COMMANDS.repository);
    assert.deepEqual(codes.map((code) => code.hidden), [false, true]);
    const pressed = box.querySelectorAll('button[data-os]').map((button) => [button.dataset.os, button.getAttribute('aria-pressed')]);
    assert.deepEqual(pressed, [['unix', 'true'], ['windows', 'false']]);
  }
});

test('the results are the README\'s table, version for version', () => {
  const rows = page.querySelectorAll('.results tbody tr').map((row) => row.children.map(words));
  assert.deepEqual(rows, table(README, 'Coding agent').map(([name, version, ...figures]) => [`${name} ${version}`, ...figures]));
});

test('what it says it holds in memory is the README\'s figure', () => {
  const [, , , , , memory] = table(README, 'Coding agent')[0];
  assert.ok(words(page.querySelector('.hero p')).includes(`holds ${memory} of memory`), memory);
});

test('it says when and on what the agents were measured, as the benchmark\'s own pages do', () => {
  const measured = words(page.querySelector('.measured'));
  assert.match(measured, /21 December 2026/);
  for (const name of ['startup', 'idle-cpu', 'input-latency', 'memory']) assert.match(read(`docs/performance/${name}.md`), /2026-12-21/, name);
  assert.match(measured, /Intel Core i5-13420H/);
  assert.match(read('docs/performance/startup.md'), /Intel Core i5-13420H/);
});

// What the page calls a provider that goes by the plan somebody has rather than by the app's name for it
const CALLED = { 'Agent Zero API': 'Agent Zero', 'ChatGPT Codex': 'ChatGPT', 'Anthropic Console': 'Claude Console', 'xAI Grok': 'SuperGrok' };

test('every provider the app ships with is named, by how you connect to it, and no other', () => {
  const expected = { sign: [], key: [], odd: [], own: [] };
  for (const text of read('providers.toml').split(/^\[providers\.(?=\w+\]$)/m).slice(1)) {
    const own = text.split(/^\[/m)[0];
    const value = (key) => own.match(new RegExp(`^${key} = "([^"]*)"`, 'm'))?.[1];
    const auth = value('auth');
    const way = !auth ? 'key' : auth === 'optional_key' ? 'own' : /unofficial/.test(value('description')) ? 'odd' : 'sign';
    expected[way].push(CALLED[value('name')] || value('name'));
  }
  const says = (air) => words(page.querySelector(`button[data-air=${air}] .small`));
  const [, sign, key, odd] = says('hose').match(/^Sign in with (.+), or paste a key for (.+)\. (.+) sign-ins work too, unofficially\.$/);
  const [, own] = says('tank').match(/^(.+), running on this machine or another one\./);
  for (const [way, names] of Object.entries({ sign, key, odd, own })) {
    assert.deepEqual(names.split(/, | or | and /).toSorted(), expected[way].toSorted(), way);
  }
});

test('the modes are the app\'s permission modes, shortest line first, on its default', () => {
  const source = read('src/permission.rs').match(/pub enum PermissionMode \{([\s\S]*?)\n\}/)[1];
  const modes = [...source.matchAll(/^ {4}(\w+),$/gm)].map(([, mode]) => mode);
  const buttons = page.querySelectorAll('[data-mode]');
  assert.deepEqual(buttons.map((button) => words(button.querySelector('.name'))), modes);
  assert.deepEqual(buttons.map((button) => button.dataset.mode), modes.map((mode) => mode.toLowerCase()));
  const [, usual] = source.match(/#\[default\]\n\s+(\w+),/);
  const pressed = buttons.filter((button) => button.getAttribute('aria-pressed') === 'true');
  assert.deepEqual(pressed.map((button) => button.dataset.mode), [usual.toLowerCase()]);
  assert.match(words(pressed[0]), /The default\./);
});

test('the cron line would run: it names the program and the folder the way the guide does', () => {
  const line = words(page.querySelector('#alone .listing'));
  const guide = read('docs/guides/scripting-and-ci.md');
  // Cron looks in hardly any folder for a program
  for (const part of ['$HOME/.local/bin/alter-zero -p -C $HOME/', '< /dev/null > $HOME/']) {
    assert.ok(guide.includes(part), part);
    assert.ok(line.includes(part), part);
  }
});

test('three letters go with the bottles, one of them shown, and the paper says that it is an example', () => {
  const notes = page.querySelectorAll('.letter .note');
  assert.deepEqual(notes.map((note) => note.hidden), [false, true, true]);
  for (const note of notes) {
    const lines = note.querySelectorAll('p').map(words);
    assert.equal(lines.length, 4);
    for (const line of lines) assert.ok(line.length < 110, line);
  }
  assert.match(words(page.querySelector('.letter .ours')), /example/);
});

test('the commands and keys it mentions are the app\'s', () => {
  const guide = read('docs/guides/commands-and-keys.md');
  const scripts = readdirSync(new URL('js/depths/', PUBLIC)).map((name) => file(`js/depths/${name}`)).join('\n');
  const said = `${words(page.querySelector('body'))}\n${scripts}`;
  const commands = new Set([...said.matchAll(/(?<=[\s>])\/(fork|goal|login|mascot|model|secrets)\b/g)].map(([command]) => command));
  assert.deepEqual([...commands].toSorted(), ['/fork', '/goal', '/login', '/mascot', '/model', '/secrets']);
  for (const command of commands) assert.ok(guide.includes(`\`${command}\``) || guide.includes(`\`${command} `), command);
  for (const key of ['Shift+Tab', 'Ctrl+O', 'Ctrl+D', 'Esc']) {
    assert.ok(said.includes(key), key);
    assert.ok(guide.includes(key), key);
  }
  assert.ok(said.includes('az mcp add') && read('docs/guides/using-mcp-servers.md').includes('`az mcp add`'));
});

test('everybody in the dark is one of the app\'s mascots, and guards something their own entry explains', () => {
  const buttons = page.querySelectorAll('[data-who]');
  assert.deepEqual(buttons.map((button) => button.dataset.who).toSorted(), Object.keys(CAST).toSorted());
  for (const button of buttons) {
    const entry = words(button.parentNode);
    assert.equal(words(button).toLowerCase(), button.dataset.who);
    for (const part of new Set(button.dataset.trick.split(' ').filter((word) => !/skills/.test(word)))) assert.ok(entry.includes(part), part);
  }
});
