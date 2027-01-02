# Background shells — `wait: 0`, a `wait` that passes, Ctrl+B, and the ↓ manager

> Since `docs/tools/bash-tools.md` a `bash` call asks for the background with
> `wait: 0` (or a trailing `&`) where it used to set `run_in_background`,
> which still parses; a command still running when its `wait` passes goes on
> here too rather than being killed, and the companion tools
> (`bashsend`/`bashwait`/`bashkill`/`bashlist`) take over what
> `bash_session` did. The mechanism below is unchanged.

Claude-Code-style background command execution: the model can launch a `bash`
command that keeps running while the conversation continues, the user can move
a running command to the background with **Ctrl+B** (with nothing
backgroundable running, Ctrl+B is the terminal's cursor-left instead —
`docs/input/textarea.md`), and a **↓ manager band**
(reached from an empty composer — ↓ lights up the footer's shell indicator,
Enter opens the band) lists the running shells, streams a selected shell's
output live, and can stop one. When a background shell finishes, the
feedback is **immediate** — mid-turn, its model-facing note is posted onto the
registry's notice board (the in-flight agent takes the board before each round,
so a shell the model just `kill`ed — or the user just `x`-stopped — is known to
it *within the same turn*, right after the tool result that did the deed) and
the notice cell commits **where the model read it** — the round boundary the
agent announces it took the note at (`StreamEvent::NoticeDelivered`), not the
first tool boundary that came along, nor the turn's distant end; while idle,
the notice commits at once and — for a model-launched shell whose note no agent
read — the model is automatically told the result in a new turn.

