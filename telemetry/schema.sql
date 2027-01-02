-- The Alter Zero telemetry table (docs/distribution/telemetry.md): one row per install per
-- UTC day, whatever the client does — the primary key is the dedup, and the
-- worker's `ON CONFLICT(day, id) DO UPDATE` refreshes the row on the day's
-- second ping (the one an update sends), so it says what the install is on now.
--
--   npx wrangler d1 execute alter-zero-telemetry --remote --file=schema.sql
CREATE TABLE IF NOT EXISTS pings (
  day     TEXT NOT NULL,  -- the UTC date the ping ARRIVED (YYYY-MM-DD), by the server's clock
  id      TEXT NOT NULL,  -- the install's anonymous id: 32 lowercase hex characters
  country TEXT NOT NULL,  -- ISO 3166-1 alpha-2 from the edge (request.cf.country); 'ZZ' when it had none
  version TEXT NOT NULL,  -- the app version the ping named
  os      TEXT NOT NULL,  -- std::env::consts::OS
  arch    TEXT NOT NULL,  -- std::env::consts::ARCH
  distro  TEXT NOT NULL DEFAULT '',  -- the Linux distribution's os-release ID; '' off Linux, and from any client older than payload v2
  os_version TEXT NOT NULL DEFAULT '',  -- the platform's own version: the distribution's VERSION_ID, or macOS's ProductVersion; '' when it names none
  install    TEXT NOT NULL DEFAULT '',  -- how the app was installed (script, npm, cargo, aur, ...); '' from any client older than payload v3
  terminal   TEXT NOT NULL DEFAULT '',  -- the terminal program's name, from a fixed list; 'other' for one not on it
  wsl        INTEGER NOT NULL DEFAULT 0,  -- 1 when it runs in WSL, a container, or over SSH
  container  INTEGER NOT NULL DEFAULT 0,
  ssh        INTEGER NOT NULL DEFAULT 0,
  cores      INTEGER NOT NULL DEFAULT 0,  -- processor count, rounded down to a power of two; 0 when unknown
  memory_gb  INTEGER NOT NULL DEFAULT 0,  -- memory, rounded to a power of two in GB; 0 when unknown
  PRIMARY KEY (day, id)
);

-- "New installs" and "installs seen" walk the ids; the primary key already
-- serves every per-day query.
CREATE INDEX IF NOT EXISTS pings_by_id ON pings (id, day);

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
