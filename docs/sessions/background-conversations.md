# Background conversations — switch while one keeps working

One alter-zero process can hold several conversations at once. The agent
command center (← on an empty composer, or `/agents`,
`docs/agents/agent-command-center.md`) lists them. **Enter** on another
conversation shows it, mid-turn included. The conversation you leave keeps
working in the background: its reply streams, its tools run, its agents and
shells carry on, and its next queued message starts when the turn ends.
**`n`** starts a new conversation beside the others. A saved conversation of
this directory opens from the same list, with Enter on its row.

```
──────────────────────────────────────────────────────────────────────────
  Agent command center
  Your conversations and this one's agents — open one to follow its work
  or talk to it

   All 5   Needs you 1   Working 2   Ready 1   Inactive 1

  ❯ ● main                         Working    1m 2s
      ◯ Fetch weather in Warsaw    Working      48s
      ◯ Explore the wrap code      Ready         12s
    ◯ Port the theme picker        Needs you  3m 10s
    ◯ Rename the config dir        Saved      2d ago

  ↑/↓ to select · Enter to view · n to start new · Tab to filter · Esc to close
──────────────────────────────────────────────────────────────────────────
```

## What codex does

Codex runs every conversation as its own thread on its app-server
(`core/src/session/mod.rs`, one `submission_loop` task a thread). Each runs
on whether or not a screen shows it. The TUI keeps one chat widget per
thread it has opened, in a map (`tui/src/app/thread_views.rs`). Events for a
thread that is not on screen go into that thread's store, and also into its
widget while it stays hidden (`deliver_view_event`). Approval requests are
the exception: they are held until the user opens that thread.

A switch swaps the cached widget in, or replays the thread's store into a
new one. Either way, in inline mode the TUI purges the scrollback and
rewrites it (`Tui::clear_for_thread_switch`). The center lists the threads
loaded on the server and the saved ones from disk, which sit under
*Inactive*. Its tabs are All, Needs you, Working, Ready and Inactive. A
thread waiting on an approval or on input lists under **Needs you**, and so
does one whose last turn failed. `n` starts a new session, `x` interrupts a
turn, and quitting the embedded server while threads run asks first
("Quit and stop running sessions?").

## A session per conversation

Here, one [`Session`] is one conversation, as before. The process now holds
several of them. One is **on screen**. The rest run **in the background**,
each still a whole session, with nothing it owns shared:

- its `App`: history, stream, tool queue, roster, prompts;
- its backend, with the prompt-cache state and the transcript the
  auto-approval classifier reads;
- its agents, background shells, task list, mid-turn queue, compaction and
  thread title;
- its rollout recorder and the conversation's lock
  (`docs/sessions/session-lock.md`), and its hooks session (`SessionStart`
  when it opens, `SessionEnd` when it closes).

That is what keeps each conversation correct without any per-field
bookkeeping: every handler runs exactly as it did when the process held one
conversation. The alternative — one session with its conversation state
swapped in and out — would mean sorting about 160 fields into a screen half
and a conversation half, tagging every channel, and teaching every paint
path to ask whether its conversation is on screen. One missed check would
paint a background conversation over the one you are in.

**What moves with the screen** when another conversation is shown:

- **The viewport.** A background session paints into a viewport that drops
  everything, the one a headless `-p` run uses (`InlineViewport::headless`).
  Its commits, reflows and draws go nowhere, so the four invariants hold for
  it by construction. The terminal's real viewport moves to the session
  being shown (`Screen`, owned or borrowed).
- **The one stdin reader** (AGENTS.md invariant 1). It is handed from
  session to session as a `/worktree` switch hands it on, never made twice.
  A background session has no reader at all.
- **The herdr pane** (`docs/cli/herdr.md`), whose report covers every
  conversation.
- **The MCP servers' event channel.** The servers are shared (below); their
  connect and auth events reach the session on screen, which owns the
  `/mcp` page.

**What the sessions share**, handed to each new one rather than started
again: the MCP manager and its server processes, the secrets, the plugins,
the trust decisions, and the permission mode the conversation on screen
has. A new conversation starts in that mode, and each then keeps its own,
as a `/worktree` switch's does. The rules saved for this directory are read
from disk by each. All of them run in **one working directory**, the
process's.

## The loop