The manager has one more kind of row: a call an MCP server goes on with
(*MCP servers' tasks*, below).

## The pieces

### Protocol

- `llm::tools::ToolOutcome` gains `background: Option<String>` (the task id).
  `bash` args gain `run_in_background: Option<bool>` and
  `description: Option<String>`; the tool schema advertises both.
- A backgrounded call resolves with `StreamEvent::ToolBackgrounded {id, output}`
  **instead of** `ToolEnd` (`llm::agent` picks by `outcome.background`).
  `output` is the *model-facing* text — the **session id**, the interim-output
  file path and the completion promise. The id used to be left out, since
  nothing model-facing took one back; the companion tools do now — `bashwait`
  waits on a background command, `bashsend` interrupts it with `<C-c>`,
  `bashkill` ends it (`docs/tools/bash-tools.md`) — so the launch names it. The cell never shows
  the text — it renders the fixed `⎿ Running in the background (↓ to manage)`
  row.
- That text differs by **who** backgrounded the call. A `run_in_background`
  launch gets the plain acknowledgement (`exec::background_launch_text` — the
  model asked, so the interim path + completion promise suffice). A
  **Ctrl+B handoff** gets `exec::background_handoff_text`: the same facts led
  by `The user moved this command to the background …` and closed with a
  don't-re-run/don't-poll steer — the model requested a *foreground* run, and
  without being told the user moved it, it expects the full output and
  re-reads the interim file round after round waiting for it. The recorded
  `tool.output` is this same text, so `context::context_messages` replays the
  explanation into every later turn's context too. Both close on what happens
  to the **model** — *you will be notified with the final output when it
  finishes* — rather than on the harness's own re-invocation: "you will be
  re-invoked" names a mechanism the model can do nothing with, and reads as an
  interruption to brace for instead of a result to expect. The `agent` tool's
  launch text (`backend::agent_launch_text`) promises it in the same words, so
  one vocabulary covers both ways of backgrounding. (The `bash` description
  still keeps the launch facts out — it says what the flag does and names one
  case it is for, a dev server or a full test suite, while the handoff text
  carries its own instructions at the moment they matter.)
- `ToolStatus::Backgrounded` is the resolved status: green header bullet, the
  fixed row as its body inline, in the preview, and in the Ctrl+O transcript.
  The wire/tool-result content in the derived context stays `tool.output`
  (`context::context_messages` needs no special case).
- **Subagents background too** (`docs/agents/agent-tool.md`): a subagent's executor
  carries the same registry, launching via `launch_from` with a
  `BgOrigin { agent_id, agent_type }` so the shell is attributed everywhere —
  the ↓ manager's `started by the {type} agent`, the notice's `· from the
  {type} agent` suffix, the context note's `launched by the {type} agent`
  clause (persisted on the notice record; omitted when absent so old rollouts
  parse). The **Ctrl+B latch stays main-only**: a subagent's `bash` neither
  clears nor consumes it. A subagent-launched shell's completion note routes
  to its launcher first (`AgentRegistry::route_shell_note` onto that agent's
  steer seam, `docs/input/queue.md` — carrying the exit's claim details, so the
  agent's own call into the ended session can claim it there,
  `docs/tools/bash-tools.md` *One notice per exit*); a settled launcher can't hear
  it, so the note falls to the shared board — the normal main-turn /
  follow-up path. Queueing is **all** the boundary does: the
  `StreamEvent::Steered` echo records the note on the agent's transcript when
  its loop actually takes it. Recording it eagerly as well put it there
  twice, permanently — in history, the rollout and every rebuild.

### The registry (`src/background.rs` — boundary, like `term`)

`BackgroundRegistry` is a cloneable handle shared by the event loop, the
executor (`llm::exec`), and the `!` shell runner:

- Task ids are **Claude-Code-style** — a `b` prefix + 8 lowercase base36
  chars (`bvyo7tkbe`), rolled per launch from a splitmix64-mixed entropy seed
  (nanos ⊕ pid ⊕ a launch counter — `tui::host::session_id`'s no-`rand`
  pattern) with a collision re-roll against the running set. The pure
  `task_id(seed)` pins the format.
- The interim files live in the session's own temp tree
  (`docs/tools/scratchpad.md`) — the pure `scratchpad::tasks_dir(session_root)`:
  `{tmp}/alter-zero-{uid}/{session}/tasks/{id}.output`
  (e.g. `/tmp/alter-zero-0/18f…-4e2/tasks/bvyo7tkbe.output`) —
  a stable per-user root (Claude Code's `claude-{uid}` pattern) and a
  per-session dir keeping concurrent instances apart, with the `tasks` leaf
  naming these files apart from the agent's `scratchpad/` beside them. Short
  deliberately: the model reads these paths back out of every launch text, and
  the session id already separates projects, so a dashed-cwd segment would be
  pure length. The boundary injects the uid (`tui::host::process_uid` — the
  effective uid through rustix's safe `geteuid`; no `libc` in a
  `forbid(unsafe)` crate) and session id.

- `launch(command, description, from_model)` spawns `sh -c` in its own process
  group **detached from the controlling terminal**
  (`subprocess::spawn_detached_shell` with the registry's detach helper — a
  `/dev/tty` password prompt fails fast instead of wedging the task; the
  registry also *carries* that helper to the executor and the `!` runner,
  `docs/tools/tools.md`) and a **monitor thread** that merges
  stdout/stderr in arrival order, streams completed lines as
  `BgEvent::Output` — **folded** the way a terminal shows them (`pty::fold`:
  a `\r` progress bar arrives once, finished, and colour escapes never, so
  the manager and the completion note read text; the line left unfinished
  arrives at the exit) — tees every byte, as written, to
  `{tasks_dir}/{id}.output` (so the model can `read` interim output), and
  sends `BgEvent::Exited {code, killed}` when the child dies. `BgEvent::Started {id, command, description,
  from_model, origin, started}` is sent up front. Between chunks the monitor polls what nothing
  announces — an exit behind a process still holding the output, a terminal
  session's line mode — every 20 ms while a call waits on the session or
  output has just arrived, and otherwise every eighth of the quiet so far, a
  second at most: a server left running all day costs a wakeup a second
  (`docs/performance/idle-cpu.md`).
- `adopt(…, Handoff {child, chunk_rx, prior, started})` is the **Ctrl+B
  transfer**: a foreground `bash` (or `!` shell) run hands its child + pipe
  channel + already-read output — the bytes as read — to a fresh monitor thread
  mid-run, which takes `prior` as its first chunk into the same fold as the
  rest, so a bar interrupted mid-line finishes as one line.
- A shell's **runtime counts from its command's start** (`started`), wherever
  it ran first. A command moved here by Ctrl+B or by a `wait` that passed, or a
  terminal session announced after its call, goes on from the time its running
  cell showed, in the ↓ manager and in `bashlist`. The manager used to start
  over at `0s` with the `Started` event, and `bashlist` with a hand-over.
- `request_background()` / `take_background_request()` is the Ctrl+B flag: the
  loop sets it when a running `bash`/`!` command is on screen; the runner's
  poll loop consumes it (and clears any stale request when a new command
  starts). At most one command ever runs at a time, so one flag suffices. A
  wait that sleeps instead of polling (a foreground agent group's, a waiting
  `agentoutput`'s, a persistent turn's `sleep`) arms its waker with
  `on_background_request`, which the raise wakes
  (`docs/performance/idle-cpu.md`).
- `kill(id)` / `kill_all()` send `SIGKILL` to all that runs in the task's
  **session** directly (synchronously — quit must not depend on monitor-thread
  scheduling) after marking the task killed, so the monitor reports `killed:
  true`. The kill of the task's process group alone passed by the jobs of a
  script with job control (`set -m`), which has a group for each, and after a
  quit there is no monitor left to find them
  (`subprocess::kill_whole_session`).
- The **completion notice board** (`PendingNotice { seq, context,
  from_model, agent, shell, ended }`, `post_exit_notice`/`post_waiting_notice`/
  `post_agent_notice`/`take_pending_notices`): the event loop posts a finished
  shell's model-facing note (`BgCompletion::context_text` — the same text the
  settled notice replays into later contexts) the moment it handles the
  `Exited` event. Every note is **numbered** as it is posted (`seq`) and
  tagged with the shell (or agent) it reports, and with what it says is over
  (`ended`), which is all that auto mode's reviewer hears of it
  (`docs/tools/permissions.md` *The session so far*). Two consumers race, each
  taking a note exactly once:
  - the **in-flight agent** — `llm::agent::run_agent` takes the board at the
    top of every round (after its cancel check, so an abandoned turn can't
    steal notes) and appends each note as a user-role message after the prior
    round's tool results, so the model hears "was terminated by a signal"
    right after the tool result of the very `kill` it ran, within the same
    turn — and **announces each take** with `StreamEvent::NoticeDelivered {
    seq }`, the `Steered` echo's twin, which is where the loop records the
    note's held cell (see *Where a notice lands* below). A note going up also
    ends a persistent turn's `sleep` (`on_notice`,
    `docs/llm/persistent-mode.md` *Waiting*), so that round comes at once;
  - the **turn-boundary dispatch** (`tui::turn::Session::dispatch_after_turn`) — notes
    still on the board at a turn end were never heard by a model: a
    model-launched one (with nothing queued) starts the automatic follow-up
    turn; an agent that already read the note owes no follow-up, so a
    deliberate mid-turn kill no longer triggers a redundant extra turn.
  `/clear` drops the board alongside `kill_all()` (`clear_notices` — a wiped
  conversation owes no phantom follow-up).
