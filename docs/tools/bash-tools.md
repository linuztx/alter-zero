# The bash tools — a real terminal for every command, one tool per action

This is the Unix contract. Native Windows builds instead offer captured
[PowerShell](../architecture/windows.md), with wait/list/stop but no terminal
input companion. WSL uses the Unix tools below.

The model runs commands through five tools. Every command runs in a **real
terminal** under **bash**, and each tool does one thing:

| tool | arguments | what it does | asks permission |
| --- | --- | --- | --- |
| `bash` | `command`, `wait?`, `description?` | run a command in a terminal of its own; return when it exits, stops to ask for input, or `wait` seconds pass | yes — as a command |
| `bashsend` | `session_id`, `input` | type into a running command, return its answer | yes — as session input (a lone `<C-c>` does not) |
| `bashwait` | `session_id`, `wait?` | wait for new output, the exit, or a question; `wait: 0` just checks | never |
| `bashkill` | `session_id` | stop a command and everything it started | never |
| `bashlist` | — | the running sessions, and which wait for input | never |

The companions' wire names are one lowercase word each — `bashsend`,
`bashwait`, `bashkill`, `bashlist` — the task tools' convention (`taskcreate`,
`tasklist`): the cell shows `BashSend`, and the display name lowercases to the
wire name, so the context replay needs no table for them.

