# Live sessions — `← for agents`

Several top-level conversations can run side by side in one terminal. Each
one is a whole session of its own — its history, its model, its permission
gate, its background shells and subagents, its rollout file — and keeps
working while another is on screen. On an empty composer the footer offers
`← for agents`; ← opens the **Agents** page, which lists every live session
and switches between them, starts a new one, or closes one.

These are not subagents. A subagent is a helper a turn launches and the lead
reads back (`docs/agents/agent-tool.md`, the ↓ roster); a live session is a
conversation the *user* started, which nothing else reads. The page calls them
agents because that is what each one is to the user: an agent working on a
task.

## What the user sees

- **The hint.** `← for agents` sits in the footer's right zone, just left of
  the permission mode, whenever the composer is empty and plain: no palette,
  picker, search, `!` shell mode, primed backtrack, roster selection or
  subagent view. It is the first thing the footer drops when the row is too
  narrow: it shows only when the model, cwd, gauge and shells chain fits
  whole beside it, so it never truncates anything that was there before.
- **← on an empty composer** opens the page. With text in the composer, ←
  moves the cursor as it always did.
- **The page** replaces the composer, like every picker (`/export`, `/model`):

  ```text
  ──────────────────────────────────────────────────────────────
   Agents

   Each one is a session of its own, and keeps working while
   you are in another.

   ❯ 1. ● fix the flaky login test                  working 42s
     2. ◯ write the migration                   waiting for you
     3. ◯ New session                                      idle

   ↑↓ navigate  enter switch  n new  x close  esc back
  ──────────────────────────────────────────────────────────────
  ```

  - `●` marks the session on screen and `◯` the others (the ↓ roster's
    marks); `❯` is the highlight.
  - The title is the conversation's first message, on one line, or `New
    session` before it has one.
  - The state is `working {elapsed}` while a turn runs, `waiting for you`
    while a permission prompt or a question waits on it, `finished` when a
    turn ended while the user was elsewhere (until they look), else `idle`.
- **Keys on the page.** ↑/↓ move (wrapping) and Home/End jump; 1–9 jump to a
  row and switch; Enter switches to the highlighted session (Enter on the one
  on screen just closes the page); `n` starts a new session and switches to
  it; `x` closes the highlighted session — never the one on screen, which
  says `Switch to another agent before closing this one`; Esc, ← or Ctrl+C
  go back.
- **Not over a prompt.** A permission prompt or a question owns the keys of
  the session it is open in, ← included: answer it (or Esc it) first. A
  prompt raised by a session *off* screen waits there instead (below).
- **A switch** repaints the terminal from the destination's history, the way
  `/resume` and a resize do (invariant 3's purge rebuild): its transcript, its
  live strip mid-turn, its open prompt, its own composer draft.
- **News from the background.** When a session that is not on screen finishes
  a turn or starts waiting for an answer, a toast says so:
  `Agent 2 finished · ← to switch`, `Agent 3 is waiting for you · ← to
  switch` (`app::live_session_news`). Nothing else a session off screen does
  reaches the screen: its own toasts are dropped, and every row it streams
  waits in its history for the switch.
- **Prompts wait where they were raised.** A tool call in a session off
  screen that needs permission, or a question it asks, waits for the user like
  any other; it is answered after switching to it. The prompt's
  `Notification` hook fires when it comes on screen, and a question's idle
  clock (`docs/tools/ask.md`) starts then too, so a question nobody has seen
  never times out.
- **At most nine** live sessions at once (`n` beyond that is refused with a
  toast): one digit each.
- **Closing** a session stops its turn, its background shells and its
  subagents, and ends its conversation (`SessionEnd`, reason `other`). Its
  rollout stays on disk, so `/resume` can bring it back.
- **Quitting** ends every live session. The exit hint names each one that
  recorded a conversation, the one on screen first (`cli::resume_hints`):

  ```text
  Resume these sessions with:
  alter-zero --resume 18ee76c14687a614-72bb
  alter-zero --resume 18ee76c15b19501d-72bb
  ```

## What Codex does

Codex's TUI (`codex-rs/tui`) is a client of its app-server, where every thread
runs on its own task. The TUI keeps exactly **one** `ChatWidget`. A thread that
is not displayed has a bounded replay buffer (`ThreadEventStore`, 32,768
events, deltas merged and capped); a switch drains the old receiver, saves the
draft and queue, builds a fresh widget, clears the terminal and its scrollback
(`\x1b[2J\x1b[3J`) and replays the server's history plus the buffer into it.
`← for agents` opens its Command Center (`agents_overview.rs`) on an empty
composer; approvals from a hidden thread are pushed into the visible one with
a thread label. Evicted events are survived by keeping the active turn's start
and the latest turn id outside the buffer.

## Approaches considered

1. **Swap-in lanes (chosen).** Every live session other than the one on screen
   is a **lane**: the per-conversation half of `Session` — the `App`, the
   backend, the renderers, the reply / background / subagent / compaction
   channels, the registries, the permission and ask gates, the recorder and
   the checkpoint store, the in-flight turn — parked in a struct. The loop
   polls every lane's channels beside its own. An event for a parked lane is
   handled by swapping that lane into `Session`, running the **ordinary
   handler** with the session marked off screen, and swapping it back. A
   switch is the same swap, kept, followed by the purge rebuild. Every handler
   already records into `App` and commits only when allowed (invariant 4), so
   off screen is one more reason not to commit.
2. **Split `Session` in two** — a shell (terminal, workers, frame) holding a
   `Vec<Conversation>` — and rewrite every handler to take the conversation
   it acts on. Cleaner types, but it touches every `impl Session` block in
   `src/tui/` (20k lines) and every handler's borrow of `self.term`.
3. **Codex's event buffers.** Keep one conversation live and buffer the hidden
   ones' events, replaying them on a switch. alter-zero's turns run *in this
   process* and act on its loop: a hidden session would not record its rollout,
   settle its shells, drain its queue or start its next turn until it was
   looked at, and the buffers would grow without bound. Codex can buffer only
   because its server keeps running the thread.

Lanes reuse every handler unchanged, keep every session's state exact while it
is hidden, and need no replay: a switch rebuilds from `App::history`, which is
what `/resume`, `/clear` and a resize already do mid-stream.

## The mechanism (`src/tui/lanes.rs`)

### What a lane holds, and what stays

A `Lane` holds exactly the `Session` fields that belong to one conversation:
`app`, `models`, `render`, `agent_render`, the turn's clocks (`turn_start`,
`thinking_start`, `command_start`), the ask timer, the shells' and subagents'
clocks and expiries, `tx`/`reply_rx`, `paste_dir`, `bg_rx`, `agent_rx`, the
background and subagent registries, the steer queue, the compaction slot with
its channel, worker, hooks and epoch, the permission store, the ask gate, the
task registry, the recorder, the checkpoint store and `inflight` — plus
`unseen`, the page's `finished`.

Everything else is the terminal's or the process's and stays on `Session`:
the viewport, the frame scheduler, the key reader (invariant 1), the toast's
deadline, the workers' channels (`@` search, clipboard, `/model` lists,
`/usage`, `/plugins`, `/login`, the transcript renderer), the MCP manager, the
skill and agent-type registries, the secrets, the trust state, telemetry, the
update check, herdr, the input-history store and the caches of the screen.

`App` is moved whole, but a few of its fields describe the user, not the
conversation, and follow the focus instead: the input history (↑ recall and
the unpersisted drain), the `/settings` knobs, the theme, spinner and mascot
choices, the tip walk, the secrets' metadata and redactor, the toast, the
usage-since-launch ledger and the live sessions' report itself.
`App::exchange_shared` swaps exactly those between two `App`s;
`Session::exchange_lane` swaps every lane field and then calls it, so the
user's state stays in front. Both are self-inverse: swapping a lane in and
back out leaves everything where it was.

### Handling a parked lane's event

`Session::on_lane_wake(index, wake)` takes lane `index` out of its slot and
runs, through `Session::run_offscreen`:

1. swap the lane in (`exchange_lane`), swap the frame requester for one whose
   receiver is gone (`offscreen_frame`), and set `offscreen`;
2. run the handler — `on_reply_event`, `on_bg_event`, `on_agent_message` or
   `on_compaction_done`, the same methods the session on screen uses — and
   then the per-conversation half of the loop bottom
   (`after_lane_iteration`: the tool set and gauge, background compaction's
   tick, abandoned prompts released, the rollout synced);
3. clear `offscreen`, put the frame requester back and swap the lane out.

While `offscreen` is set:

- `commits_allowed()` is false, so every commit site records into `App` and
  writes nothing — exactly the subagent session view's posture — and since
  every `set_view_height` sits behind that gate, the viewport never moves;
- `draw_conversation`, `repaint_conversation` and `repaint_agent_view` return
  at once, so no handler can paint the screen with the wrong conversation;
- every `schedule_frame` goes nowhere: a session streaming off screen costs
  the one on screen no redraw;
- `Session::toast` drops its toast, and `herdr_turn_failed` does nothing —
  the pane is the screen's;
- the permission store does not mark a prompt shown, so its `Notification`
  hook fires when the user switches to it and actually sees it.

Back out, the lane's row is read again. A turn that ended marks it `unseen`
(the page's `finished`); a change of state is news (`live_session_news`, a
toast on the screen's own frame requester) and a frame, so the page and the
hint stay current. Every other event costs no frame at all.

A turn that ends off screen runs `dispatch_after_turn` there, so the lane's
queue drains and its background follow-ups start exactly as they would on
screen.

### The loop

`Lanes::poll_wake` polls every parked lane's reply, background, subagent and
compaction receivers in turn, starting one channel past whichever answered
last, so a session streaming a long reply cannot starve another's news.
`next_lane_wake` wraps it in a `poll_fn`, and it is one more fair source of
the loop's `next_wake`; its answer, `Wake::Lane(index, LaneWake)`, carries the
event already received, and `on_wake` hands it to `on_lane_wake`. Each lane
holds a sender of each of its own channels, so none closes while it is
parked.

The loop bottom is split: `after_lane_iteration` is the per-conversation
half and runs for the session on screen (from `after_iteration`) and for each
parked lane its event touched; the rest — the update notice, built-in offers,
herdr, the input history, the tip walk, the `/context` page, the transcript
warm-up, the parked lanes' configuration (below) and the reaping sweep — runs
once, for the screen.

### Switching

`Session::switch_lane(index)`:

1. takes lane `index` and `exchange_lane`s with it: the destination becomes
   `Session`'s own state, the outgoing session the parked lane, marked seen;
2. lets the destination take on the configuration the outgoing one carries
   (`ModelSession::adopt_config`, below);
3. `came_on_screen`: drops the screen's caches keyed on a history generation —
   `TranscriptCache::invalidate` (its next warm-up starts a new epoch, so a
   render still in flight for the other conversation is refused), a fresh
   `ContextCache`, and the herdr pane's failed-turn hold
   (`Tracker::session_switched`) — because every lane counts its own
   generations; then makes
   the boundary's injections again for the `App` now on screen: the
   checkpoint row, the MCP tool set, setting availability, the footer's
   backend info, the skills and agent-type listings, the project's
   instructions, the permission mode and the page's rows;
4. repaints: `repaint_conversation`, the purge rebuild, which also drops the
   banner's mascot anchor and recomputes the view flow.

The page closed itself before the answer reached the boundary, so the rebuild
seats whatever the destination has open: its composer and draft, its strip
mid-turn, or the prompt that was waiting for the user.

### Opening one

`Session::open_lane` (`n`) builds a lane (`new_lane`) off the session on
screen, parks the one on screen in its place, and shows the new one: a fresh
banner whose mascot greets it (the `/clear` rule) and `SessionStart` with
`startup` fired in the background, as at launch. The new conversation is
fresh in every way a conversation can be:

- its own session id, and with it its own temp tree under the system temp
  directory (`config::session_tmp_root`), scratchpad and tasks directory, so
  two sessions' shell logs, subagent transcripts and scratch files never mix;
- its own channels, background and subagent registries (with the detach
  helper, the secrets and the subagents, as bootstrap builds them), ask gate,
  task list, steer queue and compaction slot;
- its own permission store, opened over this project's saved rules in the
  mode the session on screen is in — a seed, never saved;
- a `ModelSession::fork`: the same model selection, thinking mode and speed,
  a backend built over the new handles, a system prompt rebuilt around the new
  scratchpad, its hooks with handles of their own, and image generation
  writing under the new id;
- a recorder under the new id, and a checkpoint store over the same
  directory's store with its own `session start` snapshot, so a backtrack to
  its first message restores the tree it started from;
- an `App` seeded as bootstrap seeds the first: the clock and offset, the path
  display with its scratchpad, the permission mode, the status verb's opening
  word (`ALTER_ZERO_FIRST_VERB` included) and the mascot's motion.

### Closing one

`Session::close_lane` (`x`) removes the lane — the numbers after it move up —
and stops it the way quitting stops the session on screen
(`stop_conversation`): the rollout synced, the turn cancelled and detached (a
`!` command's child gets the quit's bounded window to be reaped), background
compaction let go, its shells killed, its subagents cancelled, its waiting
prompts and questions released, and `SessionEnd` with `other`. Its rollout
stays on disk for `/resume`. Quitting runs the same stop for every parked
lane (`stop_parked_lanes`) after the session on screen's own, before the MCP
connections their turns call through are torn down.

### Configuration

`/settings` knobs live on `App` and follow the focus, so every session reads
the same values. What each backend was *built* around is per session: the
provider table and key store, the temperature, the tools switch, the retry
and tool-call limits, the skills and image-generation rows, and the hooks file
with its switch. `ModelSession::config_revision` takes a fresh value from a
process-wide counter on every such change (each knob's setter, a provider
reload, a saved key), and `ModelSession::adopt_config` copies all of it from
another session and rebuilds the next turn's backend — a no-op when the
revisions already agree. `Session::keep_lanes_current` runs it for every
parked lane at each loop bottom, beside the **Checkpoints** row, so a change
made in one session reaches the others at once; a switch runs it the other
way too.

The MCP manager is the process's: when its connections move, every parked
session re-checks its tool set (`refresh_parked_mcp`). A command, PowerShell
or MCP rule the user saves in one session ("don't ask again in this project")
reaches every other session's gate (`share_rule`), and approves whatever it
now covers there.

### `/resume`

The picker lists every rollout but the ones live sessions are writing
(`live_rollouts`): a conversation open on the page is switched to from there,
never loaded twice.

## The invariants

1. **One stdin reader.** Lanes add no reader; keys always go to the session
   on screen.
2. **Prefix-stable wrap.** A lane commits nothing while parked; its stream
   renderer starts over from history when it is shown.
3. **Content-anchored viewport.** A switch is a purge rebuild, like `/resume`.
   A parked lane never reseats the viewport: every `set_view_height` sits
   behind a commit gate.
4. **Flush before you interleave; overlays queue.** Unchanged. Being off
   screen is one more reason `commits_allowed()` gives for holding commits,
   and the rebuild regenerates them.

## Limits

- **One working directory.** Every session runs in the app's working
  directory and shares its checkpoint store: a rewind in one session restores
  files another may be editing. Only their temp trees are their own.
- **Prompts wait where they were raised.** A permission prompt or a question
  from a session off screen is answered after switching to it; the row and the
  toast say it is waiting. Codex pushes the approval into the visible thread
  instead.
- **One terminal.** The pages' workers (`/model` lists, `/usage`, `/plugins`,
  `/login`) answer the session on screen, the only one a page can be open in.
  The startup capability probe answers every session still waiting on it,
  so one opened in the first moments after launch learns its model's facts
  too.
- **herdr** reports the session on screen; a session off screen failing does
  not hold the pane blocked, a failure's hold ends when another session comes
  on screen, and a cold restart of herdr brings back only the session that
  was on screen (`docs/cli/herdr.md`).
- **Headless runs** (`-p`) have one session: no hint and no page, and ←
  stays the cursor's.

## Testing

- `app::tests::live_sessions`: the hint's gate, ← opening the page, every key
  on it, the row a session derives (`App::live_session_row`), the news a
  change of state makes (`live_session_news`), and `App::exchange_shared`'s
  self-inverse swap.
- `ui::tests::sessions_view`: the page's lines, rows and states, its height
  and cursor seat, and the footer hint's placement and dropping.
- `ui::tests::transcript`: `TranscriptCache::invalidate` starts a new epoch.
- `cli::tests`: the exit hint for one session and for several
  (`cli::resume_hints`).
- `tui::resume::tests`: the `/resume` picker leaves out every live session's
  rollout.
- `herdr::tests`: a failed turn's hold ends when another session comes on
  screen (`Tracker::session_switched`).
- Smoke phase `179-livesessions`: the slow markdown tour starts, ← → `n`
  opens a second session whose own turn runs while the tour streams on off
  screen and never reaches it, ← → `1` switches back mid-stream and the tour
  finishes on screen with every block exactly once; a second session's turn
  that ends off screen is news and reads `finished`; `x` refuses the session
  on screen and closes a parked one; the quit names both sessions, each with
  its own rollout file.