- **A report can take a note back** before any model reads it. A companion
  call that names a session which has just **exited** — it ended while the
  model was writing the call — reports the exit itself and claims its note
  (`claim_exit`); one that **looks** at a running session takes back the
  session's `… is waiting for input` note (`retract_shell_notices`) — each
  only the caller's own, the lead's off the board, a subagent's out of its
  queue, whose routed notes are numbered from the same count; an
  `agentoutput` that reports an agent's answer takes back that agent's
  completion note (`retract_agent_notice`). The registry remembers each
  retracted number (`take_retracted`), and the loop drops the cell it holds
  for one — by number, so a retraction can only ever cost the note it took
  back (`docs/tools/bash-tools.md` *One notice per exit*, `docs/agents/agent-tools.md`
  *One notice per answer*).

Events travel a dedicated tokio channel (`BgEvent`) — a sixth `select!`
source — because background shells outlive turns: the reply channel is
swapped on every interrupt/`/clear`, and these events must survive that.

### Pure state (`app`)

- `App::background: Vec<BackgroundShell>` — the **running** shells. Each
  keeps up to 16 KiB of piped output for the details view. A completion takes
  up to 30 lines and 4 KiB. Both caps move forward to a UTF-8 boundary before
  looking for the next newline (`pty::report::tail_start`). The boundary
  injects `runtime` before each draw, counted from the `started` of the
  shell's event, and once more as the shell exits: with no frame due, the last
  one drawn may be long past.
- `App::finished_shells: VecDeque<BackgroundShell>` — the shells that have
  **ended** in this conversation, newest first, for the ↓ manager to go on
  listing (*Finished shells* below). `BackgroundShell::ended` says how: the
  exit code, whether it was stopped, and when. What counts running shells (the
  footer, the turn's `N shells still running`, `/worktree`'s and `/cd`'s
  refusal to move) reads `App::background` alone.
- `bg_started` / `bg_output` / `bg_exited` apply `BgEvent`s. `bg_exited`
  moves the shell from the one list to the other and
  returns a `BgCompletion`; the loop posts its `context_text()` onto the
  registry board at once and **holds** the completion with the note's number
  (`pending_bg: VecDeque<Held<BgCompletion>>`, `defer_bg_completion`) until
  the model reads it — see *Where a notice lands*. `BgCompletion::context_text`
  is byte-identical to the settled notice's `context_text`, so the note the
  agent injects and the one later contexts replay never diverge.
- At **turn end** the held completions no agent read settle *above* the
  `Done for Ns` summary — after the final reply they never informed, where the
  next turn's context carries them — in both history and scrollback
  (invariant 3). `StreamDone` splits the old `App::end_turn` into
  `take_turn_summary` (clear the status → idle height, **build** the summary)
  and `record_turn_summary` (push it), settling the held completions between
  the two: reseat, commit the final reply, settle, then record + commit the
  summary. The `TurnSummary::shells` count is unaffected — a finished shell
  already left `App::background` at `bg_exited`, before the count is
  snapshotted.
- Settling a completion: record `HistoryItem::Background(BackgroundNotice)`
  (the green/red `●` one-liner; the output tail rides the item for the model,
  never rendered). The **automatic turn** is the boundary dispatch's job now:
  at turn end, an untaken **model-launched** note on the board (the agent
  never heard it) with no queued turn dispatching starts one. The notice is a
  history item, so when a queued user batch dispatches instead, the notice
  simply rides that turn's derived context (no extra request). User-launched
  (`!` + Ctrl+B) shells commit the notice only — the model learns mid-turn
  via the board if one is in flight, else on the next turn.
### Where a notice lands

A notice is recorded in the conversation **where the model read it** — and
nowhere else could it go without the transcript claiming something that did
not happen:

- **Mid-turn**, at the agent's announcement: `run_agent` sends
  `StreamEvent::NoticeDelivered { seq }` for each note it takes at a round's
  top, and the loop settles the held cell with that number
  (`App::take_delivered_bg_completion` / `take_delivered_agent_notice`,
  `tui::background::Session::settle_delivered_notice`) — after the previous
  round's tool results, before anything the next round streams, the streaming
  buffer empty (invariants 2/3).
- **At a turn's end** — `StreamDone` (above its summary), a backend error,
  either Esc outcome — every cell still held settles: no agent read those
  notes, so the next turn's context is where the model meets them (the
  automatic follow-up turn, or the user's next message). A held note the
  registry reports retracted (`take_retracted`) is dropped instead.
- **Idle**, at once (no turn to read it).

**Tool boundaries are not settle points.** They used to be: every
resolution and segment flush settled every held completion, on the theory
that a notice cell lands safely wherever the streaming buffer is empty. It
does land safely there — but in the wrong place. A shell that exited while
the model was *generating* a call had its note posted after that round's
request went out, so the model met it only at the next round's top, *after*
that call's result; the settle at the call's `ToolStart` recorded it *in front
of* the call. The transcript, Ctrl+D, the rollout and every later turn's
context then said the model had read "completed (exit code 0)" and called
`bashsend` into the finished session anyway — the reported bug, which read as
the note being "injected but never sent". (The context derivation already
re-ordered the one case it could see — a notice committed *between* two calls
of one round — `context::derive_round`'s deferred notices, which stays for
rollouts recorded before this change; a notice settled *before* a round could
not be told apart from one the model really read there, so only recording it
at the read fixes it.) Steered messages never had the bug: `Steered` has
always been an echo.

