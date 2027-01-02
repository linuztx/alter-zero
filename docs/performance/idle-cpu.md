# Idle CPU — an app waiting on its user costs nothing

## What is held

The app idles in a terminal all day, so an idle app must cost nothing: while
nothing on screen moves, no frame is drawn and no thread wakes. A screen
that moves with the clock alone — a turn's status line, a blinking bullet, a
counter, a countdown — costs a frame for each change it shows, and no more.

It did not hold. Leaving the app at a permission prompt cost 7% of a core
for as long as the prompt stayed open, and every other state that could ever
animate — a question, finished agents on the roster, an agent's session view,
the ↓ shell manager — repainted an unchanged screen thirty to forty times a
second. The thread waiting on a permission or a question looked at its cancel
flag twenty times a second, a background shell's monitor looked at its child
fifty times a second, however long it sat silent, the lead's thread looked at
its agents thirty times a second while a subagent's prompt waited on the
user, and an open `/model` picker redrew every ten seconds for a note that
changes by the minute. And any frame that changed no cell was still written
to the terminal: agents streaming in the background wrote dozens of those a
second. This page is what was measured, what each cost, and what guards the
fix.

## How it is measured

On Linux, from `/proc`: each thread's on-CPU time
(`/proc/PID/task/TID/schedstat`, the first field, in nanoseconds) and its
voluntary context switches (`voluntary_ctxt_switches` in its `status` — every
time it blocked and was woken again: a wakeup), read at both ends of a window
in which nothing touches the app. And the bytes it wrote to its terminal over
the window, through `tmux pipe-pane`: a still screen writes none. `strace -tt
-p PID` shows what one wakeup is, which is how the timer-wheel steps below
were found.

**Phase 179** (`scripts/smoke/phases/179-idlecpu.sh`) is the gate: eleven
sessions left in the states below, one window over all of them. The window
opens once every still screen has gone a second without writing, so the last
frames a state's own arrival draws are waited out however long a loaded
machine takes, not guessed at; a screen that never goes quiet opens it at a
cap and fails in it. A still screen writes no bytes at all. A screen that
moves with the clock — a question's countdown, the ↓ details page, the agent
tree blinking over a subagent's prompt — draws a frame each time it changes,
counted as synchronized updates: too many is waste, and too few is a frame
the app never booked, which is also the meter's own control (a blind pipe
would pass every still screen). And, where there is a `/proc`, each state
has a wakeup budget, except the shell continuously writing a log. Its
reader and monitor must wake to process the output, but the terminal
must stay silent while the log is hidden. The bytes see only a frame that
changes something, since one that changes nothing is not written (*A frame
that changes nothing is not written*, below): a state that books frames for
nothing shows up in its wakeups, not its bytes.

## Idle CPU across configured coding harnesses

On 2026-12-21 we ran the four installed CLIs in this repository using
the probes from `8a4cb17c` on an Intel Core i5-13420H (Linux
7.3.6-17-omarchy x86_64, tmux 3.8). Each round shows CPU milliseconds
consumed while waiting for the first message. The last two columns show
the lowest and median 30-second averages as percentages of one logical CPU.

| Harness | Version | Round 1 (ms) | Round 2 (ms) | Round 3 (ms) | Lowest CPU | Median CPU |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Alter Zero | 0.24.0 | 0.000 | 0.000 | 0.000 | 0.000% | 0.000% |
| Claude Code | 2.1.345 | 273.134 | 269.363 | 241.848 | 0.806% | 0.898% |
| Codex CLI | 0.177.1 | 49.910 | 44.248 | 49.864 | 0.147% | 0.166% |
| OpenCode | 2.5.1 | 1142.563 | 1165.557 | 890.624 | 2.968% | 3.807% |

Alter Zero's [mascot animation](../screen/mascot-animation.md#turning-it-off)
is on by default. We disabled it for these runs so the banner scheduled
no frames while waiting for input. The CPU counter for Alter Zero and
its helpers stayed unchanged in all three windows, totaling 90.025 seconds.

Across all four agents, the windows lasted 30.005 to 30.011 seconds.
Each pane inherited `NO_COLOR=1` and used `TERM=tmux-256color` and
`COLORTERM=truecolor`.
These results describe the installed profiles on this machine. Settings,
extensions and background services can change the numbers.

