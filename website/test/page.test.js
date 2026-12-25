import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { exists, read, table } from '../testkit/repo.js';
import { luminance } from '../testkit/crest.js';
import { parse } from '../testkit/html.js';
import { visit } from '../testkit/visit.js';
import { AGENTS, COMMANDS, DOMAIN } from '../public/js/facts.js';
import { ink } from '../public/js/pixels.js';
import { ROOM } from '../public/js/moon/drift.js';
import { TALES } from '../public/js/moon/houston.js';
import { BESIDE } from '../public/js/moon/monitors.js';
import { ROOMS } from '../public/js/moon/rooms.js';
import { STATIONS } from '../public/js/moon/stations.js';
import { dotOf, marginOf } from '../testkit/widths.js';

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

test('no window breaks a word of the command, long or short, or leaves its end on a line of its own', () => {
  const phone = media('(max-width: 759.98px)');
  const code = rule('.commands code');
  const [, least, share, most] = rule('.commands code, .commands code[data-os=windows]', phone)['font-size'].match(/^clamp\(([\d.]+)px, ([\d.]+)vw, ([\d.]+)px\)$/).map(Number);
  // What there is to both sides of it: the panel, which reaches out into the margin, and the glass with its frame
  const [, out] = rule('.panel', phone).margin.match(/^0 -(\d+)px$/).map(Number);
  const [, sides] = rule('.panel', phone).padding.match(/^\d+px (\d+)px/).map(Number);
  const glass = rule('.commands');
  const [, right, left] = rule('.commands', phone).padding.match(/^\d+px (\d+)px \d+px (\d+)px$/).map(Number);
  const frame = 2 * Number(glass.margin.match(/^(\d+)px$/)[1]);
  // The button only stands next to it where this much is left for the glass
  const [, beside] = glass.flex.match(/^1 1 (\d+)px$/).map(Number);
  // A letter is 0.7 of its height across at its full width, and 0.6 at three quarters of that
  const wide = 0.3 + 0.004 * Number(code['font-stretch'].match(/^(\d+)%$/)[1]);
  const letters = (width) => {
    const room = Math.min(width - 2 * (marginOf(width) - out + sides) - frame, beside) - left - right;
    return Math.floor(room / (Math.min(most, Math.max(least, (width * share) / 100)) * wide));
  };
  const kept = [...page.querySelectorAll('.commands .keep')].map((part) => part.textContent.length);
  const short = Object.values(COMMANDS.domain).flatMap((command) => command.split(' ')).map((word) => word.length);
  const end = COMMANDS.domain.unix.replace('curl -fsSL ', '').length;
  for (let width = 320; width < 760; width += 1) {
    assert.ok(letters(width) >= Math.max(...kept, ...short), `a word breaks at ${width}`);
    if (width >= 360) assert.ok(letters(width) >= end, `the end is left alone at ${width}`);
  }
  assert.equal(code['text-wrap'], 'balance');
});

test('the results are the README\'s table, version for version', () => {
  const rows = [...page.querySelectorAll('.results tbody tr')].map((row) => row.children.map(words));
  assert.deepEqual(rows, table(README, 'Coding agent').map(([name, version, ...figures]) => [`${name} ${version}`, ...figures]));
});

test('the four pads say who is on them, and how long each took', () => {
  const pads = [...page.querySelectorAll('.pad')];
  assert.deepEqual(pads.map((pad) => words(pad.querySelector('b'))), AGENTS);
  // What stands there before anything has left
  assert.deepEqual(pads.map((pad) => words(pad.querySelector('.figure'))), table(README, 'Coding agent').map(([, , startup]) => startup));
});

test('it says when and on what the agents were measured, as the benchmark\'s own pages do', () => {
  const measured = words(page.querySelector('.fine'));
  assert.match(measured, /21 December 2026/);
  for (const name of ['startup', 'idle-cpu', 'input-latency', 'memory']) assert.match(read(`docs/performance/${name}.md`), /2026-12-21/, name);
  assert.match(measured, /Intel Core i5-13420H/);
  assert.match(read('docs/performance/startup.md'), /Intel Core i5-13420H/);
});