The offline dummy reads the board once a scripted tool round resolves — its
announced batch's last call, its stand-in for a round's top
(`DummyAi::with_background`, beside its mid-turn queue; a call no batch
announced is a round of its own, and between two calls of one batch is never
a boundary, since the real loop reads only after the round's last result) —
and
announces each note the same way, so the demo — and `smoke.sh` Phase 43 —
settle a mid-turn notice through this same path. `smoke.sh` Phase 131 drives
the reported case through the real backend against a stub provider that takes
its time: a job finishing while the stub writes an unrelated call must reach
the wire, Ctrl+D and the next turn's request *after* that call's result (the
unfixed build fails all three).

- `TurnSummary::shells` snapshots the running count at `end_turn`, rendering
  `✻ Done for Ns · 11:14 PM · N shells still running` (not persisted — none
  still runs in a resumed session).
- `/clear` kills everything (the conversation reset is a hard reset);
  quitting kills every shell (no orphan pings), once each is recorded as
  stopped (*Finished shells*), and leaves a server's tasks alone.

### The footer's shell indicator, and ↓ focusing it (`App::background_focus`)

The running count on the footer's model row (`{model} · {n} shell(s)`, with
`· {n} MCP task(s)` behind it or in its place) is
also the **entry point**, Claude-Code-style: ↓ does not jump straight into
the manager, it **steps onto the indicator** — that one segment lights up on
the palette cyan (`ui`'s `footer_focus_bg()`/`footer_focus_fg()`) and waits,
while every other footer segment keeps its text *and* its own styling:

```
────────────────────────────────────────────────────────────────────
❯
────────────────────────────────────────────────────────────────────
  ◆ kimi-k3 medium (openrouter) · 1 shell     ▰▱▱▱▱▱▱▱ 1.8k/1M (<1%)
                                  ▔▔▔▔▔▔▔ cyan
  ▸ ~/Codes/rust/alter-zero ⎇ main                           ⏵⏵ auto
```

- `App::background_focus` is the pure flag (`App::background_focused()` feeds
  `ui::footer_model_line`). It is set by ↓ from an idle composer, gated
  by `background_focusable`: an empty composer, no palette/file-picker/search/
  shell-mode, history recall tried first — **and a shell actually running**.
  The highlight lands *on* the footer's count, so you can only focus an
  indicator that is on screen: with none running ↓ keeps its history-recall/
  cursor meaning and the manager has no hidden keybinding. (That replaced the
  old `had_background` "ever ran this session" gate, which is gone with
  `background_ever()`.)
- **A finished shell doesn't count.** A conversation keeps those to its end,
  so a count of them would never leave the row, and `· 1 shell` is worth a
  glance because it says that something is running. They are on the list it
  opens (*Finished shells*).
- While lit, `App::on_key_background_focus` claims a few keys ahead of
  everything else (routed at the top of `on_key`, right after the band, so it
  also wins over the global Ctrl+C/Ctrl+O/Ctrl+D): a **plain Enter** opens the
  manager band, **Esc** / **↑** / **Ctrl+C** dismiss the highlight, a second
  **↓** keeps it — or, with an agent roster listed, steps past the indicator
  into the roster selection (`docs/agents/agent-tool.md`; ↑ from the roster's
  `● main` row steps back onto the indicator the same way, so ↑/↓ walk
  composer ⇄ indicator ⇄ roster symmetrically). Every other key clears the
  highlight and then does its normal job — codex's reset-after-activity, the
  `?` band's rule — so typing dismisses it and types, the newline keys
  (Alt/Shift+Enter, Ctrl+J — `docs/input/shift-enter.md`) still insert their newline
  rather than opening the band, and a Ctrl+O/Ctrl+D overlay can never be
  returned from onto a stale lit indicator.
- The highlight is dropped by anything that removes the indicator: the **last
  shell exiting** (`bg_exited`), opening the band (`open_background_view`), and
  `/clear`.

### The ↓ manager band (`App::background_view` + `ui`)

An **inline** band that replaces the composer, exactly like the `/model`
picker (never an alternate-screen overlay): `Option<BackgroundView>` with
`List {selected}`, `Earlier {selected}` and `Details {id}` modes, owning every
key while open.

It replaces the composer **only** — never the streaming strip. Opening the
manager mid-turn keeps the running tool's live cell (its streamed tail
included), the spinner status line, the queued messages, and the toast in
their rows *above* the band (a user report: the band used to take the whole
region, so the manager hid exactly the foreground command it sat next to).
`ui::background_view_height` reserves the strip's rows over the band's own
line count, and `render_live_with_preview`'s band branch paints the same
strip the composer path does (the shared `render_strip` helper) with the
band pinned at the bottom — on a terminal too short for both, the band keeps
its full height and the strip is squeezed first. The **three inline pickers**
(`/model`, `/login`, `/settings`) had the same bug and now share this exact
geometry (updated 2026-08-08): the reservation is `ui::layout`'s
`strip_above_rows`, the split `view_split`, the paint `render_strip_above` —
all four views go through them, so none can drift (`docs/llm/llm.md`).
Tool cells still commit
beneath the region as they resolve (commits stay allowed while the band is
open — unless its page is flowing, where they pause like under any other
flowed view and the flow-exit rebuild regenerates them), so the transition
running-cell → committed-cell reads exactly like it does over the composer. One consequence of the band owning every key: the
running cell's delayed `(ctrl+b to run in background)` hint is suppressed
while the band is open — `App::background_hint_elapsed` reads `None`, the
permission-prompt rule — since Ctrl+B would not reach the runner from
inside the band.

