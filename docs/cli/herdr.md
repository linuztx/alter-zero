# herdr support — the pane's state, reported by the agent itself

**Run alter-zero in a [herdr](https://herdr.dev) pane and the sidebar tells
the truth about it: working while a turn runs, blocked the moment a
permission prompt or a question waits on you — or a turn has failed — idle,
"done" until you look, when the turn ends, and back where it was after a
herdr restart.** Nothing to install or configure: herdr sets three variables
on every process in a pane, and when the app finds them it reports to herdr's
local socket on its own. **In [herdr-core](https://herdr.dev/core)**
(`hc`, the runtime under the Herdr app), which sets `HC_TERMINAL_ID`
instead, the same state goes to the terminal itself as an OSC 7501 escape
(*herdr-core: the state as an escape*).

herdr is a terminal multiplexer for coding agents. It recognises the agents it
ships rules for by their process and their screen; it has none for
alter-zero, and a third-party agent cannot add screen rules (herdr's manifest
overrides key on the agents it already knows). What it offers instead is
self-reporting — herdr's *Add Herdr support* page — and a self-reporting agent
is the pane's only authority: no screen scraping, no hooks file, no
`herdr integration install`. The pure half and the socket worker are
`src/herdr.rs`; the boundary is `src/tui/herdr.rs`. Everything below was
checked against herdr 0.9.3's source (the latest release, 2026-09-29), not
only its docs, and the parts that decide behaviour were run against a real
herdr.

## What the sidebar shows, and when

The state is **derived from the app, never tracked as events**:
`herdr::activity(&App)` reads what the session is doing at every loop
bottom, after everything that iteration did, and `herdr::Tracker` turns it
into what herdr is told — first match wins:

| herdr state | while |
|---|---|
| `blocked` | A permission prompt or an `AskUserQuestion` modal is open (`App::modal_open`) — whoever raised it, a background subagent included — or the startup review of hooks and project MCP servers waits for an answer ([config-review.md](../config/config-review.md)): nothing it asks about runs until then. Or the conversation on screen is open in another alter-zero, shown read-only under the open-elsewhere notice ([session-lock.md](../sessions/session-lock.md)): nothing is sent until R takes it, f forks it or n leaves it for a new conversation. |
| `working` | A reply, a `/goal` continuation, a `!` command, `/compact` or `/init` is in flight. |
| `blocked` | The last turn failed on a backend error — until a turn starts again, or the conversation is replaced or rewound (`/clear`, `/resume`, a backtrack). |
| `working` | A subagent is at work — running, or settled with a message or a Tab follow-up queued for it. |
| `idle` | Otherwise. |

herdr derives the fourth state itself: **done** is idle the user has not
looked at yet. A move from working or blocked to idle is a *completion* —
the "finished" toast and sound when the pane is not in view — and entering
blocked is the "needs attention" one. Those two notifications shaped every
rule:

- **No idle between chained turns.** Because the state is read at the loop
  bottom, after the turn end has already dispatched whatever comes next —
  a queued message, a background notice's follow-up turn, an auto-compaction
  — a chain of turns reports one `working` and one `idle`, never a false
  "finished" in the middle of it (the job herdr's own reporters do with a
  250 ms debounce or Pi's `agent_settled`).
- **Subagents at work are work.** The lead's turn can end with agents still
  at it, and their results start the next turn by themselves; reporting idle
  there would announce "finished" while the work goes on, and again when it
  really ends. An agent that settled with something queued for it counts
  too — a message its loop takes up, or a Tab follow-up the boundary hands
  over at the next tick (`herdr::agent_busy`) — or the moment between its
  settle and its next run would be a "finished" of its own. This
  deliberately differs from herdr's newest rule for its own Grok and agy
  support, which counts anything left running at the prompt as idle —
  because there a background *monitor* can run forever and hung `herdr agent
  wait` for an hour. A subagent always finishes; a background **shell** may
  not (a dev server runs until stopped), so shells never count, which is
  herdr's own Claude rule.
- **A failed turn stays blocked.** Idle would be a completion — herdr's
  "finished" — for a turn that died on a rate limit, a refused request or an
  expired key with its work half done. Blocked is herdr's "needs attention",
  which is what it is: the user has a decision to make (retry, switch model,
  sign in again), and the message says what happened —
  `Turn failed: HTTP 429: …`. The hold is released by the user moving past
  it: any turn starting (a retry, a queued message, a follow-up), or the
  conversation it ended leaving the screen — the tracker keeps the failed
  turn's history generation (`App::history_generation`, which a `/clear`, a
  `/resume` or a backtrack moves) and drops the hold once it changes, for
  good. An open modal still outranks it, and it outranks a subagent still at
  work beside it. Only the lead's turn holds: a subagent's failure is the
  lead's to read.

A blocked report carries what it waits on in one line — `Bash command: cargo
test`, `Create file: src/hello.py` (the path as the prompt's own target row
shows it), `Tool use: Deepwiki - ask_question`, `Question: Which database?
(+2 more)`, `Trust hooks: Stop, PreToolUse · bash`, `Enable MCP servers:
github`, `This conversation is open in another app`, `Turn failed: …` — every run of whitespace and control characters
one space, so a terminal escape in a command line never reaches herdr, cut at
80 characters. herdr 0.9.3 stores the message but shows it nowhere yet; it is
sent because the docs ask for it, and costs a few bytes.

## The session, and coming back after a restart

Every report carries the command that brings the session back:

```
alter-zero --resume 18dbf0f64f371a36-4473
```

once the conversation has a rollout file (the first message), and `alter-zero`
alone before that and after a `/clear` — the fresh session the pane was.
herdr keeps the newest such command per pane and, after a **cold restart** of
its server (with `resume_agents_on_restore`, the default), types it into the
restored pane's shell in the pane's own directory. Nothing short of a release
clears a command herdr holds, so a report without one would leave the last
session's in place: a `/clear` followed by a herdr restart would bring back the
conversation the user had just cleared. The bare command replaces it.

The first word is the name the app was invoked by (`argv[0]`'s basename, `az`
or `alter-zero`: `docs/cli/cli.md` *The program's name*) and is offered only
when an executable of that name (`az.exe` on Windows) is on `PATH`, since that shell
is where herdr runs it — and herdr replays no scrollback for a pane with a
resume command, so a name the shell cannot find would cost the pane its
history *and* its session. A development build run by path reports no command
at all. herdr validates the command (`[A-Za-z0-9_.-]` first word not leading
with `-`, no apostrophe or control character anywhere, ≤ 64 words, ≤ 8 KiB)
and refuses an invalid one **together with the state it rode in with**, so
`herdr::resume_argv` applies the same rules first: a session id that breaks
one is left off, offering the fresh launch rather than losing the report.
The command needs herdr ≥ 0.9.2; an older herdr ignores the unknown key.

A session whose directory is not the one the pane's shell stands in, after
`-C` or a `/worktree` switch (`docs/sessions/worktree.md`), starts its command
there, as the exit hint does:

```
alter-zero -C /home/me/.alter-zero/worktrees/9378/app --resume 18dbf0f64f371a36-4473
```

herdr types the command in the pane's own directory, and `--resume` resumes
where it is run: without the `-C`, a restore would carry on in the checkout
the user left, and its edits would land there. The fresh launch, before the
first message, goes there too. A directory herdr's rules refuse takes the
session with it, offering the bare fresh launch rather than resuming the
conversation in the wrong tree. Each session compares its working directory
with where the launching shell stood (read in `main` before `-C` moves the
process) once, as it starts, so a switch's first report carries the new
command.

`/resume` reports the new command at once (the report differs, so it is sent
even though the state did not change), and a `--resume`/`--continue` launch
carries it on its very first report. No `agent_session_id` is sent: herdr
keeps one only from its own integrations.

## The wire

herdr's API socket is an `AF_UNIX` stream socket at `$HERDR_SOCKET_PATH`
speaking **one request per connection**: one compact JSON line ending in
`\n`, one reply line back, then the server closes. A line that never ends is
dropped unanswered.

```json
{"id":"alter-zero:1791290217491819","method":"pane.report_agent","params":{"pane_id":"w1:p3","source":"alter-zero","agent":"alter-zero","state":"working","seq":1791290217491819,"resume_argv":["alter-zero","--resume","18dbf0f64f371a36-4473"]}}
{"id":"alter-zero:1791290262462611","method":"pane.release_agent","params":{"pane_id":"w1:p3","source":"alter-zero","agent":"alter-zero","seq":1791290262462611}}
```

The reply is `{"id":…,"result":{"type":"ok"}}` or `{"id":…,"error":{"code":…,
"message":…}}` (`pane_not_found`, `invalid_resume_argv`, …). `source` and
`agent` are both `alter-zero`: herdr's own sources are `herdr:`-prefixed,
and an agent name herdr knows (or an alias of one) would be rewritten into
that agent and judged by its rules. Keys the app does not know are left out,
never sent as `null`; herdr ignores keys it does not know, so a newer field
never breaks an older herdr. `herdr::send` writes only to a socket this user
owns — the path's own entry, never followed through a symlink, since what is
checked must be what is connected to — because a report can carry the
command a prompt asks about. herdr's socket is its owner's alone anyway.

**`seq` is the whole ordering contract.** herdr keeps, per pane and per
source, the highest `seq` it has accepted, and drops any request that does not
exceed it — still answering `ok` — for the **lifetime of the pane**, across
the agent quitting and relaunching in it. So `herdr::next_seq` follows the
clock in microseconds (the unit herdr's own plugin reporters count in; its
shell hooks count nanoseconds, which is fine because the mark is per source)
and steps one past the last value when the clock has not moved on or went
back; a relaunch outranks the process before it because the clock has moved
on, and the unit must never become a coarser one, or the old mark would
outrank every new request. The id is `alter-zero:{seq}`, unique for free.

Every turn, then, is a handful of requests — `working`, maybe `blocked` and
`working` again, `idle` — and a quit is one `release`, which tells herdr to
forget the agent, its state and its resume command and to read the screen
again. The release is the last thing a quit does (`/quit`, Ctrl+C on an empty
composer), after the `SessionEnd` hooks and the MCP servers' teardown, so the
pane is the agent's for as long as any of it runs — and dropping the
reporter sends it too, so a loop that bails out on an error still hands the
pane back. It is never sent on `/clear` or `/resume`, where the next report
names the new session instead. A process that dies without one — killed, or
hung up by its terminal closing (there is no handler: the hang-up's default
ends the process) — is caught by herdr ≥ 0.9.2 within about a second, once
the pane's shell is back alone in the foreground.

## Never in the agent's way

herdr's own advice is "don't let Herdr slow your agent down", and the code is
built to it:

- **The loop never touches the socket.** `Session::sync_herdr` runs at every
  loop bottom (after the recorder's sync, so the first message's report
  already names the file it created), reads `herdr::activity` and posts the
  report `Tracker::update` answers — only when the state, its message or the
  session changed: a compare and nothing else on the common path. Outside
  herdr there is no reporter at all: no thread, no I/O.
- **One worker, one request at a time, newest report only.** `herdr::Reporter`
  owns a detached thread draining a single slot: a report the worker has not
  sent yet is replaced by a newer one, never queued behind it, and requests
  go out one at a time — herdr serves every connection on its own thread, so
  two in flight at once could be applied out of order. The worker owns the
  `seq` and stamps each send fresh.
- **Bounded, silent failure — and repair.** Each request's write and reply
  are bounded at 500 ms; a refused or failed send is retried after 1 s, 2 s,
  4 s … up to 30 s (`Timing::resend_after`), and a delivered one is re-sent
  every 30 s while nothing changes. herdr holds a self-reported state with no
  expiry, so without the resend a report lost to a timeout — or to herdr's
  live upgrade (`herdr update --handoff`), which carries the state of six of
  herdr's own integrations across and drops everyone else's — would stand
  wrong until the next change: an idle session, or one waiting on a prompt,
  would vanish from the sidebar until it was next used. A resend of an
  unchanged state notifies nobody (herdr compares the state before raising
  anything); an absent herdr costs a failed connect every half minute.
- **The quit waits at most 400 ms.** `release` replaces any unsent report,
  nothing is reported after it, and the quit waits that long for the worker
  to write it before the process exits regardless. Against a socket nobody
  listens on, the connect fails at once and the quit is not delayed at all.

## herdr-core: the state as an escape

herdr-core replaces herdr's panes with terminals, and its socket takes no
reports: a terminal's status comes only from what the program in it writes
to the terminal, the **Program Status Protocol**, OSC 7501. herdr-core sets
`HC_TERMINAL_ID` (an address such as `t1` or `t1b`) and `HC_TERMINAL_SOCKET`
on a terminal's processes, and none of herdr's variables. `herdr::host` finds
it by the first, which is herdr-core's own test in its agent skill ("If
`$HC_TERMINAL_ID` is set, you're running inside herdr-core"), once no herdr
pane was found: a herdr pane's three variables win, since that is where the
socket reports work. `ALTER_ZERO_HERDR=0` turns this off too. The escape
needs no socket, so it works on every platform.

The state is derived as above (`herdr::activity`, then `herdr::Tracker`), and
`herdr::Escapes` turns each report into one escape:

| escape `state` | while |
|---|---|
| `blocked` | A modal, the startup review or the open-elsewhere notice waits (the first row above), with `kind=permission` for a permission prompt or the startup review and `kind=question` for an `AskUserQuestion` modal. |
| `working` | A turn runs, or a subagent is at work. |
| `error` | The last turn failed, held exactly as the socket's `blocked` is. |
| `done` | A turn, or the subagents' work, ended on its own: the protocol's "finished a task, the result is waiting". |
| `idle` | Anything else at rest: at launch, after a turn is stopped before it finishes — Esc, or `/clear` or `/archive` in the middle of it, since the protocol asks for idle when the user cancels — and when `/clear` or `/resume` puts another conversation on screen. |

```
ESC ] 7501 ; state=blocked:kind=permission:app=alter-zero:msg=QmFzaCBjb21tYW5kOiBjYXJnbyB0ZXN0 ESC \
```

- **`app=alter-zero` rides in every report**, because a report replaces the
  terminal's record whole and herdr-core names the agent by it. Without it
  the terminal reads as the shell that started it.
- **`msg` is the blocked or failed message**, the same line the socket
  carries, in base64 as the protocol asks: its `…` and a path's own
  characters survive, and no byte of it can end the escape.
- **`done` comes once.** herdr-core keeps a `done` until the program reports
  again (hc's picker: "Done stays done after you looked"), and counts a turn
  each time the state leaves `working`. So a turn's end is `done` only when
  the report before it was `working` and nothing stopped it: every way of
  stopping a turn goes through `Session::abandon_inflight`, which marks it.
- **Nothing is sent twice.** The escape goes to the terminal itself, so it
  cannot be lost the way a socket request can: there is no `seq`, no
  keepalive and no retry, and an identical report is never written again.
  No resume command rides along either (herdr-core's resume protocol, OSC
  7577, is not spoken yet).
- **The loop writes it, between frames.** `Session::sync_herdr` runs at the
  loop bottom, where every paint has flushed, and writes the escape in one
  write through `InlineViewport::write_escape`, never from a worker, so it
  can never land inside a frame. A headless run (`-p`) writes none.
- **The quit clears it**: `state=clear`, where the herdr release goes, so the
  terminal keeps no `done` or `error` for a process that has gone. herdr-core
  forgets a terminal's status by itself when the terminal's program ends, and
  within half a second of the terminal's own shell coming back to the
  foreground on Unix, but not under a nested shell, which the clear covers.
  A loop that bails out on an error writes no clear.
- **Nested agents keep `HC_TERMINAL_ID`.** Unlike herdr's pane id, it opens
  no channel to the status: a program the session starts writes into the
  pipe or the terminal the session gave it, never into this one, and `hc` in
  the model's shells needs the variable to find its terminal.

Checked against herdr-core 0.1.23's source (2026-12-01) and the protocol's
parser in its Ghostty (`src/terminal/osc/parsers/program_status.zig`,
protocol revision 0.4): `state` is required, `kind` is read only with
`blocked`, `app` is at most 32 characters of `[A-Za-z0-9_.+-]`, `msg` is
standard base64 of at most 2048 decoded bytes, and the whole escape stays
under 4096 bytes, which the 80-character message keeps it far below.

## The session's title and the agent's name in the Herdr app

The Herdr desktop app shows a terminal's **title** beside its agent: in the
agents list, on the tab bar and in the pane header. The title is the
terminal's own, set with OSC 0 or 2 (herdr-core records it per terminal and
sends a `title` event when it changes), so alter-zero's is the conversation's
title and the project's name, `Fix the wrap bug | alter-zero`, written on
every platform and in every terminal (`docs/screen/terminal-title.md`). Herdr
drops a title that is only the program's name, a path or the terminal's
address, so before the conversation is titled, a tab keeps its own name.
The **Terminal title** row in `/settings` turns it off.

### The agent's name and icon in the Herdr app

The agent's **program** — the name and icon a row and a pane header show it
under — is not something an agent can send: no OSC 7501 key carries a name
or an icon. Herdr looks the report's `app` up in its program table
(`programs.json`, built in, with the person's own file on top of it), and an
`app` it does not list shows as itself with the generic agent icon:
`alter-zero`. Herdr ships no entry for alter-zero, so a session in a
herdr-core terminal adds one to the person's file itself (`herdr::program`,
written by `src/tui/herdr.rs`), once at launch, on a thread of its own:

```json
{ "programs": {
    "alter-zero": { "name": "Alter Zero", "icon": "icons/alter-zero.svg", "tint": false,
                    "tile": "#1c1d21", "color": "#ffffff",
                    "run": ["alter-zero"] } } }
```

with the Crest mascot (`assets/crest.svg`, built into the binary) written to
`icons/alter-zero.svg` beside Herdr's own icons. The icon is an SVG with no
ground of its own, as Herdr's built-in agents' icons are: it stays sharp at
every size Herdr draws it, and the entry's dark `tile` is its ground
(`assets/crest.png` stays opaque for the places that have none). Herdr reads the file live,
so the row turns into **Alter Zero** with its icon within a moment, and the
entry's `run` puts alter-zero in Herdr's menu of agents to start.

- **Where**: Herdr's own folder, found as Herdr finds it —
  `$HERDR_APP_HOME`, else `$XDG_CONFIG_HOME/herdr-app`, else
  `~/.config/herdr-app`, on macOS too. Only a folder that exists is written
  to: herdr-core without the app has no use for one, and none is created.
- **The person's file stays theirs.** The entry is appended to `programs`,
  every other key kept in its order. A file that already has an
  `alter-zero` entry — in any case, as Herdr matches keys — is never
  touched, so a name or icon of their own wins and deleting a field of ours
  sticks. Nor is one where another program's `match` already names
  `alter-zero`: Herdr matches a key before a `match` name, so adding ours
  would take the name from theirs. A file Herdr would not read is left for
  them to fix: bad JSON, `programs` not an object, or any field of the wrong
  type (`name`, `icon`, `tile`, `color` not a string, `tint` not a boolean,
  `run`, `match`, `shells` or `interpreters` not a list of strings — null
  optional fields are fine), for which Herdr drops the whole table. An
  unreadable file is never written over.
- **Only a regular file is replaced.** A `programs.json` or icon that is a
  symlink (a dotfiles manager's) or anything else stays as it is, its
  target untouched. A replaced file keeps its permissions, and every write
  goes through a temp file renamed into place, so Herdr never reads half a
  file.
- **The icon follows the build**: rewritten when it is missing or differs
  from the one built in, the way Herdr keeps its own shipped icons. To use
  another icon, point the entry's `icon` at another file.
- **Silent.** A failure costs the icon and nothing else; nothing is shown.
- **`ALTER_ZERO_HERDR=0`** writes nothing, with everything else here.

The key is `alter-zero` because that is the `app` every report carries: the
one spelling herdr's and herdr-core's rules accept (`[A-Za-z0-9_.+-]`, no
space), so the name on the wire never changes. The entry has no `match`:
Herdr also names a terminal by the program it runs, and `az`, the short
name, is Azure CLI's too, whose terminals would then show as Alter Zero.
A session started as `az` is named all the same, by its report. The same
entry is what an
upstream change to Herdr's built-in table would add (the same SVG in its
`defaults/icons/`), after which the file's entry, on top of the built-in
one, changes nothing.

## Nested agents stay out of the pane

Every process in a herdr pane inherits its variables. An agent run *by* the
session — `claude -p` or `codex exec` in a `bash` call, a hook that asks
another model for a review, an MCP server that is an agent itself (`codex
mcp-server`), another alter-zero — would report into this pane under them,
and one of herdr's official integrations doing so is not a fight over the
state but the end of it: its session report makes that agent the pane's
session owner, after which herdr drops every report alter-zero sends —
answering `ok` — for as long as the pane lives, a relaunch included (herdr's
`current_session_owner_conflicts`; reproduced against a real herdr with the
Claude and Codex integrations). A third-party source cannot claim the pane
back: herdr keeps a session identity only from its own integrations.

So **nothing the session starts gets `HERDR_PANE_ID`**: the model's terminal
sessions (`pty::spawn`'s `FOREIGN_TERMINAL_VARS`, beside `TMUX_PANE` and
`WEZTERM_PANE`, for the same reason — it names the pane the TUI is drawn in,
not the session's own terminal), every pipe-run child — the `!` shell, the
hooks, a `bash` call with no terminal to be had (`subprocess::command_in`) —
and the MCP stdio servers (`StdioTransport`, where a server's own config
naming the variable still wins). Every herdr integration requires a pane id,
so they all stand down, and so does a nested alter-zero, whose `herdr::pane`
needs one too.

Why the pane id and not `HERDR_ENV`, which every integration also requires
to be `1`? Because herdr's own tools read that one: herdr's agent skill opens
with `test "${HERDR_ENV:-}" = 1` and tells the agent to say it is not inside
herdr and stop when it fails, and herdr refuses to start nested when it sees
it. Without the pane id, herdr's CLI still works from every child —
`HERDR_ENV`, `HERDR_SOCKET_PATH` and `HERDR_BIN_PATH` stay, so the model can
list panes, split one, start an agent there — and what it loses is
`--current`, an untargeted command going to the focused pane instead. That
is exactly the environment herdr gives its own popups, the one other place a
process runs under herdr without being a pane's occupant (`without_pane_identity`
in its source); it also keeps `herdr pane run --current` from typing into the
TUI itself.

## Pictures in a pane

Separate from the state reports, and needing no setup either: a herdr pane
draws alter-zero's pictures (a pasted screenshot, an image `read`) as kitty
graphics. herdr's emulator is libghostty, which speaks the kitty graphics
protocol, unicode placeholders included, but a pane's environment names none
of it — `TERM=xterm-256color`, `TERM_PROGRAM=herdr`, and the outer terminal's
`KITTY_WINDOW_ID` stripped — so detection by environment alone fell to
half-blocks there. Where the environment names nothing, alter-zero asks the
terminal inside its startup cursor query, and herdr answers `OK` and calls
itself `libghostty` (`docs/rendering/images.md` *Asking the terminal*). herdr's
`terminal.kitty_graphics` setting has been on by default since 0.9.0; with it
off, a pane's terminal has no kitty graphics to answer for, says nothing, and
the pictures stay half-blocks. herdr then draws the picture on its own outer
terminal, so what an outer terminal without kitty graphics shows is herdr's
call; `terminal.kitty_graphics = false` in herdr's config, or
`ALTER_ZERO_IMAGE_PROTOCOL=halfblocks` in the pane, keeps half-blocks there.

## Links in a pane

Also separate from the reports, and also needing no setup: in a herdr pane a
reply's `[label](url)` is shown as its label alone, the address behind it as
a hyperlink (`docs/rendering/links.md` *Labelled links*). That presentation is used
only where something is known to open the hyperlink, and the pane's own
`TERM_PROGRAM=herdr` is what says so here — herdr's emulator keeps an OSC 8
link clickable after it renders the pane (herdr 0.5.6), and Ctrl-click opens
it (0.6.3), provided the outer terminal passes that click on to herdr. The
variable is the pane's, not a leftover: it outranks whatever the terminal
herdr itself was started from left in the environment.

Where the click does not arrive — an outer terminal that keeps Ctrl-click
for itself, a herdr older than those releases — the address is behind a link
nothing opens. `ALTER_ZERO_LINK_TARGETS=show` in the pane puts it back on
screen, as it is everywhere the app cannot vouch for the terminal; `/copy`
and `/export` carry the address either way. `ALTER_ZERO_HERDR` does not
touch any of this.

## Turning it off

`ALTER_ZERO_HERDR=0` (`false`/`no`/`off`, the usual grammar) turns it off for
a run: no reporter is started, nothing is sent, and herdr treats the pane as
an unknown program. In herdr-core no escape is written, and `hc` names the
terminal after the program it started, the shell. There is no `/settings` row — outside herdr the feature
does nothing, and inside it the reports are the point of running there.

## Testing

`src/herdr.rs`'s unit tests pin `herdr::activity` against real `App` states (a
turn, a `!` command, a compaction, each modal and its message, the
open-elsewhere notice below them, a running, a
settled and a follow-up-holding subagent, the history generation), the
tracker's state machine (the ranking, the failure hold and both ways it ends,
nothing sent while nothing changed, the resume command following the
conversation and the session's directory), the pane detection with
`HERDR_ENV` exactly `1` and the off switch, the request shapes field by
field, `seq`, the resend schedule and herdr's resume-command rules, a
directory's included. The worker is tested against real Unix sockets:
reports in order under climbing `seq`s with the release last, a burst behind
a slow send collapsing to the newest, the release overtaking a waiting
report, a drop releasing, a release that waits no longer than told, posting
that never blocks on a dead herdr, a refused report sent again within the
first retry and a delivered one on the keepalive — each mutation-checked.
`send` is tested against real sockets too: the reply read back, a refusal
surfaced, a silent server costing its timeout, a missing socket failing at
once, a symlink to a live socket refused, a plain file never written.
`pty::spawn`, `subprocess` and the MCP transport each pin the `HERDR_PANE_ID`
drop. `smoke.sh` Phase 132 drives the real binary against a stub socket that
logs what it is sent: the launch's `idle` with `alter-zero` as its resume
command, a turn's `idle working blocked working idle` with the prompt's
message, `alter-zero --resume {id}` on every report from the first message
on, strictly climbing `seq`s, a `!` command seeing no pane id but herdr's
marker and socket, the release as a quit's last request, a `--resume`
relaunch carrying its command on its first report and outranking the old
release, nothing at all with `ALTER_ZERO_HERDR=0`, a dead socket costing a
turn and a quit nothing — and, through the real backend against a stub
provider that refuses every request, a failed turn reporting `blocked` with
`Turn failed: …` and holding it until a `/clear`, whose report goes back to
`idle` with the bare `alter-zero`. The fixture unsets every `HERDR_*`
variable, so a suite run from a herdr pane never reports to the real one.
Its last launch runs with `-C` elsewhere: `alter-zero -C {dir}` on its first
report and `alter-zero -C {dir} --resume {id}` after a turn.

herdr-core's half is tested the same way. Unit tests pin `herdr::host` (the
terminal id alone is a host, a herdr pane outranks it, a blank id or the off
switch is none), the escape byte for byte (`state`, then `kind`, `app` and
the base64 `msg`, a UTF-8 message, the clear, the protocol's name and size
limits), `herdr::Escapes`' mapping (launch `idle`; a turn's `working` then
`done`; an interrupt's `idle`; `done` once; a prompt's `blocked`; a wait
that ends in rest `idle`; a failure's `error`; nothing twice and nothing
after the clear), `herdr::activity`'s need for each modal, and
`InlineViewport::write_escape` writing the escape whole, and nothing when
headless. `smoke.sh` Phase 132b drives the real binary in a pane whose raw
bytes `tmux pipe-pane` records from before the app starts: the launch's
`idle`, a turn's `working blocked working done` with
`kind=permission:msg=` decoding to `Create file: hello.py`, Esc's `idle`, a
`!` command seeing `HC_TERMINAL_ID`, a mid-turn `/clear`'s `idle`, `clear`
as the quit's last escape, `app=alter-zero` on every report and no escape
inside a synchronized frame, then nothing at all with `ALTER_ZERO_HERDR=0`
or in a herdr pane. Removing the mark `abandon_inflight` leaves makes the
phase fail on the interrupted turn's `done`.