Run the following in a trusted Linux checkout with the
[idle RAM prerequisites](memory.md#idle-ram-across-configured-coding-harnesses),
cgroup v2 and a running systemd user manager.

```bash
ALTER_ZERO_MASCOT_ANIMATION=0 python3 scripts/idle_mem.py --cpu
```

The probe launches the installed `az`, `claude`, `codex` and `opencode` with
your profiles. Startup may contact services and run configured hooks.
The probe sends no input.

Each of three rounds runs one CLI at a time in a fresh 120×36 tmux pane.
After the first prompt appears, allow eight seconds for startup to settle.
Measure 30 seconds of idle CPU, checking the prompt once a second and
taking the five RAM samples in the same window. A lost prompt invalidates
the run. For each agent, the README uses the lowest of its three CPU
percentages printed to stderr. The script's summary table reports the
median of those percentages and the median of the three launch medians
for each RAM metric.

The probe starts each CLI in a fresh `systemd-run --user --scope` unit and
checks the pane PID's membership in `/proc/<pid>/cgroup`. It reads
`usage_usec` from the scope's `cpu.stat` at both ends of the window. The
difference includes user and kernel time for all threads and helpers in
the scope, even helpers that exit between reads. The Python probe, tmux
and services already running elsewhere are outside the scope. The probe
stops the scope after closing the pane so helpers cannot carry over.

Divide CPU time by actual elapsed time on a monotonic clock and multiply
by 100. One fully occupied logical CPU is 100%. The script writes each
launch's CPU and elapsed times to stderr and the median table to stdout.
Startup and active turns are outside the measurement. Background work
and animations that continue at the prompt count toward the result.

## What it cost, and what it costs now

The release binary on Linux, the offline demo, a 10-second window — wakeups
summed over every thread, then their CPU:

| The app left… | Before | Now |
| --- | --- | --- |
| at the composer, after a turn | 0 · 0 ms | 0 · 0 ms |
| at a fresh start, the banner still | 0 · 0 ms | 0 · 0 ms |
| under Ctrl+O or Ctrl+D | 0 · 0 ms | 0 · 0 ms |
| at a permission prompt | 627 · 727 ms | 0 · 0 ms |
| at a subagent's permission prompt, its agent tree blinking | 1,327 · 140 ms | 43 · 8.6 ms |
| at a question, its countdown running | 647 · 124 ms | 22 · 4.7 ms |
| with finished agents lingering on the roster | 450 · 89 ms | 0 · 0 ms |
| in a finished agent's session view, for as long as it is open | 452 · 84 ms | 0 · 0 ms |
| in the `/model` picker | 3 · 0.6 ms | 0 · 0 ms |
| with a silent shell in the background, from a second after Ctrl+B | 497 · 33 ms | 20 · 1.7 ms |
| …once it has been quiet ten seconds | 497 · 37 ms | 10 · 0.7 ms |
| in the ↓ shell manager, over a silent shell | 947 · 153 ms | 18 · 1.4 ms |
| as a toast fades, its one frame | 3 · 0.3 ms | 3 · 0.5 ms |
| in the `/spinner` picker, which animates on purpose | 446 · 180 ms | the same |

In a separate ten-minute Linux release run, `tmux pipe-pane` recorded
the following writes on three still screens. Each background command
printed one line every 25 ms. Every frame in the before column only
hid, moved or showed the cursor.

| Screen | Frames before | Frames after |
| --- | ---: | ---: |
| `/spinner` with no matches | 14,572 | 0 |
| Composer above a hidden log | 17,611 | 0 |
| Shell list with that log running | 17,617 | 0 |

An idle composer after a turn, a permission prompt and a stationary
transcript wrote zero bytes throughout both runs. A matching spinner
preview and a visible details page continued to update.

### Frames are booked for the next change, not thirty times a second

The draw tick re-armed a 32 ms frame whenever anything on screen *could*
animate (`App::wants_animation_frames`): a turn, the ↓ band, the spinner
picker, any agent on the roster. Only the status line moves all the time — its
spinner, the verb's shimmer, its timer. Everything else moves rarely, and a
permission prompt or a finished agent's view not at all, yet each was redrawn
whole at the status line's rate; a permission prompt's context alone cost
70 ms of CPU a second to repaint unchanged.

`ui::animation_frame_in` answers the one question the tick needs answered:
how long until the live region next changes with the clock alone.

- **The status cadence**, `STATUS_FRAME_INTERVAL` (32 ms), while a turn's
  status line is on screen, and for the `/spinner` picker's preview of it.
  A search with no matching spinners has no preview to animate.
- **Otherwise the soonest change on screen**: a bullet's next blink edge
  (`tool_pulse_edge_in`, every half period), the next turn of a running
  command's `(Ns)`, of the one on a recap's row
  (`docs/slash-commands/recap.md`), of a running agent's roster counter or of
  a running shell's in the ↓ manager (`app::elapsed_change_in` — the next
  whole second, the next minute past an hour), the moment the Ctrl+B hint
  joins a running command or a slow `/cd` its row (`docs/sessions/cd.md`), the
  open group's `⎿` row stepping on through the calls it holds
  (`App::group_hint_step_in`), and the second an open `/model` picker's
  `updated 2h ago` reads older (`model_view::model_age_change_in`: the minute
  a list is old enough to date, then by the minute under an hour, by the
  hour under a day, by the day after; it kept a frame every ten seconds of
  its own, `docs/llm/model-cache.md`).