- **Enter on the lit footer indicator** opens the list — the only way in, so
  the band never opens without a running shell behind it. The renderer keeps a
  `No background shells` page as the defensive fallback for a band opened with
  none at all (`App::open_background_view` is public; the app's own entry gate,
  `background_focusable`, can't reach it).
- **It stays open as the last shell ends** (`App::bg_exited`), since how that
  one ended is what the user is looking at. One row is left on it, the finished
  ones' (*Finished shells*), with the highlight on it:

  ```
    Background shells
    None running

    ❯ Earlier in this session (3)

      Last: Run the unit tests · exit 101 · 3:58 PM

    Enter to view · Esc to close
  ```

  Esc closes it until the next shell runs.
- Every page is the menu family's frame (`docs/architecture/tui-design.md`):
  a title in the pages' title dress over one dim line saying how things
  stand, blocks one blank row apart, the spoken hint last. None says
  `running` beside a shell: how long one has run says the same and more.

**The list** says which shells run and for how long:

```
  Background shells
  3 running

    ping -c 50 google.com   26s
  ❯ npm run dev             2m 5s
    cargo watch -x test     1h 12m

    Earlier in this session (0)

    Start the dev server · started by the main agent

  ↑/↓ to navigate · Enter to view · x to stop · Esc to close
```

- A row is the command on one line, its line breaks read as spaces, and its
  runtime (`format_elapsed`). The runtimes share a column `BG_RUNTIME_GAP`
  past the longest command, the hidden rows' included, and a command too long
  for the row gives way to it with a `…`. Room is kept for the widest reading
  a runtime has in its first four days (`59m 59s`, `BG_RUNTIME_COLS`), so
  neither the column nor a cut moves as the clocks tick.
- **The last row leads to the shells that have finished** and counts them,
  `Earlier in this session (3)` (`earlier_row`): an event's row on `/hooks`,
  the count in the accent, and a narrow terminal cuts the name before it. At
  `(0)` the row is dim and the highlight passes it by, since there is nothing
  behind it. It is on the page all the same, so where a shell goes when it
  ends is no surprise.
- Under the list, the highlighted shell's detail: the model's description of
  it, if it gave one, and who started it: `started by you` for a `!` command,
  else `started by the main agent` or the subagent's type in its place. That
  is what to know before `x`. The rows show runtimes rather than who:
  `Main agent` down the whole list would say as little as `(running)` did.
- For the last row it is the shell that ended last, and how: `Last: Run the
  unit tests · exit 101 · 3:58 PM`, or the command where the model gave no
  description. It takes one row whatever the shell is called
  (`last_finished`), and every other row has at least who started it, so the
  page keeps its height as the highlight moves.
- Five shells show at once (`HOOKS_MENU_MAX_ROWS`). The blank rows around them
  say how many more there are, `↑ 2 more above` and `↓ 1 more below`
  (`model_view::model_compact_list`), so scrolling never changes the page's
  height. With the highlight on the row under them, the last five do.
- On a short terminal the page gives up rows as `/worktree`'s list does: the
  detail first, then the count and rows of the window, down to the title
  (`model_view::compact_page`), where the finished ones' row is the window's
  last. Before any of them goes that row while it counts none. The page never
  flows. The clocks tick on every row, so rows left in scrollback would go
  stale there or cost a rebuild a second.
- The hint names what a key does now: a lone shell's list has nowhere to move
  to and leaves `↑/↓` out, the finished ones' row leaves `x to stop` out, and
  a narrow terminal drops whole clauses (`model_view::fitted_hint`).
- It shows no output. Choosing a shell is its job, the page behind Enter
  shows what one printed, and a list that followed it would redraw for every
  line of it.

**The details page** is about one shell:

```
  Shell details
  Running for 2m 5s · started by the explore agent

  cd web && npm run dev -- --host 0.0.0.0
  Start the dev server

  ╭─ Output ─────────────────────────────────╮
  │ VITE v7.1.2  ready in 412 ms             │
  │                                          │
  │ ->  Local:   http://localhost:5173/      │
  ╰──────────────────────────────────────────╯

  x to stop · ← to go back · Esc to close
```

- The runtime and who started the shell share a row where the widest runtime
  leaves room for both, else each takes its own (`details_state`). Measured
  with the runtime at hand, the row wrapped and unwrapped as `1m 9s` became
  `1m 10s`, and the page under it moved.
- The command stands over its description with no labels, as the permission
  prompt shows the same two. It is never cut: it **wraps** with its own
  spacing (`wrap_output`), so the page's height depends on the width.
- The output box holds the newest `BG_OUTPUT_ROWS` lines, **a row each**. A
  line too wide for it keeps both ends around a `…` (`wrap::ellipsize_middle`),
  since the last words are often the ones worth reading (a ping's
  `time=36.7 ms`); it used to be cut at the border with no `…`. Wrapping
  would show it whole, but long lines come in runs, from a ping, a build or a
  JSON log, and wrapped they fill the box with three or four entries and
  nothing lines up. The cost is a one-off long error, which loses its middle.
- A terminal session's screen is cut at its right edge instead
  (`BackgroundShell::is_screen`), as a narrower terminal would show it. Its
  120 columns are a picture: cut in the middle, each row of `top` lost a
  different stretch and the table fell apart. Tabs are expanded either way
  (`expand_code_tabs`), since a tab paints as nothing.
- The box is the one `/hooks` draws a command in (`model_view::titled_box`).
  When there is more than it shows, the far end of its top border says so,
  `last 10 lines`; on a narrow page that gives way before the label does.
  Lines that already left the kept tail count too
  (`BackgroundShell::output_trimmed`).
- The box is as tall as its output, so a server that printed three lines gets
  three rows, and one that printed nothing gets the one that says
  `No output yet`. It never gets shorter while the shell runs
  (`BackgroundShell::most_lines`). Otherwise a `watch` or a `tsc --watch`,
  which clears its screen to draw it again, would move the hint up and down
  with every pass, and so would a log line of several kilobytes, which pushes
  a few others out of the tail at once.
- Once its shell has finished, the page opens with how instead: `✘ Exit 101
  after 1m 30s · 3:58 PM · started by the main agent` (*Finished shells*).
- On a short terminal the box gives up rows first, down to
  `BG_OUTPUT_MIN_ROWS`, so the title, the state and the command stay on screen
  beside the latest output. A page still too tall flows (below), and its box
  then stands at those three rows whatever has been printed.
- The loop keeps receiving every shell's log or screen, but only output for
  the visible details page schedules a frame (`App::bg_output_shown`: the page
  is open and no overlay or modal covers it). Opening the page shows the
  latest output immediately.

The list and a running shell's page show clocks, so the draw tick books a
frame for when one next turns: the watched shell's on its page, the first of
the visible rows' on the list (`ui::animation_frame_in`,
`docs/performance/idle-cpu.md`). A finished shell's has stopped, so neither the
page of one nor the page that lists them books any.

