# Telemetry — counting users by day and country

**One anonymous ping a day per install**, so the project can answer three
questions and nothing else: *how many people ran Alter Zero today?*, *where in
the world are they?* and *what does it have to run well on?* The client side is
a couple of hundred bytes of JSON sent once a day from a background thread
after the first frame; the server side is a Cloudflare Worker over a D1 table
that notes the **country** the connection came from (never the address) and
serves a small website. Both halves live in this repository — the client in
`src/telemetry.rs`, `src/telemetry/machine.rs` and `src/tui/telemetry.rs`, the
collector in `telemetry/` — because a ping with nothing listening is just a
request that fails quietly, and the collector is the half a "usage counter" is
most often missing.

The design is Homebrew's / Next.js's / Astro's: **opt-out, anonymous,
disclosed before it says anything new, off with one setting or one variable,
and honouring `DO_NOT_TRACK`.** What follows is exactly what is sent, what is
deliberately not, how the two halves agree, and how to deploy the collector.

This file is the *design*. The **user-facing statement** — what leaves a
user's machine, how to turn it off, what the server keeps, and how to verify
any of it — is `TELEMETRY.md` at the repository root, which is where the
app's own notice sends people. The README carries none of it by
design — a privacy statement is a document someone goes looking for, not a
section they scroll past. Change one of the two and re-read the other: they
describe the same feature to two different readers.

## What is sent

One `POST` to the collector, body `application/json`, once per UTC day per
install — and once more on the day the install is updated, since the version
is one of the fields (*When it is sent*):

```json
{"v":3,"id":"6f1c2a4d9e0b7c3a5f8e1d2c4b6a7980","version":"0.26.0","os":"linux","arch":"x86_64","distro":"ubuntu","os_version":"24.04","terminal":"kitty","install":"npm","cpus":8,"memory_gb":16,"runs_in":["ssh"]}
```

| field | what it is | why |
|---|---|---|
| `v` | the payload version, `3` | so a future shape can be told from this one; the collector still accepts `1` and `2` |
| `id` | the **install id** — 16 random bytes as 32 hex characters, minted once and kept in `telemetry.json` | "how many people" needs to tell two launches by one person from two people; a random id does that without identifying anyone. It is not derived from anything about the machine — no MAC, no hostname, no user name — so it cannot be reversed into one, and deleting the file mints a new one |
| `version` | `CARGO_PKG_VERSION` | which versions are still out there |
| `os`, `arch` | `std::env::consts::OS` / `ARCH` | which platforms to build for |
| `distro` | the Linux distribution's os-release `ID` — **Linux only**, and absent from the body entirely elsewhere | which distributions to test and package for (below) |
| `os_version` | the version of whatever `distro`/`os` names: the distribution's `VERSION_ID`, or macOS's `ProductVersion`. Absent when the platform names none | which versions to build against — glibc, SDK floor (below) |
| `terminal` | the terminal the app is drawn by: a name from `telemetry::machine`'s list, or `other` | where to fix a drawing bug first (*The machine*) |
| `install` | how the app got there: `npm`, `pnpm`, `yarn`, `bun`, `script`, `aur`, `docker`, `cargo`, `source` or `other` | which ways in people use |
| `cpus`, `memory_gb` | cores and gigabytes, each rounded to a power of two. `memory_gb` is absent on Windows | how small a machine the app has to run well on |
| `runs_in` | which of `container`, `ssh`, `wsl`, in that order; absent for none of them | what explains a clipboard, a browser or a sandbox that isn't there |

### The platform

`os: "linux"` answers "should we ship a Linux build" and nothing after it.
`distro` and `os_version` answer the next question — Debian-family or Arch,
which glibc, which macOS SDK floor — and between them they read **two lines
of two files**:

| platform | file | keys |
|---|---|---|
| Linux | `/etc/os-release`, then `/usr/lib/os-release` (systemd's search order) | `ID`, `VERSION_ID` |
| macOS | `/System/Library/CoreServices/SystemVersion.plist` | `ProductVersion` |
| Windows | — | neither |

Five decisions are worth stating, because each of them is where these fields
could have gone wrong:

- **The machine-readable keys, never the display ones.** `ubuntu` + `24.04`,
  not `Ubuntu 22.04.3 LTS (Jammy Jellyfish)`: `PRETTY_NAME` and `VERSION` are
  free text that would make the column ungroupable, and macOS's
  `ProductBuildVersion` (`24D70`) is a build id, not a version anyone reads.
  `telemetry::os_release_value` matches its key with `split_once('=')` rather
  than a prefix, because `ID_LIKE=debian` is Ubuntu's ancestry and not its
  identity; `macos_version_from_plist` matches `<key>ProductVersion</key>`
  *with its tags*, so neither `ProductBuildVersion` (which comes first in the
  file) nor `ProductUserVisibleVersion` (which contains the whole key name)
  can be picked up in its place.
- **Files, not subprocesses.** macOS's version is read straight out of the
  plist `sw_vers` itself reports from — one `read_to_string` and a `find`,
  rather than spawning a process before the first frame. Nothing is run, and
  no dependency is added: one key out of a nine-line file does not need a
  plist parser.
- **One read serves both on Linux.** `ID` and `VERSION_ID` are two keys of
  one file, so `tui::telemetry::platform` opens it once.
- **Absent beats invented.** A rolling release names no `VERSION_ID`, so it
  sends none — `arch` says more than `arch` with a made-up number would.
  macOS and Windows have no distribution, and `distro: "macos"` would be a
  bucket on the website that is not a distribution. Both fields are
  `Option<String>` with `skip_serializing_if`, so a platform that names
  neither sends a body byte-identical to v1's plus the version bump.
- **A value that will not fit is dropped, never sent.** One malformed field
  is a `400`, and a refused ping counts nobody — so a value outside the
  wire's charset costs the field and not the install.

A Linux system whose os-release names no `ID`, or that has no such file,
reports `linux`: the [spec's own default][os-release], and the honest answer
for a minimal container. **Windows reports neither** — its version lives in
the registry, which means a crate or a subprocess, and neither has earned a
place at startup yet.

[os-release]: https://www.freedesktop.org/software/systemd/man/os-release.html

### The machine

`telemetry::machine` (`src/telemetry/machine.rs`) is pure: the boundary's
`about_this_machine` hands it the environment, the terminal's own answer and
what it read from files, on the ping's worker, so nothing on the loop waits for
any of it. Two rules keep these facts from singling anyone out:

- **A name is one of ours.** `terminal_name`, `install_method` and `runs_in`
  return words written in that file, never one read from the machine. A
  terminal this build doesn't know is `other`: its own name, if only its
  author runs it, is a name for its author. The collector checks the shape of
  a name and not the list, so a client that learns a terminal needs no new
  Worker.
- **A size is rounded where it is stored.** `Machine::new` takes the cores and
  the bytes and keeps the nearest power of two, the lower one halfway, so no
  caller can pass on an exact number, and the collector refuses one. Memory is
  rounded in megabytes, since the kernel keeps some for itself and a 16 GB
  machine has 15 and a half.

**The terminal is the nearest one.** A terminal started from another inherits
its variables, so `KITTY_WINDOW_ID` is set in a tmux, in a Neovim terminal and
in an Alacritty that kitty started. What is believed comes in the order of how
hard it is to inherit:

1. a `TERM` of `tmux` or `screen`, which those set over any other (tmux goes
   by `screen` too, and `TMUX` says which it is);
2. the variables of a program that is a terminal to what runs in it: Neovim's,
   Vim's, Emacs' and JetBrains' own terminals, then tmux, screen and zellij
   under another `TERM`, then herdr-core. A test holds this list to the ones
   `links` and `images` keep for their own questions;
3. the terminal's answer to `XTVERSION`, where the startup read asked for it
   (`InlineViewport::terminal_name`): over ssh it is all there is. An answer that names
   a library (`libghostty`, `VTE(7600)`) says nothing about the terminal made
   of it, so the rest is asked first;
4. a `TERM` only one terminal uses, `xterm-kitty` or `alacritty`. `xterm` is
   not one: nearly every terminal says it;
5. `TERM_PROGRAM`. One that is set but isn't on the list settles it as
   `other`, rather than as the terminal around it;
6. the variables of terminals that say their name nowhere else
   (`KONSOLE_VERSION`, `WT_SESSION`, …), VTE's last, since GNOME Terminal and
   Ptyxis set it too.

**The install is where the binary is**: a `node_modules` (`update::package_manager`),
cargo's build directory (`update::is_cargo_build_dir`, sent as `source`) or its
`bin`, and the folders `install.sh` and `install.ps1` choose. `/usr/bin` and
`/usr/local/bin` hold anything, so the AUR packages are known by their license
folder and the Docker image by its `/run/alter-zero`. A binary anywhere else is
`other`, an installer pointed at another folder included.

**One command is run**, on macOS: memory is in no file there, and asking the
kernel takes unsafe code, so `/usr/sbin/sysctl -n hw.memsize` is asked, by its
full path, on the worker. Windows gives it to neither a file nor a command
worth starting, so it isn't sent.

`container` is a marker file of Docker's or Podman's, a Kubernetes variable, or
systemd's `container` variable, whose `wsl` is not one. `ssh` is the question
the scrollback's pace asks (`term::ssh`). `wsl` is its variable or a kernel of
Microsoft's.

### The rest of the request

Two headers ride along: `User-Agent: alter-zero/{version}` and
`Content-Type: application/json`. The response body is ignored; any `2xx`
counts as delivered.

**The country is not in the payload.** The collector reads it off the
connection at the edge (`request.cf.country`, Cloudflare's own lookup on the
peer address) and stores the **two-letter code only** — `PH`, `DE`, `US`, or
`ZZ` when the edge has none. The address itself is never written anywhere:
not to the table, not to a log line. That is why the country lookup belongs
to the collector and not the client — asking the client to geolocate itself
would either need a database it does not have or an IP it should not be
sending.

The collector also uses the address transiently for the
[ping rate limit](#ping-abuse-prevention). Only a daily keyed digest reaches
that counter; no raw address, digest, or network-to-install mapping is added
to the telemetry database, a log, or the response.

### What is deliberately not sent

No prompts, no replies, no file paths, no working directory, no model or
provider names, no keys, no hostname, no user name, no locale, no exact size,
no session id, no timings. The rollout and the input history never leave the
machine. A reader who wants to check this against the code has one function
to read: `telemetry::Ping::to_json` is the whole wire body, and
`the_payload_carries_these_fields_and_no_others` pins it.

## When it is sent

At **startup**, after the first frame is queued (`Session::bootstrap` calls
`start_telemetry` right after `paint_first_frame`), on a detached worker
thread that only *sends* — the loop never waits on it, so a slow or dead
collector costs the user nothing (invariant 1 holds too: it reads no stdin).
The send rides the same cached HTTP client every provider request uses
(`llm::http_client` at the chat's own timeout), so the ping adds no second
connection pool and no second runtime thread to a process that idles in a
terminal all day (`docs/performance/memory.md`).

The client throttles itself to **one ping per UTC day**: `telemetry.json`
records `last_ping_day` and `last_ping_version`, and `telemetry::should_ping`
compares them with the boundary's UTC date and `CARGO_PKG_VERSION`. Both are
recorded **only when the collector answered `2xx`** — the worker reports back
over its own channel (`telemetry::Delivery`: the day and the version the ping
carried; `Session::on_telemetry_result`) and
the *loop* does the read-modify-write, so a launch while offline is simply
retried by the next launch that day rather than lost, and the file is never
written from two threads. The collector keys its row on `(day, id)` too, so
even a client that pinged twice (a clock jump, two machines sharing one
config home) counts once.

**The day the app is updated pings twice**, and that is the rule's one
exception. The ping names the version, and `alter-zero update` changes the
answer mid-day: keyed on the day alone, the throttle kept the next launch
silent until midnight UTC, so the website's Versions panel showed an
install still on the old release for the rest of the day it had updated —
the reported *updated to 0.1.1, but the site still says 0.1.0*. So the
version is recorded beside the day, and a launch on a different version (a
downgrade too — the row should say what the install is on) sends the day's
ping again. The collector's half of the same fix is that its `(day, id)` row
is an **upsert**, not an `INSERT OR IGNORE`: the second ping *moves* the row
onto the new version rather than being dropped — which it was, silently,
with a `204`: a re-ping forced by editing the file's day back by hand was
accepted, the client recorded the day, and the table kept the old row, which
is exactly why the file updated and the site did not. A file written by a
build that recorded only the day reads `last_ping_version: None`, which is
an update by definition, so the first launch on this build pings once more
too. What does *not* move is the count of installs: the id lives in
`telemetry.json`, which an update leaves alone, so an update is never a new
install — one person counted twice would be the bug the id exists to
prevent.

It is also checked at **every turn start**, not only at launch: this app idles
in a terminal all day, so a session left open across midnight would otherwise
count once for a week of use — an undercount of exactly the heaviest users.
The check is cheap on the common path (`Session::telemetry_day_check`): the
day this session already attempted is held in memory, so a turn that is not
the first of a new day costs a date read and a string compare and touches no
file.

That memory is also the **bound on a failing collector**. Because the day is
recorded on delivery, a collector that never answers leaves the file unchanged
— and a turn-start check with no other guard would then re-send on every turn.
So an attempt is remembered whether or not it succeeds: at most one per UTC
day *per session*, with the file's `last_ping_day` still retrying at the next
launch.

Turning the setting **on** mid-session sends today's ping right away if it has
not gone yet; turning it **off** sends nothing more (a result already in
flight still records its day, which the read-modify-write keeps from
resurrecting the `true` the user just cleared).

**No ping is ever sent before the disclosure.** Every path that can send — the
launch, a turn's rollover, the `/settings` row — goes through the one
`Session::telemetry_tick`, which commits the notice first when this install
has not seen the newest (*The notice*). Leaving that to each call site is
exactly how the `/settings` path once came to send a ping nobody had been told
of.

## Turning it off

Three doors, any one of which is enough:

| door | scope | how |
|---|---|---|
| **`/settings` → Telemetry** | persistent, for this user | turned `off`; written to `telemetry.json` as `"enabled": false` |
| **`ALTER_ZERO_TELEMETRY=0`** | this run | the app's own on/off grammar (`0`/`false`/`no`/`off`); `=1` turns it on for a run whose file says off |
| **`DO_NOT_TRACK=1`** | this run | the cross-tool convention (consoledonottrack.com); when it is set it outranks `ALTER_ZERO_TELEMETRY` — a blanket statement beats an app default |

An environment that forbids telemetry is **hard**, unlike every other
`ALTER_ZERO_*` override: it does not merely seed the row, it makes the row
*unavailable* (`config::telemetry_forbidden_by_env` feeds
`SettingAvailability::telemetry`), so it reads `unavailable`, naming the two
variables, and changing it raises the refusal toast instead of opting back in.
An opt-out a keystroke could undo is not an opt-out — and the keystroke used to
work: the row turned on, wrote `enabled: true`, and sent a ping under
`DO_NOT_TRACK=1`.

The asymmetry is deliberate and one-directional. An environment that forces
telemetry **on** (`ALTER_ZERO_TELEMETRY=1`) leaves the row changeable, because
turning it *off* must always be possible; only "no" is enforced against the
UI.

And a fourth that is not a door but a fact: **no config home, no telemetry**.
Without `~/.alter-zero` (or `ALTER_ZERO_CONFIG_DIR`) there is nowhere to keep
an install id, and a fresh random id per launch would count one person as
many; the `/settings` row then reads `unavailable` like every knob the host
can't serve.

The Telemetry row is the one `/settings` knob that is **not per directory**
(`docs/config/per-directory-state.md`): an opt-out that applied only to the project
you happened to be in would be a surprise, so its value lives in
`telemetry.json` beside the install id, never in `settings.json` —
`SessionSettings::telemetry` is `#[serde(skip)]` and `copy_value` never moves
it, the `PermissionMode` pattern. The environment's *value* seeds the row for
a run like any other override (`config::apply_setting_overrides`) and is never
written back; its *veto* additionally withdraws the row, as above.

### The notice

The first launch that would ping says so, once, in scrollback under the
banner:

```
  ╭─ Telemetry ──────────────────────────────────────────────────────────────╮
  │  Alter Zero sends one anonymous ping a day to count active users, and    │
  │  fetches its team's announcements.                                       │
  │  Shares App version, install method, OS, terminal, rounded CPU and       │
  │  memory, WSL, container or SSH, and connection country.                  │
  │  Never Your prompts, files, keys or IP address.                          │
  │                                                                          │
  │  Opt out /settings → Telemetry or ALTER_ZERO_TELEMETRY=0                 │
  ╰──────────────────────────────────────────────────────────────────────────╯
```

`ui::telemetry_notice_lines` renders a rounded card with the banner's indent,
an accent title, readable body text, bold labels, and accent opt-out commands.
The card is capped at 76 columns; prose and commands **wrap** inside it,
and panes too narrow for the frame show the same content without the box.
The copy lives in `telemetry::notice`, with inline markdown for emphasis.
Unlike the checkpoint notice's `startup_notice_lines`, nothing is clamped
away. It is skipped entirely when nothing will be sent (the variable or the
file says off), since there is nothing to disclose. Chrome like the banner, it
never enters `history`, and like the checkpoint notice it is a startup fact a
purge rebuild does not re-emit.

**The notice has a number**, `telemetry::NOTICE_VERSION`, and `telemetry.json`
keeps the newest one shown. Agreeing to a ping of seven fields is not agreeing
to one of twelve, so whatever makes a ping carry more raises the number, and
every install is told again before its next ping. One that has pinged before
reads *What Alter Zero shares in its anonymous daily ping has changed* in place
of the first sentence. `2` came with the machine's facts; a file from before
notices were numbered says `notice_shown`, which isn't read.
`the_notice_names_everything_a_ping_carries` fails for a field the notice
leaves out, and says to raise the number.

## `telemetry.json`

`{config_home}/telemetry.json`, its own file (one file per feature that owns
it):

```json
{
  "enabled": true,
  "install_id": "6f1c2a4d9e0b7c3a5f8e1d2c4b6a7980",
  "last_ping_day": "2027-01-06",
  "last_ping_version": "0.26.0",
  "notice_version": 2
}
```

`telemetry::TelemetryFile` is the pure format. `parse` is lenient — a
corrupt or empty file reads as the defaults (on, no id, never pinged, notice
not yet shown), so a bad file costs at most a new id and a repeated notice,
never the session; a file from a build that never wrote `last_ping_version`
reads as pinged from no version, which is what makes that build's first
launch ping again (*When it is sent*). `install_id_or_mint` keeps a valid id (32 lowercase hex)
and replaces anything else with the random bytes the boundary hands it
(`getrandom`, the PKCE verifier's source), so the module never touches the
entropy source itself and a test can mint a known id. Every write is a
read-modify-write over the file (`config::update_telemetry_file`), so the
loop's `last_ping_day` write and the `/settings` toggle's `enabled` write
cannot clobber each other.

Deleting the file resets the install: a new id next launch, and the notice
once more.

## The collector

`telemetry/` is a **Cloudflare Worker** over a **D1** (SQLite) database —
chosen because the free tier covers this project many times over, because the
edge already knows the country (`request.cf.country`) so no GeoIP database
has to be shipped or updated, and because it deploys with one command and no
server to keep patched. Nothing in it depends on a package: `worker.js` is
plain ES modules, and its pure half (`lib.js`) is tested with Node's built-in
runner.

### Routes

| route | who | does |
|---|---|---|
| `POST /v1/ping` | the app | checks the network rate limit before reading the body or using D1; validates the payload (`v` ∈ {1, 2, 3}, `id` 32 hex, `version` ≤ 32 chars of `[0-9A-Za-z.+-]`, `os`/`arch` ≤ 16 of `[a-z0-9_]`, an optional `distro` ≤ 32 of `[a-z0-9._-]` and an optional `os_version` ≤ 16 of the same opening on a letter or digit, the optional machine facts (`terminal` and `install` ≤ 24 of `[a-z0-9-]`, `cpus` and `memory_gb` powers of two, `runs_in` ≤ 4 names), body ≤ 1 KiB of UTF-8, enforced while streaming); then upserts one row keyed on **the server's** UTC date and the id with the edge's country — an install's second ping that day refreshes the row's version, platform and country (`INSERT … ON CONFLICT(day, id) DO UPDATE`) rather than adding a row or being dropped, which is what lets the ping an update sends move the install onto its new version. Answers `204`; a bad or unreadable body `400`; a big one `413`; anything but `POST` `405`; rate limiting `429`; unavailable protection `503`. Every refusal is a JSON `{"error": …}` |
| `GET /v1/stats?days=30` | you | JSON: today's users, 7- and 30-day distinct users, total installs seen, per-day users and new installs, users per country, per app version, per OS, per platform (`ubuntu` + `24.04`), and the machines (terminal, install method, cores, memory, what they run in) over the window (`days` clamped to 1–365). Its refusals are JSON too — this is the route a script reads |
| `GET /` | you | the same numbers as a page (below) |
| `GET /v1/announcements`, `POST /v1/answers`, `/announcements…`, `/signin`, `/signout` | the app, and you | `docs/distribution/announcements.md` *Routes* |
| `GET /healthz` | uptime checks | `ok` |

"Users" is always `COUNT(DISTINCT id)`; a "new install" is an id whose
earliest day is the day in question. A **machine** is counted once, under what
it said last: of the installs that named a terminal (only payload 3 does, and
it always does), the newest row in the window speaks for each, so every one of
those lists adds up to the same number. Set the `DASHBOARD_TOKEN` secret and
`/` and `/v1/stats` require it (signed in, `Authorization: Bearer …` or
`?token=`); unset, they are public. The rate limits do not cover these read
routes; configure the token to protect access to their database queries.
The app's routes require no dashboard token but do enforce theirs. Every
response, the ping's `204` included, carries `cache-control: no-store` and
`x-robots-tag: noindex`: this is a private counter with a maintainer's pages
on it, and that rule is stated once (`telemetry/src/http.js`) rather than on
the routes that happen to print numbers.

### The website

Pages rendered on the server, in the app's own look: dark and monospaced, the
theme's accent for what is selected, block bars, a world of dots, and a reply
drawn the way the app draws a message. Two tabs: **Overview**, which is the
stats document and nothing that isn't in it, and **Announcements**
(`docs/distribution/announcements.md` *On the website*).

The overview leads with four numbers, then the days one by one, the systems,
the countries, what is live now (for whoever is signed in), the versions and
the machines, and a table of every day. Lists draw each row against their
largest and fold their tail behind `… N more`, unless the tail is a single
row, which would take the line it hides. New installs have a scale of their
own in the chart, since they are a fraction of the people.

**The map lights countries, never places.** A country is lit as a whole, in one
of three steps of how many people are in it, because there is no finer fact to
show. One too small to catch a dot of the grid gets one at its label's place,
and people whose country is unknown are counted in words under the map.
`telemetry/scripts/world-dots.js` turns the Natural Earth outlines
(`telemetry/scripts/world-map-data.md`) into the dots the Worker ships, so a
page view draws them without the outlines or the arithmetic; a test fails when
the two disagree.

Rules the pages keep:

- **A page works without its script.** Links are links and changes are forms.
  The script (`site-client.js`) adds keys, the theme, the chart's readout and
  the preview of an announcement. A key has no handler of its own: it presses
  the element whose `data-key` says it, so a hint can't name something the
  page doesn't do.
- **Values never become code or markup.** Every template goes through `html`
  (`src/html.js`), which escapes whatever it didn't build itself, and the
  script writes text with `textContent` only. These pages print words that
  strangers typed on the screen that publishes to everyone, so there is a
  second wall: the content policy runs only the two scripts carrying the
  response's nonce, loads nothing from anywhere else, and lets no form post
  elsewhere.
- **Nothing is loaded from another site.** The font is JetBrains Mono, cut to
  Latin, arrows and box drawing (20 KB a weight, `telemetry/public/fonts/`)
  and served by the same Worker's assets. It has no `⎿ ▰ ▱`, so gauges and a
  reply's corner are drawn in CSS.
- **A theme is thirteen colours.** They are the app's palettes
  (`src/ui/palette.rs`) with the dim ink raised where a browser needs it, and
  a test holds each to a contrast of 4.5. Mocha is the default; the choice
  stays in the browser under `alter-zero-telemetry-theme`, and `System`
  follows its light or dark preference with Latte or Mocha.
- **The address never keeps the token.** `?token=` signs in and redirects to
  the clean address; a page never prints it.

`cd telemetry && npm run preview` runs the real Worker over an in-memory SQLite
filled with made-up numbers (`scripts/sample-data.js`), at
`http://127.0.0.1:8788`. Everything on it works, and the app can be pointed at
it with `ALTER_ZERO_TELEMETRY_URL`, which is the quickest way to see an
announcement arrive and its answer come back.

### The table

```sql
CREATE TABLE IF NOT EXISTS pings (
  day     TEXT NOT NULL,  -- the UTC date the ping arrived, YYYY-MM-DD, by the server's clock
  id      TEXT NOT NULL,  -- the install's anonymous id
  country TEXT NOT NULL,  -- ISO 3166-1 alpha-2 from the edge; 'ZZ' when it had none
  version TEXT NOT NULL,
  os      TEXT NOT NULL,
  arch    TEXT NOT NULL,
  distro  TEXT NOT NULL DEFAULT '',  -- the os-release ID; '' off Linux, and from any client older than payload v2
  os_version TEXT NOT NULL DEFAULT '',  -- VERSION_ID, or macOS's ProductVersion; '' when the platform names none
  terminal  TEXT NOT NULL DEFAULT '',  -- from here on payload v3; '' or 0 from an older client
  install   TEXT NOT NULL DEFAULT '',
  cpus      INTEGER NOT NULL DEFAULT 0,
  memory_gb INTEGER NOT NULL DEFAULT 0,
  runs_in   TEXT NOT NULL DEFAULT '',  -- joined by '+'; '' for none of them
  PRIMARY KEY (day, id)
);
```

The platforms panel groups on `CASE WHEN distro != '' THEN distro ELSE os END`
and `os_version`, so a blank distro is not a bucket of its own: a macOS row
files under `macos`, and a Linux row from a client older than payload v2
files under plain `linux`. An existing deployment gains what its table lacks
from `migrations/`, `0001_platform.sql` for those two columns and
`0002_announcements.sql` (`npm run db:migrate`) for the machine's; a database
created from the current `schema.sql` already has them all.

One row per install per day, whatever the client does — and the row holds
the newest thing the install said that day: the worker's `ON CONFLICT(day,
id) DO UPDATE` refreshes every describing column from the incoming ping, so
the one an update sends moves the install onto its new version instead of
being ignored, and the same day's count of users never changes. A daily cron
(`scheduled`) deletes rows older than `RETENTION_DAYS` (400 by default) so
the table stays a rolling window rather than a permanent record of every
install's every day; "new installs" is derived from the rows that remain, so
past the retention horizon an old install can read as new again — an
accepted imprecision for a counter, not a ledger.

### Ping abuse prevention

The native `PING_RATE_LIMITER` binding permits **60 POST attempts per
minute** per IPv4 address or IPv6 `/64` prefix. The threshold leaves room
for installs behind shared networks; the client itself still sends at most
once a day. Malformed POST attempts count too, because the check precedes
body reading and database work. Neither changing the install ID nor
rotating the host part of an IPv6 address grants a fresh budget.

This is an approximate limit at each Cloudflare location. Enforcement is
eventually consistent, and distributed requests or different network
prefixes can receive separate budgets. The native API is not a strict
global quota. Configure `[[ratelimits]]` with a namespace unique to this
application in your account; another Worker using that namespace can share
the same counters. It requires Wrangler **4.36.0 or later**. See
[Cloudflare's rate-limiting API](https://developers.cloudflare.com/workers/runtime-apis/bindings/rate-limit/).

`RATE_LIMIT_SECRET` is a separate Worker secret: exactly 64 hexadecimal
characters representing 32 cryptographically random bytes. HMAC-SHA-256
combines that secret with the operation's scope, the server's UTC day, and
the normalized address or prefix. Only the digest is passed to the binding.
There is no address-to-digest map, no key-to-install association, and no
rate-limit data in D1, logs, or responses. The key changes at UTC midnight;
that also starts a fresh budget. This is pseudonymous abuse-prevention
state, not an additional telemetry field or a promise about Cloudflare's
internal counter retention. Workers observability and Logpush are
explicitly disabled in `wrangler.toml`.

The source address must come from `CF-Connecting-IP` at direct Cloudflare
ingress. No fallback accepts `X-Forwarded-For` or a payload-supplied address.
If the primary address is in `240.0.0.0/4`, Cloudflare's Pseudo IPv4 range,
the worker instead requires a valid `CF-Connecting-IPv6` original address;
otherwise that alternate header is ignored. Keep any same-zone forwarding
Workers trusted, because they can alter the apparent client address.
Cross-zone Worker subrequests can share a fixed source address and budget.
See [Cloudflare's HTTP headers](https://developers.cloudflare.com/fundamentals/reference/http-headers/)
and [Pseudo IPv4](https://developers.cloudflare.com/network/pseudo-ipv4/).
Grouping IPv6 by `/64` limits evasion through changing interface identifiers;
temporary addresses can change those identifiers within a prefix, as
described in [RFC 8981](https://www.rfc-editor.org/rfc/rfc8981.html).

A rejected attempt returns JSON `429` and `Retry-After: 60`. An absent or
invalid secret, missing or failed binding, or unavailable trusted source
address returns JSON `503` with the same retry header. Both stop before
reading the body or writing a row: configuration mistakes must not silently
disable protection. Allowed requests still have a 1,024-byte body cap,
checked while streaming even without a trustworthy `Content-Length`;
oversized streams are cancelled and refused with `413`, and unreadable
bodies return `400`. The client's existing silent failure behavior and
once-per-day attempt guard remain unchanged.

### Deploying it

```bash
cd telemetry
npm install                                         # Wrangler >= 4.36.0
npx wrangler login
npx wrangler d1 create alter-zero-telemetry          # paste the database_id into wrangler.toml
npx wrangler d1 execute alter-zero-telemetry --remote --file=schema.sql
npm run secret:rate-limit                            # required: generate and upload RATE_LIMIT_SECRET
npm run secret:token                                 # what you sign in with; announcements need it
npx wrangler deploy                                  # prints https://alter-zero-telemetry.<subdomain>.workers.dev
```

An existing deployment runs the migrations its database lacks **before** the
new Worker is deployed, since the Worker writes columns an old table doesn't
have: `npm run db:migrate` for the newest, `migrations/0001_platform.sql` first
if the table predates payload 2.

`npm run secret:rate-limit` generates the random 32-byte secret and pipes
its hex value directly to Wrangler. Provision it before upgrading an
existing deployment; the rate limit requires no new D1 table or migration.
Do not reuse `DASHBOARD_TOKEN` or put either secret in source control.
For local `wrangler dev`, create `RATE_LIMIT_SECRET` in the ignored
`telemetry/.dev.vars` using the setup in
[`telemetry/README.md`](../../telemetry/README.md#develop), preserving any
existing dashboard token. The `.dev.vars.example` placeholder must be
replaced with generated random bytes. `npm run preview` needs neither secret
nor wrangler.

The client's `telemetry::DEFAULT_ENDPOINT` is
`https://alter-zero-telemetry.linuztx.workers.dev/v1/ping` — the URL
`wrangler deploy` prints for a worker named `alter-zero-telemetry` on the
`linuztx` workers.dev subdomain. **If the printed URL differs, change the
constant** (or give the worker a custom domain and point the constant at it);
until the deployed URL and the constant agree every ping fails silently and
the website stays empty. `ALTER_ZERO_TELEMETRY_URL` overrides the endpoint
for a run — how the smoke suite points a real binary at a local stub, and how
anyone who forks the app points their build at their own collector.

`cd telemetry && node --test` runs the collector's unit tests;
`telemetry/README.md` repeats the deploy steps for someone who never opens
this file.

## Testing

- **Pure** (`src/telemetry.rs`): the file round-trip and its leniency, the id
  mint (a valid id is kept, an invalid one replaced, the hex shape), the
  payload's exact fields, the notice naming every one of them and coming back
  when its number is raised, the once-a-day decision and its update-day
  exception (a new version the same day is due, a downgrade too, and so is a
  file that recorded no version), and the environment predicate
  (`DO_NOT_TRACK` outranking `ALTER_ZERO_TELEMETRY`, an unset pair deferring
  to the file).
- **The machine** (`src/telemetry/machine.rs`): each way a terminal says its
  name, the nearest one winning over what it inherited, an unknown one never
  sent by its name, where each install puts the binary, the rounding, and what
  the app runs inside; every name held to the shape the collector takes.
- **Settings** (`src/settings/tests.rs`, `src/app/tests/settings.rs`,
  `src/ui/tests/settings_view.rs`): the row exists, cycles, is never
  serialized into `settings.json`, never moves through `copy_value`, and
  reads unavailable without a config home.
- **Header** (`src/ui/tests/header.rs`): the wrapped notice.
- **Collector** (`telemetry/test/lib.test.js`): payload validation edge by
  edge, the country normalisation, the day arithmetic, the stats shaping,
  the country label (flag, name, an unnameable code, junk) and the byte length
  a body is capped by.
- **Collector routes** (`telemetry/test/worker.test.js`): the fetch handler
  over a fake D1 — the upsert's shape (`ON CONFLICT(day, id) DO UPDATE`,
  every describing column refreshed from `excluded`) and its binding *in
  order*; wherever the Node has `node:sqlite` (22.13 and later; skipped with
  a reason elsewhere), the statement the worker actually issues replayed
  against the real `schema.sql` — and against a v1-era table brought up by
  the migration — proving that the day's second ping moves the row's version
  and adds no row; the edge's country reaching the row (and `ZZ` when it has
  none), a malformed body as a 400 that writes nothing, the size and method
  refusals, each route refusing in its own content type, and the retention
  cron's cutoff. The pure half can be entirely right while the handler files
  every install under the wrong column.
- **Website** (`telemetry/test/{stats,overview,page,site,site-client,dot-map}.test.js`):
  the queries over a real SQLite built from `schema.sql`, every address through
  the Worker's own `fetch` (who gets in, what a change needs, what each one
  does), and the pages' markup parsed by a small DOM (`test/dom.js`) that runs
  the real scripts on it, so a selector that no longer matches is a failure.
- **Ping protection**: tests cover address normalization and IPv6 prefix
  grouping, opaque daily keys, refusal before body reads and D1 writes,
  missing configuration and limiter failure, and bounded streamed bodies.
  Native counter distribution and Cloudflare header rewriting require the
  deployed edge; a local test double cannot prove those properties.
- **Boundary** (`scripts/smoke.sh` Phase 115): a local Python stub stands in
  for the collector; a fresh config home's first launch shows the notice,
  posts exactly the promised body once, naming tmux and a source build, and
  records the day and the version; the relaunch shows no notice and posts
  nothing; `/settings` turns
  it off with a toast and the file says so; the first launch after an update
  (the file's recorded version edited to another) posts exactly one more
  ping, carrying the same id and the crate's version, records it, and repeats
  no notice; a file that saw the older notice is told what has changed before
  its next ping, and once; under `DO_NOT_TRACK=1` the row is unavailable, Space
  refuses, and no file or ping appears; and against a collector that answers
  `500`, one attempt is made at boot and **still one** after a turn — the
  rollover check must not retry per turn. Every other phase runs with
  `ALTER_ZERO_TELEMETRY=0`, so the suite never pings anything real.

One thing the suite deliberately does not test is the rollover's *positive*
case — a session crossing midnight and pinging again — which needs control of
the clock. What is covered is that it cannot fire twice in a day and cannot
storm a failing collector; `should_ping` itself is unit-tested.