test('every room on board has a card that says what it is for, and the light is on in the first', () => {
  const [rooms, cards] = ['room', 'card'].map((what) => [...page.querySelectorAll(`[data-${what}]`)]);
  assert.deepEqual(rooms.map((room) => room.dataset.room), ROOMS);
  assert.deepEqual(cards.map((card) => card.dataset.card), ROOMS);
  assert.deepEqual(rooms.map((room) => room.getAttribute('aria-pressed')), ['true', ...Array(ROOMS.length - 1).fill('false')]);
  assert.deepEqual(cards.map((card) => card.hidden), [false, ...Array(ROOMS.length - 1).fill(true)]);
  assert.match(words(page.querySelector('#ship .intro')), /there are fourteen rooms in it/);
  assert.equal(ROOMS.length, 14);
  // Two of the fourteen aren't features, and the card is where it says so
  assert.match(words(page.querySelector('[data-card=storage]')), /^Storage ?Not a feature\./);
  assert.match(words(page.querySelector('[data-card=empty]')), /^Empty ?He never found anything to put in it\./);
});

test('nothing that can be read changes when the scripts come in', async () => {
  const said = '[data-note], .figure, [data-visited], [data-run], [data-rank], [data-why], [data-pay], .aloud, [data-mode-name], .away, button';
  const open = await visit();
  assert.deepEqual(open.findAll(said).map(words), [...page.querySelectorAll(said)].map(words));
  const lit = (html) => [...html.querySelectorAll('[aria-pressed=true]')].map(words);
  assert.deepEqual(lit(open.document), lit(page));
});

// The app's name for a provider, where the page calls it by the name on the bill
const CALLED = { 'Agent Zero API': 'Agent Zero', 'ChatGPT Codex': 'ChatGPT' };

