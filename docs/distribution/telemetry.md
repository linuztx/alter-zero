# Telemetry — counting users by day and country

**One anonymous ping a day per install**, so the project can answer three
questions and nothing else: *how many people ran Alter Zero today?*, *where in
the world are they?* and *what does it have to run on?* The client side is
about two hundred bytes of JSON
sent once a day from a background thread after the first frame; the server
side is a Cloudflare Worker over a D1 table that notes the **country** the
connection came from (never the address) and serves a small dashboard. Both
halves live in this repository — the client in `src/telemetry.rs`,
`src/machine.rs` and `src/tui/telemetry.rs`, the collector in `telemetry/` — because a ping with
nothing listening is just a request that fails quietly, and the collector is
the half a "usage counter" is most often missing.

The design is Homebrew's / Next.js's / Astro's: **opt-out, anonymous,
disclosed once, off with one setting or one variable, and honouring
`DO_NOT_TRACK`.** What follows is exactly what is sent, what is deliberately
not, how the two halves agree, and how to deploy the collector.

This file is the *design*. The **user-facing statement** — what leaves a
user's machine, how to turn it off, what the server keeps, and how to verify
any of it — is `TELEMETRY.md` at the repository root, which is where the
app's own first-run notice sends people. The README carries none of it by
design — a privacy statement is a document someone goes looking for, not a
section they scroll past. Change one of the two and re-read the other: they
describe the same feature to two different readers.

## What is sent

One `POST` to the collector, body `application/json`, once per UTC day per
install — and once more on the day the install is updated, since the version
is one of the fields (*When it is sent*):

```json
{"v":3,"id":"6f1c2a4d9e0b7c3a5f8e1d2c4b6a7980","version":"0.26.0","os":"linux","arch":"x86_64","distro":"ubuntu","os_version":"24.04","install":"script","terminal":"ghostty","ssh":true,"cores":8,"memory_gb":16}
```

| field | what it is | why |
|---|---|---|
| `v` | the payload version, `3` | so a future shape can be told from this one; the collector still accepts `1` and `2` |
| `id` | the **install id** — 16 random bytes as 32 hex characters, minted once and kept in `telemetry.json` | "how many people" needs to tell two launches by one person from two people; a random id does that without identifying anyone. It is not derived from anything about the machine — no MAC, no hostname, no user name — so it cannot be reversed into one, and deleting the file mints a new one |
| `version` | `CARGO_PKG_VERSION` | which versions are still out there |
| `os`, `arch` | `std::env::consts::OS` / `ARCH` | which platforms to build for |
| `distro` | the Linux distribution's os-release `ID` — **Linux only**, and absent from the body entirely elsewhere | which distributions to test and package for (below) |
| `os_version` | the version of whatever `distro`/`os` names: the distribution's `VERSION_ID`, or macOS's `ProductVersion`. Absent when the platform names none | which versions to build against — glibc, SDK floor (below) |
| `install` | the way this copy was installed, a word from a list | which installers to look after (*The machine*) |
| `terminal` | the terminal program, a word from a list | which terminals to test in; most drawing bugs belong to one |
| `wsl`, `container`, `ssh` | `true`, and absent otherwise | how many people the clipboard, pictures and a browser sign-in have to work for from there |
| `cores`, `memory_gb` | the machine's size, each a power of two | what "fast enough" and "small enough" have to mean |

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
  bucket on the dashboard that is not a distribution. Both fields are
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

`src/machine.rs` is pure over what the boundary (`tui::telemetry::machine`)
reads, and **every answer it gives is a word from a list in that file, a yes,
or a band**. A path, a variable's value, a version or an exact size has no way
into the payload: what the lists don't know is `other`.

| field | read from | decided by |
|---|---|---|
| `install` | the running binary's path, links resolved | `install_method`: a package manager's `node_modules` (`update::package_manager`), a build directory, `~/.cargo/bin`, `~/.local/bin` (`script`), `/usr/bin` (only the AUR packages put it there), and the image's `/usr/local/bin`, which counts as `docker` only inside a container since anyone can install there |
| `terminal` | `TERM_PROGRAM`, `TERM`, the terminals' own variables | `terminal`: a multiplexer or an editor's terminal first, since the variables of the terminal around it reach inside |
| `wsl` | `WSL_DISTRO_NAME`, `/proc/sys/kernel/osrelease` | `is_wsl` |
| `container` | `/.dockerenv`, `/run/.containerenv`, the `container` variable | `is_container` |
| `ssh` | `SSH_CONNECTION`, `SSH_TTY`, `SSH_CLIENT` | `is_ssh`: that one is set, never what it says |
| `cores` | `available_parallelism` | `core_band`: the largest power of two reached |
| `memory_gb` | `/proc/meminfo`; `sysctl -n hw.memsize` on macOS | `memory_band`: the nearest power of two, since a 16 GB machine reports 15.5 |