- **A details page taller than the terminal flows its top into real
  scrollback** (`docs/architecture/view-flow.md`). The band is bottom-anchored
  like every framed view, so its interactive tail — the hint, the closing
  rule — always stays on screen; the rows the anchor skips used to be dropped
  into **no buffer at all**, which on a 24-row terminal ate the page's top
  rule and left the conversation running straight into a headless box (the
  reported bug: *"it removes the line texts when I scroll up"*). They are
  committed above the live region now, so the terminal's own scrolling reads
  the page whole. The page changes **between** keystrokes, its runtime once a
  second and its box with each piece of output, so its flow is signed on the
  shell's id (`ui::view_flow`'s `FlowSign::Frozen`) rather than on its rows:
  the flowed top **freezes** in scrollback where it was committed, instead of
  re-signing the flow and purge-rebuilding the screen on every frame that
  moves it. A flow's row count is signed as well, which is why the box of a
  page that flows holds its height: a server's first lines would otherwise
  rebuild the screen one after another. A resize, `←` back to the list, or a
  different shell re-signs it and the rebuild re-flows the page. So does the
  shell's end, once, since the frozen rows above still say `Running for`:
  from there nothing on the page moves, and it signs its rows.
- A paste is swallowed: no page has a field, and the draft it used to
  land in is out of sight under them (`docs/input/paste.md` *Where a paste
  goes*).
- `x` returns `Action::KillBackground(id)`; the loop kills via the registry
  and the resulting `Exited` event settles the shell. On a finished one it
  does nothing.
- The highlight stays on its shell while others exit (`App::bg_exited`): one
  that leaves from above it moves it up a row. As a bare index it slid onto
  the next command, and an `x` meant for the second of three shells killed
  the third if the first happened to finish. When the highlighted shell is
  the one that exits, the highlight goes with it to the finished ones' row,
  whose detail says how it ended, and a second `x`, pressed because the first
  seemed to do nothing, finds nothing to stop. A highlight on that row stays
  on it as well when a new shell joins just above (`App::bg_started`).
- The footer's model row gains a running count: `{model} · {n} shell(s)` —
  which doubles as the band's entry point (see above).

### Finished shells

A shell used to leave the list the moment it ended. Its notice in the
conversation said how, `completed (exit code 0)`, and that was all there was:
what it had printed could not be looked at again, and a details page open on
it closed under the reader just as the last lines arrived. So the manager
keeps the finished ones too.

- **They have a page of their own**, which the list's last row opens and ←
  leaves, the one that has just ended first:

  ```
    Earlier in this session
    3 shells finished

    ❯ cargo test --lib        1m 30s   ✘ exit 101
      npm run build           12s      ✔ exit 0
      ping -c 50 google.com   49s      ✘ stopped

      Run the unit tests · finished 3:58 PM

    ↑/↓ to navigate · Enter to view · ← to go back · Esc to close
  ```

  On the list, under the running ones, they would soon be most of it: an hour
  of work leaves a dozen old builds to one dev server, and that page is for
  what runs and how to stop it. The one thing they would add there is an
  answer to *how did it go?* without another key, and its last row has that,
  for the shell that ended last.
- **The list is the only way to them, and it opens for a shell that runs.**
  With none running the footer has no count to step onto, and nothing else
  leads here: the manager is for what is running, and a count of old builds on
  screen all day would only draw the eye from that. Little is out of reach
  meanwhile. A shell's notice in the conversation says how it ended, Ctrl+D
  shows the last lines it printed as the model read them, and the next shell
  to start brings the list back with all of them behind its last row.
- **It is the list again** (`ShellsPage` draws both): the same window, columns
  and ladder. These runtimes have stopped, so their column is as wide as they
  are and keeps no room for a clock. The detail says when a shell ended where
  a running one's says who started it, `finished 3:58 PM`, since there is
  nothing left to be careful with, and its page still says whose it was. A
  highlight there stays on its shell as another joins them.
- **How each ended is a marked status**, `/skills`' column
  (`model_view::RowStatus`): `✔ exit 0`, `✘ exit 101`, `✘ stopped` or, for a
  signal, `✘ terminated`. Only the mark is coloured, as in every such column.
  The words are dropped on a narrow terminal, once the commands have given way
  down to `BG_MIN_COMMAND_COLS`, and the mark alone answers. `stopped` does not
  say by whom, the user (`x`, an interrupted wait) or an agent (`bashkill`):
  the shell's notice in the conversation does.
