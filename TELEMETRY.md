# Telemetry

Alter Zero sends **one anonymous ping a day** so the project can answer three
questions: how many people use it, roughly where they are, and what kind of
machine it has to run well on. That is the whole purpose. It is on by default,
it is disclosed in the app before the first one is sent, and again before one
says more than that disclosure did, and it goes away with a single setting, a
single environment variable, or the `DO_NOT_TRACK` convention.

This document is the complete statement of what leaves your machine. The
implementation is `src/telemetry.rs`, `src/telemetry/machine.rs` and
`src/tui/telemetry.rs`; the design
notes are in [`docs/distribution/telemetry.md`](docs/distribution/telemetry.md), and the collector that
receives the ping is in [`telemetry/`](telemetry/) — nothing here talks to a
third-party analytics service.

## What is sent

One `POST` of about two hundred bytes, once per UTC day — and once more on the
day you update the app, since the version is one of the fields:

```json
{"v":3,"id":"6f1c2a4d9e0b7c3a5f8e1d2c4b6a7980","version":"0.26.0","os":"linux","arch":"x86_64","distro":"ubuntu","os_version":"24.04","terminal":"kitty","install":"npm","cpus":8,"memory_gb":16,"runs_in":["ssh"]}
```

| field | what it is |
|---|---|
| `v` | the payload's shape version, so a later shape can be told from this one |
| `id` | the **install id**: 16 random bytes as hex, generated once and kept in `telemetry.json`. It is drawn from the OS random source, not derived from your machine — no MAC address, no hostname, no user name — so it cannot be turned back into you. Delete the file and the next launch generates a new one |
| `version` | the app version, so we know which releases are still in use |
| `os`, `arch` | `linux`/`macos`/`windows` and `x86_64`/`aarch64`, so we know what to build for |
| `distro` | **Linux only**: the distribution's `ID` from `/etc/os-release` — `ubuntu`, `arch`, `fedora`, `nixos` — so we know which distributions to test and package for. On macOS and Windows the field is not sent at all |
| `os_version` | the version of that platform: on Linux the distribution's own `VERSION_ID` (`24.04`), on macOS the system's `ProductVersion` (`15.3.1`). Not sent when the platform names none — a rolling release like Arch — and not sent on Windows |
| `terminal` | the terminal the app is drawn by, as one name of a [fixed list](#about-the-terminal-the-install-and-the-machine) or `other`, so we know where to fix a drawing bug first |
| `install` | how the app got there: `npm`, `pnpm`, `yarn`, `bun`, `script`, `aur`, `docker`, `cargo`, `source` or `other`, so we know which ways in people use |
| `cpus`, `memory_gb` | the processor's cores and the memory in gigabytes, each **rounded to a power of two**, so we know how small a machine the app has to run well on |
| `runs_in` | which of `container`, `ssh` and `wsl` the app runs inside, since each explains a clipboard, a browser or a sandbox that isn't there. Not sent when it is none of them |

### About `distro` and `os_version`

Together they say `ubuntu 24.04` or `macos 15.3.1`, which is the whole point
of them: a build that works on one distribution's glibc may not work on
another's, and knowing which versions people are actually on is the
difference between guessing and knowing what to build against.

They come from **two lines of two files**, and nothing else on either:

| your system | where it is read | what is taken |
|---|---|---|
| Linux | `/etc/os-release` (then `/usr/lib/os-release`) | the `ID=` and `VERSION_ID=` lines |
| macOS | `/System/Library/CoreServices/SystemVersion.plist` | the `ProductVersion` key |
| Windows | nothing is read | neither field is sent |

Everything else in those files is left where it is. Not `PRETTY_NAME`, not
`BUILD_ID`, not `VARIANT`, not `HOME_URL`; on macOS not `ProductBuildVersion`
(`24D70`) and not the serial number, hardware model, or anything else about
the machine — the plist holds none of that, and this reads one key out of it.
So `ubuntu` and `24.04`, never `Ubuntu 22.04.3 LTS (Jammy Jellyfish)`.

Nothing is run to find this out: both are file reads, so no `sw_vers`, no
`lsb_release`, no subprocess of any kind.

Some systems name less than that, and the ping says so rather than
inventing a value:

- **A rolling release** — Arch, Void, Debian sid — has no `VERSION_ID`, so no
  `os_version` is sent. `arch` on its own is more honest than `arch` with a
  number attached to it.
- **No `ID`, or no os-release file at all** (a minimal container) reads
  `linux`, which is what the [os-release
  spec](https://www.freedesktop.org/software/systemd/man/os-release.html)
  says to default to.
- **Windows** sends neither: reading its version needs a registry crate or a
  subprocess, and neither is worth adding for this.

And if either value does not fit the shape the collector accepts, that field
is dropped and the rest of the ping is sent without it.

### About the terminal, the install and the machine

None of these goes out as your machine has it.

**The names are ours.** `terminal`, `install` and `runs_in` are words from
`src/telemetry/machine.rs` and nothing else. A terminal that isn't on the list
is sent as `other`, never by the name it gives itself: one that only you use
would say who you are. The list is `alacritty`, `apple-terminal`, `contour`,
`emacs`, `foot`, `ghostty`, `gnome-terminal`, `herdr`, `hyper`, `iterm2`,
`jetbrains`, `kitty`, `konsole`, `linux-console`, `mintty`, `neovim`, `ptyxis`,
`rio`, `rxvt`, `screen`, `st`, `tabby`, `tmux`, `vim`, `vscode`, `vte`, `warp`,
`wave`, `wezterm`, `windows-terminal`, `xterm`, `zed` and `zellij`.

**The sizes are rounded** before they are put in the ping: 12 cores are sent as
`8`, and a 16 GB and an 18 GB Mac both send `16`. The collector refuses any
other number, so it can't hold an exact one.

| field | where it is read |
|---|---|
| `terminal` | `TERM`, `TERM_PROGRAM` and the variables that terminals, multiplexers and editors set (`KITTY_WINDOW_ID`, `TMUX`, `NVIM` and the like), and the name your terminal gave if the app asked for it at startup |
| `install` | the folder the program runs from, and whether the license folder of the AUR package or `/run/alter-zero` of the Docker image is there. The path is not sent |
| `cpus` | how many cores the system lets the app use |
| `memory_gb` | Linux: the `MemTotal` line of `/proc/meminfo`. macOS: `/usr/sbin/sysctl -n hw.memsize`, the one command a ping runs. Windows: not read and not sent |
| `runs_in` | whether `/.dockerenv` or `/run/.containerenv` exists; the variables `container`, `KUBERNETES_SERVICE_HOST`, `WSL_DISTRO_NAME` and the ones an ssh login sets; on Linux, the kernel's release name and whether an ssh server started the app |

A variable is only looked at for whether it is set, or for which terminal it
names. What it holds is not sent.

Two headers ride along: `Content-Type: application/json` and
`User-Agent: alter-zero/{version}`. The reply is ignored.

## What is never sent

No prompts. No replies. No file names, paths, or contents. No working
directory. No model, provider, or API key. No hostname, user name, locale, or
session id. No hardware model or serial number, and no exact size. No timings,
and no record of which commands or features you used. Your conversations, your
rollout files and your input history never leave the machine.

There is one function to read if you want to check that rather than take my
word for it — `Ping::to_json` in `src/telemetry.rs` is the entire request
body, and the test `the_payload_carries_these_fields_and_no_others` fails the
build if another field is ever added. A second test fails it if the notice in
the app doesn't name everything the ping carries.

## The country, and your IP address

The ping itself carries no location. The collector reads the country from the
connection at the edge — Cloudflare's own lookup on the incoming request — and
stores the **two-letter code alone** (`PH`, `DE`, `US`, or `ZZ` when it has
none). Your IP address is never stored in the database and never written to a
log; the collector runs with request logging off for exactly that reason.

Doing it this way is deliberate: the alternative is asking your machine to
work out where it is, which means either shipping a geolocation database or
sending an address that should not be sent.

To slow spam, the collector also uses the connection's address in memory to
apply a limit of **60 ping attempts per minute** from one IPv4 address or
IPv6 network prefix (`/64`). People behind the same network share that
budget. Cloudflare's enforcement is approximate and applies separately at
each edge location.

The rate limiter receives only a keyed cryptographic digest that changes
each UTC day. The collector does not keep the address or a mapping back to
it, save that digest in the telemetry database, associate it with install
IDs, or send it to the app. This is separate abuse-prevention state, not
another field in your daily ping or a new location record. Excess requests
are refused before they can add a row; the app remains silent on a refused
ping, just as it does when the collector is unavailable.

## When it is sent

At startup, after the first frame is drawn, on a background thread. The app
never waits for it — a slow or unreachable collector costs you nothing, and a
failed ping is silent, since there is nothing you could act on.

It is also checked when you start a turn, so a session you leave open across
midnight is counted on the new day rather than only on the day you launched
it. Either way it is one ping per day: launch the app fifty times, or leave it
open and send a hundred messages, and the day still produces exactly one.

The one exception is the day you update. The ping names the app version, so
the first launch after `alter-zero update` sends the day's ping again with the
new one — under the same install id, so it is still one user, now on the new
version; the collector replaces that day's row rather than adding one.

The day — and the version that ping carried — is recorded only once the
collector has actually accepted the ping, so launching while offline does not
burn the day; the next launch that gets through counts. A collector that keeps
failing is tried once per day, not once per message.

## Turning it off

Any one of these is enough:

| how | scope |
|---|---|
| **`/settings` → Telemetry** | permanent, for your user, in every directory |
| **`ALTER_ZERO_TELEMETRY=0`** | that run (`0`/`false`/`no`/`off` all work; `=1` turns it on for a run) |
| **`DO_NOT_TRACK=1`** | that run — the [cross-tool convention](https://consoledonottrack.com), and it outranks the variable above |

When either variable turns telemetry off, the `/settings` row goes with it:
it reads `unavailable`, says why, and will not change, so nothing running in
the app can quietly opt you back in. Turning it *off* from the row always
works, whatever the environment says.

```bash
ALTER_ZERO_TELEMETRY=0 alter-zero        # this run
export DO_NOT_TRACK=1                    # every tool that honours it, including this one
```

There is also a case where it never runs at all: **no config home**. Without
`~/.alter-zero` (or `ALTER_ZERO_CONFIG_DIR`) there is nowhere to keep an
install id, and inventing a fresh one each launch would count one person as
many — so nothing is sent, and the `/settings` row reads `unavailable`.

Turning it off stops the sending; it does not delete what has already been
counted, since a row of `(day, random id, country)` has nothing in it to
identify the person who would ask.

The Telemetry row is the only `/settings` knob that is **not** per working
directory. Every other one is a fact about a project; this is a fact about
you, and an opt-out that quietly applied only to the folder you happened to be
in would be worse than useless.

## The notice

No ping is ever sent before this notice has appeared — not at launch, not
when you switch the row on. The first launch that would send one says so,
once, under the banner:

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

**When a ping comes to carry more, you are told again first.** The notice has
a number, and an update that raises it shows the new one, opening on *What
Alter Zero shares in its anonymous daily ping has changed*, before it sends
anything. Whoever updates from a version whose ping had only the app's version
and the system in it sees it once.

A run that will not ping — the variable or your saved choice says off — shows
nothing, because there is nothing to disclose.

## What is kept on your machine

`~/.alter-zero/telemetry.json`, which you are welcome to read or edit:

```json
{
  "enabled": true,
  "install_id": "6f1c2a4d9e0b7c3a5f8e1d2c4b6a7980",
  "last_ping_day": "2027-01-06",
  "last_ping_version": "0.26.0",
  "notice_version": 2
}
```

`notice_version` is the newest notice you have been shown. Setting
`"enabled": false` by hand is the same as turning the `/settings` row off.
Deleting the file resets the install: a new id, and the notice once more.

## What is kept on the server

One row per install per day — the primary key — and a second ping that day
from the same install updates that row (the ping an update sends moves it
onto the new version) rather than adding another:

```sql
CREATE TABLE pings (
  day     TEXT NOT NULL,  -- the UTC date the ping arrived, by the server's clock
  id      TEXT NOT NULL,  -- the anonymous install id
  country TEXT NOT NULL,  -- two-letter code from the edge; 'ZZ' when unknown
  version TEXT NOT NULL,
  os      TEXT NOT NULL,
  arch    TEXT NOT NULL,
  distro  TEXT NOT NULL DEFAULT '',  -- Linux only; '' elsewhere
  os_version TEXT NOT NULL DEFAULT '',  -- '' when the platform names none
  terminal  TEXT NOT NULL DEFAULT '',
  install   TEXT NOT NULL DEFAULT '',
  cpus      INTEGER NOT NULL DEFAULT 0,  -- a power of two; 0 when not sent
  memory_gb INTEGER NOT NULL DEFAULT 0,  -- the same
  runs_in   TEXT NOT NULL DEFAULT '',  -- '' for none of them
  PRIMARY KEY (day, id)
);
```

There is no rate-limit table or request log. Cloudflare's rate limiter keeps
separate counters keyed by the daily digest described above. A daily job
deletes telemetry rows older than 400 days, so the database is a rolling
window rather than a permanent history.

## Check it for yourself

Point the app at a collector you control and watch exactly what it sends:

```bash
# In one terminal — a server that prints whatever arrives:
python3 -c "
from http.server import BaseHTTPRequestHandler, HTTPServer
class H(BaseHTTPRequestHandler):
    def do_POST(self):
        print(self.rfile.read(int(self.headers['content-length'])).decode())
        self.send_response(204); self.end_headers()
HTTPServer(('127.0.0.1', 8787), H).serve_forever()"

# In another — a fresh config home, so this is a 'first install':
ALTER_ZERO_TELEMETRY_URL=http://127.0.0.1:8787/v1/ping \
ALTER_ZERO_CONFIG_DIR=/tmp/az-telemetry-check alter-zero
```

The first terminal prints the one line the app sends, and nothing else, for as
long as you leave it running. `scripts/smoke.sh` Phase 115 is the same check,
automated.

## Running your own collector

Forks and self-hosters are the reason `ALTER_ZERO_TELEMETRY_URL` exists.
[`telemetry/`](telemetry/) is a complete Cloudflare Worker over a D1 database
with a website: users per day, per country, per app version, per platform
(`ubuntu 24.04`, `macos 15.3.1`) and per terminal, install and machine size,
and the pages to write an announcement and read its answers.
[`telemetry/README.md`](telemetry/README.md) deploys it in about five
commands. Point your build at it with that variable, or change
`telemetry::DEFAULT_ENDPOINT` in `src/telemetry.rs`.

## Announcements

Four other requests leave your machine on their own: this one, and
[the update check](#the-update-check),
[the automatic recap](#the-automatic-recap) and
[the prompt suggestion](#the-prompt-suggestion) below.

Now and then the project has something to tell everyone who uses the app, or a
question for them. It stands on one line above the input box until you have
dealt with it, and `/announcements` opens it.

**Looking for news sends nothing about you.** Once a day after the first
frame, once more on the day you update, and when you open `/announcements`,
the app asks the collector what there is to say:

```
GET https://alter-zero-telemetry.linuztx.workers.dev/v1/announcements
User-Agent: alter-zero/0.26.0
```

**No body, no install id, no query string.** Everyone gets the same reply, and
your own copy of the app decides which of it is for your system and version, so
the collector never learns what you were shown, or that you saw it. It goes by
the notice's rule too: nothing is asked before the notice has appeared.

**An answer is sent only when you give one**, and the page says what goes with
it before you do. This is all of it:

```json
{"v":1,"announcement":"k3v9q2m7x1pd","response":"5b0e9a71c2d84f36a1e07b93d5c8f264","choices":[1],"text":"hjkl in the text box","version":"0.26.0","os":"linux","arch":"x86_64","distro":"ubuntu","os_version":"24.04"}
```

| field | what it is |
|---|---|
| `v` | the payload's shape version |
| `announcement` | which one you answered |
| `response` | 16 random bytes drawn for this one answer, so sending it again changes it instead of adding another. It is **not** your install id and is never used twice, so your answers can't be tied to each other or to your pings |
| `choices` | the rows you picked, counted from 0 |
| `text` | what you typed, and nothing else. The value of a secret stored with `/secrets` is masked before it leaves. Not sent when you typed nothing |
| `version`, `os`, `arch`, `distro`, `os_version` | the ping's own fields, read the same way |

The collector adds the two-letter country, as it does to a ping. So write
nothing in an answer that you want kept private: the project reads it. Skipping
a question, reading news and leaving a line alone send nothing.

| how to turn it off | scope |
|---|---|
| **`/settings` → Announcements** | permanent, for your user, in every directory |
| **`ALTER_ZERO_ANNOUNCEMENTS=0`** | that run (`0`/`false`/`no`/`off`; `=1` turns it on for a run) |
| **anything that turns Telemetry off** | the app then never contacts the collector at all, so there is nothing to show |

What is kept on your machine is `~/.alter-zero/announcements.json`: the switch,
the last day it looked, what was live then, and what became of each. On the
server an answer is a row with the fields above, the country and the time it
arrived; it goes with its announcement, or after 400 days. The design is
[`docs/distribution/announcements.md`](docs/distribution/announcements.md), and
`scripts/smoke.sh` Phase 225 drives it against a local stand-in server.

## The update check

**Once a day**, after the first frame, the app asks whether a newer release is
out, so it can say so under the banner and point you at `alter-zero update`
(or, for an npm install, at `npm install -g @linuztx/alter-zero@latest`). It is
a separate feature with a separate switch, described in
[`docs/distribution/update.md`](docs/distribution/update.md), and it belongs in
this document because the document promises to be the complete list.

The whole request is one `HEAD` of the repository's releases page —

```
HEAD https://github.com/linuztx/alter-zero/releases/latest
User-Agent: alter-zero/0.1.0
```

— and the answer is a redirect to `…/releases/tag/vX.Y.Z`, whose tag is the
version. **No body, no install id, no query string**: nothing identifies the
install, and nothing is recorded by this project. GitHub sees the connection
the way it sees you opening that page in a browser, no more. It is not the
GitHub API and it downloads nothing; only `alter-zero update`, when you run
it, downloads a release archive and checksums. The command fetches the Unix
installer on Linux and macOS. Windows runs the bundled PowerShell installer.
The explicit command runs whatever the switches below say.

It is not covered by `DO_NOT_TRACK`, because it is not tracking: the
convention is about analytics, and this measures nothing. It has its own
switches instead, because a request to github.com you did not type is still
one you may not want:

| how | scope |
|---|---|
| **`/settings` → Update check** | permanent, for your user, in every directory |
| **`ALTER_ZERO_UPDATE_CHECK=0`** | that run (`0`/`false`/`no`/`off`; `=1` turns it on for a run) |

As with Telemetry, the variable withdraws the `/settings` row, which then reads
`unavailable`, so nothing in the app can quietly turn it back on, and without
a config home nothing runs at all. What is kept is
`~/.alter-zero/update.json`: the switch, the last day a check was attempted,
the newest version the last check found, and the last day the notice was
shown. `ALTER_ZERO_UPDATE_URL` points the check at another repository — a
fork of your own — and `scripts/smoke.sh` Phase 116 drives the whole thing
against a local stand-in server, so you can watch the one request it makes.

## The automatic recap

This one goes to the model provider you are using, never to this project.
When you have been away for five minutes (the terminal out of focus, or
nothing typed where it doesn't report that) and the agent has nothing left to
do, the app asks the model you have selected where the work stands, so the
answer is there when you come back. A shell still running in
the background does not hold it off. It sends the conversation's newest
messages and replies, the agent's questions and your answers to them, the goal
if it has one, the error a turn failed with, and the title when older messages
are left out: 32 KiB at most, and no tool output. Tools and a web search that
you switched on in your provider's settings are left out of it, where the app
knows the setting by its name, and so are `store`, `background` and
`conversation`, which would have the provider keep it. A request that failed is tried again where that can help, and then not
until you have been back or another turn has run.

**Auto recap** in `/settings` changes the five minutes, and `never` turns it off,
for that directory; `ALTER_ZERO_AUTO_RECAP_SECS=0` does for one run. The
offline demo sends nothing.
[`docs/slash-commands/recap.md`](docs/slash-commands/recap.md) says exactly
what the request carries.

## The prompt suggestion

This one goes to the model provider you are using too, never to this project.
When a turn has finished and you have typed nothing, the app asks the model for
the message you are likely to send next and shows it dim in the empty input box. It sends the conversation's
newest messages and replies, the agent's questions and your answers to them, the
goal if it has one, the error a turn failed with, and the title when older
messages are left out: 12 KiB at most, and no tool output. What the automatic recap leaves out of your provider's settings is
left out here as well.

**Prompt suggestions** in `/settings` turns it off for that directory, and
`ALTER_ZERO_PROMPT_SUGGESTION=0` for one run. `-p` runs and the offline demo send
nothing. [`docs/input/prompt-suggestion.md`](docs/input/prompt-suggestion.md)
says exactly what the request carries.

## The auto mode reviewer

This one goes to the model provider you are using too, never to this project,
and only as part of a turn you started. In `auto` mode a command that could
change something, an MCP call, and input typed into an interactive program are
each checked by the model before they run. The request holds that action, the
paths of the working directory and the agent's scratchpad, your own messages
and the agent's last actions cut to a fixed size, and no tool output. If the
command runs a script, the script's text goes with it, which may be a file the
agent has not read: up to three of them, 12,000 characters in all, and never
an `.env` file. Outside the working directory and the scratchpad only a file
that is a script, by its ending or its `#!` line, is read. The values of your stored secrets are left out of everything
in it.

**Ctrl+D** then **Tab** shows the conversation it reads. The other permission
modes send no such request, and neither does the offline demo.
[`docs/tools/permissions.md`](docs/tools/permissions.md) says exactly what it
carries.

## Why this is opt-out

An opt-in counter measures the people who go looking for a setting, which is
not the number anyone actually wants to know. The compromise the project makes
in exchange is the rest of this document: there is nothing personal in the
payload, the disclosure is in the app rather than buried here, the off switch
is one keystroke and honours a convention you may already have set globally,
and both halves of the system are in this repository where you can read them.