`tui::conversations` drives them all on the one thread. The conversation on
screen keeps the loop's order: a key first, then a due frame, then
everything else (`docs/performance/input-latency.md`). Its data channels and
every background session's are then chosen fairly among themselves, so a
fast stream on either side can't starve the other.

A background session's event runs through that session's own handler, the
same code as on screen, so its queued batches and follow-up turns start by
themselves. Its loop-bottom bookkeeping follows: the context gauge,
background compaction, abandoned prompts released, and the rollout synced.
What only a screen needs waits until it is shown: the paint, the Ctrl+O
renderer's work, the update notice and the startup offers.

Its frame ticks are drained but never painted. On a tick only the clocks
that matter to its state move: the roster's sweep and its waiting
follow-ups. No animation frame is booked for it. A background conversation
waiting on a prompt therefore costs no CPU, and a working one costs only
what its events cost (`docs/performance/idle-cpu.md`).

## Switching

**Enter** on a background conversation's row in the center shows it:

1. The viewport, the stdin reader, the herdr pane and the MCP event channel
   move to it, and the conversation left gets the dropping viewport.
2. The conversation left goes to the background, still live, whether or
   not it is working. An **empty** one, which you never wrote to, closes
   instead: there is nothing in it to come back to.
3. What follows the screen carries over to the conversation shown: the
   input history and its unsaved entries, the looks (theme, mascot,
   spinner), and any `/settings` knob changed meanwhile, applied as the
   `/settings` page applies it. The permission mode does not carry: each
   conversation keeps its own.
4. It repaints with a **purge rebuild** at the terminal's size
   (`repaint_conversation`, AGENTS.md invariant 3), as `/resume` and the
   agent view do. Its stream renderer is reset there, so what it committed
   at the dropping viewport's width is never seen.

When the conversation left is working, a toast says so:
`"Fix the wrap bug" continues in the background`.

## Opening one

- **`n`** in the center starts a **new** conversation, the way a launch
  starts one but sharing the process's services: its own temp tree and
  scratchpad, its own `session start` checkpoint, `SessionStart` with
  source `clear`. It is shown at once, the banner on top.