- **The page of one** says the same in full, `✘ Exit 101 after 1m 30s ·
  3:58 PM · started by the main agent`, its rows hanging beside the mark. A
  page that was open as its shell ended **settles in place**: the state turns,
  `x to stop` leaves the hint, and the command and the box between them hold
  still. ← then goes to the finished ones, where the shell is by now, rather
  than to the list it was opened from.
- **The time is read when it is shown** (`ShellEnd::at` is an instant,
  `FinishClock::label` its reader), a turn receipt's rule: `3:58 PM`, and
  `Dec 18 at 3:58 PM` once that is no longer today.
- **Every shell that ends is listed**, one whose exit the model read for itself
  included. No notice is posted for that one (*Interactive sessions*), so the
  list may be the only place that says how it ended.
- **What is kept is bounded** (`docs/performance/memory.md`): the newest 64
  shells (`BG_FINISHED_MAX`), each with the lines its page shows
  (`BackgroundShell::finish`), not the 16 KiB a running one may hold. The
  completion notice takes its 30 lines first. The page of a shell pushed off
  the end goes back to those that are left.
- **They belong to the conversation**, whose file records each as it ends (a
  `background_shell` line, `docs/sessions/rollout-records.md`). Resume it, or
  carry it on with `/fork`, `/worktree` or `/cd`, and they are listed again; a
  `/clear`'s new conversation has none.
- **A shell the quit stops is listed too**, as `✘ stopped`: which server was up
  and what it last said is what the next session is most likely to ask. No
  loop is left to hear it end, so `Session::record_stopped_shells` records it
  just before the sweep. Only a quit does this: a shell that `/clear` or
  `/archive` stops, or that a `/resume` to another conversation leaves
  running, is on no list.

### Ctrl+B

The running `bash` or `!` shell cell appends a dim
`(ctrl+b to run in background)` to its last preview row if it fits (live-only —
never committed). A running `bashwait` or `bashsend` cell gets
`(ctrl+b to stop waiting)` instead: its session already runs in the
background, so there the key ends the wait and the command keeps going.
`bashkill` shows no hint because the key does nothing to a kill
(`ui::tool::ctrl_b_hint` picks which), and `mcptaskoutput`, which waits for a
server's task, has the second one too, as does the `sleep` of a turn in
persistent mode (`docs/llm/persistent-mode.md`). The hint is **delayed**,
Claude-Code-style: it appears only once the command has been running for
`ui::TOOL_BACKGROUND_HINT_DELAY` (3s). A foreground agent launched as a group
keeps its hint under the agent cell or tree.

A due draw can see `sleep 3` still running just before its exit event reaches
the loop. The hint used to add a row for that one frame and remove it in the
next, jolting the composer even though both frames painted atomically. Keeping
the hint on an existing row avoids the height change without delaying the key
or reserving a blank row. If the hint doesn't fit, the command or clock takes
priority and the `?` shortcuts band still lists the key.

