# Live conversations: switching while one works

Several conversations can be live in one alter-zero. One is on screen; the
others carry on out of sight: their turn streams, their tools, agents and
shells keep going, and their rollouts record everything as it happens. The
agent command center (`←`, `/agents`, `docs/agents/command-center.md`)
lists them and switches between them, and `/resume` opens a conversation
beside the one on screen instead of replacing it. This is codex's model:
the task you leave keeps running in the background.

## What the user sees

- **Leaving a working conversation parks it.** A conversation is *working*
  while its turn runs, an agent on its roster has not settled, one of its
  background shells runs, or one of its permission prompts or questions is
  open. Parked, it goes on exactly as it would on screen, and nothing of it
  is painted.
- **Leaving an idle conversation closes it**, the way `/resume` closes the
  conversation it replaces: its SessionEnd hook fires and its rollout and
  lock are let go. It is a saved conversation from then on, one Enter from
  coming back.
- **A prompt in a parked conversation waits for you.** The turn that asked
  blocks as it would on screen; a parked question does not time out. The
  command center lists the conversation under **Needs you** with what it
  asks, a toast on screen says `Conversation "…" needs you`, and the prompt
  is up when you switch to it.
- **A parked conversation that settles** (its turn over, nothing of it still
  running) says `Conversation "…" finished · {time}` in a toast, and its row
  reads Ready. A conversation is named by its thread's title, else its
  first message, in its row and its toasts alike.
- **The command center lists two blocks**: the conversation on screen
  (`main`, then each agent it started, as before), then every other
  conversation, one row each, `conversation  {title}  {status}  {time}`.
  The live ones (Needs you, then Working, then Ready) come first, then this
  directory's ten newest saved ones (Inactive, with their age). A live
  conversation's agents fold into its status. The tabs are All, Needs you,
  Working, Ready and Inactive.
  - **Enter** on another live conversation switches to it; on a saved one it
    opens it. Either way, the conversation you leave is parked or closed as
    above, and the screen is rebuilt from the one you reach (a purge
    rebuild, AGENTS.md invariant 3), with its own draft, its prompt if one
    waits, and its agent view if it was in one.
  - **`x`** on a parked conversation whose turn runs — working, or waiting
    on you — stops the turn, as Esc would on screen (`x to stop`), and its
    agents and shells run on, as they do there. On any other it closes the
    conversation, as quitting would (`x to close`): its agents and shells
    stop and its SessionEnd hook fires. Stopping only what runs in the
    background would post their endings to the conversation, and those
    notices start a turn of their own. A saved row takes no `x`.
  - **The times move**: while the page is open and a parked turn runs, it
    books a frame each second (`ui::animation_frame_in`), and the boundary
    reads every parked conversation's summary again before drawing it
    (`Session::refresh_conversations`). The saved rows arrive from their
    worker a moment after the page opens, and join the list then.
- **`/resume` works mid-turn**: picking a conversation while one runs parks
  the conversation on screen and opens the one picked, instead of refusing.
- **Quitting ends every live conversation**, as quitting ends the one on
  screen today: each one's turn, agents and shells stop, and each one's
  SessionEnd hook fires. While another conversation is still working, the
  first Ctrl+C, Esc or `/quit` that would quit raises a toast instead
  (`2 other conversations still working — ctrl+c again to quit`), and a
  second one quits; any other key lets the guard down.
- **What every conversation shares**: the working directory, the settings,
  the theme, the permission mode and its "don't ask again" rules, the model
  list, the input history and the MCP servers. The draft is each
  conversation's own, as codex keeps one per task.
- **Held back while another conversation is live**: a `/worktree` switch,
  which moves the whole process and so every conversation in it, is refused
  with a toast; and a rewind's file restore (`docs/sessions/checkpoint.md`)
  is skipped, with a toast (`Can't reset files: another conversation is
  live`), since the files are shared with a conversation still working on
  them. Esc-Esc still rewinds the conversation itself. `/clear` keeps the
  process's permission decisions and the pictures encoded for the wire while
  another conversation is live, since its turns still need them.

## How it works (`src/tui/live.rs`)

One `Session` still runs the app. Its fields fall into three kinds: the
**screen's** (the terminal, the one stdin reader, the frame scheduler, the
pages' workers), the **process's** (settings, MCP, the gates, plugins,
skills, trust, the input history) and the **conversation's** (its `App`,
recorder and lock, reply channel and in-flight turn, agent and shell
registries with their channels, steer queue, compaction, title job, task
registry, ask gate, its agents' clocks). `ModelSession` splits the same way:
its per-conversation half (`ModelConversation`: the backend, the selection,
the handles its backend was built over, the per-conversation hook state)
lives in a field of its own.

