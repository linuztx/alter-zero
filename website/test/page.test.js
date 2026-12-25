import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { exists, read, table } from '../testkit/repo.js';
import { luminance } from '../testkit/crest.js';
import { parse } from '../testkit/html.js';
import { AGENTS, COMMANDS, DOMAIN } from '../public/js/facts.js';
import { ink } from '../public/js/pixels.js';
import { Bill, clock, lineFor } from '../public/js/ramen/bill.js';
import { tail } from '../public/js/ramen/closing.js';
import { wordsFor } from '../public/js/ramen/counter.js';
import { CROSSINGS } from '../public/js/ramen/crossings.js';
import { MAKERS, SMALL_PRINT } from '../public/js/ramen/makers.js';
import { gutter } from '../public/js/ramen/noodle.js';
import { COURSES } from '../public/js/ramen/orders.js';
import { SCREEN } from '../public/js/ramen/plates.js';
import { STALL } from '../public/js/ramen/stall.js';
import { JOKES, TOPPINGS } from '../public/js/ramen/toppings.js';
import { BELL_STANDS } from '../testkit/widths.js';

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

test('no phone breaks a word of the command, and hardly any leaves its end on a line of its own', () => {
  const [, least, share, most] = rule('.commands code', media('(max-width: 759.98px)'))['font-size'].match(/^clamp\(([\d.]+)px, ([\d.]+)vw, ([\d.]+)px\)$/).map(Number);
  const [, sides] = rule('.panel').padding.match(/^\d+px (\d+)px/).map(Number);
  /** How many letters go on a line: each is half as wide as it is high. */
  const letters = (width) => Math.floor((width - 2 * gutter({ width }) - 2 * sides) / (Math.min(most, Math.max(least, (width * share) / 100)) / 2));
  const kept = [...page.querySelectorAll('.commands .keep')].map((part) => part.textContent.length);
  const end = 'linuztx/alter-zero/main/install.sh | sh'.length;
  for (let width = 320; width < 760; width += 1) {
    assert.ok(letters(width) >= Math.max(...kept), `a word breaks at ${width}`);
    if (width >= 345) assert.ok(letters(width) >= end, `the end is left alone at ${width}`);
  }
});

test('the results are the README\'s table, version for version', () => {
  const rows = [...page.querySelectorAll('.results tbody tr')].map((row) => row.children.map(words));
  assert.deepEqual(rows, table(README, 'Coding agent').map(([name, version, ...figures]) => [`${name} ${version}`, ...figures]));
});

test('the four kitchens say whose they are to somebody who can\'t see them, and where to read the values', () => {
  const label = page.querySelector('.kits[role=img]').getAttribute('aria-label');
  for (const agent of AGENTS) assert.ok(label.includes(agent), label);
  assert.match(label, /The table below lists every value/);
  const shops = [...page.querySelectorAll('.kits .shop')];
  assert.deepEqual(shops.map((shop) => words(shop.querySelector('.who'))), AGENTS);
  // What stands there before anything has moved
  assert.deepEqual(shops.map((shop) => words(shop.querySelector('.val'))), table(README, 'Coding agent').map(([, , startup]) => startup));
});

test('it says when and on what the agents were measured, as the benchmark\'s own pages do', () => {
  const measured = words(page.querySelector('.measured'));
  assert.match(measured, /21 December 2026/);
  for (const name of ['startup', 'idle-cpu', 'input-latency', 'memory']) assert.match(read(`docs/performance/${name}.md`), /2026-12-21/, name);
  assert.match(measured, /Intel Core i5-13420H/);
  assert.match(read('docs/performance/startup.md'), /Intel Core i5-13420H/);
});

test('every strip on the wall has a card that says what it is, and nothing is in the bowl to begin with', () => {
  const strips = [...page.querySelectorAll('[data-top]')];
  assert.deepEqual(strips.map((strip) => strip.dataset.top).toSorted(), Object.keys(TOPPINGS).toSorted());
  assert.deepEqual([...page.querySelectorAll('[data-card]')].map((card) => card.dataset.card).toSorted(), Object.keys(TOPPINGS).toSorted());
  for (const strip of strips) assert.equal(strip.getAttribute('aria-pressed'), 'false', words(strip));
  // The card of the first is there to read
  assert.deepEqual([...page.querySelectorAll('[data-card]')].map((card) => card.dataset.on), ['true', ...Array(13).fill('false')]);
  assert.equal(page.querySelector('[data-card]').dataset.card, strips[0].dataset.top);
  // Two of the fourteen aren't features, and the card is where it says so
  for (const joke of JOKES) assert.match(words(page.querySelector(`[data-card=${joke}]`)), /^No |Not a feature/);
  const { button, note } = wordsFor(new Set(), false);
  assert.equal(words(page.querySelector('#bowl .after')), `${button} ${note}`);
});

