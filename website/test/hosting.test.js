import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { exists } from '../testkit/repo.js';
import { parse } from '../testkit/html.js';
import { Host } from '../scripts/host.js';
import { DOMAIN, SCRIPTS } from '../public/js/facts.js';

const SITE = new URL('../', import.meta.url);
const host = new Host(new URL('public/', SITE));
const get = (path, origin = `https://${DOMAIN}`) => host.answer(origin + path);

test('a page may load our own files and nothing else', () => {
  for (const path of ['/', '/404.html', '/no/such/place']) {
    const policy = Object.fromEntries(get(path).headers['content-security-policy'].split('; ').map((rule) => rule.split(/ (.*)/)));
    assert.equal(policy['default-src'], "'none'");
    for (const [rule, allowed] of Object.entries(policy)) assert.match(allowed, /^'(self|none)'$/, rule);
    // What default-src does not cover
    for (const rule of ['base-uri', 'form-action', 'frame-ancestors']) assert.equal(policy[rule], "'none'", rule);
    assert.equal(get(path).headers['x-content-type-options'], 'nosniff');
  }
});

test('the short install addresses lead to the scripts in the repository', () => {
  for (const script of ['install.sh', 'install.ps1']) {
    const { status, headers } = get(`/${script}`);
    // Not a permanent one: a browser would never ask again
    assert.equal(status, 302);
    assert.equal(headers.location, `${SCRIPTS}/${script}`);
    assert.ok(exists(script));
  }
});

test('only the fonts are kept without asking, since only their files never change', () => {
  for (const name of host.files()) {
    const cache = get(`/${name}`).headers['cache-control'];
    if (name.endsWith('.woff2')) assert.match(cache, /max-age=31536000, immutable/, name);
    else assert.equal(cache, 'public, max-age=0, must-revalidate', name);
  }
});

test('the address before the domain is kept out of search results', () => {
  assert.equal(get('/', 'https://alter-zero.example.workers.dev').headers['x-robots-tag'], 'noindex');
  assert.equal(get('/').headers['x-robots-tag'], undefined);
});

test('every file goes out as what it is', () => {
  const types = { '/': 'text/html; charset=utf-8', '/style.css': 'text/css; charset=utf-8', '/js/main.js': 'text/javascript; charset=utf-8' };
  for (const [path, type] of Object.entries(types)) {
    const { status, headers, body } = get(path);
    assert.deepEqual([status, headers['content-type']], [200, type]);
    assert.ok(body.length > 100);
  }
  for (const name of host.files()) assert.ok(get(`/${name}`).headers['content-type'], name);
});

test('anything else is the 404 page, and nothing outside public/ is ever served', () => {
  const missing = get('/no/such/place');
  assert.equal(missing.status, 404);
  assert.match(String(missing.body), /Nothing lives down here/);
  const paths = ['/../package.json', '/%2e%2e/package.json', '/..%2fpackage.json', '/..%5cpackage.json', '/%', '/js', '/js/', '/_headers', '/_redirects'];
  for (const path of paths) assert.equal(get(path).status, 404, path);
});

test('the page is light enough for a phone on a train', () => {
  const page = parse(String(get('/').body));
  const first = ['/', ...page.querySelectorAll('script').map((script) => script.getAttribute('src'))];
  for (const link of page.querySelectorAll('link')) {
    if (['stylesheet', 'preload', 'modulepreload'].includes(link.getAttribute('rel'))) first.push(link.getAttribute('href'));
  }
  const size = (path) => get(path).body.length;
  const kilobytes = first.reduce((sum, path) => sum + size(path), 0) / 1024;
  // Before the host compresses it, and without the picture, which waits until it is scrolled to
  assert.ok(kilobytes < 320, `${Math.round(kilobytes)} KB to open`);
  for (const picture of page.querySelectorAll('img')) {
    assert.equal(picture.getAttribute('loading'), 'lazy');
    assert.ok(size(picture.getAttribute('src')) < 200 * 1024);
  }
});

test('it is deployed as files and nothing more, with its own 404 page', () => {
  const config = readFileSync(new URL('wrangler.toml', SITE), 'utf8');
  assert.match(config, /^directory = "\.\/public"$/m);
  assert.match(config, /^not_found_handling = "404-page"$/m);
  assert.doesNotMatch(config, /^main\b/m);
  assert.ok(config.includes(`"${DOMAIN}"`));
});

test('each typeface comes with its licence', () => {
  const fonts = host.files().filter((name) => name.startsWith('fonts/'));
  const faces = new Set(fonts.filter((name) => name.endsWith('.woff2')).map((name) => name.match(/fonts\/(\w+)/)[1]));
  assert.equal(faces.size, 3);
  for (const face of faces) {
    const licence = fonts.find((name) => name.startsWith(`fonts/${face}`) && name.endsWith('.txt'));
    assert.match(String(get(`/${licence}`).body), /SIL OPEN FONT LICENSE Version 1\.1/, face);
  }
});
