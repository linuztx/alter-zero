// D1's own methods over Node's SQLite, built from the real `schema.sql`, for
// the tests and the local preview: a statement that is wrong there is wrong
// here. `node:sqlite` is unflagged since Node 22.13; without it the tests that
// need a database say they were skipped.
import { readFileSync } from 'node:fs';

const sqlite = await import('node:sqlite').then((module) => module, () => null);

export const NEEDS_SQLITE = { skip: sqlite === null && 'node:sqlite is not available on this Node' };

export const sql = (name) => readFileSync(new URL(`../${name}`, import.meta.url), 'utf8');

/** A database made by running `files`, with D1's own methods over it. */
export function database(...files) {
  const raw = new sqlite.DatabaseSync(':memory:');
  for (const file of files.length ? files : ['schema.sql']) raw.exec(sql(file));
  const statement = (text, args = []) => ({
    bind: (...values) => {
      // D1 refuses these at run time; node:sqlite would take one of them.
      for (const value of values) {
        if (value === undefined || typeof value === 'boolean') throw new TypeError(`D1 can't bind ${value}`);
      }
      return statement(text, values);
    },
    // Null-prototype rows would fail a strict comparison on the prototype.
    async all() { return { success: true, results: raw.prepare(text).all(...args).map((row) => ({ ...row })) }; },
    async first() { return (await this.all()).results[0] ?? null; },
    async run() { return { success: true, meta: { changes: Number(raw.prepare(text).run(...args).changes) } }; },
  });
  return {
    raw,
    rows: (text) => raw.prepare(text).all().map((row) => ({ ...row })),
    prepare: (text) => statement(text),
    async batch(statements) {
      const results = [];
      for (const one of statements) results.push(await one.all());
      return results;
    },
  };
}