test('the bill is made out for somebody who hasn\'t touched anything yet', () => {
  const bill = new Bill();
  const counts = Object.fromEntries([...page.querySelectorAll('[data-count]')].map((count) => [count.dataset.count, words(count)]));
  assert.deepEqual(counts, { bowls: '0', toppings: '0', cooked: '0', hot: String(bill.hot.count), tickets: '0', burnt: '0', clock: clock(0) });
  assert.equal(words(page.querySelector('[data-hot]')), bill.hot.what);
  assert.equal(words(page.querySelector('[data-line]')), lineFor(bill));
  assert.equal(words(page.querySelector('.bill .sum')), 'Total 0.00');
});

test('there is a strip of the way down between all sections, and the noodle hangs beside each, on the side it came in', () => {
  const parts = page.querySelector('.ramen').querySelectorAll('.gap, section');
  assert.equal(page.querySelectorAll('.gap').length, CROSSINGS.length);
  assert.deepEqual([...parts].map((part) => part.tag), Array.from({ length: CROSSINGS.length * 2 }, (_, i) => (i % 2 ? 'section' : 'div')));
  // The first strip takes it from the right to the left
  const sides = [...page.querySelectorAll('section')].map((section) => section.querySelectorAll('.lane'));
  assert.deepEqual(sides.map((lanes) => lanes.length), sides.map(() => 1));
  assert.deepEqual(sides.map(([lane]) => lane.classes().includes('right')), sides.map((_, i) => i % 2 === 1));
});

// The app's name for a provider, where the page calls it by the name on the bill
const CALLED = { 'Agent Zero API': 'Agent Zero', 'ChatGPT Codex': 'ChatGPT' };

