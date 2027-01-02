-- Brings a database made before announcements (payload v2) up to date:
-- the payload-v3 columns on `pings`, and the two announcement tables
-- (`docs/distribution/announcements.md`, `docs/distribution/telemetry.md`).
--
--   npm run db:migrate          (or db:migrate:local)
--
-- Run it BEFORE deploying the worker that came with it: that worker writes
-- these columns on every ping. The worker it replaces doesn't mind them.
-- Running it twice is a "duplicate column name" error and nothing worse.
ALTER TABLE pings ADD COLUMN install TEXT NOT NULL DEFAULT '';
ALTER TABLE pings ADD COLUMN terminal TEXT NOT NULL DEFAULT '';
ALTER TABLE pings ADD COLUMN wsl INTEGER NOT NULL DEFAULT 0;
ALTER TABLE pings ADD COLUMN container INTEGER NOT NULL DEFAULT 0;
ALTER TABLE pings ADD COLUMN ssh INTEGER NOT NULL DEFAULT 0;
ALTER TABLE pings ADD COLUMN cores INTEGER NOT NULL DEFAULT 0;
ALTER TABLE pings ADD COLUMN memory_gb INTEGER NOT NULL DEFAULT 0;

-- What the author tells or asks everyone (docs/distribution/announcements.md).
CREATE TABLE IF NOT EXISTS announcements (
  id          TEXT PRIMARY KEY,           -- 16 random hex characters
  kind        TEXT NOT NULL,              -- notice, yes_no, choice, choices, rating, text
  title       TEXT NOT NULL,
  body        TEXT NOT NULL DEFAULT '',
  options     TEXT NOT NULL DEFAULT '[]', -- the choices, a JSON array an answer's picks index into
  reply       INTEGER NOT NULL DEFAULT 0, -- 1 when it takes a written reply
  os          TEXT NOT NULL DEFAULT '',   -- the systems it is for, comma-separated; '' for all
  min_version TEXT NOT NULL DEFAULT '',   -- the oldest app version it is for; '' for all
  ends        TEXT NOT NULL,              -- the last UTC day it is shown
  status      TEXT NOT NULL,              -- draft, live, ended
  created     TEXT NOT NULL,
  published   TEXT NOT NULL DEFAULT ''    -- the UTC day it went live
);

-- One row per person per announcement. `id` is random, made by the app for
-- that one announcement: never the install id in `pings`, so an answer can't
-- be joined to anyone's daily pings or to their answers elsewhere.
CREATE TABLE IF NOT EXISTS answers (
  announcement TEXT NOT NULL,
  id           TEXT NOT NULL,
  day          TEXT NOT NULL,              -- the UTC day it arrived, by the server's clock
  picks        TEXT NOT NULL DEFAULT '[]', -- the choices picked, by their place
  text         TEXT NOT NULL DEFAULT '',   -- the written reply
  country      TEXT NOT NULL,
  version      TEXT NOT NULL,
  os           TEXT NOT NULL,
  arch         TEXT NOT NULL,
  distro       TEXT NOT NULL DEFAULT '',
  os_version   TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (announcement, id)
);
