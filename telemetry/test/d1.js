// A D1 stand-in over Node's own SQLite, running the real schema, for the
// routes whose answer is the database's (docs/distribution/announcements.md):
// a tally over `json_each` or an upsert is only proved by the engine.
import { readFileSync } from 'node:fs';

const sqlite = await import('node:sqlite').then((m) => m, () => null);

/** Why a test over it is skipped, or `false` where this Node has SQLite. */
export const NO_SQLITE = sqlite === null && 'node:sqlite is not available on this Node';

export function realDb() {
  const db = new sqlite.DatabaseSync(':memory:');
  db.exec(readFileSync(new URL('../schema.sql', import.meta.url), 'utf8'));
  const plain = (rows) => rows.map((row) => ({ ...row }));
  const statement = (sql, args = []) => ({
    bind: (...next) => statement(sql, next),
    run: async () => ({ success: true, meta: { changes: db.prepare(sql).run(...args).changes } }),
    all: async () => ({ results: plain(db.prepare(sql).all(...args)) }),
    first: async () => plain(db.prepare(sql).all(...args))[0] ?? null,
  });
  return {
    db,
    rows: (sql, ...args) => plain(db.prepare(sql).all(...args)),
    prepare: (sql) => statement(sql),
    batch: async (statements) => Promise.all(statements.map((s) => s.all())),
  };
}

/** An environment whose limiter admits everything, over `db`. */
export const openEnv = (db, extra = {}) => ({
  DB: db,
  DASHBOARD_TOKEN: 's3cret',
  RATE_LIMIT_SECRET: '11'.repeat(32),
  PING_RATE_LIMITER: { async limit() { return { success: true }; } },
  ...extra,
});