test('there is a button for every provider the app ships with, under how you connect to it', () => {
  const providers = read('providers.toml').split(/^\[providers\.(?=\w+\]$)/m).slice(1);
  const expected = providers.map((text) => {
    const own = text.split(/^\[/m)[0];
    const value = (key) => own.match(new RegExp(`^${key} = "([^"]*)"`, 'm'))?.[1];
    const auth = value('auth');
    const way = !auth ? 'key' : auth === 'optional_key' ? 'own' : /unofficial/.test(value('description')) ? 'odd' : 'sign';
    return `${way}: ${CALLED[value('name')] || value('name')}`;
  });
  const rows = [...page.querySelectorAll('[data-way]')].flatMap((row) => [...row.querySelectorAll('[data-ticket]')].map((button) => ({ row, button })));
  assert.deepEqual(rows.map(({ row, button }) => `${row.dataset.way}: ${words(button)}`).toSorted(), expected.toSorted());
  for (const { row, button } of rows) {
    const { name, way, colour } = MAKERS[button.dataset.ticket];
    assert.deepEqual([words(button), row.dataset.way], [name, way]);
    assert.equal(rule(`[data-ticket=${button.dataset.ticket}]`)['--c'], colour, name);
  }
  assert.equal(rows.length, Object.keys(MAKERS).length);
  // The ticket that is out when somebody comes by is for the button that is lit
  const [lit, ...others] = rows.filter(({ button }) => button.getAttribute('aria-pressed') === 'true').map(({ button }) => MAKERS[button.dataset.ticket]);
  assert.deepEqual(others, []);
  assert.deepEqual(['name', 'how', 'small'].map((part) => words(page.querySelector(`.stub [data-${part}]`))), [lit.name, lit.how, SMALL_PRINT[lit.way]]);
});

test('the stove has a heat for each of the app\'s permission modes, most careful first, and its default is on', () => {
  const source = read('src/permission.rs').match(/pub enum PermissionMode \{([\s\S]*?)\n\}/)[1];
  const modes = [...source.matchAll(/^ {4}(\w+),$/gm)].map(([, mode]) => mode);
  const choices = [...page.querySelectorAll('[data-mode]')];
  assert.deepEqual(choices.map((choice) => words(choice.querySelector('b'))), modes);
  const [, usual] = source.match(/#\[default\]\n\s+(\w+),/);
  const pressed = choices.filter((choice) => choice.getAttribute('aria-pressed') === 'true');
  assert.deepEqual(pressed.map((choice) => choice.dataset.mode), [usual.toLowerCase()]);
  assert.equal(words(pressed[0].querySelector('em')), 'the usual');
  // What it says under each dish at that heat
  assert.deepEqual([...page.querySelectorAll('[data-dish] [data-held]')].map((held) => [held.dataset.held, words(held)]), [['0', 'he may'], ['0', 'he may'], ['1', 'cat checks'], ['1', 'cat checks']]);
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
  assert.ok(words(prompts.askChange).includes('Do you want to make this edit to menu.py?'));
  says('Do you want to make this edit to §?');
  assert.deepEqual(options(prompts.askChange), ['Yes', 'Yes, allow all edits during this session (shift+tab)', 'No']);
  says('Yes, allow all edits during this session (shift+tab)');
  assert.match(words(prompts.askChange), /Esc to cancel · Tab to amend$/);

  const guard = words(page.querySelector('.guard'));
  for (const [shown, said] of [['User rejected edit to menu.py', 'User rejected edit to §'], ['User rejected command', 'User rejected command']]) {
    assert.ok(guard.includes(shown));
    says(said);
  }
  assert.match(guard, /Denied by auto mode classifier ?Reason: It would delete everything/);
  assert.ok(read('src/llm/agent.rs').includes('"Denied by auto mode classifier"'));
});

test('the cron line is the one in the guide, and its flags are the app\'s', () => {
  const listing = page.querySelector('#hands .cron');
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
  assert.deepEqual(commands, ['/goal', '/secrets', '/resume', '/skills', '/mcp', '/hooks', '/mascot', '/login', '/model']);
  for (const command of commands) assert.ok(guide.includes(`\`${command}\``) || guide.includes(`\`${command} `), command);
  const keys = [...page.querySelectorAll('kbd.chip')].map(words);
  assert.deepEqual(keys, ['Esc Esc', 'Ctrl+B', 'Ctrl+O', 'Ctrl+D', 'Shift+Tab']);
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
  const [, body] = css.match(new RegExp(`(?:^|\\n)${selector.replace(/[.()[\]]/g, '\\$&')} \\{([^}]*)\\}`)) || [];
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
  // The ticket stays at the top of the window while the buttons of the machine go by, and lies on top of it
  const phone = media('(max-width: 759.98px)');
  const side = rule('.side', phone);
  assert.deepEqual([side.position, side.top], ['sticky', '8px']);
  assert.ok(Number(side['z-index']) > 0);
  assert.equal(rule('.machine', phone).order, '1');
  // With JavaScript off there is nothing to press, and every card is out at once
  const plain = file('no-script.css');
  assert.equal(rule('.side', plain).position, 'static');
  assert.equal(rule('.card', plain).display, 'block');
});

/** How much of the street there is before the stall on the page that isn't there, in dots. */
const STREET = Number(file('js/lost.js').match(/^const STREET = (\d+);$/m)?.[1]);

test('the styles and the scenes agree about where things are', () => {
  const style = file('style.css');
  const pixels = (value) => Number(value.match(/^(-?[\d.]+)px$/)[1]);
  // The margin that the noodle hangs in is the page's own
  const [, least, share, most] = rule(':root')['--edge'].match(/^clamp\((\d+)px, (\d+)vw, (\d+)px\)$/).map(Number);
  for (const width of [320, 390, 700, 1000, 1440, 2560]) assert.equal(gutter({ width }), Math.min(most, Math.max(least, (width * share) / 100)), width);
  // The last lane ends where the picture has the noodle begin: at the top of the window's own strip above the foot
  const below = (sheet) => -pixels((rule('.last', sheet).bottom ?? rule('.last', sheet)['margin-bottom']));
  const between = media('(max-width: 1310px)');
  const phone = media('(max-width: 759.98px)');
  for (const [width, sheet] of [[1440, style], [1000, between], [390, phone]]) assert.equal(tail({ width }), pixels(rule('.dawn .lane', sheet).bottom) + below(sheet), width);
  // The case round the television is as thick as it is painted, and its aerial stands above it
  const { side, foot, aerial } = SCREEN;
  assert.equal(rule('.tv').padding, `${side * 4}px ${side * 4}px ${foot * 4}px`);
  assert.equal(rule('.tv .case').top, `${-aerial * 4}px`);
  assert.equal(rule('.tv', phone).padding, `${side * 3}px ${side * 3}px ${foot * 3 + 2}px`);
  assert.equal(rule('.tv .case', phone).top, `${-aerial * 3}px`);
  // On a phone what the bell says stands above its button, both on the street in front of the stall
  const bell = rule('.bell', phone);
  assert.deepEqual([bell.bottom, bell.gap], [`${BELL_STANDS.bottom}px`, `${BELL_STANDS.gap}px`]);
  // On the page that isn't there, the words end above the roof of the stall
  const tall = STALL.roof + STREET;
  assert.ok(Number(rule('.lost main').padding.match(/(\d+)px$/)[1]) > tall * 4);
  assert.ok(pixels(rule('.lost main', phone)['padding-bottom']) > tall * 3);
});

test('the television has a line for each step of an order, and shows the last of the first one', () => {
  const lines = (tale) => page.querySelector(`[data-tale=${tale}]`).children.filter((line) => line.classes().includes('ln')).length;
  assert.deepEqual(['cent', 'tour', 'tip'].map(lines), [COURSES.cent.lines.length, COURSES.tour.lines.length, COURSES.tip.lines.length + COURSES.tipped.lines.length]);
  assert.deepEqual([...page.querySelectorAll('.tale[data-on=true]')].map((tale) => tale.dataset.tale), ['cent']);
  assert.equal(page.querySelector('.tv .screen').dataset.step, String(lines('cent')));
  const style = file('style.css');
  for (let step = 1; step <= 8; step += 1) assert.ok(style.includes(`.screen[data-step='${step}'] .ln:nth-child(-n+${step})`), step);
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
      const [head, result] = words(line).split(/ ?⎿ /);
      const colour = /^Waiting…$/.test(result) ? 'dim' : /rejected|Denied/.test(result) ? 'minus' : 'ok';
      assert.deepEqual(bullet(line), [colour], words(line));
      if (colour === 'ok' && !/questions:$/.test(head)) assert.match(words(line), /^● Edit\((\w+\.py)\) ?⎿ Updated \1 \((\+\d+){1,3} -\d+\)$/);
    }
    // Nothing else on the screen wears a bullet
    assert.equal([...screen.textContent].filter((c) => c === '●').length, said.length + tools.length);
  }
  // So does what the visitor answered, as the app puts it
  const [, headline] = read('src/ask.rs').match(/ANSWERED_HEADLINE: &str = "([^"]+)"/);
  assert.ok(words(page.querySelector('.tv')).includes(`● ${headline}`));
});

