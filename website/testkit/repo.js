// Reads the repository the site is part of, so a test can hold the page to it.
// See docs/distribution/website.md *Facts live once*.
import { existsSync, readFileSync } from 'node:fs';

const ROOT = new URL('../../', import.meta.url);

export const exists = (path) => existsSync(new URL(path, ROOT));
export const read = (path) => readFileSync(new URL(path, ROOT), 'utf8');

/** The rows of the first Markdown table whose heading row starts with `heading`, bold marks and links taken off. */
export function table(markdown, heading) {
  const lines = markdown.split('\n');
  const start = lines.findIndex((line) => line.startsWith(`| ${heading} |`));
  if (start < 0) throw new Error(`no table headed "${heading}"`);
  const rows = [];
  for (let i = start + 2; lines[i]?.startsWith('|'); i += 1) {
    rows.push(lines[i].slice(1, -1).split('|').map(plain));
  }
  return rows;
}

const plain = (cell) => cell.replace(/\*\*/g, '').replace(/\[([^\]]*)\]\([^)]*\)/g, '$1').trim();