- **Bands, because a size is half a fingerprint.** 7,812 MB and 12 cores
  narrow a person down; 8 GB and 8 cores are everyone.
- **A `no` is absent**, as a missing `distro` is, so the common machine sends
  the shorter body and the dashboard counts what was said.
- **It is gathered on the ping's thread** (`workers::spawn_telemetry_ping`).
  macOS has no file that says its memory, so this is the one fact that runs a
  command, and the loop never waits for it.
- **The notice came first.** These fields are more than what people had been
  told, so the release that added them says so before it sends them (*The
  one-time notice*).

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
provider names, no keys, no hostname, no user name, no locale, no
session id, no timings, no processor name, no exact size. The rollout and the input history never leave the
machine. A reader who wants to check this against the code has one function
to read: `telemetry::Ping::to_json` is the whole wire body, and
`the_payload_carries_exactly_the_fourteen_fields` pins it.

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
carried; `Session::on_telemetry_result`, the eleventh `select!` source) and
the *loop* does the read-modify-write, so a launch while offline is simply
retried by the next launch that day rather than lost, and the file is never
written from two threads. The collector keys its row on `(day, id)` too, so
even a client that pinged twice (a clock jump, two machines sharing one
config home) counts once.

**The day the app is updated pings twice**, and that is the rule's one
exception. The ping names the version, and `alter-zero update` changes the
answer mid-day: keyed on the day alone, the throttle kept the next launch
silent until midnight UTC, so the dashboard's Versions panel showed an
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
`Session::telemetry_tick`, which commits the notice first when it has never
been shown, or when the one shown was of a ping that said less. Leaving that to each call site is exactly how the `/settings` path
came to send a ping with `notice_shown: false` still in the file.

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

### The one-time notice

The first launch that would ping says so, once, in scrollback under the
banner:

```
  ╭─ Telemetry ──────────────────────────────────────────────────────────────╮
  │  Alter Zero sends one anonymous ping a day to count active users.        │
  │  Shares App version, OS, country, how it was installed, terminal, cores  │
  │  and memory, and if it runs in WSL, a container or over SSH.             │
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
away. `notice_shown`
in `telemetry.json` keeps it to once, and it is skipped entirely when nothing
will be sent (the variable or the file says off), since there is nothing to
disclose. Chrome like the banner, it never enters `history`, and like the
checkpoint notice it is a startup fact a purge rebuild does not re-emit.

**It is shown again when the ping starts to say more.** `telemetry.json`'s
`notice_version` is which notice was shown, and `telemetry::NOTICE_VERSION`
which one this build has; an older one is due again
(`TelemetryFile::notice_due`), before the first ping with the new fields. To
someone who saw the first it opens with *Alter Zero's one anonymous ping a day
now also says what it runs on.* A file with `notice_shown` and no version
saw the first. A change to what is sent raises the constant in the same
commit; a change of wording alone doesn't.

## `telemetry.json`

`{config_home}/telemetry.json`, its own file (one file per feature that owns
it):

```json
{
  "enabled": true,
  "install_id": "6f1c2a4d9e0b7c3a5f8e1d2c4b6a7980",
  "last_ping_day": "2026-09-06",
  "last_ping_version": "0.26.0",
  "notice_shown": true,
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
| `POST /v1/ping` | the app | checks the network rate limit before reading the body or using D1; validates the payload (`v` ∈ {1, 2, 3}, `id` 32 hex, `version` ≤ 32 chars of `[0-9A-Za-z.+-]`, `os`/`arch` ≤ 16 of `[a-z0-9_]`, an optional `distro` ≤ 32 of `[a-z0-9._-]` and an optional `os_version` ≤ 16 of the same opening on a letter or digit, and from `v3` an optional `install` and `terminal` of a `distro`'s shape, three optional booleans, and `cores` and `memory_gb` a power of two up to 1024, body ≤ 1 KiB of UTF-8, enforced while streaming); then upserts one row keyed on **the server's** UTC date and the id with the edge's country — an install's second ping that day refreshes the row's version, platform and country (`INSERT … ON CONFLICT(day, id) DO UPDATE`) rather than adding a row or being dropped, which is what lets the ping an update sends move the install onto its new version. Answers `204`; a bad or unreadable body `400`; a big one `413`; anything but `POST` `405`; rate limiting `429`; unavailable protection `503`. Every refusal is a JSON `{"error": …}` |
| `GET /v1/stats?days=30` | you | JSON: today's users, 7- and 30-day distinct users, total installs seen, per-day users and new installs, users per country, per app version, per OS, per platform (`ubuntu` + `24.04`), and per install method, terminal, place, core and memory band over the window (`days` clamped to 1–365). Its refusals are JSON too — this is the route a script reads |
| `GET /` | you | the same numbers as a page (below) |
| `/v1/announcements`, `/v1/answers`, `/announcements` | the app, and you | the announcements (`docs/distribution/announcements.md` *The collector*) |
| `GET /healthz` | uptime checks | `ok` |

"Users" is always `COUNT(DISTINCT id)`; a "new install" is an id whose
earliest day is the day in question. Set the `DASHBOARD_TOKEN` secret and
`/` and `/v1/stats` require it (`Authorization: Bearer …` or `?token=`);
unset, they are public. The ping limiter does not cover these read routes;
configure the token to protect access to their database queries.
`/v1/ping` requires no dashboard token but does enforce its rate limit. Every
response — the ping's `204` included — carries `cache-control: no-store` and
`x-robots-tag: noindex`: this is a private counter with a maintainer's page
on it, and that rule is stated once rather than on the two routes that
happen to print numbers.

### The dashboard

`GET /` is the stats document as **server-rendered HTML with inline CSS and
vanilla JavaScript**. The browser receives the numbers, chart geometry, map,
and interactions in one document. There are no runtime packages, external
assets, web fonts, or map tiles to load; inspecting data or changing the
theme contacts no other service. Refresh and window navigation request the
same collector again.

Panels of lit glass stand on a **drawn background**: the site opens over a
scene, not a flat colour, and the numbers stay on surfaces opaque enough to
read. A bar across the top switches between the overview and the announcements
(`docs/distribution/announcements.md`), and holds the theme picker:

- The **7d / 30d / 90d / 365d** switcher also includes the current window
  when it is none of those. Four summary cards show users today, their change
  from yesterday, distinct users over 7 and 30 days, and installs seen within
  retained history.
- **Activity** switches between bars and a line, and between daily users and
  new installs. Hover or focus a day for its exact numbers; **Left / Right /
  Home / End** move through the chart with the keyboard. A zero day stays on
  the baseline, and an empty window has an explicit no-data state.
- **Around the world** uses bundled Natural Earth outlines and fixed country
  anchors in an SVG. The map works offline once the document is loaded.
  Markers represent country totals, never device positions or more precise
  locations. Select a marker or country row to inspect its count; markers
  support **Enter / Space**, and zoom controls let the reader inspect the
  map. Unknown or unmapped countries stay in the textual list and are never
  assigned invented positions. Source and transformation details live in
  `telemetry/src/world-map-data.md`.
- **Countries**, **Versions**, and **Platforms** show counts and bars
  relative to each panel's largest row. Additional rows expand in place.
  **Platforms** is `distro` where the row named one and `os` where it did
  not, qualified by `os_version`: `ubuntu 24.04`, `macos 15.3.1`, `arch`,
  `linux`. **Operating systems** shows a ring and counts for the coarse OS
  split. An install can appear in multiple country or system groups, so
  those grouped counts do not imply a global distinct-user total.
- **Installed with**, **Terminals**, **Runs in** (WSL, a container, over SSH),
  **Processor cores** and **Memory** describe the machines, over the installs
  on a version that says. The two sizes are columns on a power-of-two axis
  with the empty bands kept, so the shape reads as a distribution.
- **Daily data** is a native `<details>` table with every day of the window,
  newest first. The footer defines the counts and links to the same numbers
  as JSON.

The site opens on **Atlas**, whatever the browser prefers (`DEFAULT_THEME` in
`dashboard-client.js`), and the theme picker changes it. It has two groups.
**Atlas** and **Ridge**, light, and **Aurora** and **Tide**, dark, are the
backgrounds: `src/scenes.js` draws each as inline SVG, layered so it has depth
(a sky, its light, the ground in front), and each is a theme of its own in
`dashboard-style.js`, with panels, shadows and chart colours chosen against it.
The plain ones are the terminal's own palettes: the four Catppuccin flavours
**Mocha / Macchiato / Frappé / Latte**, **Nord** and **Dracula**. **System**
is Aurora for a dark browser preference and Ridge for a light one. An explicit
choice is saved only in that browser's local storage under
`alter-zero-telemetry-theme`; it neither changes the terminal's theme nor goes
to the collector. Unknown saved values or unavailable storage fall back to
Atlas. Text keeps a 4.5:1 contrast on every panel of every theme, over the
brightest and the darkest the scene puts behind it. Reduced-motion preferences
turn off animated transitions and smooth scrolling.

The page is also useful without JavaScript: server-rendered charts, the
map, counts, native expandable tables, and ordinary window/JSON links
remain available. Theme, chart-mode, refresh, and zoom controls are hidden.
The enhancements add theme persistence, keyboard chart inspection, map
selection, and section navigation without replacing that underlying page.

The renderer preserves four data and privacy rules:

- **Its own window and JSON links carry only the query token it was given.**
  A reader who authenticated through `Authorization` gives the page no token
  to print, and it never invents one from `DASHBOARD_TOKEN`. A no-referrer
  policy also prevents the dashboard URL from becoming a referrer.
- **Counts describe installs and retained history.** A user is an anonymous
  install ID; a new install is an ID first seen that day within the rows
  still retained. No zero count receives an artificial visible bar.
- **Country rows retain their readable identity.** Flags come from the
  code's regional-indicator letters and names from `Intl.DisplayNames`.
  Unknown codes receive the globe; a malformed stored country value remains
  visible as escaped text. The map does not discard those rows from the
  rest of the dashboard.
- **Telemetry values never become executable source.** Every printed string
  is escaped and every count is coerced at the renderer. The two inline
  scripts are static application code; they read escaped `data-*`
  attributes and update readouts as text. A hand-edited database row cannot
  inject markup or an executable script.

The page lives in `telemetry/src/dashboard.js`, inside the frame every page
shares (`shell.js`), its layout and theme roles in `dashboard-style.js`, and the
static scripts in `dashboard-client.js`. Scripts run by a nonce each response
draws, under a policy that lets a page load nothing and be framed by nothing:
the written replies on the announcements pages are text from anyone.
`world-map.js` renders the bundled outlines and anchors in
`world-map-data.js`; `lib.js` retains the shared helpers and re-exports the
dashboard renderer. Node's built-in tests cover the collector, renderer,
script behaviour, and map without a network or client framework.

For design work, `cd telemetry && npm run preview` starts a dependency-free
Node server at `http://127.0.0.1:8788`, with every page on it. Its dashboard is labeled **Sample
data** and uses generated numbers, not actual telemetry; `/?empty=1`
previews the empty state. It has no D1 connection and does not collect pings.
The existing `npm run db:init:local` / `npm run dev` Wrangler flow remains
the way to exercise the actual Worker and local D1.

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
  install  TEXT NOT NULL DEFAULT '',    -- from payload v3 on, like the six after it
  terminal TEXT NOT NULL DEFAULT '',
  wsl       INTEGER NOT NULL DEFAULT 0,
  container INTEGER NOT NULL DEFAULT 0,
  ssh       INTEGER NOT NULL DEFAULT 0,
  cores     INTEGER NOT NULL DEFAULT 0,
  memory_gb INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (day, id)
);
```

The platforms panel groups on `CASE WHEN distro != '' THEN distro ELSE os END`
and `os_version`, so a blank distro is not a bucket of its own: a macOS row
files under `macos`, and a Linux row from a client older than payload v2
files under plain `linux`. The machine's panels
count only rows that say, so installs on an older app are left out of them
rather than filed under a blank. An existing deployment gains the platform's
columns with `migrations/0001_platform.sql` (`npm run db:migrate:platform`) and
the machine's, with the announcements' tables, with
`migrations/0002_announcements.sql` (`npm run db:migrate`); a database created
from the current `schema.sql` already has them all.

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
minute** per IPv4 address or IPv6 `/64` prefix, and as many reads of the
announcements and answers to them: each has a scope of its own in the digest,
so a flood of one never spends another's budget. The threshold leaves room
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
npm run db:migrate:platform                          # only if the table predates payload v2
npm run db:migrate                                   # only if it predates announcements; before the deploy
npm run secret:rate-limit                            # required: generate and upload RATE_LIMIT_SECRET
npm run secret:token                                 # gate the dashboard; announcements need it
npx wrangler deploy                                  # prints https://alter-zero-telemetry.<subdomain>.workers.dev
```

`npm run secret:rate-limit` generates the random 32-byte secret and pipes
its hex value directly to Wrangler. Provision it before upgrading an
existing deployment; the rate limit requires no new D1 table or migration.
Deploy the collector **before** releasing an app that sends a newer payload
version: a collector that doesn't know it answers `400`, and those installs
count for nothing until it does.
Do not reuse `DASHBOARD_TOKEN` or put either secret in source control.
For local `wrangler dev`, create `RATE_LIMIT_SECRET` in the ignored
`telemetry/.dev.vars` using the setup in
[`telemetry/README.md`](../../telemetry/README.md#develop), preserving any
existing dashboard token. The `.dev.vars.example` placeholder must be
replaced with generated random bytes. The sample `npm run preview`
dashboard needs no secret and collects no pings.

The client's `telemetry::DEFAULT_ENDPOINT` is
`https://alter-zero-telemetry.linuztx.workers.dev/v1/ping` — the URL
`wrangler deploy` prints for a worker named `alter-zero-telemetry` on the
`linuztx` workers.dev subdomain. **If the printed URL differs, change the
constant** (or give the worker a custom domain and point the constant at it);
until the deployed URL and the constant agree every ping fails silently and
the dashboard stays empty. `ALTER_ZERO_TELEMETRY_URL` overrides the endpoint
for a run — how the smoke suite points a real binary at a local stub, and how
anyone who forks the app points their build at their own collector.

`cd telemetry && node --test` runs the collector's unit tests;
`telemetry/README.md` repeats the deploy steps for someone who never opens
this file.

## Testing

- **Pure** (`src/telemetry.rs`): the file round-trip and its leniency, the id
  mint (a valid id is kept, an invalid one replaced, the hex shape), the
  payload's exact fields, the once-a-day decision and its update-day
  exception (a new version the same day is due, a downgrade too, and so is a
  file that recorded no version), the notice that is due again, and the
  environment predicate
  (`DO_NOT_TRACK` outranking `ALTER_ZERO_TELEMETRY`, an unset pair deferring
  to the file).
- **The machine** (`src/machine.rs`): every install path, terminal and band,
  and that an unknown one reads `other`.
- **Settings** (`src/settings/tests.rs`, `src/app/tests/settings.rs`,
  `src/ui/tests/settings_view.rs`): the row exists, cycles, is never
  serialized into `settings.json`, never moves through `copy_value`, and
  reads unavailable without a config home.
- **Header** (`src/ui/tests/header.rs`): the wrapped notice.
- **Collector** (`telemetry/test/lib.test.js`): payload validation edge by
  edge, the country normalisation, the day arithmetic, the stats shaping,
  the country label (flag, name, an unnameable code, junk), the byte length a
  body is capped by, the token-carrying links, and that the dashboard escapes
  and coerces what it prints — including that an empty window draws no bar.
- **Collector routes** (`telemetry/test/worker.test.js`): the fetch handler
  over a fake D1 — the upsert's shape (`ON CONFLICT(day, id) DO UPDATE`,
  every describing column refreshed from `excluded`) and its binding *in
  order*; wherever the Node has `node:sqlite` (22.13 and later; skipped with
  a reason elsewhere), the statement the worker actually issues replayed
  against the real `schema.sql` — and against a v1-era table brought up by
  the migration — proving that the day's second ping moves the row's version
  and adds no row; the edge's country reaching the row (and `ZZ` when it has
  none), a malformed body as a
  400 that writes nothing, the size and method refusals, the stats and
  dashboard shapes, the token gating both read routes but never the ping (and
  reaching the page's own links without ever printing a token the reader did
  not send), each route refusing in its own content type, every response
  being `no-store`/`noindex`, and the retention cron's cutoff. The pure half can be entirely right while the
  handler files every install under the wrong column.