- **None for a still screen**: a permission prompt over still cells, a
  finished agent's view, a picker whose lists are not
  dated, nothing at all. The question modal books none either: its countdown
  books its own frame a second (`docs/tools/ask.md`).

The boundary adds what only it knows (`Session::schedule_roster_frames`): a
finished row's linger deadline, the soonest of them, and a 32 ms poll while a
Tab follow-up waits for its agent to become ready — a flag that flips with no
event to announce it. Under an alternate-screen overlay none of it is booked,
as before (`docs/architecture/overlay-repaint.md`). Leaving an agent's view
restarts its full linger as it always did, which once came free with a sweep
every frame: the first sweep after the view closes counts it as still open
(`Session::swept_agent_view`).

What makes the rule trustworthy is a property, not a list: for every state
`src/ui/tests/animation.rs` builds, the region painted a millisecond before
the booked frame is the region painted now, and the region painted at the
frame is not — the frame is never early, never late, never for nothing — and
a state that books none paints the same an hour later.

### The gates sleep until they are answered or cancelled

A tool thread waiting on the user — `PermissionGate::wait`, `AskGate::wait`
— slept on its gate's condvar in 50 ms slices, waking to look at its turn's
`CancelToken`, since nothing told it the token had tripped. Now something
does: `CancelToken::wake_on_cancel` arms a `Waker` on the token, and `cancel`
wakes every waker armed. A gate is its own `Wake` — the notice takes the
gate's lock before it notifies, so it cannot fall between a waiter's look at
the token and its sleep. The waker is armed for as long as the wait lasts and
no longer: `wake_on_cancel` hands back a guard (`wake::Armed`) that takes it
back when the wait ends, however it ends, so a turn that raises a hundred
prompts leaves nothing on its token. The wait has no timeout left: it ends
with the decision or the cancel, and Esc reaps the thread at once rather than
within 50 ms.

### The lead's waits on its agents sleep until something changes

