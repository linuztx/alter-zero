-- The Alter Zero telemetry database: the pings (docs/distribution/telemetry.md)
-- and the announcements with their answers (docs/distribution/announcements.md).
-- The two halves share no key: nothing ties an answer to an install.
--
--   npm run db:init          a new database, from this file
--   npm run db:migrate       an existing one, from migrations/

-- One row per install per UTC day, whatever the client does — the primary key
-- is the dedup, and the worker's `ON CONFLICT(day, id) DO UPDATE` refreshes the
-- row on the day's second ping (the one an update sends), so it says what the
-- install is on now.
CREATE TABLE IF NOT EXISTS pings (
  day     TEXT NOT NULL,  -- the UTC date the ping ARRIVED (YYYY-MM-DD), by the server's clock
  id      TEXT NOT NULL,  -- the install's anonymous id: 32 lowercase hex characters
  country TEXT NOT NULL,  -- ISO 3166-1 alpha-2 from the edge (request.cf.country); 'ZZ' when it had none
  version TEXT NOT NULL,  -- the app version the ping named
  os      TEXT NOT NULL,  -- std::env::consts::OS
  arch    TEXT NOT NULL,  -- std::env::consts::ARCH
  distro  TEXT NOT NULL DEFAULT '',  -- the Linux distribution's os-release ID; '' off Linux, and from any client older than payload v2
  os_version TEXT NOT NULL DEFAULT '',  -- the platform's own version: the distribution's VERSION_ID, or macOS's ProductVersion; '' when it names none
  -- The machine, from payload v3 on; '' or 0 from an older client.
  terminal  TEXT NOT NULL DEFAULT '',  -- the terminal's name from the client's fixed list, or 'other'
  install   TEXT NOT NULL DEFAULT '',  -- how the app was installed: npm, script, aur, docker, source, …
  cpus      INTEGER NOT NULL DEFAULT 0,  -- cores, rounded to a power of two by the client
  memory_gb INTEGER NOT NULL DEFAULT 0,  -- memory, rounded the same way
  runs_in   TEXT NOT NULL DEFAULT '',  -- 'container', 'ssh', 'wsl', joined by '+' in that order; '' for none of them
  PRIMARY KEY (day, id)
);

-- "New installs" and "installs seen" walk the ids; the primary key already
-- serves every per-day query.
CREATE INDEX IF NOT EXISTS pings_by_id ON pings (id, day);

-- What the maintainer has said, and to whom.
CREATE TABLE IF NOT EXISTS announcements (
  id          TEXT PRIMARY KEY NOT NULL,  -- 12 characters of [a-z0-9]
  kind        TEXT NOT NULL,  -- note, yes_no, poll or text
  title       TEXT NOT NULL,
  body        TEXT NOT NULL DEFAULT '',
  link        TEXT NOT NULL DEFAULT '',  -- https only
  options     TEXT NOT NULL DEFAULT '[]',  -- the answers to choose from, a JSON array
  multiple    INTEGER NOT NULL DEFAULT 0,  -- a poll that takes more than one
  other       INTEGER NOT NULL DEFAULT 0,  -- a poll that takes "something else" in words
  comment     INTEGER NOT NULL DEFAULT 0,  -- words may be added to an answer
  systems     TEXT NOT NULL DEFAULT '',  -- linux, macos, windows, joined by ','; '' for everyone
  min_version TEXT NOT NULL DEFAULT '',
  max_version TEXT NOT NULL DEFAULT '',
  created_at  TEXT NOT NULL,  -- when it was published, as an ISO instant
  closes_on   TEXT NOT NULL DEFAULT '',  -- its last UTC day; '' until it is closed by hand
  closed_at   TEXT NOT NULL DEFAULT ''  -- when it was closed by hand; '' while it isn't
);

-- One row per person per announcement. `response` is drawn by the app for this
-- announcement alone and is never the install id, so changing an answer
-- changes this row and no two rows can be tied to one person.
CREATE TABLE IF NOT EXISTS answers (
  announcement TEXT NOT NULL,
  response     TEXT NOT NULL,  -- 32 lowercase hex characters
  at           TEXT NOT NULL,  -- when it arrived or last changed, as an ISO instant
  choices      INTEGER NOT NULL DEFAULT 0,  -- a bit per answer, the lowest for the first
  text         TEXT NOT NULL DEFAULT '',  -- a comment, a reply, or the words for "something else"
  country      TEXT NOT NULL,  -- from the edge, as a ping's is
  version      TEXT NOT NULL,
  os           TEXT NOT NULL,
  arch         TEXT NOT NULL,
  distro       TEXT NOT NULL DEFAULT '',
  os_version   TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (announcement, response)
);

CREATE INDEX IF NOT EXISTS answers_by_time ON answers (announcement, at);
