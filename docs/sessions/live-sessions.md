# Live sessions — `← for agents`

Several top-level conversations can run in one alter-zero at once, and you can
switch between them while they work. Each one is a whole session: its own
conversation, model, turn, permission and question prompts, background shells,
subagents, task list and rollout file. Only the one on screen draws. The others
keep streaming, calling tools and asking for permission while you work in
another. The UI calls them **agents**, as codex does. In the code they are
**live sessions**, because "agent" already means a subagent there
(`docs/agents/`).

These are not the subagents the `agent` tool starts, which belong to one
conversation and live in its ↓ roster (`docs/agents/agent-tool.md`). A live
session is a peer of the one you launched, and it is the same as running
alter-zero again in the same directory, inside the same terminal.

## Using it

- **`←` on an empty composer** opens the **Agents** page in the composer's
  place. The footer says so: `← for agents` while this is the only agent,
  `← 3 agents` once there are three.
- **`/agents`** opens the same page from the slash menu, even with a draft.
- **`/new`** starts another agent beside this one and switches to it. A
  turn still running here keeps running.
- **`Alt+←` / `Alt+→`** on an empty composer step to the previous or next agent
  without opening the page, wrapping at the ends. `Alt+b` / `Alt+f` do the same
  for terminals that send those for Option+←/→. With a draft, all four keep
  their word-motion meaning.

The page lists every agent in the order they were started:

```text
────────────────────────────────────────────────────────────────────────────────
  Agents

  Each agent is its own conversation, working on while you are in another.

  ❯ 1. Fix the flaky login test (current)  working
    2. Draft the release notes             needs input
    3. New agent                           ready

  ↑↓ navigate  enter switch  n new  x end  esc close
────────────────────────────────────────────────────────────────────────────────
```

A row's title is the conversation's first message (`New agent` until it has
one), and its status is one of:

| Status | Means |
| --- | --- |
| `needs input` | A permission prompt or a question is waiting for you |
| `working` | A turn is running |
| `done` | A turn finished while you were in another agent, and you have not looked since |
| `ready` | Idle, nothing new |

Keys on the page: `↑`/`↓` move (wrapping), `PgUp`/`PgDn` move ten rows,
`Home`/`End` jump to the ends, `Enter` or `→` switch to the highlighted agent,
a digit switches to that row, `n` starts a new agent, `x` ends the highlighted
one, and `Esc`, `←` or `Ctrl+C` close the page. An agent that is working or
waiting for you is ended by pressing `x` twice (the hint row says what the
second press stops), so a stray key cannot stop work. The last agent cannot be
ended from the page: `/quit` is how you leave. Ending an agent stops its turn,
shells and subagents, as quitting does. Its rollout is kept, so `/resume` can
bring it back.

While you are in one agent, the others report on their own. When another agent
starts waiting for you or finishes a turn, a toast says which one, for example
`Agent 2 needs your input — /agents to switch`.

**Quitting** quits every agent. If another agent is still working or waiting,
the first `/quit`, `Ctrl+C` or `Esc` only warns with
`2 other agents are still running — quit again to stop them`, and a second
attempt within four seconds quits. On the way out, alter-zero prints a
`--resume` line for every agent that recorded a conversation, the one on screen
first.

## What codex does (findings)

Codex runs many threads in one TUI. Its sources are `tui/src/app/agents_overview*.rs`
(the overview, its grouping, its actions), `tui/src/app/agent_navigation.rs`
and `tui/src/app/input.rs` (the keys),
`tui/src/bottom_pane/chat_composer/agents_navigation.rs` and
`tui/src/bottom_pane/chat_composer/passive_hints.rs` (when ← means "agents"),
and `tui/src/bottom_pane/footer.rs` (the hint).

- On an empty composer the footer reads `← for agents · ? for shortcuts`, even
  with a single thread, and ← opens the overview of the top-level threads.
- The overview groups rows by status (needs input, working, ready, inactive)
  with an unread marker. Enter or → opens a row, `n` starts a thread, `x` stops
  one, and Esc goes back.
- Option+←/→ step between threads on an empty composer with no popup open.
  Alt+b/f stand in for them when the terminal has no enhanced key reporting.
