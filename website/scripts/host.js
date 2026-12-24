// Answers a request the way the host does: the files in public/, under the rules
// in its _headers and _redirects. The preview serves with it, and the tests ask
// it what a visitor would get. See docs/distribution/website.md *Hosting*.
import { readFileSync, readdirSync } from 'node:fs';
import { extname, join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const TYPES = {
  '.css': 'text/css; charset=utf-8',
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.txt': 'text/plain; charset=utf-8',
  '.webp': 'image/webp',
  '.woff2': 'font/woff2',
};

/** Files that tell the host what to do, and that it never serves. */
const RULES = ['_headers', '_redirects'];

export class Host {
  constructor(folder) { this.folder = fileURLToPath(folder); }

  /** Every file a visitor can ask for, as its path in the folder. */
  files() {
    return readdirSync(this.folder, { recursive: true, withFileTypes: true })
      .filter((entry) => entry.isFile() && !RULES.includes(entry.name))
      .map((entry) => relative(this.folder, join(entry.parentPath, entry.name)).split(sep).join('/'));
  }

  /** The status, headers and body that come back for a whole address. */
  answer(address) {
    const { hostname, pathname } = new URL(address);
    const redirect = redirects(this.read('_redirects')).find(({ from }) => from === pathname);
    if (redirect) return { status: redirect.status, headers: { location: redirect.to }, body: '' };

    const asked = pathname === '/' ? 'index.html' : decode(pathname.slice(1));
    // Looked up rather than opened, so no path leads out of the folder
    const found = this.files().includes(asked);
    const name = found ? asked : '404.html';
    const headers = { 'cache-control': 'public, max-age=0, must-revalidate', 'content-type': TYPES[extname(name)] };
    for (const { pattern, set } of headerRules(this.read('_headers'))) {
      if (pattern.test(pathname) || pattern.test(`https://${hostname}${pathname}`)) Object.assign(headers, set);
    }
    return { status: found ? 200 : 404, headers, body: this.read(name) };
  }

  read(name) { return readFileSync(join(this.folder, name)); }
}

/** The path as it was typed, or nothing we have if it isn't one. */
function decode(path) {
  try {
    return decodeURIComponent(path);
  } catch {
    return '';
  }
}

const lines = (text) => String(text).split('\n').filter((line) => line.trim() && !line.startsWith('#'));

const redirects = (text) => lines(text).map((line) => {
  const [from, to, status = 302] = line.trim().split(/\s+/);
  return { from, to, status: Number(status) };
});

/** Blocks of an address, and under it the headers that its answers get. */
function headerRules(text) {
  const rules = [];
  for (const line of lines(text)) {
    if (/^\S/.test(line)) rules.push({ pattern: matcher(line.trim()), set: {} });
    else {
      const [, name, value] = line.match(/^\s+([\w-]+):\s*(.*)$/);
      rules.at(-1).set[name.toLowerCase()] = value;
    }
  }
  return rules;
}

/** In a rule's address `*` is anything at all, and `:name` one part of a path or of a host's name. */
const matcher = (address) => new RegExp(`^${address
  .replace(/[.?+^$()[\]{}|\\]/g, '\\$&')
  .replace(/\*/g, '.*')
  .replace(/:[a-z]\w*/gi, '[^/.]+')}$`);