- **A saved conversation** (the center's *Inactive* rows): its lock is
  taken and its file read first, as `/resume` does, so a failure leaves the
  screen as it was. Then it opens as its own session and is shown, with
  `SessionStart` source `resume`. **It never restores the code.** Switching
  is not rewinding, and the working tree may hold another conversation's
  work. A conversation another alter-zero holds is refused with the error
  toast a headless run prints for it, `This conversation is open in another
  app (session {id}). Close it there and try again.`, rather than shown
  read-only.
- **A live conversation** in the `/resume` picker is a switch to it, never
  a second open of the same file. Taking the lock again would make the
  process see its own conversation as held elsewhere.

## Running, idle, closed

A background conversation is **running** while it has work: a turn or a `!`
command in flight, a queued message, an agent at work, a background shell
running, a background summary being written, or a prompt waiting on you.
That is read at its loop bottom, after its turn end has dispatched whatever
comes next, so a chain of turns is never idle half-way. When its work ends
on its own, a toast says so — `"Port the theme picker" finished` — and its
row reads **Ready**: it stays live, as codex keeps a finished thread warm,
so showing it again is a switch, not a load.

Idle background conversations are kept up to `CONVERSATIONS_IDLE_KEPT`
(four). Past that, the one shown least recently **closes**: the way a quit
ends a session (`Session::close`, `SessionEnd` with reason `other`, its
lock released), except that the shared MCP servers keep running. Its row
becomes a *Saved* one. A conversation left before anything was said in it
closes at once, as there is nothing to come back to. A running
conversation never closes on its own.

## Needs you

A permission prompt or a question from a background conversation does
**not** open over the conversation on screen. It opens in its own
conversation, invisible, and waits there. Its row moves to the **Needs you**
tab, and a toast says `"Port the theme picker" needs you`. The `Notification`
hook fires when it opens, as for a prompt on screen, since that is the
moment a desktop notification is for. The ask modal's idle clock runs only
on screen (`docs/tools/ask.md`), so a background question waits rather
than timing out. Showing the conversation shows the prompt, which owns every
key as always.

A background turn that **fails** lists under Needs you too, and says
`"…" failed: {reason}` in an error toast. Once that conversation has been shown, the failure
has been seen and no longer holds it there.

This does not change how the conversation on screen behaves: its own
subagents' prompts still open at once, over any view.

## The command center's rows

The rows are still derived, never stored. The boundary injects a
`BackgroundConversation` per background session at every loop bottom, and
the saved list once a worker has read it. A `/resume` listing, newest
first, holds this directory's conversations minus the live ones, the newest
`CONVERSATIONS_SAVED_MAX` of them.

| row | tab | reads | Enter | x |
| --- | --- | --- | --- | --- |
| `main`, the conversation on screen | Working or Ready | `Working` / `Ready` | back to it from an agent's view | — |
| its agents, indented under it | Working, Ready, Inactive | as before | the agent's view | stop or clear |
| a background conversation | Working, Needs you or Ready | its word and its turn's runtime | show it | stop its turn |
| a saved conversation | Inactive | `Saved` and its age | open it | — |

A background conversation whose turn is done reads `Ready`, a shell of its
still running or not. The detail under the list names what it waits on —
the prompt's message, as herdr's report reads it — or how many agents and
shells it has running.

The page now always opens. Even with no agent and no other conversation,
`main` is a row and `n` starts one. So `/agents` raises no toast any more.

## `/resume`, `/worktree`, `/clear`, quitting

- **`/resume` while the conversation on screen is running** (in the sense
  above: a turn, a queued message, an agent, a shell) opens the pick
  beside it, and the running one goes to the background, where it is no
  longer refused mid-turn. While it is idle, `/resume` keeps its old
  behaviour: the conversation is replaced in place, and its code is
  restored to the pick's last checkpoint. It never restores while a
  background conversation is running, and its toast says when it skipped
  (`Code left as it is — another conversation is running`).
- **`/worktree`** moves the whole process into another directory, so it is
  refused while a background conversation is running
  (`/worktree is disabled while another conversation is running`, as it
  reads for a background shell). Its switch ends every idle background
  conversation first, as a quit would.
- **`/clear`, `/archive`, `/fork`** act on the conversation on screen, as
  before.
- **Quitting** while a background conversation is running asks first, on a
  confirmation page built from `/archive`'s: `Quit and stop 2 running
  conversations?`, with `Stay in Alter Zero` first and `Stop and quit`
  second, so an Enter straight away changes nothing. Idle ones don't
  count. A quit winds down every session: each turn stops, each
  conversation stays saved, and the exit hint names the one on screen.
  Stdin closing still quits at once.

## Known limits

- **One working tree.** Two conversations edit the same files. Each
  conversation's checkpoints snapshot the whole directory, the other's
  edits included, and a rewind or `/resume`'s restore rewrites files under
  a running conversation. That is why switching never restores, and
  `/resume` doesn't while another runs.
- **Shared MCP servers.** A stateful server — a browser, a database
  session — is shared by every conversation, as it is by a conversation's
  agents.
- **Rules saved in one conversation** reach the others when they next read
  the rules file, not at once.
- **Nothing outlives the process.** Quitting stops every conversation.
  Codex's daemon mode, which leaves threads running after the TUI exits,
  needs a server process this app does not have.

## Code

- `src/tui/conversations.rs`: the set of sessions, the loop that drives
  them, switching, opening, closing, the summaries and toasts.
- `src/tui/mod.rs`: `Screen`, the viewport a session paints into.
- `src/tui/bootstrap.rs`: `Session::bootstrap_sibling`, given a `Sibling`
  (the shown session's servers, secrets and start directory), builds a
  conversation beside the others; `Session::close` ends a background one.
- `src/app/agents_page.rs`, `src/ui/agents_view.rs`: the conversation rows,
  the Needs you tab, `n` and `x`.
- `src/app/quit.rs`, `src/ui/quit_view.rs`: the quit confirmation.
- `herdr::merge`: one pane's report over every conversation.

## Testing

- `src/app/tests/agents_page.rs` and `src/ui/tests/agents_view.rs`: the
  conversation rows, their tabs and words, the keys and their actions, and
  the hint per row.
- `src/app/tests/quit.rs` and `src/ui/tests/quit_view.rs`: the
  confirmation page.
- `scripts/smoke/phases/194-conversations.sh`: the real binary in tmux.
  It starts a turn, opens a new conversation with `n` mid-turn, waits for
  the first one's turn to finish in the background (the `finished` toast,
  its row `Ready`), and switches back to find its whole reply rebuilt.