- A switch clears the screen and replays the target's history. Input waits for
  the replay, and a key typed against the old screen never answers a prompt
  the new one reveals.
- Quitting with a thread still running asks first.

We keep the door (the hint, ←, Alt+←/→), the statuses and the switch-is-a-rebuild
rule. We do not group the rows: the list is short and its order is the order
you started agents in, so a row never moves under the highlight. We do not
archive either, since `/resume` is the archive.

## Design

### Approaches considered

1. **A deck of whole sessions (chosen).** Each agent is a complete
   `tui::Session`, the struct that already owns everything one conversation
   needs. The event loop holds a deck of them: one on screen, the rest
   *parked*. Nothing about a conversation is shared, so nothing can leak between
   agents, and each `Session` handler keeps working as written.
2. **One `App`, many conversations.** Move the conversation's fields into a
   `Conversation` struct that `App` swaps, and tag every backend event with a
   conversation id. That is a rewrite of about 40 boundary fields: the
   backend, the gates, five registries, the recorder, the temp tree and the
   hooks. Every channel's events would need a tag that a missed spot drops on
   the wrong conversation.
3. **One process per agent behind a pty.** This isolates the agents completely,
   but means a terminal emulator inside the TUI, a second copy of everything in
   memory, and no shared sign-in or caches.

### The deck

`src/tui/deck.rs` holds the deck: the session on screen, the parked ones in the
order they were started, and the little the deck itself must remember:

- each session's last state, for the transition toasts;
- the `done` marks;
- the quit warning's deadline;
- the moment of the last switch, for the settle guard below;
- each session's rollout file, for the guards in *What two agents in one
  directory share*;
- the command line's permission mode and system prompt, which a new agent
  starts with.

`Session::term` is a `Term`: either the real `InlineViewport` (`Term::Screen`)
or a **sink** (`Term::Sink`), a headless viewport sized like the screen that
drops everything written to it. Only the session on screen holds the real
one, the terminal's `EventStream` (invariant 1) and the herdr reporter. A
switch moves those three across.

A parked session's `commits_allowed()` is false, the same rule that holds a
conversation's commits back while an agent session view is open (invariant 4).
Everything still lands in its `App`, so the switch back rebuilds it from
history.

### The loop

`event_loop::run` keeps its order:

1. Terminal input goes to the session on screen.
2. A due draw tick goes to the session on screen.
3. Every other data channel goes to whichever session owns it. The parked
   sessions' channels are polled beside the on-screen session's, fairly
   (`tokio::select!` across the two groups, and a rotating start among the
   parked). A stream flooding the agent on screen therefore cannot starve one in
   the background.

A parked session's wake runs the same handler it would on screen, then that
session's own `after_iteration`: its rollout is written, its abandoned prompts
are released and its compaction ticks. Its draw ticks are drained and dropped,
because a parked session paints nothing. Within a parked session the
channels are polled from a start that moves on at every wait, since a poll
has no `select!` to draw a branch at random. Its toasts, its question's idle clock
and its roster sweep wait for the first frame after it comes back. The
permission prompt's `Notification` hook still fires when a parked session
starts asking, which is when a desktop notifier is most useful.

After every iteration the deck rebuilds the roster. Each session reports its
title (`App::live_title`, the first user message) and its state
(`App::live_state`). The list goes to the on-screen `App`
(`App::set_live_sessions`) only when it changed, so the footer, the page and
the keys always read the current list. The roster is derived, never kept
beside the sessions.

### A switch

1. The outgoing session gives up the screen, the event stream and the herdr
   reporter, takes a sink sized to the screen, and is parked.
2. The incoming session takes them, its `done` mark clears, and the deck
   hands it the roster. Its `App` still holds the roster from when it was
   last on screen (none, for a new agent), and the rebuild's footer would
   show that for a frame.
3. Its look is made the process's again: the palette (`ui::activate_theme`),
   the picture policy and the settings rows that depend on the terminal.
4. It is **purge-rebuilt** (`Session::repaint_active_view`, invariant 3).
   Scrollback and screen are replaced by its history and its streaming
   partial in one synchronized frame, just as `/resume` and a resize
   rebuild them.
