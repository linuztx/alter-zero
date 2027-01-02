# Collapsed tool groups — the non-verbose tool view

An agent spends much of a turn finding its way around before it changes
anything: a listing, a search, a file, another file. Drawn as a cell per call,
that exploring fills the screen with output nobody reads — a `● Bash(ls -la)`
over a directory listing, a `● Read(src/app.rs)` over ten numbered lines, a
`● Bash(grep -rn …)` over its matches — and pushes the part of the turn that
matters, the change and the reply, off the top. Claude Code's non-verbose view
folds such a run into one line, and this is that, ported — with the
throwaway files the agent writes into its own scratchpad folded in beside the
reads (*Scratchpad edits*, below), the **shell commands** it runs and the
running programs it drives (*Shell commands*, *Session steps*, below), and
the **MCP tools** it calls (*MCP calls*, below).

```
● I'll get my bearings first.

● Searching for 1 pattern, reading 2 files, listing 1 directory… (ctrl+o to expand)
  ⎿  $ grep -rn 'card()' .
```

while it runs, and once something that is not part of it arrives:

```
● I'll get my bearings first.

Ran 1 shell command, searched for 1 pattern, read 2 files, listed 1 directory (ctrl+o to expand)

● Found it: `card()` in `about.py` builds the line.
```

A shell command the model described shows what it is for while it runs —
the model's own `description` over the command itself:

```
● Showing current directory and list its contents… (ctrl+o to expand)
  ⎿  $ pwd && ls -la
```

```
Ran 1 shell command (ctrl+o to expand)
```

Every call is still recorded whole: the **Ctrl+O** transcript expands each one
exactly as before, the derived context (Ctrl+D) and the rollout are untouched,
and a `/resume` repaints the same line from the same records. The group is only
what the *conversation* shows of them.

## Verbose output

The `/settings` **Verbose output** row (`docs/config/settings.md`) chooses between
the two views, and it is **off by default** — the collapsed view, Claude
Code's default too. On, nothing groups at all: every call keeps the cell it
always had, byte for byte, so the row is a way back to the old design rather
than a third one. Cycling it purge-rebuilds the conversation, so what is
already in scrollback changes shape at once; `ALTER_ZERO_VERBOSE` seeds it for
a run (the smoke suite exports `1`, so its phases keep the per-call cells they
assert on).

Turned **off in the middle of a turn**, the members the turn already showed as
cells of their own — reads, commands, session steps — become the **open**
group (`App::hold_trailing_group`), so the rebuild draws them in the strip and
the next member joins them: otherwise scrollback would get one line for the
calls before the switch and another for the ones after it, while every later
rebuild — which reads the history as one
run — drew a single line. Nothing is held between turns, where a rebuild draws
a finished run's line by itself, nor once the run has ended (reply text, a
call of another kind, a subagent launch — though a `write` the model is still
writing into the scratchpad continues it, *Scratchpad edits*). Turned **on**, the open group lets
go and the rebuild paints its calls as cells.

## The two looks

**Live**, in the streaming strip, while the group is open:

```
● Reading 1 file, listing 1 directory… (ctrl+o to expand)
  ⎿  $ ls -la
```

- The bullet is the running tool's **blinking grey** (`docs/rendering/tool-pulse.md`),
  and it keeps blinking for as long as the group is open — **between calls
  too**. A read that has finished does not end the group: the model's next
  call may well be another read, and a cell that stopped blinking between
  rounds only to start again would say the work had stopped when it had not.
  It stops when the group closes (below): a call of another kind, text, an
  error, the turn's end.
- The clauses are in the reference's order — what the group did, then what it
  read: scratchpad edits, shell commands and the steps that worked a running
  program (typed into, waited on, stopped, listed the running sessions), the
  times it slept, its looks at the clock, the MCP servers it called, then
  searches, reads and listings — each verb in the tense the group is in
  (`Making`, `running`, `typing into`, `sleeping`, `checking`, `calling`,
  `searching for`, `reading`, `listing`), the first capitalised, the counts
  **bold**, the nouns pluralised past one (`1 pattern`, `2 patterns`;
  `1 directory`, `2 directories`), the line closed by a `…`.
- While the row shows a shell command the model **described**, the headline
  is that description instead of the clauses (*Shell commands*, below).