test('a diff adds up to what its header says', () => {
  const count = (diff) => [diff.querySelectorAll('.add').length, diff.querySelectorAll('.del').length];
  const said = (line) => words(line).match(/\(\+(\d+) -(\d+)\)$/).slice(1).map(Number);
  const edits = [...page.querySelectorAll('.diff')].filter((diff) => !diff.querySelectorAll('[data-answer]').length && !diff.classes().includes('dash'));
  assert.equal(edits.length, 2);
  for (const diff of edits) {
    const lines = diff.parentNode.children;
    assert.deepEqual(count(diff), said(lines[lines.indexOf(diff) - 1]));
  }
  // The tip comes out differently for each answer
  const tale = page.querySelector('[data-tale=tip]');
  const header = [...tale.querySelectorAll('.tool')].find((line) => words(line).includes('Edit('));
  const removed = Number(words(header).match(/ -(\d+)\)$/)[1]);
  for (const answer of ['whole', 'food', 'fixed']) {
    const [added] = [...header.querySelectorAll(`[data-answer=${answer}]`)].map((part) => Number(words(part).slice(1)));
    assert.deepEqual(count(tale.querySelector(`.diff [data-answer=${answer}]`)), [added, removed], answer);
  }
  // What the prompt shows is what the edit then does
  const [asked, done] = ['askChange', 'change'].map((name) => page.querySelector(`.guard [data-show=${name}] .diff`));
  assert.equal(words(asked), words(done));
});