`herdr::program`'s tests pin Herdr's folder (`HERDR_APP_HOME`, then
`XDG_CONFIG_HOME`, then the home, empty variables unset), the entry and its
key against the reported `app`, no `match`, the icon being the Crest SVG,
and the file's edits: a missing or blank file becoming the entry alone, the
entry appended with the person's keys in their order, an `alter-zero` entry
in any case kept, a program whose `match` names alter-zero kept, a file
Herdr cannot read or would reject for a field's type left alone, and null
or unknown fields no reason to stop. Phase 132b launches with a
`programs.json` of the person's own, mode 600, and checks the Crest SVG,
the appended entry and the mode kept, then that a launch without the app's
folder creates none and one whose `programs.json` is a symlink leaves the
link and its target as they were; returning early from the write, dropping
the permissions or following the link makes it fail.

## Limits

- **herdr's socket is Unix only.** herdr's Windows socket is a named pipe
  this integration does not speak; there, no reporter starts in a herdr pane.
  herdr-core's escape needs no socket and is written on every platform.
- **A herdr popup** has no pane id, so nothing is reported from one.
- **The blocked message is not shown** by herdr 0.9.3 (see above).
- **`--current` fails in the model's shells** (see *Nested agents*): herdr's
  CLI there behaves as it does in a herdr popup.
- **herdr-core gets no resume command.** herdr-core's own resume protocol
  (OSC 7577, with its `OSC7577_TOKEN`) is not spoken yet, so a restored
  herdr-core terminal does not bring the conversation back.
- **An error exit writes no clear.** herdr-core forgets the status once the
  terminal's own shell is back in the foreground; under a nested shell, or
  off Unix where herdr-core does not watch the foreground, the last state
  stays until another program reports or the terminal ends.
- **The Herdr app's folder is the local one.** A session on another
  machine, in a terminal the app shows remotely, writes the entry into that
  machine's folder, which the app does not read: there, the entry goes in
  the app's own `programs.json` by hand.
- **The variable is the only test.** A leftover `HC_TERMINAL_ID` in another
  terminal (a tmux started inside herdr-core) costs an escape per change,
  which a terminal that does not know OSC 7501 drops unseen.