The gate is the command's **own** elapsed — `App::background_hint_elapsed`,
boundary-injected each frame from `StatusClocks::command_start`
(the `set_status_times` pattern): a
model `bash` call's clock starts at its `ToolStart`, a `!` shell run's in
`run_shell`, cleared at the command's resolution and each turn start. Turn
elapsed won't do — a model tool can start deep into a turn. The same clock
is what the running cell **displays** — the `bash` cell's `+N lines (Ns ·
timeout …)` clock row and the `!` shell's `⎿ Running… (Ns)` row read it through the plain
`App::command_elapsed`, what `set_command_elapsed` set; `background_hint_elapsed`
is that value *masked* for the hint's one job: the band and every
composer-replacing picker blank it (they swallow the key) while keeping the
running cell on screen above themselves, where its footer must go on
counting (`docs/tools/tool-streaming.md`, *Whose clock the footer shows*). **Ctrl+B itself
works the whole time** (`can_move_to_background` is ungated); only the
discoverability hint waits, so pressing it on a still-fresh command still
backgrounds it. Ctrl+B returns
`Action::MoveToBackground` when a running command is on screen; the loop sets
the registry flag; the runner (executor `run_bash` or `spawn_shell_command`)
consumes it mid-poll, `adopt`s the child, and resolves the call as
backgrounded — the model bash via `ToolBackgrounded` (the agent loop keeps
going with the **handoff text** as the tool result — the user-moved preamble
over the launch facts, see Protocol above), the `!` shell via its normal
`ToolEnd`+`StreamDone` with the cell resolving to the backgrounded row.

The `?` shortcuts band lists the key too, as `ctrl+b to background`
(`docs/input/shortcuts.md`): the delayed hint names it only on a command that has
already run for a while, and the band is where the keys are looked up.

### Interactive sessions

A `bash` call runs in a pseudo-terminal and is a task of this same registry
(`launch_tty`, `docs/tools/interactive-shell.md`) — the footer count, the ↓
manager, `kill_all` and subagent attribution all hold — with five
differences. It is **announced** (`BgEvent::Started`) only if it outlives its
launching call, so a command that finishes inside its call never shows up
here. Its monitor sends `BgEvent::Screen` (the emulated screen, throttled)
instead of line output, which the details page shows in place of a tail. An
exit its own conversation *saw* — a companion result framed `Exit code: N` or
`Stopped` — arrives as `Exited { observed: true }`, which posts no completion
notice and starts no follow-up turn. One an agent's `bashkill` brought about
starts none either, though the conversation whose session it was gets its
notice (`docs/tools/bash-tools.md` *One notice per exit*). At most
`MAX_TTY_SESSIONS` (16)
announced sessions run at once. And a session nobody waits on that stops to
**ask for input** arrives as `BgEvent::Waiting`, which the loop reports the
way it reports an exit — the note posted for the model (naming the session,
so `bashsend` can answer it), the amber `● Background command "…" is waiting
for input` cell settled at the next safe boundary, the idle follow-up turn
started for a model launch — while the shell keeps its row
(`docs/tools/bash-tools.md`). Ending one (`bashkill`) sends `SIGINT`, then
`SIGTERM`, then `SIGHUP` — to the session found by its id, or, where `pkill`
has no `-s` (macOS), by its terminal — and then kills everything left in it
(`docs/tools/interactive-shell.md`).
A session that ends with **no call waiting** — its note unread — stays
claimable until that note is read: a companion call naming it then reports the
exit itself and the note is not owed (`docs/tools/bash-tools.md` *One notice per
exit*).

### MCP servers' tasks

A server may keep a call as a **task** and work on while the conversation moves on
(`docs/extensions/mcp-tasks.md`). For whoever looks after it that is what a
background shell is, so it is one of these rows and not a list of its own:
`BackgroundShell::kind` is `BgKind::McpTask`, and everything above holds — the
count, the pages, the notice and where it lands, the turn that follows it.

- **It is named by the call**, `docs - render`, where a shell has its command.
  The list is called after what is in it: `Background shells`, `MCP tasks`, or
  `Shells and MCP tasks`, with one count under it for both. The page of those that
  are over counts each kind (`1 shell and 4 MCP tasks finished`).
- **Under the list it says what its call was given**, `MCP task · scene: "intro" ·
  started by the main agent`, cut at `BG_TASK_GIVEN_MAX_COLS` and whole on its page,
  where a shell has its description. Two calls of one tool read alike but for that.
- **Its output is what the server has said of it**, a line each time, and once it is
  over what it returned. Servers keep no other log.
- **What its server asked the user**, and how that went, hangs under the notice of
  its end on a `⎿`.
- **It ends as `✔ completed`, `✘ failed`, `✘ stopped` or `✘ outcome unknown`**
  where a shell has an exit code. The last is one whose server could no longer
  be asked.
- **`x` tells its server to stop it.** So do `/clear` and `/archive`, where a quit
  leaves it running: the next session that takes the conversation up asks after
  it again.
- **No process is behind it**, so it is not the registry's (`src/background.rs`)
  but `McpManager`'s, whose events (`McpEvent::TaskStarted`, `TaskNews`,
  `TaskEnded`) `Session::on_mcp_event` turns into the same calls on `App`. What
  the registry lends is the notice board, on which its note waits with the
  shells'.
- **`/worktree` and `/cd` wait for it** (`WORKTREE_TASKS_NOTICE`,
  `CD_TASKS_NOTICE`), as they do for a shell.

### Persistence (`session`)

- `ToolRecord` gains `backgrounded: bool` (skipped when false — old files
  parse unchanged) mapping to `ToolStatus::Backgrounded`.
- A new `background` line record round-trips `BackgroundNotice`. `killed` says
  that the shell was stopped, and `by_agent`, omitted when false, that an
  agent's `bashkill` did it rather than the user. `note` is what else the
  model was told (`docs/tools/bash-tools.md`), and `answers` what a task's server
  asked the user (`docs/extensions/mcp-elicitation.md`), each omitted when
  nothing. Old builds skip unknown record types (the forward-compatibility
  contract).
- A `background_shell` line round-trips a finished `BackgroundShell`, for the
  ↓ manager alone (*Finished shells*).
- An `mcp_task` line is written as a server's task goes to the background, so a
  resumed session can ask after it (`docs/sessions/rollout-records.md`).

## Invariant notes

- Background shells are **turn-independent**: Esc-interrupt, `fail_stream`,
  and channel swaps never touch them (their events ride their own channel).
- Completion notices are committed only where the model read them — the
  agent's `NoticeDelivered` at a round's top — or at a turn's end, never
  inside a streaming text run: a foreign cell inside a streaming reply would
  corrupt the committed-row order (invariant 2/3). Commits happen only in the
  conversation view (invariant 4); history always records them, so overlay
  returns/resizes repaint them.
- The board and `pending_bg` hold the same completions for two readers — the
  board feeds the **model**, `pending_bg` the **TUI/history** — and they can
  no longer disagree about order: the board's take is announced on the reply
  channel, in order, and the cell follows the announcement. (They were
  parallel queues drained at unrelated moments before; a note could reach
  the model a round after its cell committed, and the cell then sat in front
  of a call the model made without it.) Each note still lands exactly once:
  read by an agent, settled at a turn's end, or taken back by a report.
- The band is inline state, not a `View` — all four alternate-screen views
  and the resize repaint behave exactly as before. It displaces the composer
  but not the streaming strip: a running tool's preview, the status line,
  the queue, and the toast render above it from the same helpers the
  composer path uses, so the strip's geometry (`preview_rows`,
  `strip_has_status`) stays the single source of truth for both.
- The finished shells are the **manager's alone**. The transcript, the Ctrl+D
  context and what the model reads know a shell's end by its notice
  (`HistoryItem::Background`), whatever the manager still lists.
- The footer highlight is **not a mode**: it claims only a plain
  Enter/Esc/↑/↓/Ctrl+C and lets every other key through (after clearing
  itself), so no keystroke can be stranded on it and no existing key loses its
  meaning — the newline keys included. It also changes no geometry — the
  footer's model row it paints is one `ui::footer_rows` already reserved, so
  `live_height`, the cursor seat, and the scrollback commits are untouched.