5. The herdr reporter starts a fresh tracker, so the pane reports this
   session whole, and a failed turn's hold from the last one is not carried
   over (`docs/cli/herdr.md`). Then it schedules a frame.

**The settle guard.** For 300 ms after a switch, a key aimed at a permission
prompt or a question that the switch revealed is dropped
(`app::switch_key_dropped`). A `y` typed in the old session's composer must
never approve a tool call in the new one.

### A new agent

`/new`, or `n` on the page, boots a fresh `Session` with
`Session::bootstrap_another`. It runs the same sequence as the first boot,
because the order is the behaviour (`src/tui/bootstrap.rs`), but skips what
must happen once per process:

- the built-in skill and agent sync, and its offers;
- the link and picture-cache globals;
- the telemetry ping and the update check;
- the herdr reporter;
- the event stream;
- the typeahead replay;
- the first frame.

It boots on a **sink**, not the screen. The deck then switches to it, and that
switch is what puts it on screen: its purge rebuild writes the banner over
its empty conversation, and the switch re-syncs the picture policy and the
settings rows, which the boot read from the sink. A boot that fails therefore
costs nothing on screen: the session the user was in stays put, under a toast
saying why. The new session starts with the command line's
`--permission-mode` and system prompt flags, like a second launch with the
same flags. It gets its own session id, temp tree, scratchpad, backend, MCP
connections, rollout and `SessionStart` hook, which fires as it boots unless
its startup review holds it.

### Ending and quitting

Ending a session runs the same `Session::shutdown` as quitting, so its rollout
gets a final sync and its turn, shells, subagents and MCP servers stop. An
agent on screen is first switched away from, to the one after it (or before,
for the last), and the page stays open there. Quitting shuts every session
down, the one on screen first, and returns each recorded id for
`cli::resume_hints`. Stdin closing quits without the warning: no one is there
to answer it.

### What two agents in one directory share

Every agent works in the same directory, so two of them editing the same file
see each other's changes, exactly as two alter-zero processes would. Two guards
stop one agent from undoing another's work:

- **Checkpoint restores are skipped while another agent is live.** An Esc-Esc
  backtrack and a `/resume` load normally reset the files to a checkpoint
  (`docs/sessions/checkpoint.md`). Doing that under a running agent would revert
  its edits mid-turn. So with other agents live, only the conversation rewinds,
  and a toast says `Files kept: other agents are working in this directory`.
- **Another agent's rollout is not offered by `/resume`.** Each live session's
  file is left out of the picker, as the session's own file already is. A
  second writer would corrupt it, and switching to that agent is the way back
  to it.

### Accepted limits

- **Look settings are per agent.** `/theme`, `/mascot` and `/spinner` change the
  agent you are in, and the next new agent reads the saved choice. An agent
  already running keeps its look until you change it there.
- **One picture cache.** The encoded-attachment cache is per process. A
  `/clear` or a turn start in one agent can evict another's encodings, which
  are re-encoded the next time that agent sends them.
- **MCP servers are per agent.** Each agent connects its own servers, so a
  stdio server runs once per agent.
- **The herdr pane reports the agent on screen.**
- **Parked agents' clocks pause.** A parked agent's toasts, question timeout and
  subagent linger sweep run again once it is back on screen.

## Code

| Piece | Where | Tests |
| --- | --- | --- |
| The roster, the page's keys, the switch keys, the quit and settle rules | `src/app/live_sessions.rs` | `src/app/tests/live_sessions.rs` |
| The page | `src/ui/sessions_view.rs` | `src/ui/tests/sessions_view.rs` |
| The footer hint | `src/ui/footer.rs` | `src/ui/tests/footer.rs` |
| The exit lines | `cli::resume_hints` | `src/cli.rs` |
| The deck, the loop, the switch | `src/tui/deck.rs`, `src/tui/event_loop.rs` | smoke phase 179 |
| The second boot | `src/tui/bootstrap.rs` | smoke phase 179 |
| The sibling guards (kept files, the `/resume` picker) | `src/tui/resume.rs`, `Deck::sync_siblings` | smoke phase 180 |
| The herdr pane across a switch | `src/tui/herdr.rs` | none: smoke phase 132 drives the reporter with one agent (`docs/cli/herdr.md`) |