- The `⎿` row says what the group is doing, **one call's value at a time,
  in the order the calls ran** (*The hint row*, below), and between rounds it
  keeps saying what the group last did. A read or a scratchpad edit names its
  file (by the session's path display rule, `docs/tools/tools.md` *Path display*),
  **wrapped** under the corner when the row is too narrow for it — a path's
  file name is at its end, which a cut would take — over as many rows as it
  takes; a command is `$ {command}` as it was typed — every line that has
  text on a row of its own, its spacing kept — **wrapped** the same way, the
  rows after the first hanging under the text after the `$ `; a session step
  names the session by its command and what it typed, `$ ./configure.sh ←
  y⏎` (*Session steps*, below); an MCP call is the call as its permission
  prompt names it, `Deepwiki - ask_question(repoName: "…")` (*MCP calls*,
  below). A path is never cut with a `…`; a long command or call is cut the
  way its own cell's header cuts it (*What the row says*, below).
- The dim `(ctrl+o to expand)` is the first thing a narrow terminal drops;
  past that the clauses are cut with a `…`.

### The hint row

A parallel batch resolves in milliseconds — three reads and a listing are
done before the next frame is drawn — so a row that named the newest call
showed only the batch's **last** value, and the others never reached the
screen at all. The reference has the same problem one step removed: it holds
each hint for `MIN_HINT_DISPLAY_MS` (700 ms), but as a *throttle* (its
`useMinDisplayTime`), which drops every value that arrives during the hold
and shows the newest once the hold ends — so its batch, too, jumps from the
first value to the last.

Here the row is a **queue**. The values are the group's calls in the order
they ran — the held ones, then the running one — and the row steps through
them one at a time, each holding it for [`GROUP_HINT_HOLD`] (the reference's
700 ms) before the next replaces it, never skipping one however late a frame
comes. A read and a listing in one round read

```
● Reading 1 file, listing 1 directory… (ctrl+o to expand)
  ⎿  README.md
```

for 700 ms, then

```
● Reading 1 file, listing 1 directory… (ctrl+o to expand)
  ⎿  $ ls -la
```

while the clauses count the whole round from the start. A call still waiting
its turn in a batch is never shown ahead of the ones before it (the batch's
first call stands in until something has run), a group a round at a time
shows each call's value the moment it runs (the model's seconds of writing
its next call are longer than the hold), and the last value stays on the row
until the group closes. The queue lags reality by at most one hold per call
that finished faster than one — a few seconds for a large batch, played out
while the model writes its next call. It is deliberately not capped: a cap
that let the oldest waiting values go would skip a large batch's **first**
calls, the very values this queue exists to show, and the lag ends with the
group anyway, since a closed group resets the row.

The state is pure: `App::group_hint` — which call is on the row and since
when — stepped by [`App::advance_group_hint`] on the boundary's frame clock
(the reading `set_pulse` takes, injected before every draw), and reset
whenever a group closes, so the next group starts from its own first call.
The permission prompt's still frame steps through the held calls alone,
since the call it asks about has a cell of its own there — on a frame booked
for each step (`App::group_hint_step_in`), the prompt otherwise drawing none
(`docs/performance/idle-cpu.md`).

