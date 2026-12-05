# Idle — a session that waits costs what it shows

## What is held

A session left alone spends nothing on what does not change. That covers the
empty composer, a permission prompt or a question waiting on the user, a
finished agent's row lingering on the roster, the ↓ band left open, and a
background shell with nothing to say:

- a screen where nothing moves writes nothing, and wakes nothing;
- a screen with a clock or a blink draws one frame when its reading changes
  (a countdown once a second, a blink twice) and no more;
- a thread that waits for something sleeps until it happens. It never polls.

The empty composer already held to this: no frames, no wakeups, no CPU. The
screens that wait on the user did not. A permission prompt nobody had
answered yet re-rendered itself about thirty times a second and spent 5.6%
of a core doing it. Under it, the tool thread woke twenty times a second to
check whether the turn had been cancelled. Every background shell's monitor
woke fifty. On a laptop, a prompt left up over lunch was battery spent on
the same frame, again and again.

## How it is measured

[Phase 179](../../scripts/smoke/phases/179-idle.sh) is the gate. The table
below comes from a longer version of the same method: the release binary on
Linux, in a 100×30 tmux pane, 10 seconds per screen, with the offline demo
driving each one.

- **Frames and bytes.** `tmux pipe-pane` captures every byte the app writes.
  A frame is one synchronized update, `ESC[?2026h` … `ESC[?2026l`.
- **Wakeups.** A thread that wakes is switched in, so the sum of
  `voluntary_ctxt_switches` and `nonvoluntary_ctxt_switches` over
  `/proc/PID/task/*/status`, read before and after the window, counts every
  wakeup of every thread.
- **CPU.** The first field of `/proc/PID/task/TID/schedstat` is the
  nanoseconds that thread ran.

The wakeup count is the sensitive measure. A thread that polls every 20 ms
spends a few microseconds each time, which barely shows as a percentage, but
it is fifty wakeups a second that keep the core out of its deep idle states.

## What it found

Over 10 seconds, frames, wakeups a second and the share of one core:

| Waiting on the user | Before | After |
| --- | --- | --- |
| The empty composer, after a turn | 0 · 0/s · 0% | 0 · 0/s · 0% |
| A permission prompt (the main turn's call) | 286 · 63.4/s · 5.58% | 0 · 0/s · 0% |
| A subagent's permission prompt | 301 · 131.1/s · 1.07% | 20 · 4.7/s · 0.079% |
| A question | 301 · 64.7/s · 0.84% | 10 · 3.1/s · 0.040% |
| A finished agent's row, lingering | 302 · 45.0/s · 0.59% | 0 · 0/s · 0% |
| A background shell with no output (`sleep 1000`) | 0 · 49.6/s · 0.19% | 0 · 1.0/s · 0.008% |
| The ↓ band's details page over it | 300 · 94.6/s · 1.18% | 10 · 3.2/s · 0.065% |

What is left is what each screen shows: the subagent's prompt draws its live
agent tree's blink, the question its countdown, the details page its
Runtime field. The shell's one wakeup a second is its monitor checking
whether the child has exited.

## What each screen was doing

### The animation chain ran under a modal

The 32 ms chain (`STATUS_FRAME_INTERVAL`) re-arms while
`App::wants_animation_frames` says something on screen moves that fast. It
said so for the whole of an active turn, and a turn waiting on a permission
prompt or a question is still active. An inline modal replaces the whole
live region, though, so the status line it was animating was not even on
screen: each frame rebuilt the prompt (its diff, its highlighted file, about
2 ms) to paint the same cells as the frame before. The chain now stops while
a modal is open (`App::modal_open`). What still moves under one books its
own frame for the moment it changes:

- the question's countdown reads in whole seconds, so `tick_ask_clock` books
  a frame a second (`docs/tools/ask.md`);
- a prompt over a subagent's call shows the lead's live agent tree, whose
  bullet blinks on `TOOL_PULSE_PERIOD`. `App::prompt_blinks` says when it is
  on screen, and `ui::tool_pulse_turns_in` books the frame for the instant
  the blink turns, twice a second (`docs/rendering/tool-pulse.md`).

### A finished agent kept the chain

The chain also ran while any agent was on the roster, including finished
ones, for the whole 30 s they linger (`AGENT_LINGER`). A finished row does
not move (its runtime is frozen), so only running agents keep the chain now.
The sweep that removes the row used to run on one of those frames;
`tui::agent::tick_agent_roster` now books the one frame that removes it,
for the soonest deadline still counting (`docs/agents/agent-tool.md`).

### The ↓ band's details page

The details page kept the chain for its Runtime field, which reads in whole
seconds, or whole minutes past an hour (`format_elapsed`).
`App::background_tick_in` books the frame for when that reading next
changes (`format_elapsed_changes_in`), and nothing under an overlay or a
modal (`docs/tools/background.md`).

### The gates polled their cancel

A permission prompt or a question parks the tool thread on its gate
(`PermissionGate::wait`, `AskGate::wait`) until the user answers. The wait
used to time out every 50 ms to check the turn's `CancelToken`: twenty
wakeups a second for as long as the prompt was up, an hour away from the
keyboard being 72,000 of them. Now it has no timeout. It arms a wake on the
token (`CancelToken::on_cancel`) that notifies the gate's condvar under the
board's lock, so an Esc or a quit wakes it at once and nothing else does
(`docs/tools/permissions.md`, `docs/tools/ask.md`).

### The lead polled its agents

The lead's wait on a foreground group of agents (`run_agent_calls`) slept
30 ms between looks at the registry, its cancel and the Ctrl+B latch, and
the offline demo's copy napped in 20 ms slices. A waiting `agentoutput`
slept 50 ms between looks. While a subagent's prompt waits on the user, that
was the lead's thread waking 33 to 66 times a second. These waits now sleep
on a `wake::Bell`, their own wake flag, which three sources ring:

- the agent registry, at every change the waits read: a call, an update or
  a message recorded, a settle, a stop, a slot let go
  (`AgentRegistry::on_change`);
- the cancel (`CancelToken::on_cancel`, through `Bell::ringer`);
- the Ctrl+B latch (`BackgroundRegistry::on_background_request`).

`AgentRegistry::wait_for_group` is the foreground wait, shared by the real
backend and the demo. `agentoutput` sleeps until its deadline at most, and
`agentsend`'s wait for an agent the lead just stopped sleeps the same way
(`docs/agents/agent-tool.md`, `docs/agents/agent-tools.md`).

### Every background shell polled fifty times a second

A background shell's monitor thread folds its output, watches for the kill
and collects the exit. Output arrives on a channel and wakes it at once, but
it polled every 20 ms (`MONITOR_POLL_INTERVAL`) to call `try_wait` on the
child. That pace is right while output flows or someone watches: a
`bashwait` on the session, a screen due for the agent, the input probe. A
shell that has said nothing for 5 s (`MONITOR_BUSY_QUIET`) and that nobody
watches is now polled once a second (`MONITOR_IDLE_POLL_INTERVAL`). An exit
still shows at once: a child's exit closes its pipes, the closed channel
wakes the monitor, and the quick poll then runs until the exit is collected.
Only a child that exits while something it started still holds its pipes
waits for the slower poll, a second at most (`docs/tools/background.md`).

## The rules

- **Book a frame for when the screen changes.** The 32 ms chain is for what
  moves that fast: an active turn's status line (never under a modal), a
  running agent's row, the `/spinner` page. Anything slower calls
  `schedule_frame_in` with the time to its next change, worked out from what
  it shows (`ui::tool_pulse_turns_in`, `format_elapsed_changes_in`).
- **A waiting thread sleeps until what it waits for happens**: a condvar, a
  channel, a `wake::Bell`. Whatever can end the wait rings it: the cancel
  (`on_cancel`), the agent registry (`on_change`), the Ctrl+B latch
  (`on_background_request`). A timeout is a deadline the wait was given,
  never a polling interval.
- **A poll that cannot be avoided backs off when nothing happens** and
  nobody is watching, as the monitor's does.
- Phase 179 holds the screens above to their numbers; Phase 53 sees a
  finished agent's row leave when its linger ends.

## What still moves, by design

- **The banner's mascot**, while the conversation is still empty: one frame
  per pose change, three to five wakeups a second on a fresh launch and
  fewer once it naps, drawn on the banner's account alone
  (`docs/screen/mascot-animation.md`). *Animate mascot* in `/settings`, or
  `ALTER_ZERO_MASCOT_ANIMATION=0`, turns it off.
- **`/spinner`** animates at the chain's pace: the page is a preview of the
  animation.
- **`/usage`** draws a frame every 5 s (its countdowns run in minutes),
  **`/model`** every 10 s (what it says about its lists' age), and the
  **`/login` device page** once a second (its countdown).
- **A question's countdown**, **a subagent prompt's blink**, **the details
  page's Runtime**, and **a quiet shell's monitor**, as above.

## Tried and refused

- **A longer poll.** Waking every 250 ms or every second instead of every
  20–50 ms would still wake for nothing for as long as a prompt waits, and
  an Esc or a Ctrl+B would wait out the interval. The waits are woken by
  the sources they wait on instead.
- **`std::thread::park` as the bell.** The park token belongs to the thread,
  and anything else that thread runs may park and take a wake meant for the
  wait (std's own locks do on some platforms). A `Bell` is a flag of the
  wait's own.
- **An event for the child's exit.** `pidfd` on Linux and `kqueue` on macOS
  could wake the monitor when a child exits, but they are a different
  mechanism on each platform. The pipes closing already wake it at once for
  almost every exit, and a quiet shell's poll costs 0.008% of a core.

## Where the code lives

| What | Where |
| --- | --- |
| `App::wants_animation_frames`, `App::modal_open` | `src/app/views.rs` |
| `App::prompt_blinks` | `src/app/permission.rs` |
| `ui::tool_pulse_turns_in` | `src/ui/tool.rs` |
| `App::background_tick_in`, `format_elapsed_changes_in` | `src/app/background.rs`, `src/app/turn.rs` |
| The frames booked after each draw | `src/tui/view.rs` (`on_draw_tick`), `src/tui/agent.rs` (`tick_agent_roster`), `src/tui/ask.rs` (`tick_ask_clock`) |
| `CancelToken::on_cancel` | `src/stream/cancel.rs` |
| The gates' waits | `src/permission.rs`, `src/ask.rs` |
| `Bell`, `Wakes` | `src/wake.rs` |
| `AgentRegistry::on_change`, `wait_for_group` | `src/agents.rs` |
| The companions' waits | `src/llm/agent_tools.rs` |
| `BackgroundRegistry::on_background_request`, the monitor's pace (`monitor_wait`) | `src/background.rs` |
| `SessionIo::quiet_for`, `SessionIo::waited_on` | `src/pty/session.rs` |
| The gate | `scripts/smoke/phases/179-idle.sh` |
