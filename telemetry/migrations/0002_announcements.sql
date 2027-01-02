-- Payload v3's machine columns, and the announcements with their answers
-- (docs/distribution/announcements.md). For a database that has `distro` and
-- `os_version` already; a new one comes from `schema.sql` and needs nothing.
--
--   npm run db:migrate          (or db:migrate:local)
--
-- Run it before deploying the worker that uses it: the running one ignores
-- what it doesn't know, while the new one can't file a ping without these.
ALTER TABLE pings ADD COLUMN terminal TEXT NOT NULL DEFAULT '';
ALTER TABLE pings ADD COLUMN install TEXT NOT NULL DEFAULT '';
ALTER TABLE pings ADD COLUMN cpus INTEGER NOT NULL DEFAULT 0;
ALTER TABLE pings ADD COLUMN memory_gb INTEGER NOT NULL DEFAULT 0;
ALTER TABLE pings ADD COLUMN runs_in TEXT NOT NULL DEFAULT '';

CREATE TABLE IF NOT EXISTS announcements (
  id          TEXT PRIMARY KEY NOT NULL,
  kind        TEXT NOT NULL,
  title       TEXT NOT NULL,
  body        TEXT NOT NULL DEFAULT '',
  link        TEXT NOT NULL DEFAULT '',
  options     TEXT NOT NULL DEFAULT '[]',
  multiple    INTEGER NOT NULL DEFAULT 0,
  other       INTEGER NOT NULL DEFAULT 0,
  comment     INTEGER NOT NULL DEFAULT 0,
  systems     TEXT NOT NULL DEFAULT '',
  min_version TEXT NOT NULL DEFAULT '',
  max_version TEXT NOT NULL DEFAULT '',
  created_at  TEXT NOT NULL,
  closes_on   TEXT NOT NULL DEFAULT '',
  closed_at   TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS answers (
  announcement TEXT NOT NULL,
  response     TEXT NOT NULL,
  at           TEXT NOT NULL,
  choices      INTEGER NOT NULL DEFAULT 0,
  text         TEXT NOT NULL DEFAULT '',
  country      TEXT NOT NULL,
  version      TEXT NOT NULL,
  os           TEXT NOT NULL,
  arch         TEXT NOT NULL,
  distro       TEXT NOT NULL DEFAULT '',
  os_version   TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (announcement, response)
);

CREATE INDEX IF NOT EXISTS answers_by_time ON answers (announcement, at);