The lead's tool thread waits on its agents in three places: a foreground
group of them (`run_agent_calls`, and the offline demo's copy of it), a
waiting `agentoutput`, and an `agentsend` to an agent still letting go of
its run. Each slept 30 to 50 ms between looks at the agent registry, the
turn's cancel and the Ctrl+B latch — and a subagent's permission prompt
holds its group for as long as nobody answers it, so the lead's thread woke
33 times a second for an unanswered prompt (66 in the offline demo, whose
copy slept its 30 ms in 20 ms slices).

Each wait now sleeps on a `wake::Bell` of its own: a wake flag that keeps a
ring that comes before the wait, so a change that lands between a look and
the sleep is never lost. It arms the bell's waker on the three things it
reads, each with a guard that takes it back when the wait ends: the
registry's `Wakes`, woken at every change a wait reads — a call, an update,
a message read or sent, a settle, a stop, a slot let go
(`AgentRegistry::on_change`) — the turn's cancel, and the latch
(`BackgroundRegistry::on_background_request`). `AgentRegistry::wait_for_group`
is the foreground wait, shared by the backend and the demo. A `Wakes` wakes
its wakers with its own list unlocked, so a waker that takes a lock of its
own — a gate's — can never deadlock with a waiter arming or disarming on the
same source. The cancel token is a `Wakes` too, woken once, when it trips.

The `sleep` of a turn in persistent mode (`docs/llm/persistent-mode.md`) is the
same wait with the clock for a deadline: up to twelve hours on one bell, armed
on the cancel, the latch, the steer queue (`SteerQueue::on_input`) and the
notice board (`BackgroundRegistry::on_notice`). The thread wakes when one of
them has something, or once, when the time is up. What such a turn does cost is
its status line, which moves for as long as any turn's does: 1.0% of one core
over 30 seconds asleep, and 2.9 kB a second to the terminal (a `release` build
on x86_64 Linux).

### A quiet background shell's monitor backs off

A background shell's monitor thread (`background::MonitorHandle::run`)
blocked on its output channel for 20 ms at a time, then polled what nothing
announces: the child's exit while a process it started still holds its
output, the terminal's line mode, the probe a waiting call needs, the notice
of a question nobody is waiting on. Fifty wakeups a second, for as long as
the shell ran.

`monitor_poll_interval` keeps the 20 ms poll while a call waits on the session
(`SessionIo::unwatched_quiet` is `None` then) and right after output or
input, and otherwise sleeps an eighth of the quiet so far, at most
`MONITOR_POLL_MAX` (one second). Whatever comes due at a quiet of T — a
question's notice at three seconds — is seen by 9T/8, and a server left
running all day costs a wakeup a second.

Output wakes the monitor as it always did: it blocks on the channel the
output arrives on. A call that begins to wait wakes it too
(`SessionIo::begin_wait` → `SessionIo::wake_monitor`), so a wait's probe and
line mode are as fresh as before however long the session sat quiet: a
terminal session's monitor is knocked through its own output channel, with
an empty chunk (`monitor_knock`). The knock goes through a `Weak` handle on
the reader's one sender, so the channel still closes when the reader lets go
— the monitor's sign that the output is over. A pipe task's monitor is not
knocked: nothing a call waits for on a pipe depends on the poll but an exit
behind a process holding the pipes. The reader knocks too, each time everyone
in the session has let go of the terminal (`forward_terminal`), which is how
an exit begins. A monitor that was woken counts the quiet from there
(`quiet_since_woken`), as it does from the close of an output that is over
while the command runs on, so an exit right behind either is seen within
20 ms.

### Hidden shell output

The loop applies every `BgEvent::Output` and `BgEvent::Screen` so the
details page and exit notice see current output. Only the visible details
page for that shell needs a frame: `App::bg_output_shown` says when that
is (the page open, no overlay or modal over it), and the page's runtime
follows the shell `App::watched_background_shell` names, so the
two cannot disagree. The manager's list shows no output, so none redraws it:
it books a frame for the first of its visible runtimes to turn, once a second
until every shell on it has run for an hour, then once a minute. A finished
shell's runtime is its last, so a page with no running shell on it books none.
A line arriving behind the composer used to send a cursor hide, move and show even though no cell changed.
Phase 179 measures the still composer over a running log, then opens the
details to check that the log arrived. Phase 42 checks it keeps advancing.

### A frame that changes nothing is not written

A frame is booked for a change of state, and not every change of state
reaches a cell: a background agent's token count that still rounds to the
same `4.4k`, a key that moves nothing, a footer fact that is what it was.
Each such frame rendered the region, found every cell as the last frame
left it, and still wrote a synchronized update, the cursor hidden, moved to
the seat it already had and shown again. The overlay had stopped doing this
long before (`docs/architecture/overlay-repaint.md`); the inline region had
not. Against a live provider, two agents left streaming in the background
after the lead's turn ended booked thirty-five to sixty frames a second, and
two fifths to three quarters of them changed nothing: 76 to 145 empty
frames in every five-second window, over two runs.

`InlineViewport::draw` now renders a frame with no line to commit before it
writes a byte, and writes nothing at all when the screen already shows it:
the region neither scrolls nor leaves a row to blank, every cell is the
last frame's, the banner has no pose due, and the cursor sits, shown or
hidden, on the seat the frame would give it (the viewport records the seat
each frame leaves). Run again on the same prompt, the agents wrote only
frames that changed something, and not one empty frame in any window. A
frame with a line to commit is drawn as before, since the commit moves the
region it renders, and so is the first inline frame after an overlay, whose
screen switch rides in it (`docs/architecture/flicker.md`).

## When the terminal goes away

A process can have a terminal on stdin without owning it as its controlling
terminal. Closing the other end then leaves the process alive. On Linux the
release binary consumed 4.89 CPU seconds in five seconds after that close,
all on the input thread. The reader retried a zero-byte read indefinitely.

The Unix event source remembers the hangup so both the blocking worker
and the event loop's immediate poll can see it. The worker wakes the loop
and the stream ends. A pending write to the lost terminal can fail
before the reader reports EOF. The loop runs the same session cleanup
in both cases, including the bounded wait for a foreground shell to stop,
then propagates any I/O error.

Phase 197 gives the binary a pseudo-terminal in a separate session and
closes its master after a turn. The process must exit without a panic.
It repeats the close during a large Ctrl+O paint with a command still
running and checks that the command also exits (`vendor/README.md`).

## What is left, and why

- **A turn's status line**, and the `/spinner` picker's preview of it: 32 ms
  frames, because they move continuously. The mascot's animation, when it is
  on, books its own (`docs/screen/mascot-animation.md`).
- **A question's countdown**: a frame a second, which costs two wakeups —
  tokio's timer wheel files a deadline a second away in a 64 ms slot of its
  second level and wakes at the slot's start to move it down a level, then at
  the deadline. Every deadline past 64 ms takes those two steps, which is
  why a toast's one frame costs three wakeups.
- **The wait for a recap**: with a conversation worth one and a terminal
  that lost the focus, or never says, a single deadline minutes away
  (`docs/slash-commands/recap.md`). It draws nothing and polls nothing. The
  timer wheel moves it down a level at a time, as it does a countdown's, so
  the whole wait costs a handful of wakeups, and phase 179 sees none of
  them in its window.
- **The end of a pause in fast mode**: one deadline as well, a minute away as
  a rule, for the footer to stop saying `fast paused`
  (`docs/llm/fast-mode.md` *When a fast request is refused*).
- **The pages that keep a clock of their own**, each only while it is open:
  the `/login` device page's frame a second for its `mm:ss` countdown
  (`docs/providers/copilot.md`), the `/plugins` page's second-by-second
  count while a job runs (`docs/extensions/plugins.md`), and the `/usage`
  page's frame every five seconds, which also starts the minute re-read
  that page does over the network by design (`docs/slash-commands/usage.md`).
- **A background shell**: a look a second once it has been quiet eight
  seconds — the price of noticing an exit that nothing announces, and a
  terminal mode switched without a word, within a second. One look in ten
  also asks the kernel what the shell's processes are blocked in, once it has
  been quiet for eighty seconds — a few reads of `/proc` for each of their
  threads — which is what notices a command that asks for input without
  printing a thing (`SessionIo::probe_interval`). It stops once the model has
  been told.
- **A subagent's permission prompt**: the lead's live agent tree stays on
  screen above it, and its bullet blinks — a frame at each turn of the
  blink, two a second. Its counters move only when the agent does, and the
  threads under it sleep.
- **A frame booked for a change no cell shows**: it still renders the
  region and compares it with the last frame, which is how it learns there
  is nothing to write. Its wakeup budget, not its bytes, is what catches a
  state that books them.
- **Each wakeup of the loop** also pays crossterm's `EventStream` a burst of
  `sched_yield`s: polled for input, it tries its global reader lock, which
  its own helper thread holds while it blocks on stdin, and spins on it
  before reporting nothing ready. That is per wakeup, not per idle second,
  and it sits on the one stdin reader (`AGENTS.md` invariant 1); left as it
  is.

## Considered and refused

- **A slower cadence for everything** (100 ms, 250 ms): still wakes a still
  screen, and makes the status line stutter. Booking the next change needs
  no cadence at all.
- **A longer gate poll**: trades Esc's latency for wakeups, and still wakes a
  prompt left open overnight. The token's waker costs neither.
- **The thread's own park token** (`thread::park`) in place of a bell: it
  keeps an early unpark the way a bell keeps an early ring, but anything
  else the thread runs may take it. A bell belongs to its one wait.
- **A wake channel of its own for the monitor**: `std::sync::mpsc` cannot
  wait on two receivers, and a second sender on the output channel held
  anywhere but the reader would keep it from ever closing — which is how the
  monitor learns the output is over. The weak handle keeps both.
- **Exit notification instead of a poll** (`pidfd`, `SIGCHLD`): no poll at
  all for an exit, but a platform-specific path for the one case the poll
  still covers, an exit behind a process holding the output; a second's
  delay there is the cheaper price.