- **Ping protection**: tests cover address normalization and IPv6 prefix
  grouping, opaque daily keys, refusal before body reads and D1 writes,
  missing configuration and limiter failure, and bounded streamed bodies.
  Native counter distribution and Cloudflare header rewriting require the
  deployed edge; a local test double cannot prove those properties.
- **Boundary** (`scripts/smoke.sh` Phase 115): a local Python stub stands in
  for the collector; a fresh config home's first launch shows the notice,
  posts exactly the promised fields once, and records the day and the
  version; the relaunch shows no notice and posts nothing; someone who saw the
  first notice sees the one that says what was added, before the ping that
  carries it; `/settings` turns
  it off with a toast and the file says so; the first launch after an update
  (the file's recorded version edited to another) posts exactly one more
  ping, carrying the same id and the crate's version, records it, and repeats
  no notice; under `DO_NOT_TRACK=1` the row is unavailable, Space
  refuses, and no file or ping appears; and against a collector that answers
  `500`, one attempt is made at boot and **still one** after a turn — the
  rollover check must not retry per turn. Every other phase runs with
  `ALTER_ZERO_TELEMETRY=0`, so the suite never pings anything real.

One thing the suite deliberately does not test is the rollover's *positive*
case — a session crossing midnight and pinging again — which needs control of
the clock. What is covered is that it cannot fire twice in a day and cannot
storm a failing collector; `should_ping` itself is unit-tested.