It replaces `bash`'s `tty`, `timeout` and `run_in_background` flags and the
four-actions-in-one `bash_session` tool (`docs/tools/interactive-shell.md` has that
design's history, and the pty engine both share).

## Why

What the old shape asked of a model, measured through the real executor
(`examples/pty_drive.rs`):

- **A mode picked before the command ran.** `tty` × `run_in_background` made
  four behaviours with different stdin, timeout and return rules, and
  `tools::tty_hint` existed to rescue a model that picked the wrong one.
- **`timeout` meant three things, in milliseconds.** A kill deadline on a
  plain call, a wait budget with `tty`, ignored in the background — and a
  model that meant seconds lost its command: `"timeout": 30` killed
  `sleep 1; echo finished` after 30 ms.
- **`bash_session` was four actions in one call shape** — type, wait, kill,
  type-then-kill — told apart by which optional fields were set. Most of its
  live-model failures came from exactly that: `stop` read as *stop waiting*,
  a last answer sent with `kill`, `"input": ""` meant as Enter, each patched
  with an alias or a note.
- **`bash` ran `sh -c`**, which is dash on Debian, Ubuntu, Kali and this
  project's own Docker image: `[[ … ]]`, `source`, `{1..3}` and `pipefail`
  failed with `sh: 1: [[: not found`.
- **Long output was cut silently.** A plain call kept the first 64 KB,
  stopped mid-line and told the model nothing (the `…` was the cell's alone);
  a `tty` call kept only the last 2000 lines. Either way one end was lost.

## The contract

### `bash`

```json
{"command": "cargo test", "wait": 300, "description": "Run the test suite"}
```

The command runs as `bash -c {command}` — `sh -c` where no `bash` is
installed (`subprocess::tool_shell`) — in a **pseudo-terminal of its own**
(120×40, `docs/tools/interactive-shell.md` *The terminal*), in the working
directory. The call returns when the first of these happens:

- **the command exits** — `Exit code: N` over its output, exactly the frame a
  plain call always had;
- **it waits for input** — `Running (session {id}, waiting for input)` over
  what it printed (`waiting for a password — only bashsend can type it` at
  a password prompt), the command still running;
- **`wait` seconds pass** — `Running (session {id})` over the output so far.
  **The command is not stopped**: it keeps running as a session, the model
  continues it with `bashsend`/`bashwait`/`bashkill`, and it is told when
  the command exits. `wait` is seconds (default 120, max 600), a count models
  write in one unit only.

`wait: 0` starts the command **in the background**: the call returns at once
with the session id and the path of its log, and the completion notice
follows when it exits. A command that ends in a lone `&` is taken the same
way — the `&` dropped — since that is what the model asked for, and `&` in a
command whose shell then exits would otherwise stop what it started. The
shell's reading of the command says whether one ends it
(`left_behind::without_last_ampersand`), not its last character: `npm run dev &
# serve` ends in one, and a comment, a quote or a heredoc whose text happens to
end in `&` does not. Going by the character, `make # not make &` was started in
the background and its result never waited for. Of 95,000 generated programs,
bash's own parse (`declare -f`) agreed on every one the scan took for a
background one. What it misses, such as a `case` inside a quoted `"$(…)"`, runs
in the foreground like any other command.

A command is one argument to the shell, and Linux takes 128 KB in one: a file
of more than that written inside a heredoc cannot start. The error says so and
names the way out, the `write` tool (`subprocess::launch_error`), where
`Argument list too long (os error 7)` named a list the model never wrote.

Nothing a model wrote before is refused. The executor still reads the old
spellings — `timeout` / `timeout_ms` in milliseconds, `run_in_background:
true` as `wait: 0`, `tty` (every command has a terminal now) — so a hook's
`updatedInput`, an older fixture or a model's habit keeps working; the schema
simply no longer offers them.

### `bashsend`, `bashwait`, `bashkill`, `bashlist`

```json
{"session_id": "b7x2k9m1q", "input": "import math; print(math.pi)<Enter>"}
{"session_id": "b7x2k9m1q", "wait": 600}
{"session_id": "b7x2k9m1q"}
{}
```

- `bashsend` types `input` (the key notation of `docs/tools/interactive-shell.md`
  — `<Enter>`, `<C-c>`, `<Up>`, a newline pressing Enter) and returns the
  answer once the program waits again, exits, or its fixed budget
  ([`SEND_WAIT`], 10 s) passes. It never kills. After submitting a password,
  line breaks or terminal controls alone do not make the old prompt another
  input request: visible answer text or a terminal read seen by the probe
  is needed, and a visibly reprinted retry prompt counts too.
- `bashwait` types nothing and waits up to `wait` seconds (default 120) for
  the exit or a question — silence does not end it, so one call waits out a
  long build. `wait: 0` returns what is new at once. A program already
  waiting on keys the model has seen — a REPL at its prompt, nothing new
  printed — ends the wait at once rather than holding it to its budget.
  A recognised Node REPL on Linux keeps a submitted line pending beyond
  its own echo and ordinary newline-terminated logs, so raw terminal mode
  during a top-level `await` is not mistaken for its next prompt. The scope
  includes supported Node/V8 runtime flags and `ts-node`/`tsx` launcher
  symlinks. A silent asynchronous stdin listener can still report `Running`
  when it prints no question; visible nested questions and kernel-observed
  reads remain detectable. The full scope and limits are in
  `docs/tools/interactive-shell.md`.
- `bashkill` asks the command to stop — `SIGINT`, then `SIGTERM`, a second
  each ([`KILL_GRACE`]) — hangs up on what ignored both (`SIGHUP`, half a
  second), and `SIGKILL`s whatever is left, the session's whole process tree
  included: a `docker compose up` stopped with `SIGKILL` alone leaves its
  containers running. An interactive shell ignores the first two and ends when
  its terminal goes, and `docker run -it … bash` passes each signal on to the
  shell inside: without the hangup its container ran on. It comes last and on
  its own because a Go program dies of one at once, `docker compose` halfway
  through stopping its containers. A program back at its prompt after a signal
  is winding nothing down and gets the next one half a second later
  (`settle::WaitKind::Stop`), so stopping a shell takes one second rather than
  two and a half; one that says nothing more may be cleaning up, and has all
  its time. After the `SIGKILL` only the exit is waited for, whatever the
  screen shows (`settle::WaitKind::Killed`), so `Stopped` is said of a session
  that has ended. An Esc meanwhile answers the call `Interrupted by user` at
  once, and the stop goes on behind it to its end: cut short, it sent every
  signal in a row and left the program no time at all. A container whose main
  process heeds no signal (`docker run …
  sleep 600`) runs on, as it does when a person closes the window. Each signal
  reaches every process in the session — found by the session's id, or on
  macOS, whose `pkill` has no `-s`, by the session's terminal
  (`docs/tools/interactive-shell.md`).
- `bashlist` names every running session — its id, its command, how long it
  has run, and whether it waits for input, on Linux asked of the kernel as the
  list is made (*a look at a quiet session*, `docs/tools/interactive-shell.md`)
  — so a model that lost an id to a `/compact` or a `/resume` finds it without
  guessing. A session at a password prompt is listed with the report's own
  clause (`waiting for a password — only bashsend can type it`), so a model
  that learns of the prompt from the list is told the same thing a report would
  tell it.

Every result is the same small grammar: `Exit code: N`, `Running (session …)`
with or without `waiting for input`, `Stopped (session …)`, and the output
since the model's previous look.

### One notice per exit

A session can end **while the model is writing a call to it**: `bash` comes
back at a `sudo` password prompt, the command then finishes by itself (a
cached credential, a fingerprint), and the model's `bashsend` with the
password arrives a few seconds later. The exit's `[background] … completed`
note was posted after that round's request went out, so the model had not
read it — yet the call answered `No running session … its final output was
already reported`, and the note arrived after it. The model typed into
nothing, was told something untrue, and read the truth one round late.

So an exit **no call reported** (the monitor finalized it with nobody
waiting — `Finish::Now` — or the waiting call reported something else) is kept
in the registry, with the session's output, until its note is read
(`background::UnreadExit`). A companion call naming the session in that window
**claims** it (`BackgroundRegistry::claim_exit`) and reports the exit itself —
the look that covers it, what the command printed since the model's last look
under `Exit code: N`, exactly as a call that saw the exit happen reports it —
with a model-only note saying what became of the call
(`pty::report::EXITED_BEFORE_INPUT_NOTE`: nothing was typed;
`EXITED_BEFORE_KILL_NOTE`: nothing to stop), who stopped the command, when
somebody did — the user's `x` (`USER_STOPPED_NOTE`) or an agent's `bashkill`
(`AGENT_STOPPED_NOTE`) — or else what it left behind (`left_behind::note`). A
call that is waiting as another stops the session says so too: told only
`killed by signal`, a model has every reason to take it for a crash and start
the command again. The note that would have said the same is then not owed, by
the agents' *One notice per answer* rules under one lock:

- the claim comes first — the loop's `post_exit_notice` finds the exit
  claimed and posts nothing, and no notice cell is recorded;
- the note is posted but unread — the claim takes it back off the board and
  the registry remembers its number, so the loop drops the cell it held for it
  (`take_retracted`);
- the note was read — there is nothing to claim, and the call is told the
  session ended, how, and that its final output was already reported, which
  is true again.

A session can also end **as the call names it**, once the call has found it
and before it has done a thing to it. The call used to begin its wait only
then, so an exit in between found nobody waiting and owed a note, and the call
reported it all the same: the model read of it twice. Keys were refused as if
the session had never been, and a `bashkill` said `Stopped` of what had ended
by itself. A call now joins the session's waiters in the step that looks it up
(`BackgroundRegistry::join`), under the registry lock its monitor records an
exit under, so an exit is either there to claim or left to the call. One that
lands before the call has acted is reported as a claimed one is, with the note
saying what became of its keys or its kill. The call leaves in one step too
(`BackgroundRegistry::leave`), and the last one out finalizes the exit.

**A report counts for the conversation that reads it.** A subagent can wait on
a session of the lead's, or stop it, and what its call says goes to the
subagent alone. That used to settle the matter for everybody: the lead, whose
server it was, never heard that it had ended. A call now says whose it is as
it joins and marks that conversation told as it reports the end
(`Joined::tell_exit`), and the note is owed unless the session's own
conversation is among the told. A call the user interrupted tells nobody, as
no model reads its answer: a `bashkill` cut off by an Esc is followed by the
note of the exit it brought about.

**Who stopped a session is said alike everywhere** (`background::Stopper`): it
`was stopped by the user` (`x` in the ↓ manager) or `by an agent`
(`bashkill`), in the cell, in the note, and in what a later call is told. One
conversation's `bashkill` used to read as the user's doing in the other's. The
first to ask is named, so an `x` pressed while `bashkill` waits changes
nothing. Which agent it was is not said. A session that an agent stopped starts
no follow-up turn (`post_exit_notice`): the one that asked for it is not
waiting to hear.

**Only a note's own reader claims it.** The board is the lead's: a subagent's
call naming the lead's session — it learned the id somehow — must not take the
lead's note back, or the lead never hears how its own command ended. So an
exit whose note sits on the board is the lead's to claim, and one not yet
posted is its launcher's (`UnreadExit::claimable_by`).

A call with no exit to claim is never told the session "has exited (its final
output was already reported) or never existed" when the registry knows better.
It remembers its newest endings — code, who stopped it, whom a call told, and
whose note it is (`background::EndedSession`, the last 64) — and says how the
session ended and what that means for this call: the output was already
reported, when the note was the caller's to read or a call of its own reported
the exit; otherwise `It is not this conversation's session: its exit is
reported to the main conversation` (or `to agent {id}`), with nothing typed or
stopped.

A shell a **subagent** launched reports to that agent's own queue rather than
the board, and the same race happens there — a subagent's `bashsend` into its
own session that ended while it was writing the call. So the routed note
carries the exit's claim details with it: the loop routes it in one step under
the agent registry's lock, asking the board whether it is still owed
(`AgentRegistry::route_shell_note` → `BackgroundRegistry::take_shell_notice`,
the agents-then-board lock order the agents' own notices already use), and the
subagent's call claims it **from its own queue**
(`AgentRegistry::claim_routed_exit`, reached through `claim_exit`'s `caller`).
Only the launching agent may: anyone else taking that note back would leave
the agent that started the command never hearing how it ended. A claimed exit
routes nothing; a note the agent's loop already read is reported, and the
call is told so. A routed note is numbered from the board's own count
(`Route::Routed(seq)`), so the cell the loop holds for it goes with it when
the agent's own call takes it back, exactly as a board note's does.

The same rule covers the **waiting-for-input** note: a companion call's look
shows the model whatever the session is asking, so it takes back that
session's unread `… is waiting for input` note (`retract_shell_notices`, after
the look) — the lead's off the board, a subagent's out of its own queue
(`AgentRegistry::withdraw_routed_notes`), and only the caller's own: a
subagent that looked at the lead's session saw the prompt, the lead did not.
A note the loop posts after the look is not posted at all
(`SessionIo::prompt_seen`). Otherwise the note would reach the model after its
answer and read as a second question.

`smoke.sh` Phase 131 replays the reported race end to end: a stub provider
whose `bash` call comes back at a `Password: ` prompt, then takes six seconds
to write the `bashsend` while the command finishes by itself — the call must
read back `Exit code: 0` with `Nothing was typed`, and no `[background]` note
for it may reach the wire or the screen.

The legacy `bash_session` tool is still **executed** (a resumed conversation
may hold calls to it, and a model may remember it) but no longer offered, and
its recorded calls replay as the tool that does the same thing now: a kill as
`bashkill`, typed input as `bashsend`, anything else as `bashwait`
(`context::record_calls`), so every call a request carries names a tool the
request offers.

## What a terminal by default needed

Running every command in a terminal was the other design
`docs/tools/interactive-shell.md` compared this one against, and turned down for
three reasons: output should be *data*, programs format differently for a
terminal, and emulating one costs something. Flipping the default alone would
also have broken quiet commands. What came with the flip:

1. **A quiet command is not a waiting one** (`pty::settle`). A terminal
   launch used to return after 2 s of silence (`LINE_QUIET`) whatever the
   command was doing: `sleep 4; echo done` came back `Running` at 2.02 s and
   then exited with nobody watching — a completion notice, and possibly an
   automatic follow-up turn, for every quiet `curl`, link step or `terraform
   plan`. Now silence ends a launch or an input only when the kernel cannot
   see the program at work: a tree the probe sees **all at work**
   (`Probe::Idle`) runs on to its exit or its `wait`; a tree waiting on
   descriptors — the terminal (`Probe::Polling`), or none of it
   (`Probe::Elsewhere`: a network client, an idle server, as its `poll`,
   `select` or epoll set says) — or one the probe cannot see (`sudo`, macOS)
   must be silent for [`LAUNCH_QUIET`] (10 s) before a launch returns —
   unless a process waiting on no terminal has a descendant at work, which
   makes its wait work too: a build whose compiler runs in silence (cargo
   polling rustc's pipes) runs to its exit or its `wait` instead of coming
   back `Running`, while a shell or a REPL at its prompt over a job at work is
   still seen at its prompt. A prompt still ends a
   call in half a second, as before — but a tree waiting only elsewhere, or a
   display on the alternate screen that left the terminal in line mode
   (`gh run watch`), is no prompt, and a wait on it rides it out
   (`docs/tools/interactive-shell.md`). A hidden cursor can still mark a question
   or a menu. Its position is rejected only with evidence of a display: a
   rewrite above the end of live output, excluding erased menu tails, or a
   numeric percentage at the cursor accompanied by a progress bar or
   transfer cue. Pacman's initial 0% frame and rewritten repository status
   lines meet those checks; a percentage in a question alone does not.
   Those same displays also keep a quiet launch or `bashsend` waiting until
   exit, another input signal or its wait budget, rather than returning at
   the usual silence cutoff. A stale progress display can therefore hold
   the whole budget; it is screen evidence, not proof that work continues.
   Kernel-observed reads, password prompts, key-reading programs and
   interactive screens keep their independent input signals.
2. **Finished output is data** (`pty::session`'s data view). The terminal's
   transcript is what a person reads — tabs expanded to stops, trailing
   spaces trimmed — so `printf 'a\tb   \n'` came back as `a       b`. The
   same stream is folded a second time the way a plain call always folded a
   pipe (`pty::fold`), and a command that **exits inside its own call**
   without drawing a screen — no cursor addressing, no moves back over its
   lines, no alternate screen — reports that fold: tabs, trailing spaces and
   all, exactly what the pipe returned.
3. **Long output keeps both ends** (`pty::fold::HeadTail`). The first
   [`HEAD_BYTES`] and the last [`TAIL_BYTES`] are kept, and the cut says so on
   a line of its own — `[… 12345 lines omitted — the full output is in
   /tmp/alter-zero-1000/{session}/tasks/{id}.output]` — naming the log every
   session already writes (`crate::background`), which the model can `read`
   or search. The log keeps every line: a burst read in one chunk used to
   lose lines from its middle to the transcript's 2000-line retention cap,
   which a line feed applies before the chunk's finished lines are taken, so
   `SessionIo::absorb` feeds it a thousand lines at a time. A pipe fallback
   with no log says how much it dropped.

   **A line too long for the tail is cut by the character.** One line of JSON,
   a minified bundle or `base64 -w0` used to come back as its middle with its
   start counted as `1 line omitted`, or not at all once another line
   followed, because everything past 64 Ki characters of a line was dropped
   and whole lines only were kept. Its start now fills what is left of the
   head and its end the tail, and the mark counts what is missing:
   `[… 163348 characters omitted — the full output is in …]`, or `2 lines and
   812 characters` where lines went too. `Fold` hands a line longer than it
   holds out in parts (`Fold::take_settled`), the front half at a time. The
   log, which held the first 8,192 columns of a line, has all of it
   (`docs/tools/interactive-shell.md`). A cut that goes through a stored
   secret's value shows neither half (`docs/slash-commands/secrets.md`).
4. **A background session that stops to ask something says so.** Before, a
   notice was posted only at an exit; a dev server asking `Port 3000 is in
   use. Use another? (Y/n)` would have waited unseen. The monitor now posts a
   notice (`BgEvent::Waiting`) when an announced session nobody is waiting on
   has sat quiet for 3 s at a prompt it printed since the model last looked —
   reported the way an exit is: an amber `● Background command "…" is
   waiting for input` cell, a note naming the session, the idle follow-up
   turn for a model launch. Only what looks like a question counts — a line
   left open at the cursor, or one whose words ask (`pty::question`) — which
   the probe then checks is not a program at work, nor one waiting only on
   files that are no terminal — a display holding the terminal key by key
   while it waits on a pipe asks nothing. A read the kernel sees counts
   whatever the screen shows (`IoState::unseen_read`): `read answer` prints
   nothing, `sleep 60; read answer` reads long after the model was told that
   it runs, and either used to wait for good with nobody told. The model is
   told once that a session waits and not again until it has looked at it, so
   a program that keeps asking cannot start turn after turn; and once a report
   has said that a session waits, only a new question on the screen or an
   answer typed makes its reading news again, so a server with a console does
   not send a note for every request it logs.
5. **The session cap counts what outlived its call.** The 16-session cap
   counted every terminal, including a command still inside its own call, so
   concurrent subagents' ordinary commands could have hit it.
6. **bash, not sh.** Resolved once per process from `PATH`; a non-login,
   non-interactive shell, so the Docker image's virtualenv (`ENV`, not
   `.bashrc` — `docs/distribution/docker.md`) still reaches every command.
7. **A pipe where no terminal can be had.** Off Unix, or where neither
   `setsid` nor the helper can give the command a controlling terminal, the
   command runs on a pipe as it always did — same frames, same data view —
   and a `wait` that passes hands it to the background registry rather than
   killing it; with no registry at all (an embedder, a test) it is killed at
   its `wait`, the one thing that can be done with it.

The trade-offs that stay are the terminal's own, and the result says what
happened each time, so none of them is silent:

- **Terminal formatting.** `ls` prints columns, `ps` cuts at 120 columns,
  colours are stripped, a progress bar shows its final state. `| cat` gives a
  program a pipe to format for.
- **A program that reads stdin waits for it.** `grep needle` with no file
  returns `Running (session …, waiting for input)` in half a second instead of
  `Exit code: 1`; `< /dev/null` gives it end-of-file. On Linux this also
  covers modern GNU `cat` reading through `splice` when the kernel's wait
  channel confirms a terminal read (`docs/tools/interactive-shell.md`).
- **`sudo` asks for a password** instead of failing: the frame says `waiting
  for a password — only bashsend can type it`, and the model is told never to
  type one it was not given. The clause names the one way in because the
  user has none: told only that typed input was hidden, a model asked the
  user to "enter it in the terminal prompt", a terminal they cannot reach —
  now it asks for the password in chat.
- **Output streams.** A program that line-buffers only on a terminal
  (Python, most CLIs) shows its output as it goes.
- **A job left behind is named from the command's words.** `server & curl …`
  stops `server` when the command exits, and the model has to hear it, or its
  next `curl` fails for no reason it can see (`tools::REAPED_NOTE`). On a pipe
  the job is still there to be found. A terminal hangs its foreground process
  group up as the shell exits, before anyone can look: of twelve commands
  that left a `sleep 30 &`, a `nohup` or a server behind, not one was named.
  So the note also goes by the command itself (`left_behind::leaves_a_job`): a
  lone `&` outside quotes, comments, heredocs and arithmetic, with no `wait`,
  `fg` or `kill` after it, and no `setsid` or `trap` anywhere, since those see
  to the job. Nor does it go by the words under job control (`set -m`): the
  terminal hangs up no such job, so one that has to stop is found, and one set
  apart runs on. Of 1,283 shell scripts it named the four that do leave one
  running. The note says *anything left running*, true of a job that had
  finished by then too. Where the monitor does find one (it ignored the
  hangup, or has a process group of its own), one that has exited and waits to
  be reaped is not named as running work on Linux; a live worker still counts
  even if its main thread exited, and unreadable details stay uncertain.
  A command that ends in the background has the note in its completion notice
  (`BackgroundNotice::note`), for the model alone: that notice used to say
  `completed (exit code 0)` and nothing of the server that had gone with it.
- **Output sent through a `>(…)` can be cut off.** The shell starts what is in
  the parentheses beside the command and ends without waiting for it, and the
  same hangup stops it there: `make > >(tee build.log)` came back without its
  last lines, or with none, and so did the log. The words of the command say
  so here too (`left_behind::cuts_a_substitution`), unless a `wait` or a
  `sleep` comes after, and the note asks for a pipe, which the shell waits for
  (`tools::SUBSTITUTION_NOTE`). It does not suggest `; wait`: behind an
  `exec > >(tee log)` that never ends, as `tee` reads until the shell is gone.
  A `>(…)` in a script that the command runs is not named: its words are not
  the command's.

The emulation's cost measured nothing on a trivial command: `echo hi` took
0.00 s either way through the executor.

## When the output ends

A pipe or a terminal ends when the last process holding it lets go, and that
need not be one of the command's. `setsid server &` starts one in a session of
its own, out of reach of every signal the command's end sends: the one way to
leave something running, and left alone. It has the command's output open for
as long as it runs, though, and whatever read that output to its end waited
for the *server*:

- on a pipe, the call: `setsid sleep 20 & echo done` took twenty seconds;
- in a terminal, no call, since the monitor gave its reader 150 ms — but the
  thread reading the terminal, the one typing into it if it waited for room,
  and the terminal itself, all kept until the server ended;
- behind a server that never stops printing (`setsid yes &`), whatever read
  on for as long as there was more to read.

So the threads on a command's output are told by the command that it is over
(`subprocess::Over`). The signal is a pipe that closes. Its writing end sits in
the child's own `stdin` slot, which is free, since a command reads `/dev/null`
or a terminal: the child lets go of what is there as it is waited for, the last
step of `subprocess::kill_process_group`, and it goes wherever the child goes,
so a Ctrl+B hands it to the background with the rest. A reader waits on both,
its output and the signal, and ends once the command is over and what it left
is read; the terminal's writer hears it while it waits for room. Only the
signal says so, never a silence, so that a slow reader loses nothing.

`subprocess::read_output` is that reader for every command on a pipe, the
model's and the `!` shell's, and `subprocess::rest_of_output` takes what is
left at the exit: all of it, but no more than a command can have left behind
(4 MB: the queue, the readers' hands and the pipes), which is where a process
that prints on is let go of. macOS takes a terminal from everyone who has it
once its session's leader exits, so there only the pipes need telling; on
Windows the job object ends every process the command started.

A terminal can read as ended too early as well. On Linux its reader gets the
end of it whenever nobody in the session has it open, and that need not be for
good: `nohup ssh-keygen …`, or a script that sends all it prints to a log,
opens `/dev/tty` again to ask for a passphrase. The thread that read the
terminal was gone by then, so nobody saw the question, and a program that
printed more than a terminal holds waited for good. Once everyone has let go
of the terminal the thread now holds it open itself, until there is something
to read or the command is over (`forward_terminal`, `src/subprocess/output.rs`).
Not from the start: a command's exit begins with that same end, and the thread
tells the monitor of each, so that the exit of a session quiet for an hour is
seen at once. The thread that types into the terminal does the same while it
waits for room, or what was typed ahead would be cut where the terminal was
full (`spawn::wait_for_room`).

What else the command left running stops with it. That is not its process
group alone: job control (`set -m` in a script, any interactive shell) gives
each job a group of its own, and the kill of the command's group passed those
by, so `bash start.sh` could leave a server behind with nobody told.
`subprocess::kill_process_group` looks for them in the command's session. It
kills a whole group at a time, so that nothing is missed mid-fork, looks again
for as long as it finds more, and says whether it found something, for the
note above. The look reads each process's `stat` under `/proc`, some 5 µs
each, and is made for every command that ends: less than the `sh -c kill` it
replaces costs to start on a machine with 250 processes.

A group that has let go of the command runs on: one that has neither the
command's terminal nor one of its pipes as standard input, output or error
(`at_a_stream`). That is how a tool starts a helper it means to find again.
Lima, which Colima runs Docker on, starts the agent of its VM in a process
group of its own, but not in a session of its own, with nothing to read and a
log to print to; killing all of the session would have ended the VM at the end
of every `limactl start`. A shell starts a job first and only then points it
elsewhere, so a group seen at a stream is looked at again 50 ms later before it
counts as a job. Off Linux nothing says which groups were set apart, since a
terminal is taken from all who have it as the command exits: there the kill
ends the command's own group and no other, as it always did.

## Wiring

- **Permissions** (`llm::approval::permission_request`): `bash` asks as a
  command, `bashsend` as session input (inheriting the launch command's
  allowlist rule, `docs/tools/interactive-shell.md` *Permissions*); `bashwait`,
  `bashkill` and `bashlist` never ask — what used to be a special case
  inside one tool is now the tool's name. Saved rules are keyed by command
  text, not tool name, so every rule survives.
- **Auto mode's classifier** reviews `bash` commands and `bashsend` input,
  the two calls that ask.
- **Hooks** (`hooks::claude_code_alias`): each tool answers to its cell's
  display name as a second exact name — `Bash`, `BashSend`, `BashWait`,
  `BashKill`, `BashList` (and `BashSession` for the legacy tool).
- **Subagent tool lists** (`subagents::AgentTools::allows`): `Bash` grants the
  whole family, and each companion answers to its display spelling too
  (`BashSend`), which lowercases to its wire name.
- **Cells.** `● Bash(npm run dev)`, `● BashSend(python3 ← print(1)⏎)`,
  `● BashWait(cargo build)`, `● BashKill(npm run dev)` — a session named by
  its command from the moment the call is announced
  (`tools::summarize_call_naming`). The running cell's clock names the wait:
  `(22s · wait 2m)`. Those are the **Verbose output** view's; by default the
  family folds into the collapsed group (`docs/tools/tool-groups.md` *Shell
  commands*, *Session steps*): a command is the clause `ran N shell
  commands`, a companion its step — `typed into`, `waited on`, `stopped`
  that session, `listed the running sessions` (its row what it found, `2
  sessions running`) — the launch's own `description` heads the group while
  it, an answer to it or a wait on it is on the row (`● Run the setup
  wizard…` over `⎿ $ ./configure.sh ← y⏎`; a stop keeps the clauses), and
  the row's tail says where a session stands, `(waiting for input)`, or how
  a command failed, `(exit 101)`.

[`SEND_WAIT`]: ../../src/llm/tools.rs
[`KILL_GRACE`]: ../../src/llm/exec.rs
[`LAUNCH_QUIET`]: ../../src/pty/settle.rs
[`HEAD_BYTES`]: ../../src/pty/fold.rs
[`TAIL_BYTES`]: ../../src/pty/fold.rs