test('there is a station for every provider the app ships with, under how you connect to it', () => {
  const WAYS = { 'Sign in': 'sign', 'On your own machine': 'own', 'Paste a key': 'key', 'Unofficial, so take care': 'odd' };
  const providers = read('providers.toml').split(/^\[providers\.(?=\w+\]$)/m).slice(1);
  const expected = providers.map((text) => {
    const own = text.split(/^\[/m)[0];
    const value = (key) => own.match(new RegExp(`^${key} = "([^"]*)"`, 'm'))?.[1];
    const auth = value('auth');
    const way = !auth ? 'key' : auth === 'optional_key' ? 'own' : /unofficial/.test(value('description')) ? 'odd' : 'sign';
    return `${way}: ${CALLED[value('name')] || value('name')}`;
  });
  const keys = [...page.querySelectorAll('.bank [role=group]')].flatMap((group) => {
    assert.equal(words(group.querySelector('p')), group.getAttribute('aria-label'));
    return [...group.querySelectorAll('[data-station]')].map((button) => ({ way: WAYS[group.getAttribute('aria-label')], button }));
  });
  assert.deepEqual(keys.map(({ way, button }) => `${way}: ${words(button)}`).toSorted(), expected.toSorted());
  // From one end of the dial to the other, as the radio has them
  assert.deepEqual(keys.map(({ button }) => [button.dataset.station, words(button)]), STATIONS.map(({ name }, i) => [String(i), name]));
  for (const [i, { near = false, shaky = false }] of STATIONS.entries()) assert.deepEqual([near, shaky], [keys[i].way === 'own', keys[i].way === 'odd'], STATIONS[i].name);
  assert.match(words(page.querySelector('#radio h2')), /^Sixteen stations$/);
  assert.equal(STATIONS.length, 16);

  // What is on when somebody comes by
  const [dial, [first]] = [page.querySelector('.dial input'), STATIONS];
  assert.deepEqual(['min', 'max', 'value', 'aria-valuetext'].map((name) => dial.getAttribute(name)), ['0', String(STATIONS.length - 1), '0', first.name]);
  assert.deepEqual(keys.map(({ button }) => button.getAttribute('aria-pressed') === 'true').indexOf(true), 0);
  assert.equal(words(page.querySelector('.rds')), `${first.name}: ${first.pay}`);
});

test('there is a rope for each of the app\'s permission modes, shortest first, and its default is on', () => {
  const source = read('src/permission.rs').match(/pub enum PermissionMode \{([\s\S]*?)\n\}/)[1];
  const modes = [...source.matchAll(/^ {4}(\w+),$/gm)].map(([, mode]) => mode);
  const choices = [...page.querySelectorAll('[data-mode]')];
  assert.deepEqual(choices.map(words), modes);
  const [, usual] = source.match(/#\[default\]\n\s+(\w+),/);
  const pressed = choices.filter((choice) => choice.getAttribute('aria-pressed') === 'true');
  assert.deepEqual(pressed.map((choice) => choice.dataset.mode), [usual.toLowerCase()]);
  assert.match(words(page.querySelector('#rope .note')), /^You start with this one\./);
  assert.equal(words(page.querySelector('[data-mode-name]')), `⏵⏵ ${usual.toLowerCase()}`);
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
  assert.ok(words(prompts.askChange).includes('Do you want to make this edit to rover.py?'));
  says('Do you want to make this edit to §?');
  assert.deepEqual(options(prompts.askChange), ['Yes', 'Yes, allow all edits during this session (shift+tab)', 'No']);
  says('Yes, allow all edits during this session (shift+tab)');
  assert.match(words(prompts.askChange), /Esc to cancel · Tab to amend$/);

  const guard = words(page.querySelector('.guard'));
  for (const [shown, said] of [['User rejected edit to rover.py', 'User rejected edit to §'], ['User rejected command', 'User rejected command']]) {
    assert.ok(guard.includes(shown));
    says(said);
  }
  assert.match(guard, /Denied by auto mode classifier ?Reason: It would delete everything in the home folder/);
  assert.ok(read('src/llm/agent.rs').includes('"Denied by auto mode classifier"'));
});

test('the cron line is the one in the guide, and its flags are the app\'s', () => {
  const listing = page.querySelector('.cron');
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
  assert.deepEqual(commands, ['/goal', '/skills', '/mcp', '/resume', '/secrets', '/hooks', '/mascot', '/login', '/model']);
  for (const command of commands) assert.ok(guide.includes(`\`${command}\``) || guide.includes(`\`${command} `), command);
  const keys = [...page.querySelectorAll('kbd.chip')].map(words);
  assert.deepEqual(keys, ['Ctrl+O', 'Ctrl+D', 'Esc Esc', 'Ctrl+B', 'Shift+Tab']);
  for (const key of keys) assert.ok(guide.includes(key), key);
});

test('how to leave is what the guide says, for either system', () => {
  const guide = read('docs/guides/installation.md');
  const [unix, windows] = page.querySelectorAll('.seagrid [data-os]');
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
  const [, body] = css.match(new RegExp(`(?:^|\\n)${selector.replace(/[.()[\]]/g, '\\$&')} \\{([^}]*)\\}`)) || [];
  assert.ok(body, `no rule for ${selector}`);
  return Object.fromEntries([...body.matchAll(/([\w-]+):\s*([^;]+);/g)].map(([, name, value]) => [name, value.trim()]));
};

/** All that the style sheet says for windows like these, as a sheet of its own. */
const media = (query) => {
  const blocks = [...file('style.css').matchAll(new RegExp(`\\n@media ${query.replace(/[()]/g, '\\$&')} \\{\\n([\\s\\S]*?)\\n\\}`, 'g'))];
  assert.ok(blocks.length, `nothing for ${query}`);
  return blocks.map(([, body]) => body.replace(/^ {2}/gm, '')).join('\n');
};

test('the styles and the scenes agree about what a phone is', () => {
  // A scene asks for less than 760 pixels, and a zoomed window can be a fraction of one wide
  const widths = [...file('style.css').matchAll(/\(max-width: (7[56][\d.]+)px\)/g)].map(([, width]) => width);
  assert.deepEqual(widths, ['759.98']);
});

test('with everything in one column, what a button changes is still in sight when it is pressed', () => {
  // What a room is for stays at the top of the window while the ship goes by under it
  const card = rule('.tour .slate', media('(max-width: 1180px)'));
  assert.deepEqual([card.position, card.top], ['sticky', '10px']);
  assert.ok(Number(card['z-index']) > 0);
  // The rockets stand over their buttons, and he floats over his; the screen that answers comes after both
  const phone = media('(max-width: 759.98px)');
  assert.deepEqual(['.stage', '.board'].map((part) => rule(part, phone).order), ['1', '2']);
  assert.deepEqual(['.hailer', '.reach', '.guard'].map((part) => rule(part, media('(max-width: 1240px)')).order), ['1', '2', '3']);
  // With JavaScript off there is nothing to press, and every card is out at once
  const plain = file('no-script.css');
  assert.equal(rule('.tour .slate', plain).position, 'relative');
  assert.equal(rule('.card[hidden]', plain).display, 'block');
});

/** What the style sheet says about `selector` in a window of this width: the later rule goes over the earlier one. */
const styled = (selector, width) => {
  const css = file('style.css');
  const within = [...css.matchAll(/\n@media \(max-width: ([\d.]+)px\) \{\n([\s\S]*?)\n\}/g)].filter(([, most]) => width <= Number(most)).map(([, , body]) => body.replace(/^ {2}/gm, ''));
  const said = [css, ...within].filter((sheet) => `\n${sheet}`.includes(`\n${selector} {`)).map((sheet) => rule(selector, sheet));
  return Object.assign({}, ...said);
};

test('on the smallest phones there is still room for every headline, and for the whole of the results', () => {
  /** The least a column takes, in em of what is in it, or of its head where that is the longer one: as Chromium measures Jost. */
  const [CELLS, HEADS] = [4.93 + 3.86 + 4.14, 3.4 + 3.77];
  for (let width = 320; width <= 430; width += 1) {
    const cell = styled('.results th, .results td', width);
    const [, side] = cell.padding.match(/^\d+px (\d+)px/).map(Number);
    const size = parseFloat(cell['font-size'] ?? styled('.results', width)['font-size']);
    const table = CELLS * size + HEADS * parseFloat(styled('.results thead th', width)['font-size']) + side * 10;
    const [, off] = styled('.plan', width)['margin-left'].match(/^-(\d+)px$/).map(Number);
    const [, pad] = styled('.plan', width).padding.match(/^\d+px (\d+)px/).map(Number);
    const room = width - (marginOf(width) - off + pad) * 2;
    assert.ok(size >= 12.5 && table <= room, `the results are ${Math.round(table)} wide, and there are ${room}, in a window of ${width}`);
    // `The whole ship,` is 9.24 em long in Anybody, and stays on one line
    const letters = styled('#ship h2', width)['font-size'].replace(/([\d.]+)vw/g, (_, share) => `${(share * width) / 100}px`);
    const [least, wanted, most] = letters.match(/^clamp\((.*), (.*), (.*)\)$/).slice(1).map((text) => Function(`return ${text.replace(/calc|px/g, '')}`)());
    const line = 9.24 * Math.min(most, Math.max(least, wanted));
    assert.ok(line <= width - marginOf(width) - 12, `the headline is ${Math.round(line)} wide in a window of ${width}`);
  }
});

/** Up to how many pixels a window may be wide for a rule about `selector` that sets `name`. */
const until = (selector, name) => {
  const blocks = [...file('style.css').matchAll(/\n@media \(max-width: ([\d.]+)px\) \{\n([\s\S]*?)\n\}/g)];
  const [found] = blocks.filter(([, , body]) => new RegExp(`\n  ${selector.replace(/[.()[\]]/g, '\\$&')} \\{[^}]*${name}:`).test(`\n${body}`));
  assert.ok(found, `${selector} has the same ${name} in every window`);
  return Number(found[1]);
};

test('in a window as wide as a laptop nothing beside a picture is squeezed', () => {
  // The walls of Mission Control are as wide as what hangs on them, and the screen gives way
  const [, wall, screen, other] = rule('.mission')['grid-template-columns'].match(/^minmax\((\d+)px, 1fr\) minmax\(0, (\d+)px\) minmax\((\d+)px, 1fr\)$/).map(Number);
  assert.ok(wall >= BESIDE * dotOf(1440) && other === wall, `${wall}`);
  const narrowest = until('.mission', 'grid-template-columns') + 1;
  const left = narrowest - marginOf(narrowest) * 2 - 36 - wall * 2;
  assert.ok(left >= 600 && left <= screen, `the screen is ${left} wide in a window of ${narrowest}`);

  // Beside the radio there is room for its headline: `stations` is 5.14 em long in Anybody
  const [, set] = rule('.radiogrid')['grid-template-columns'].match(/^minmax\(0, 1fr\) (\d+)px$/).map(Number);
  for (const width of [until('.radiogrid', 'grid-template-columns') + 1, 1366, 1440, 1680]) {
    const size = Math.min(74, Math.max(38, width * 0.052));
    const room = width - marginOf(width) * 2 - set - size * 5.14;
    assert.ok(room >= 16, `there are ${Math.round(room)} pixels between them in a window of ${width}`);
  }

  // The note for the night lies over the foot of the ball, and never over what is written beside that
  const over = -parseFloat(rule('.nightshift')['margin-top']);
  assert.ok(over > 0 && parseFloat(rule('.more')['padding-bottom']) >= over + 12);
});

test('the styles and the scenes agree about where things are', () => {
  const style = file('style.css');
  const [, least, share, most] = rule(':root')['--edge'].match(/^clamp\((\d+)px, (\d+)vw, (\d+)px\)$/).map(Number);
  for (const width of [320, 390, 700, 1000, 1366]) assert.equal(marginOf(width), Math.min(most, Math.max(least, (width * share) / 100)), width);
  assert.equal(rule('.in')['max-width'], '1296px');
  // On the page that isn't there, the words end above everything that goes on under them
  assert.ok(rule('.lost main').padding.endsWith(` ${ROOM[4]}px`));
  assert.equal(rule('.lost main', media('(max-width: 759.98px)'))['padding-bottom'], `${ROOM[3]}px`);
  // The buttons go with everything else, and not before the dark is there
  assert.match(style, /\[data-gone=true\] \.aim \{ visibility: hidden; transition: visibility 0s 2\.3s; \}/);
});

test('the big screen has a line for each step of a story, and the first one is there to read', () => {
  const tales = [...page.querySelectorAll('.mission [data-told]')];
  assert.deepEqual(tales.map((tale) => tale.dataset.told), Object.keys(TALES));
  for (const tale of tales) assert.equal(tale.querySelectorAll('.ln').length, TALES[tale.dataset.told].lines.length, tale.dataset.told);
  assert.deepEqual(tales.map((tale) => tale.dataset.on), ['true', 'false', 'false']);
  assert.deepEqual([...page.querySelectorAll('[data-tale]')].map((button) => button.dataset.tale), Object.keys(TALES));
  const style = file('style.css');
  for (let step = 1; step <= 8; step += 1) assert.ok(style.includes(`.screen[data-step='${step}'] .ln:nth-child(-n+${step})`), step);
  // What it says at the end is what the app has counted by then
  for (const tale of tales) {
    const { verb, seconds } = TALES[tale.dataset.told];
    const [, past, took] = words(tale.children.at(-1)).match(/^(\w+) for (\d+)s · /);
    assert.equal(past.slice(0, 5), verb.slice(0, 5));
    assert.equal(Number(took), seconds);
  }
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

test('everything in a diff is easy to read, most of all what changed', () => {
  const css = file('style.css');
  const screen = rule('.screen');
  const paint = (value) => value.replace(/^var\(--(.*)\)$/, (_, name) => screen[`--${name}`]);
  /** What the last rule that is about any of these says a thing's `name` is. */
  const said = (name, selectors) => {
    const all = [...css.matchAll(/^(\.[^{\n]*) \{([^}]*)\}/gm)].filter(([, list]) => list.split(', ').some((one) => selectors.includes(one)));
    const [last] = all.flatMap(([, , body]) => body.match(new RegExp(`(?:^|\\s)${name}: ([^;]+);`))?.[1] ?? []).slice(-1);
    return last && paint(last);
  };
  const against = (...pair) => {
    const [dark, light] = pair.map((hex) => luminance(ink(hex))).sort((a, b) => a - b);
    return (light + 0.05) / (dark + 0.05);
  };
  let read = 0;
  for (const piece of page.querySelectorAll('.screen .diff i, .screen .diff b, .screen .diff .no')) {
    const line = ['add', 'del'].find((name) => piece.closest(`.${name}`));
    const kinds = piece.classes();
    const hot = kinds.includes('hot') && line;
    const selectors = kinds.flatMap((kind) => [`.screen .${kind}`, `.diff .${line} .${kind}`, `.diff .${line} .hot.${kind}`]);
    const colour = said('color', hot ? selectors : selectors.filter((one) => !one.includes('.hot'))) ?? screen['--text'];
    const ground = (hot && said('background', [`.diff .${line} .hot`])) || (line && said('background', [`.diff .${line}`])) || screen.background;
    assert.ok(against(colour, ground) >= 4.5, `${against(colour, ground).toFixed(2)} for ${piece.textContent} (${kinds.join(' ')}), ${colour} on ${ground}`);
    read += 1;
  }
  assert.ok(read > 100, `${read}`);
  // And what changed still stands out from the rest of its line
  for (const line of ['add', 'del']) assert.ok(against(said('background', [`.diff .${line} .hot`]), said('background', [`.diff .${line}`])) > 1.2, line);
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
      if (colour === 'ok') assert.match(words(line), /^● Edit\((\w+\.py)\) ?⎿ Updated \1 \((\+\d+){1,3} -\d+\)$/);
    }
    // Nothing else on the screen wears a bullet
    assert.equal([...screen.textContent].filter((c) => c === '●').length, said.length + tools.length);
  }
});

test('a diff adds up to what its header says', () => {
  const count = (diff) => [diff.querySelectorAll('.add').length, diff.querySelectorAll('.del').length];
  const said = (line) => words(line).match(/\(\+(\d+) -(\d+)\)$/).slice(1).map(Number);
  const edits = [...page.querySelectorAll('.diff')].filter((diff) => !diff.classes().includes('dash'));
  assert.equal(edits.length, 3);
  for (const diff of edits) {
    const lines = diff.parentNode.children;
    assert.deepEqual(count(diff), said(lines[lines.indexOf(diff) - 1]));
  }
  // What the prompt shows is what the edit then does
  const [asked, done] = ['askChange', 'change'].map((name) => page.querySelector(`.guard [data-show=${name}] .diff`));
  assert.equal(words(asked), words(done));
});