- **A parked conversation** is a `live::Conversation` holding the values of
  every conversation field. Switching swaps them with the `Session`'s, field
  by field (`std::mem::swap`), so every handler keeps reading `self.app`,
  `self.recorder` and the rest as it always did.
- **A parked conversation's events** come off its own reply, agent, shell,
  compaction and title channels (and its model probe's, while one is out),
  which the loop polls beside the shown conversation's, in turn so none
  starves the others (`event_loop::next_parked`). Each is handled by the
  ordinary handler with that conversation swapped in **over a viewport that
  paints nowhere** (`InlineViewport::headless()`, the one `alter-zero -p`
  runs on), its screen state shielded (the flow, the overlay flag, a frame
  requester nobody draws for), then swapped back. Its commits are dropped as
  they are queued; its history holds them, and the purge rebuild that shows
  it paints them.
- **The loop bottom splits**: what belongs to the conversation (the gates'
  sweeps, the agent roster's linger) runs for whichever is swapped in; what
  belongs to the screen (the Notification hook's mark, herdr, the update
  notice, the builtin offers, the tip cursor, warming the Ctrl+O cache)
  runs for the shown conversation only.
- **What follows the screen**: the process's state an `App` holds (the
  settings, the permission mode, the input history, the tips' cursor, the
  usage counters, the skills and project instructions it shows) moves into
  whichever `App` is swapped in (`App::adopt_process_state_from`), so no
  parked copy goes stale; the usage counted since launch is summed, so the
  process's total survives every switch. A switch resets the screen's caches keyed on an `App`'s
  generation (Ctrl+O, Ctrl+D), since two conversations count theirs from 0.
- **The command center's second block** is derived from what the boundary
  tells the shown `App`: a summary of every parked conversation, sent after
  each of its events and each switch (`App::set_other_conversations`), and
  this directory's saved conversations, listed on a worker when the page
  opens (`App::set_saved_conversations`, an answer from an older round
  dropped).
- **Opening a saved conversation** builds a fresh conversation (its own
  channels, registries, recorder and backend: `ModelSession::new_conversation`
  sets no process state and writes no config), swaps it in, and runs
  `/resume`'s steps: a live conversation's file is switched to rather than
  locked again (the lock would call it open elsewhere), and the working tree
  is restored to its checkpoint only when it will be the only live one.
- **Settings changed while a conversation is parked** reach its backend
  before its next request: the backend records the settings generation it
  was built at and is rebuilt when that is stale, as skills already are on
  every turn.
- **A turn a parked conversation starts** (a queued message, an agent's
  report to its lead) runs out of sight like the rest; the one-time telemetry
  disclosure and update card wait for the conversation on screen.
- **Quitting** winds each live conversation down with it swapped in, one
  after another — its last records written, its lock let go, its turn and
  title request stopped, its shells and agents killed, then its SessionEnd
  hooks, each bounded as `/clear`'s are — then lets go of what the process
  holds once; the exit hint names the conversation on screen.

## Tests

The pure halves are unit-tested where they live: `src/app/tests/live.rs` (the
summaries, the toasts a change raises, the quit guard, the saved listing's
rounds, what a switch moves), `src/app/tests/agent_center.rs` and
`src/ui/tests/agent_center_view.rs` (the second block, its keys and hint).
The boundary is driven by smoke phase 194 (`194-liveconversations`): a turn
under way when `/resume` opens a saved conversation, the parked turn's
clock moving on the page, its finished toast, the switch back, a permission
prompt raised while parked and answered after the switch, the quit guard,
and each conversation's messages in its own rollout.

## What it does not do

- Conversations in different directories at once: the process has one
  working directory, so every live conversation shares it.
- A parked conversation's permission mode of its own: Shift+Tab is the
  process's posture.
- A `Notification` hook for a prompt raised out of sight: the hook runs when
  a prompt reaches the screen (`PermissionStore::mark_shown`), so a parked
  conversation's runs when you switch to it; until then the toast and the
  **Needs you** tab are what say it waits. herdr likewise reports the
  conversation on screen.
- Two alter-zero processes sharing one live conversation: a conversation
  live in another process is still open elsewhere (`docs/sessions/session-lock.md`).