A command that is still running after two seconds (`TOOL_GROUP_CLOCK_DELAY`,
the reference's threshold) wears its own **clock** at the end of the row —
`$ grep -rn todo . (12s)`, then `(12s · 34 lines)` once it has printed — so a
long search reads as alive rather than frozen. The clock stays whole on the
command's last row when it fits. If the command is already cut, move the
`…` back just enough to fit the clock or the outcome, such as `(exit 101)`.
Otherwise a final update from `1 line` to `2 lines` can push the clock onto
a new row for a single frame. Keep a fully visible command intact. The
clock goes below it if needed, as it does when even the `…` and clock
cannot share a row.

The clock is the command's own
(`App::command_elapsed`) and rides only its own value: while the row is still
showing an earlier call, it shows no clock at all. A command running long
enough for Ctrl+B shows that hint on the group's last row if it fits. For
`bashwait` or `bashsend`, whose session already runs in the background, the hint
reads `(ctrl+b to stop waiting)`. A running `bashwait` and `bashsend` wear the
clock like a command: they stream their session's output the same way.

Once a shell command or a session step has resolved, the same slot says how
it ended when that is not plainly done (*What the row says*, below):
`$ ./configure.sh (waiting for input)`, `$ cargo test (exit 101)`.

**Settled**, in scrollback, once the group closes:

```
Read 1 file, listed 1 directory (ctrl+o to expand)
```

Bullet-less, flush at the margin and dim throughout — the settled thought's
dress (`docs/rendering/thinking-stream.md`, `Thought for 4s · 1.2k tokens (ctrl+o to
expand)`), since what is left is a fact about the turn rather than something
happening. The counts stay bold.

## Which calls join a group

A **member** is a call the group takes ([`app::is_group_member`]):

- a `Read` of a file — any but an **image** (`png`, `jpg`, `jpeg`, `gif`,
  `webp`), whose cell is the picture drawn under it (`docs/rendering/images.md`):
  folded into a group's line it would draw nothing, so an image read always
  keeps a cell of its own;
- a `Bash` command that only reads, by [`read_only::read_kind`] — a
  **listing** (`ls`, `tree`, `du`), a **search** (`grep`, `rg`, `find`, `fd`,
  `which`, …) or a **read** (`cat`, `head`, `tail`, `wc`, `jq`, `sed -n
  '1,40p'`, `awk '{print $1}'`, …). A pipeline or list takes its strongest
  kind — a listing wherever one appears, else a search, else a read, the
  reference's precedence — so `ls | grep x` lists and `cat f | grep x`
  searches; `echo`, `printf`, `true` and `cd` ride along without a kind of
  their own, so `cd src && ls` is a listing;
- any other `Bash` command — a **shell command**: a build, a test run, a
  script, `pwd && ls -la` (*Shell commands*, below);
- a `bashsend`, `bashwait`, `bashkill` or `bashlist` — a **session step**,
  working a program `bash` left running (*Session steps*, below), and the
  legacy `bash_session` as the step its call does now;
- a **`sleep`** of a turn in persistent mode, once it has slept, and its
  **`current_time`** (*Sleeps*, below);
- a `Write` or `Edit` of a file in a session's **scratchpad** — but only
  once it has **succeeded** (*Scratchpad edits*, below);
- a call to an **MCP server's tool** — any tool of any server, the way any
  `bash` command joins (*MCP calls*, below);
- a `readmcpresource` or `listmcpresources` — a **read of a server's resource**
  or a listing of them (`docs/extensions/mcp-resources.md`).

and a read, a command, a session step or an MCP call joins only once it has
**run**, whether it succeeded or failed in the running — a search that
matched nothing exits 1, a read of a missing file fails, a test run exits
101, a server answers that the repository does not exist; the model read the
error either way, and Ctrl+O keeps it. A call that never ran or never
finished keeps a cell of its own, because its cell is the record of *why*:
refused at the prompt or by the classifier, blocked by a hook, cut by Esc or a
backend error, refused by the tool-call limit, stopped at its time limit, or
moved to the background (`wait: 0`, `run_in_background`, a trailing `&`, or
Ctrl+B on a long command — the cell is the process it left running, `⎿
Running in the background (↓ to manage)`). The call's own record says which:
its `ToolRun::error_kind` — only `ToolError`, *it ran and failed*, joins — and,
on a record from before the field, the refusal text it carries and the
interrupt's output. So does a `!` command the user ran.

A member's own extras ride with it into Ctrl+O: the `⎿ Allowed by auto mode
classifier` note a command the strict check could not vouch for earned
(`grep -c TODO *.rs` is a search, but its glob sends it to the classifier), a
hook's `⎿` note, the full output.

`read_kind` is deliberately **generous** about what it calls a read, and
strict about one thing only: a collapsed line must never summarise a write as
a read. A glob or a variable is fine (`grep -c TODO *.rs` is still a search),
while a redirect to a file, a `$(…)` substitution, a background `&`, a
subshell, and the flags that make a reading program write or run something
(`find -delete`/`-exec`, `sort -o`, `tree -o`/`-R`, `rg --pre`/
`--hostname-bin`, `fd -x`, `ag`/`ack`/`bat --pager`, `file -C`, `less -o`,
`bat cache`, `uniq IN OUT`, `awk` with `system`/`getline`/`>`/`|`, `sed`
beyond `-n …p` and one stdin `s///`) make it no read at all. A short flag
counts anywhere in a bundle or with its value attached (`tree -aR`, `fd
-xrm`), and a long one however GNU getopt lets it be shortened (`sort
--out=…`): a check of the whole word alone is one those spellings walk past.
Whether a command *provably* reads —
whether auto mode may skip the classifier for it — is a different, stricter
question with its own function, [`read_only::is_read_only`]
(`docs/tools/permissions.md` *Read-only commands skip the classifier*). The two share
the tokenizer and nothing else.

### What a group counts

- **Searches** — every search command, each one a "pattern".
- **Reads** — every `Read` **path once**, however often the model re-read it,
  plus every reading command, each one a "file" (`cat a b` counts one: the
  words do not say how many files a command opens, and the reference counts
  the same way).
- **Listings** — every listing command, each one a "directory".
- **Scratchpad edits** — every scratchpad `write` and `edit`, each one an
  "edit", with the lines they added and removed.
- **Shell commands** — every shell command, each one a "shell command",
  with how many of them **failed** (*Failures*, below).
- **Session steps** — the sessions typed into, waited on and stopped, each
  session **once** however many steps worked it (three answers to one
  installer are one session typed into, the way a re-read file is one file),
  and whether the running sessions were listed.
- **Sleeps** — every one, each a "time".
- **MCP calls** — every call, each one counts, with the servers they reached
  in the order the run first called each, and how many of them **failed**.
- **MCP resources** — each one read, **once** however often it was, and whether
  they were listed: `read 2 resources, listed MCP resources`.

## Scratchpad edits

The session's scratchpad (`docs/tools/scratchpad.md`) is where the agent puts what
is not the user's work — a script it writes to try something, a note, an
intermediate file. A change there is part of finding the way around rather
than a change to the project, so the newer reference folds it into the group
too, as a clause of its own, and so does this:

```
● Making 1 scratchpad edit +25… (ctrl+o to expand)
  ⎿  /tmp/alter-zero-1000/18cea7cc0aee22c0-5d77f/scratchpad/guess_the_numbe
     r.py
```

while the model writes the file, and once the group closes:

```
Made 2 scratchpad edits +26 -1 (ctrl+o to expand)
```

- The clause is `Making`/`made` **N** `scratchpad edit(s)`, then the lines
  the edits added and removed, `+A -D`, **dim** — the `(ctrl+o to expand)`
  hint's colour on the live line, the line's own dim once it settles, never
  bold like the count — with a side that changed nothing left out (a new file
  reads `+25`, never `+25 -0`). Not the diff colours a file cell's `Updated …
  (+A -D)` corner wears: the line is a summary, and the green and red belong
  to the cells Ctrl+O expands.
- The lines come from each edit's own cell head (`llm::tools::write_report`/
  `update_report`): `Wrote {N} lines to …` for a new file, `Updated … (+A
  -D)` for an overwrite or an edit, the legacy `Created … ({N} lines)` for an
  old rollout — so the line says exactly what the cells Ctrl+O expands say,
  and a `/resume` repaints it from the records alone. `No changes to …` is an
  edit that names no lines.
- **A `write` still being generated is part of the group already.** Its draft
  (`docs/tools/write-streaming.md`) streams no cell of its own: the clause counts it
  the moment its path is out and in the scratchpad, its `+N` growing as the
  lines arrive, and the hint row names its file. Queued behind its batch it
  counts the content it carries (the adopted draft, else the call's verbatim
  arguments); an `edit` names its lines only once it has run, since only
  running it reports the diff.
- **While the path is pending**, the main strip keeps the group alone,
  even if the entire file arrives first. The token count and Ctrl+O
  transcript keep updating. This avoids opening a second cell and pulling
  it back as soon as the path identifies a scratchpad write.

**What counts as the scratchpad** (`PathDisplay::in_scratchpad`): this
session's own directory, wherever `ALTER_ZERO_SCRATCHPAD_DIR` put it — the
policy the boundary injects beside the cwd and `$HOME` — and **any** session's
by its layout, `{tmp}/alter-zero-{uid}/{session}/scratchpad/…`
(`scratchpad::is_session_scratchpad`), because a conversation resumed in a new
process has a scratchpad of its own while its records name the one the earlier
process wrote into (`docs/tools/scratchpad.md` *Known limitations*), and its line
must repaint after the resume as it did before. Both checks are lexical, the
permission gate's rule: an absolute path, no `..` anywhere. The layout check
is **display only** — the permission gate's exemption still asks about this
session's own scratchpad and nothing else.

**Only an edit that succeeded joins.** One that failed, or never ran —
refused at a prompt a hook forced, blocked by a hook, cut by Esc or a backend
error — changed nothing, so it keeps its red cell, which says why, and "made
N edits" stays true. That is stricter than a read, which joins however it
ended once it ran: a read that failed still told the model something, an
edit that failed did nothing.

## Shell commands

A `bash` command that is no read — a build, a test run, a script, an
install, `pwd && ls -la` (`pwd` is no read by `read_kind`) — joins the group
as a **shell command**: the clause `running`/`ran` **N** `shell command(s)`,
right after the scratchpad edits. Drawn as a cell per call, a turn's builds and
test runs were the other half of what pushed the reply off the screen: a
`● Bash(cargo test)` over three rows of its output and a `… +N lines` hint, for
an output the model reads and the reply sums up. Once something else arrives,
the run is one fact about the turn:

```
Ran 2 shell commands, read 3 files (ctrl+o to expand)
```

While it runs the group's cell shows the command on the `⎿` row and its clock
(`$ cargo test (12s · 34 lines)`) — not the four-row tail of its output the
verbose cell streams (`docs/tools/tool-streaming.md`): that is the collapsed view's
trade, the reference's too, and the live output is one **Ctrl+O** away, where
the transcript tail-follows it, or a `/settings` switch away.

### The headline is the model's description

A clause says how much a run of reads covered and the row names the file or
the search, so the two together say what is happening. `Running 1 shell
command` says nothing a command could not be doing. The `bash` schema asks the
model for what the command does in five to ten words — its `description`
argument — so while the `⎿` row shows a command whose call carries one, the
live cell's **headline is that description** in place of the clauses:

```
● Showing current directory and list its contents… (ctrl+o to expand)
  ⎿  $ pwd && ls -la
```

The headline says what the command is for, the row exactly what runs. The
rest of the row's values keep the clauses — a read's path, a search (a
described `grep` still reads `Searching for 1 pattern`: its clause and its row
already say what it does), a command with no description, a scratchpad write —
so the headline changes with the row only around a described command, and the
**settled line is always the clauses**: the description belongs to the call
it described, and the line is about the run.

The description is cleaned for a one-row headline (`app::group_description`):
whitespace runs, newlines included, become one space, control characters go,
and a closing `.` or `…` gives way to the headline's own `…`. One too long for
the row is cut with a `…` after the hint goes, the clauses' rule. It is read
off the call's verbatim arguments (`ToolCall::arguments`), so a `/resume`
shows it too; a record without them — the `!` shell's, one from before the
field — has none.

### Failures

A command joins whatever its exit code: the model read the failure, and the
reply says what it made of it. But a failed build should not vanish into "ran
2 shell commands", so the clause counts the commands that exited non-zero or
died of a signal, after the group's first clause about commands or sessions:

```
Ran 3 shell commands · 1 errored, read 2 files (ctrl+o to expand)
```

The word is **errored**, not *failed* (`TOOL_GROUP_ERRORED`): a command that
exits non-zero has still run and printed what it printed, and the model read
it, so *failed* overstated it. And it is **dim**, the line's own colour (the
live cell's dim while the group is open): it was drawn in a softened red at
first, which made a routine non-zero exit — a test run expected to fail, a
`ping` to a host that is down — read as an alarm on a line that is a fact about
the turn. A failed call's own cell, under **Verbose output**, still shows it
red.

A command is counted **once**: a `bash` call that exited on its own is one,
and a session — a command `bash` left running — is one however many of its
steps saw it fail, by its session id. The common case is a long build: `bash`
returns it still running past its `wait`, `bashwait` reports `Exit code: 101`,
and the line reads `Ran 1 shell command · 1 errored, waited on 1 session` — the
failure counted once, though neither call alone holds both halves.

A read counts no failures: a search that matched nothing exits 1, and that
is its answer — whichever call sees it. A `grep -rn` over a large tree can
outlive its `wait`, so `bash` returns it still running and the `bashwait`
that sees it end reads the exit 1; counted there, the same search would be a
failure or not by how long it took. So a step's session is traced to the
`bash` call whose report left it running (`app::read_session`), **anywhere**
earlier in the conversation, not only in the open group, since a model often
says *still searching* between the two and the wait is then a group of its
own. A step on a session a read started counts no failure: `Waited on 1
session, searched for 1 pattern`. A session no call in the conversation left
running is traced to nothing and counts as a command's (*Limitations*).

### What the row says

The row is `$ {command}`, wrapped, its blank lines left out — and a long one
**cut** the way the verbose cell's `● Bash(…)` header cuts it
(`ui::tool::header_cut`, then the header's row ceiling): its first two lines
and at most 160 columns, held to two rows, a `…` on the last word kept. A model
that writes a whole file with a heredoc sends the file as the command, and the
row drew every line of it, pushing the group's headline and everything above it
off the screen; now it is

```
● Write the snake game to snake.py… (ctrl+o to expand)
  ⎿  $ cat > snake.py << 'EOF'
       import curses…
```

and Ctrl+O shows the whole command. A commit's `"$(cat <<'EOF' … EOF)"`
message shows as the message it carries, as on the header
(`ui::tool::collapse_heredoc`). Its tail — the slot the clock rides — goes
after the `…` when there is one, and says how the call is doing:

- while it runs, past [`TOOL_GROUP_CLOCK_DELAY`]: the clock, `(12s)`, then
  `(12s · 34 lines)`;
- once it returned with its program still running — the session frame the
  verbose cell's dim state row reads (`docs/tools/interactive-shell.md`): `(waiting
  for input)`, `(waiting for a password)`, `(still running)`, `(stopped)`;
- once it ended in failure: `(exit 101)`, `(killed by signal)`.

A clean exit adds nothing. A **read**'s row keeps no exit tail — `grep`'s exit
1 is no failure — and nor does a step's on the session a read left running,
by the same trace; but a read left running says so like a command: `$ less
README.md (waiting for input)`.

## Session steps

`bashsend`, `bashwait`, `bashkill` and `bashlist` work a program `bash` left
running (`docs/tools/bash-tools.md`). Each one is a step of a command already
running, so each gets a clause of its own naming what it did, to how many
sessions:

| tool | live | settled |
| --- | --- | --- |
| `bashsend` | `typing into 1 session` | `typed into 1 session` |
| `bashwait` | `waiting on 1 session` | `waited on 1 session` |
| `bashkill` | `stopping 1 session` | `stopped 1 session` |
| `bashlist` | `listing the running sessions` | `listed the running sessions` |

counted by **distinct session** (its `session_id`), the way a re-read file
counts once: a launch and three answers to one installer are `Ran 1 shell
command, typed into 1 session`. `bashlist` names no session, so its clause has
no number. The legacy `bash_session` counts as the step its call does now
(`llm::tools::legacy_session_call`: a kill, typed input, else a wait).

The row names the session **by its command** — the header the verbose cell
wears (`llm::tools::summarize_call_naming`, refined by the executor's title):
`$ ./configure.sh ← demo⏎` for typed input, `$ cargo build` for a wait or a
stop. A session the call could not name keeps its id, `session b7x2k9m1q ←
y⏎`, since `$ b7x2k9m1q` would read as a program. A `bashlist` names no
session, so its row says what it found — its report's first line, with no
prompt: `⎿  2 sessions running`, `⎿  No sessions are running` — and nothing
while it has found nothing yet.

**The headline follows the session's launch.** The model usually starts a
program, reads its prompt and answers in the same run — nothing said between
the rounds — so the `bash` call that started the session is in the open group,
and its description is still the best name for what is happening. A step on a
session a described command in the open group started (the command's own
session frame names it) wears that description:

```
● Run the setup wizard… (ctrl+o to expand)
  ⎿  $ ./configure.sh ← demo⏎ (waiting for input)
```

and settles with the rest:

```
Ran 1 shell command, typed into 1 session (ctrl+o to expand)
```

A step whose launch is not in the group — a wait on an earlier turn's build —
keeps the clauses, `● Waiting on 1 session… ⎿ $ cargo build (1m 2s · 340
lines)`. So does a **stop**, whatever started its session: it ends what the
launch's words describe, and `● Start the dev server…` over `$ npm run dev
(stopped)` would say the opposite of what happened — `● Ran 1 shell command,
stopping 1 session… ⎿ $ npm run dev (stopped)` says what did.

## Sleeps

A turn in persistent mode waits between its checks with the `sleep` tool
(`docs/llm/persistent-mode.md` *Waiting*). A sleep joins the group whatever
ended it, as a clause after the session steps, so a turn that checks and waits
for an hour settles as one line: `Ran 12 shell commands, slept 11 times`. One
that never slept keeps a cell of its own, for "slept" would not be true of it:
a call with no length, a refused one, one an Esc cut short.

```
● Sleeping… (ctrl+o to expand)
  ⎿  for 2m (41s) (ctrl+b to stop waiting)
```

While one runs, the headline says that alone, since the turn does nothing else
meanwhile. The row is how long it is for, then the clock and the key that ends
it (`docs/tools/background.md` *Ctrl+B*). Awake, the headline is the clauses
again, `● Running 2 shell commands, sleeping 2 times…`.

Such a turn can also read the clock between two checks, with `current_time`. That
joins as `checked the time`, behind the sleeps and without a number, since how
often says nothing. The row is the time it was told.

## MCP calls

A call to an MCP server's tool (`docs/extensions/mcp.md`) is the agent asking something
outside the machine — a DeepWiki question, a library's docs, an issue tracker
— and a turn that asks several used to leave a `Called Deepwiki (ctrl+o to
expand)` line per call between the group lines of the reads around them,
each line splitting the run in two. An MCP call joins the group as a clause
of its own, after the shell commands and session steps: `calling`/`called`
the servers it reached, and how many calls when there was more than one —
the words the MCP cell has always used, and the reference's collapsed group
uses them too:

```
● Calling Deepwiki 2 times, reading 1 file… (ctrl+o to expand)
  ⎿  Deepwiki - ask_question(repoName: "linuztx/flaredantic", question: "What
     does it do?")
```

and once the run is over:

```
Called Deepwiki 2 times, read 1 file (ctrl+o to expand)
```

- The servers are named for display (`deepwiki` → `Deepwiki`,
  `mcp::capitalize_server`), each once, in the order the run first called
  it — `Called Deepwiki, Context7 3 times` — as the aggregated MCP label
  names them (`mcp::servers_label`, which `mcp::batch_label` shares). A run
  of one call names no number, `Called Deepwiki`,
  as the MCP cell always did; past one the number is **bold**, like every
  clause's count.
- **Every call counts**, the way every shell command does: a run that asked
  DeepWiki the same question twice asked it twice. And **every call joins**,
  whatever it does — a lookup as much as a write to an issue tracker — the
  way every `bash` command joins as a shell command: the line counts what
  ran, and Ctrl+O has each call whole. That is also why the verb is
  `called`: an MCP call can change something as easily as read it, and
  `called`, unlike `read` or `searched`, does not pretend to know which.
- The `⎿` row names the call the way its permission prompt does — the
  server, the tool, and the arguments in the `key: "value"` form, in the
  model's own key order (`mcp::pretty_args`) — with no prompt in front of it
  and no ` (MCP)` after it, since the clause already says what it is. A long
  call is cut the way a command is (*What the row says*): 160 columns, two
  rows, the `…` on the last word kept. Ctrl+O shows all of it.
- A call still running after [`TOOL_GROUP_CLOCK_DELAY`] wears its clock at
  the end of the row, `(12s)`: a server answering a question can take tens of
  seconds, and a row with no clock reads as frozen. No line count follows it.
  A subagent's call that its server keeps as a task says there **what it is
  doing**, in the server's own words: `(2s · Step 1 of 8…)`, cut to fit
  (`docs/extensions/mcp-tasks.md`). No Ctrl+B hint hangs off the cell: the main
  agent's tasks go to the background by themselves, and no other call can.
- What the server **asked the user** on the way stays in sight. The group's line
  is followed by a `⎿` row for each answer, `User accepted “Which city?” ·
  Oslo`, since what the user said is theirs to find again without Ctrl+O
  (`docs/extensions/mcp-elicitation.md`).
- A call that **ran and failed** — the server's own error (`isError`), a
  server that could not be reached, one that wants signing in to — joins like
  a failed command, the model having read the error. The clause counts it in
  the line's dim, `Called Deepwiki 2 times · 1 errored`, its own count
  rather than the commands' (*Failures*), and the row's tail says so,
  `(errored)`. A call that never ran — refused at its prompt or by auto
  mode's classifier, blocked by a hook, cut by Esc — keeps its own cell, red,
  which says why (the reference fixed exactly that: MCP calls that were
  blocked read as if they ran).
- A **parallel batch** of MCP calls is the group's cell like any batch of
  members: the clause counts the whole batch from the moment it is
  announced — `● Calling Deepwiki 3 times…` — and the row steps through the
  calls as they run (*The hint row*). The one aggregated `● Calling Deepwiki
  3 times…` cell that stood for such a batch (`ui::tool::mcp_batch_lines`)
  is Verbose output's now; in the default view the group's cell is that
  cell, with the row saying what each call asks.
- A **permission prompt** about an MCP call keeps the group open, as one
  about any member does: the group at rest over the call being asked about.
  When every call left in the batch is an MCP call, that call's cell is the
  aggregated one, counting only the calls still waiting
  (`ui::tool::mcp_queue_lines`) — the ones that ran are the group's, above
  it. So is a subagent's prompt raised while the round's MCP calls wait
  behind its tree, where the strip's group cell counts them as one.

**Verbose output** keeps the MCP cells' own look (`docs/extensions/mcp.md`
*Rendering*): `● Calling Deepwiki…` while a call runs, a `Called Deepwiki
(ctrl+o to expand)` line per call — a parallel run's one `Called Deepwiki 2
times` line — and the loud red cell for a failure. In the default view that
look is gone from the conversation. Every MCP call that ran is a member, held
by the open group and committed in its line, so the parallel run's own hold —
which held a run's cells back while its batch went on and committed them as
one line (`ui::tool::mcp_run`) — stands aside: `held_run_len` holds nothing
outside Verbose output, and the commit path and the rebuild take the view
(`tool_commit_lines`, `resolved_tools_commit_lines`, `committed_history`),
so a call that is no member, refused or cut by Esc mid-batch, commits its
own cell alone rather than flushing again the calls the group's line already
holds. `mcp_batch_lines`, the aggregated cell, is `None` outside Verbose
output, so the strip draws the group's cell in its place.

## The group's lifecycle

A group is a property of the **history**, like the parallel MCP run
(`docs/extensions/mcp.md`): the records stay ordinary `HistoryItem::Tool`s, and a group is
any maximal run of members, allowing through the items that have no inline
cell of their own (a task call, a hook note without a report) and the
**thoughts** between them — a hook note carrying the hooks' cell is a cell,
and ends the group (`docs/extensions/hooks.md` *The hook-run cell*)
([`app::group_run`]). That is what lets every rebuild — a resize, an overlay
return, a `/resume` — derive the same line from the same records
(`ui::conversation_lines`), with no group id to record or to drift.

What scrollback has not taken yet is the **open** group: `App::tool_group`,
the history index it opened at, set the moment its first member resolves.
While it is open nothing it holds reaches scrollback — the strip speaks for it
— and every rebuild leaves it out the same way it leaves out an MCP run still
in flight (`ui::committed_history`). Each resolution is placed by one call,
[`App::place_resolved_tool`]: a member is **held** (opening the group if none
is open), anything else **closes** the open group ahead of itself, so the
group's line commits above the call that closed it.

### What closes a group

Whatever is not part of it, at the moment it would reach the screen — the
boundary closes the group ahead of each (`tui::commit::close_tool_group`, a
no-op with none open):

- **reply text that says something** — the line lands above the reply's first
  row; whitespace closes nothing, since it records nothing;
- **a call of another kind**: its batch announcement, its start, or its
  resolution, whichever comes first — a parallel batch led by a member (a
  read, a command, a session step, an MCP call) joins the group, one led by
  anything else closes it. A `bash` call that starts **in the background** is another kind:
  its cell is the process it left running, so it commits after the group's
  line; and a member that does not end as one — a command refused at its
  prompt, cut by Esc, or moved to the background with Ctrl+B — closes the
  group at its resolution, its own cell landing after the line;
- a **subagent launch**, a **steered message** landing, or a **notice** (an
  error notice, a background shell's or an agent's completion);
- a **`write` with a path outside the scratchpad**, as soon as the path has
  streamed in, when it is its round's first call. Behind a command or a read it
  closes nothing yet: those run first and join the group, and the write closes
  it when it starts. Closed on the path alone, the run settled as two lines
  (`Ran 1 shell command` over `Ran 1 shell command, read 1 file`) that the next
  rebuild drew as one;
- a **permission prompt** about a call that is no member, so the line
  commits above the question; a prompt about a *member* — manual mode asking
  about `ls`, any mode asking about `cargo test`, a `bashsend` or an MCP
  call — keeps the group open and shows it at rest above the asked-about
  call's own cell in the prompt's context, so a turn that asks before each
  command still folds the commands it was allowed into one line;
- a **backend error**, an **Esc interrupt**, and the **turn's end** — with a
  backstop at every turn end (`dispatch_after_turn`), so no path can leave a
  group holding its reads out of scrollback.

### Thoughts

A thought does not close a group, and it does not show inline either: the
group's line is all the conversation shows of the run, its thoughts included,
and the line's `(ctrl+o to expand)` says where they are. A thought that lands
while a group is open settles into the history inside the group
(`tui::stream`'s `settle_reasoning` holds it while a group is open), and when
the group closes its line commits alone (`ui::tool_group_lines`) — for a
thought between two reads and one after the last read alike, on the live
commit and on every rebuild. Ctrl+O, always verbose, shows each thought in its
place among the calls, and **Verbose output** gives each its own
`Thought for …` cell again. The reference instead **defers** such a thought to
just after the group's line, and so did this once: a line per thought, often
`Thought for 0s · 7 tokens`, gave back the rows the group exists to save.

While it streams, it stays out of the strip too: no `● Thinking…` block opens
under the open group's cell, which keeps the slot alone (the group outranks
the block in `ui::live::preview_lines` and `ui::preview_rows` alike, so the
rows drawn and the rows reserved agree). A block there grew the strip by a
gap and its rows on every thought and gave them back at the next call, the
box bouncing between two reads; the group's line and its hint row hold still
instead. The status clause (`Thinking for 6s`) appears after 150 ms and
Ctrl+O shows the thought as it streams. Outside a group, a shorter phase
goes straight to its summary (`docs/rendering/thinking-stream.md`).

## Where it does not apply

- **Ctrl+O** is always verbose: the transcript is what happened, every call
  whole.
- **An agent's session view** keeps a cell per call: its commits are keyed on
  the records its own run makes (`Session::commit_agent_tail`,
  `docs/agents/agent-view-streaming.md`), and a held group there would need a second
  open-group state over a second history. The main view's collapsed line is
  the lead's own calls.
- **A `!` command** is the user's own, and always its exec cell
  (`docs/input/shell-command.md`).

## Limitations

- A connection lost **mid-reply** right after a group closed on that reply's
  first words voids the attempt (`docs/llm/offline.md`): the reply goes, the
  closed group stays closed, and if the restarted round reads again a second
  group opens beside the first. Scrollback then shows two lines where the next
  rebuild shows one — harmless, and rare enough not to carry a reopen path.
- A read's session is traced by the frame its `bash` call's report opens on
  (`Running (session …)`). A read **started in the background** (`wait: 0`, a
  trailing `&`) or moved there with Ctrl+B reports its session in a sentence
  instead, so a step that later sees it exit non-zero counts it as a
  command's failure — as does a step on a session a rewind took the launch of,
  or a subagent's. Rare, and the over-count is a dim `· 1 errored`, never a
  hidden one.

## Testing

The pure halves are unit-tested: membership, runs, counts, placement and the
hint row's queue (every value in order, each held, none skipped, a new group
starting over) in `app/tests/tool_group.rs`, with the scratchpad edits'
membership, line counts and streaming drafts beside them, and the shell
commands' and session steps' — each kind, the background launches that keep
their cells, the record's own reason deciding whether a failed call ran, each
session counted once, a failed command counted once across its session's
steps, a read's late exit counting no failure with its launch in the group or
before it, the description cleaned for a headline and a step borrowing its
launch's; the two looks, the path display, the narrow-width fit, a wrapped
path and command, the clock fitting beside a clipped command as its line
count grows and moving below a fully shown command when necessary, the `+A
-D` counts, a parallel batch's first value then its next, a thought inside the
open group leaving the strip to its cell and the conversation to the group's
line, the rebuild, and for the shell — the settled `Ran 2 shell commands · 1
errored, typed into 1 session, …` line and its dim count in both looks, the
description headline and its cut, a long command cut on the row the cell
header's way, a session named by its command or by its id, a sleep's clause,
its headline only while it runs and its clock, every tail the row can wear
(`(exit 101)`, `(waiting for a password)`, `(still running)`, `(stopped)`, none
for a clean exit or a read's exit 1, its own or a later step's), a
`bashlist`'s row saying what it found, a stop keeping the clauses, the Ctrl+B
hint off a grouped command, and for MCP calls — the settled `Called Deepwiki
2 times, read 1 file` line, the servers each once in call order, the clause
after the commands, its own errored count, the call on the row (alone when
it has no arguments), its clock and its `(errored)` tail, a long call cut,
an all-MCP batch as the group's cell (the aggregated cell kept for Verbose
output), the prompt's context — under a subagent's tree too, and the whole
batch's count under Verbose output — and a refusal or an Esc mid-batch
committing its own cells without flushing the group's calls again —
in `ui/tests/tool_group.rs`; `read_kind` and `is_read_only` over the
reference's own cases plus adversarial ones (redirect spellings, unicode
spaces, `find` grouping, line continuations) in `read_only/tests.rs`; the
scratchpad layout in `scratchpad.rs`. The unit tests of the per-call running
cell — its tail, its clock row, the strip's flow — run with **Verbose
output** on, the view that cell belongs to now.

The offline dummy's **`explore`** scenario (a prompt naming "explore") drives
a whole group with no network: a listing, a thought between the rounds, a
parallel search and two reads, a second thought — a live model's pause before
its next call, in which the hint row plays the round's values through — then
a script run that joins it, and the reply that closes it, every call resolving
with the real executor's output. Its **`scratchpad`** scenario (a prompt
naming "scratchpad") streams a `write` of a little game into the session's
scratchpad the way a live model generates one, then `edit`s it, both
resolving through the real `write_report`/`update_report`. Its **`shell`**
scenario (a prompt naming "shell command") runs `pwd && ls -la` with the
description a live model writes for it, thinks, launches a described setup
wizard that stops at its prompt and answers it twice with `bashsend`,
thinking after the first answer — the thoughts are what hold each live state
on screen long enough to read — every result the real report formatter's;
its **`parallel`** one runs three pings, one of which fails.

`scripts/smoke.sh` Phase 146 plays the first against the real binary — the
live cell alone while the model thinks (the status line counting the thought,
no block under the cell), the clauses growing, the parallel round's three
values taking the hint row in turn, the one settled `Ran 1 shell command,
searched for 1 pattern, read 2 files, listed 1 directory` line above the reply
with no per-call cell, no `Thought for` line for either thought it held,
Ctrl+O expanding every call and both thoughts, a resize rebuild painting the
same line, and **Verbose output** unfolding it. Phase 147 plays the second —
the live `Making 1 scratchpad edit +N…` line counting up over the file's path
while the write streams, no `Write(` cell anywhere, one settled
`Made 2 scratchpad edits +26 -1` line, and Ctrl+O expanding both calls.
Phase 177 plays the third and the fourth — `● Showing current directory and
list its contents…` over `$ pwd && ls -la` through the first thought, the
wizard's `● Run the setup wizard…` over `$ ./configure.sh ← demo⏎ (waiting
for input)` through the second, one settled `Ran 2 shell commands, typed into
1 session` line with no cell, state row or frame line on the screen, Ctrl+O
expanding all four calls, and the pings settling as `Ran 3 shell commands · 1
errored`. Phase 178 drives MCP calls through the real backend, a stub provider
and a real stdio MCP server: a read and a slow question in one round as `●
Calling Deepwiki, reading 1 file…` over the question on the row, its clock
past two seconds; two more questions, then `pwd` and a question the server
refuses, as `Running 1 shell command, calling Deepwiki 4 times · 1 errored,
reading 1 file…` over `… (errored)`; one settled `Ran 1 shell command,
called Deepwiki 4 times · 1 errored, read 1 file` line above the reply,
Ctrl+O expanding every call and the server's error, a resize painting the
same line, and **Verbose output** — turned on in `/settings`, and in a
session launched with it — giving every call its own look back: a `Called
Deepwiki` line, the parallel run's one `Called Deepwiki 2 times`, `●
Bash(pwd)` and the refused call's red cell. Every other phase runs with
`ALTER_ZERO_VERBOSE=1`.
