# Live-streaming `bash` output — the running tail + collapsed peek

Claude-Code renders a running shell command as a **live tail**: the coloured
`● Bash(cmd)` header, the most-recent output lines under the `⎿` gutter, and a
`+N lines (Ns)` footer that ticks as more arrives — and, when the command
finishes, collapses to the first few lines plus `… +N lines (ctrl+o to expand)`.
Before this change the backend `bash` tool only showed `⎿ Running…` while it ran
and a **single** peek line once done. This document covers making it stream.

```
Running (live, in the strip above the box):        Finished (committed to scrollback):

● Bash(ping -c 10 google.com)                       ● Bash(ping -c 10 google.com)
  ⎿  64 bytes from … icmp_seq=6 … time=68.3 ms         ⎿  PING google.com (142.250.205.238) …
     64 bytes from … icmp_seq=7 … time=247 ms             64 bytes from … icmp_seq=1 … time=32.1 ms
     64 bytes from … icmp_seq=8 … time=332 ms             64 bytes from … icmp_seq=2 … time=71.1 ms
     64 bytes from … icmp_seq=9 … time=144 ms             … +11 lines (ctrl+o to expand)
     +5 lines (9s · wait 2m) (ctrl+b to run in background)

● Bash(ping -c 10 facebook.com)                     (a parallel batch's not-yet-run
  ⎿  Waiting…                                        siblings stay `⎿ Waiting…` until
                                                      each one's turn — docs/tools/parallel-tools.md)
```

The footer's clause is the **command's own clock beside the wait its call
runs under** — `(9s · wait 2m)` — and it is on the live cell whatever
the output's shape (*The clock row is always there*, below).

These are the cells of the **Verbose output** view. By default a model's
`bash` command folds into the collapsed group (`docs/tools/tool-groups.md` *Shell
commands*): while it runs, the group's cell shows the command on its `⎿` row
with its clock and how much it has printed — `$ ping -c 10 google.com (9s ·
14 lines)` — under the model's description of it, and once the run is over it
is one `Ran 1 shell command` line. The tail streams either way: Ctrl+O
follows it live (below), and the verbose cell is a `/settings` switch away.

The two states are deliberately asymmetric — while **running** you want the
**tail** (what just happened); once **finished** you want the **head** with an
expand hint. The tail shows the last `TOOL_PEEK_ROWS` (4) display rows; the
head **folds** at `TOOL_FOLD_ROWS` (3) rows over the hint — Claude Code's
fold, at most the same four rows hint included — so the cell never grows when
it settles. (It can settle *shorter*: the finished head is the output's first
**block**, so a blank line ends it — `docs/rendering/long-lines.md`. The running tail
keeps its blanks, being what the command just printed, and shows the output
as printed where the settled cell reshapes a JSON line for display.)

## The protocol — `ToolOutput` and `ToolScreen`

Two events carry the **currently-running** tool's live output, between its
`ToolStart` and `ToolEnd`:

```rust
/// A chunk of the running tool's output, appended as it is produced.
ToolOutput(String),
/// The running tool's output as it builds up: `settled` text appended for
/// good, `live` rows replacing the `live` rows sent last.
ToolScreen { settled: String, live: String },
```

`ToolOutput` is the append-only form — the offline dummy's scripted commands
stream with it. `ToolScreen` is what the real executor sends: a line still
being drawn (a progress bar redrawn with `\r`, a prompt taking its answer)
travels as `live` and is **replaced** by the next update instead of stacking
a row per frame, and a line that is final travels once as `settled`
(`docs/tools/interactive-shell.md` *Streaming the running cell*). Both target the
**front** of `App::tool_queue` (the only `Running` call — execution is
sequential even for a parallel batch, so the running call is always the
front; see `docs/tools/parallel-tools.md`). A backend that never streams simply
omits them — `ToolStart`/`ToolEnd` still work unchanged.

## App state — `push_tool_output` / `push_tool_screen`

`App::push_tool_output(chunk)` appends `chunk` to the front call's `output`
(`LiveTail::append`); `App::push_tool_screen(settled, live)` truncates the
`live` tail it appended last, appends `settled`, then the new `live`
(`LiveTail::apply`, over `app::apply_tool_screen`). The subagent fold in
`agents` goes through the same two. Both
act **only when the front call is `Running`** (a no-op otherwise), and both
bump `App::tool_revision`, which the Ctrl+O transcript cache signs on — a
redraw can leave the output the same length. Neither counts tokens — the
tally is charged once, from the authoritative `ToolEnd` output, in
`end_tool` (which overwrites `output` with the final framed text). So the live
tail and the final cell never double-count, and the final cell is always exact
even if an update was dropped.

## The executor — `run_bash` streams folded output

`ToolExecutor::execute` takes an `on_output: &mut dyn FnMut(ToolProgress<'_>)`
sink; `run_agent` maps `ToolProgress::Screen` onto `ToolScreen` (and
`ToolProgress::Title`, a companion call's refined header, onto
`ToolTitle`). `subprocess::read_output` reads both pipes on threads of their
own (so a chatty command can't deadlock a full pipe), which end with the command
(`docs/tools/bash-tools.md` *When the output ends*); each sends raw byte chunks over an
`mpsc` channel a few chunks deep (`background::OUTPUT_QUEUE_CHUNKS`, at most a
megabyte), so a command printing faster than the fold waits for room the way a
terminal holds back a program it cannot draw fast enough, and the poll loop
folds at most that many before it looks at Esc and the call's `wait` again
(`docs/performance/memory.md`, *A flood of output queued without bound*); the main poll
loop feeds them in arrival order to a
`PipeOutput`: a **fold** (`pty::fold`) that replays the stream the way a
terminal shows it — `\r` and backspace overwrite, colour escapes vanish, tabs
and trailing spaces stay — keeping each line once it ends, within the output
cap. It streams the ended lines as `settled` and the line still being drawn as
`live`, at most every `PIPE_STREAM_INTERVAL` (50 ms, and once more at the
end), so a burst of progress frames costs one redraw per interval — each
sampled in a pause between two frames (`pty::pace`), so a redraw written in
pieces, an erase and then its text, never reaches the cell half drawn
(`docs/tools/interactive-shell.md` *Streaming the running cell*). The parser
carries a UTF-8 character or an escape split across chunks to the next one,
so the tail never shows a stray replacement glyph. `read`/`write`/`edit`
ignore the sink (nothing to stream).

The final `ToolOutcome.output` is codex's `Exit code: N` frame over the
(capped) **folded** body — a `\r` progress bar reaches the model once, in its
final state — and `end_tool` overwrites the display `output` with it. A
Ctrl+B handoff gives the background registry the bytes as they were read, so
its monitor folds the whole stream itself (`docs/tools/background.md`).

## Rendering (`ui/tool.rs`)

A **command-style** tool (a non-shell backend tool that is not a `read`/`write`/
`edit` file cell — in practice `bash`) now renders its output as a multi-line
`⎿` block, like the `!` shell cell:

- **Finished** (`tool_lines`): the head of the output's display lines
  (`exec_display_lines` — the frame stripped, a JSON line reshaped, trailing
  blank lines dropped) — its first **block** (leading blank lines skipped, the
  first blank line after them closing the peek: a three-row fold cannot
  afford a row that says nothing, and hopping the gap would present two
  stretches of output as one), **folded** at `TOOL_FOLD_ROWS` display
  **rows** — then `… +N lines (ctrl+o to expand)`, via the shared
  `result_peek_block`; an output of exactly `TOOL_FOLD_ROWS + 1` rows shows
  whole, since a hint hiding one row costs the row it hides. Each line
  **word-wraps, spaces preserved** (`wrap_output`, the same wrapper the
  Ctrl+O view uses — a prose error like `sudo`'s breaks at words, never
  mid-"askpass"; `ls -l` columns that fit stay byte-exact; a token wider than
  any row fills the row it is on, Claude Code's wrap) rather than clipping at
  the terminal edge, so a long line's tail no longer disappears — and the fold
  is what bounds one pathological line (a minified bundle, a 2 KB `curl`
  body): it shows three rows of it and the hint says the rest follows
  (`docs/rendering/long-lines.md`). The `+N lines` hint
  counts the **display rows** it didn't show — what pressing Ctrl+O actually
  adds, counted with the same wrapper the expansion uses — instead of source
  lines, which is how 1.8 KB of hidden JSON used to report itself as
  `+1 lines`. (The legacy diff-fallback peek wraps **verbatim** instead —
  code, never reflowed at spaces — with each wrapped row coloured by its
  *source* line's `+`/`-` marker, so a continuation row keeps its tint.)
- **Running** (`running_command_lines`, drawn only in the live strip's preview
  where the boundary-supplied `elapsed` is available): the header, the **last**
  `TOOL_PEEK_ROWS` display **rows** of output, then the **clock row** —
  `+{hidden} lines ({elapsed} · wait {limit})` when any rows are fully
  hidden above the window, the bare `({elapsed} · wait {limit})` when
  none are. No output yet, or none for long enough (*The tail waits out a
  burst*, below) → `⎿ Running… ({elapsed} · wait {limit})`, the
  clause on the corner row itself (`quiet_command_lines`). The `{elapsed}` is
  the **command's own**
  runtime, never the turn's — *Whose clock the footer shows*, below — and
  the `{limit}` is the wait the call runs under — *The clock row is
  always there*, below. Long lines **word-wrap** the same way (`wrap_output`)
  instead of clipping at the terminal edge; the window is counted in wrapped
  rows, so a single long line tail-follows its own newest rows without
  growing the strip past its budget, and the newest-first walk wraps only
  what the window can show per animation frame. The footer counts *display
  rows* above the window — the lines wholly above it plus the rows the oldest
  shown line lost off its own top — so a 2 KB line that scrolled past reads
  `+18 lines`, not `+1 lines` (`docs/rendering/long-lines.md`; `WrapMode::rows` counts
  without building a row, so the whole retained buffer can be measured every
  animation frame). (The strip stays sized by the same
  `preview_tool_lines` walk `render_live` paints from, so the count and the
  paint agree by construction.)
- **Ctrl+O** (`tool_full_lines`): the whole output, uncapped — `wrap_output`
  too, so the expanded view and the inline peek render identically.

### Whose clock the footer shows

The `+N lines (Ns · wait …)` footer — and the `!` shell's `⎿ Running… (Ns)`
row — count from the moment the **command** started, never from the turn's start.
`preview_tool_lines` used to hand the status indicator's clock (the turn's
`elapsed`) down to `running_command_lines`, so a `bash` call that began a
minute into a turn opened on `+N lines (60s)` under a cell that had just
started, the footer and the status line's `(60s ·` beside it counting in step —
the reported bug. Two clocks, two questions: the status line answers *how
long has this turn run*, the footer *how long has this command run*.

The command clock already existed. `StatusClocks::command_start` is set at
a model `bash` call's `ToolStart` and at a `!` shell's launch (`run_shell`,
which starts it together with the turn's, so the shell row's number is
unchanged), cleared at every resolution and injected each frame as
`App::set_command_elapsed` — the delayed `(ctrl+b to run in background)`
hint had waited on it since `docs/tools/background.md`. The strip now reads the
same injection through `App::command_elapsed`, the plain getter that answers
what the setter set. The hint's gate is the separately named
`App::background_hint_elapsed`: the same value masked to `None` wherever
Ctrl+B is swallowed — a permission prompt, the ↓ manager band, every
composer-replacing picker — because those keep the running cell on screen
above themselves, where its footer must go on counting while a hint for a
key they eat must not show. Naming the masked one for its one job is what
keeps a reader from picking the wrong twin: the getter that shares the
setter's name is the honest one.

The **agent session view** had the same bug with the agent's whole runtime
(`run.runtime`, what its status line shows) and takes the same shape: a
per-agent clock, `Session::agent_command_clocks`, inserted at that agent's
`ToolStart` and injected before each draw as `AgentRun::command_elapsed`,
the thinking clock's twin (`docs/agents/agent-view-streaming.md`). Which entries
still apply is *derived* at the roster tick from the run's own queue — an
agent without a running front call loses its clock — rather than removed at
each of the four resolution events and two local settles, so no future
resolution path has to remember it. The main strip needs no such pruning:
its one `command_start` is cleared at the boundary's own resolution arms.

### The clock row is always there

The footer used to exist only while the output had overflowed the tail
window: a command whose output fit showed just its rows, and a command that
had printed nothing sat on a bare `⎿ Running…` for as long as it took — a
`sleep 100`, a build with quiet output, a test suite's warm-up — with
nothing on the cell saying it was alive, and nothing anywhere saying how
long it might go on. The status line carries the *turn's* timer, which is
the wrong number (the reported "footer counts the turn" bug, above), and the
timeout the model chose was known only to the executor.

The live cell now shows the command's clock **beside the wait its call runs
under**, in every shape the running cell takes:

```
● Bash(for i in $(seq 1 100); do echo $i; sleep 1; done)
  ⎿  19
     20
     21
     22
     +18 lines (22s · wait 1m 50s) (ctrl+b to run in background)

● Bash(python3 -u -c "
      import time…)
  ⎿  hello world
     (10s · wait 10m) (ctrl+b to run in background)

● Bash(python3 -c "import time; time.sleep(100)")
  ⎿  Running… (10s · wait 2m) (ctrl+b to run in background)
```

The delayed Ctrl+B hint never takes a row of its own. At narrow widths the
clock takes priority (`docs/tools/background.md` *Ctrl+B*).

The wait is the model's own: `llm::tools::bash_wait_ms` reads the `wait`
(seconds — or the old `timeout`/`timeout_ms`, milliseconds) off the call's
verbatim `ToolCall::arguments` and applies `BashArgs::wait_ms`'s rule — two
minutes when the call names none, clamped to the ten-minute cap — so the cell
names exactly the wait the executor applies; a companion call's clock names
its own (`session_wait_ms`: `bashsend`'s fixed 10 s, `bashwait`'s `wait`).
It was labelled `timeout` while the limit killed the command; a `wait` that
passes now leaves it running as a session (`docs/tools/bash-tools.md`), and the
label says so. A call with no
argument record (the dummy backend's scripted calls) shows the default, which
is what such a call would run under. Reading the one field off the arguments
per animation frame is deliberate: a `bash` call's `command` can be a
kilobyte of heredoc, and a typed one-field parse skips it without copying
it, where parsing the whole `BashArgs` would allocate the command thirty
times a second for nothing.

The limit is humanized by `app::format_timeout`, `format_elapsed`'s sibling
with the zero parts dropped — `2m`, `10m`, `1m 50s`, `1.5s` for a
sub-second remainder — because a limit is a whole (`2m 0s` says the same
thing twice) while the elapsed keeps its seconds because it moves. The
`!` shell's `⎿ Running… (Ns)` row is unchanged: a `!` command has no
timeout, so there is nothing to name.

The row is live-only, like the tail it closes: `tool_lines` (scrollback
commits, the permission prompt's context, the frozen Ctrl+O transcript)
still renders a running command at rest as `⎿ Running…`, since those
surfaces have no clock to tick.

### The tail waits out a burst

A search, an `ls` or a `git log` works in silence and prints everything on its
way out. All of its output is there a few milliseconds before the call ends,
and the tail used to open for that one frame: the cell went from its single
`⎿ Running…` row to five, and then to the three or four it settles into. In the
strip above the box that is a jump at the end of every quick call, and since
the strip keeps the rows a settled cell gives up, a parallel batch was left
with a hole under it (`docs/architecture/slow-stream.md` *Under a running call
they don't wait*).

So the tail opens once the output has been coming for `TOOL_TAIL_DELAY`,
150 ms: a thought's rule, for the same reason (`REASONING_PREVIEW_DELAY`,
`docs/rendering/thinking-stream.md`). Until then the cell keeps its
`⎿ Running… (3s · wait 2m)` row, and a command that is over by then settles
straight from it. A command that goes on printing opens its tail a moment
later than it did, with everything it has printed so far.

`LiveTail::began` is when the output began, by the command clock: stamped at
the first text that arrives, in either form, and cleared with the rest of the
tail at the call's start and end, so each call of a batch waits for its own.
`ui::live::tail_is_open` compares it with the clock the cell shows, for both
strips. Nothing schedules a frame for the moment the tail opens, since the
status line's own frames run under every call (`ui::animation_frame_in`), and
with no clock injected, as in most unit tests, it is open from the first line.
Ctrl+O waits for nothing: it shows the output as it arrives.

### The window follows what is still moving

The running window used to be the output's **last** four display rows, on
the assumption every command shares: the newest output is at the end. A
terminal program that redraws in place breaks it. pacman downloads its
databases in parallel and keeps one bar per file, moving the cursor up to
redraw the ones still going; a small file finishes early and its `100%`
row then sits **below** the bars that are still moving. Every one of those
rows is within the terminal's reach, so the pty transcript streams them all
as `live` (`docs/tools/interactive-shell.md`), and the window showed exactly the
finished bars while the motion sat in the `+N lines` count above them —
the reported "the inline cell only shows the finished lines; I need Ctrl+O
to see the bars move", `sudo pacman -Syy` under a pacman.conf with
`ILoveCandy`, whose chomping `C`/`c` is the animation that never reached
the strip:

```
● Bash(echo "<secret:ROOT_PASSWORD>" | sudo -S pacman -Syy)
  ⎿   multilib                    82.7 KiB  21.6 KiB/s 00:04      ← finished 46 s ago
     [----------------------------------------] 100%
      omarchy                     49.9 KiB  13.7 KiB/s 00:04      ← finished 46 s ago
     [----------------------------------------] 100%
     +5 lines (50s · wait 3m)      ← the heading, core and extra — the two still moving — hidden here
```

(Each bar is drawn at pacman's own width and wraps to two rows at the
terminal's, which is why four rows hold two bars.) The window now **ends at
the lowest row still moving** and fills upward; the finished bars are what
hides:

```
● Bash(echo "<secret:ROOT_PASSWORD>" | sudo -S pacman -Syy)
  ⎿   core                       130.6 KiB  21.6 KiB/s 00:06
     [-----------------C  o  o  o  o  o  o  o]  45%
      extra                        8.2 MiB  21.6 KiB/s 00:48
     [----c  o  o  o  o  o  o  o  o  o  o  o]  12%
     +5 lines (50s · wait 3m)
```

What "still moving" means is decided in the pure core, beside the live
tail it already kept. `App::push_tool_screen` used to track one number —
how many bytes at the end of the output the next update replaces.
`app::LiveTail` keeps that number **and a stamp per live row**: the command
clock's reading (`App::set_command_elapsed`, the per-draw injection whose
value the cell's `(Ns)` already displays, at most a frame stale) when the
row's text last changed. An update compares each new live row with the row
it replaces and stamps only the ones that differ; `settled` lines shift the
comparison, being the old block's first rows gone out of reach. A row is
**active** while it changed within `app::LIVE_ACTIVE_SPAN` (2 s) of the
**newest** change, and `LiveTail::anchor` names the lowest active row as
the display line the window ends at — the last line when there is none.
`running_command_lines` takes the tail beside the call and ends its window
on that line, filling upward — and, when fewer rows sit above the anchor
than the window holds, downward with what follows, since a window that hid
rows it had room for would be folding for nothing; the footer counts every
hidden row, below the window as well as above, so `+N lines` stays what
Ctrl+O adds. Ending on the lowest moving row rather than opening on it is
deliberate: every row below that line is by definition still, while the
rows above it are the only ones that can also be moving — pacman's `core`
above its `extra` — so filling upward is what keeps both moving bars on
screen. Two consequences fall out of the definition:

- **Every ordinary command is unchanged.** A new line is both the newest
  change and the lowest live row, so the anchor is the end and the window is
  the tail it always was; a command on a pipe streams its one partial line
  as `live`, same answer; and the default `LiveTail` — no live rows — anchors
  at the end too, which is what the offline dummy's `ToolOutput` chunks and
  every unit test that never streams a screen get.
- **A stall holds the window.** The span is measured from the newest change,
  not from the clock, so a download that receives nothing for ten seconds
  keeps the window on its bar instead of dropping to the finished rows and
  bouncing back when data flows.

A new call starts with an empty tail **and** a cleared clock: `start_tool`
resets the injected `command_elapsed` (the next draw re-injects it), so a
previous command's reading can never stamp the first rows of the next one —
a stale stamp would stay the newest for as long as its row stood still, and
every real redraw would then read as too old to be moving. Appended text
(`push_tool_output`) makes the live rows final, so a backend mixing the two
forms never has an update replace what a chunk appended after it. The
subagent session view takes the same shape: `AgentRun` keeps its own
`LiveTail`, stamped with its own injected command clock and reset at its
`ToolStart` the same way (`docs/agents/agent-view-streaming.md`), and the one
`live_call_lines` renderer serves both strips, so a subagent's `pacman`
reads like the main turn's.

### The `Exit code: N` frame is the model's, never the cell's

`tool.output` stays framed (`Exit code: 0\n…`) because `context::context_messages`
replays it verbatim as the model-facing `tool` result on later turns — the
agent's context window (and so Ctrl+D) is where the exit code lives. The
**display** (`command_display_output`) drops the leading frame line whatever
it says — `Exit code: 0`, `Exit code: 1`, `Exit code: killed by signal` — so
the cell reads like the real command output, not the frame:

```
● Bash(false)
  ⎿  (no output)
```

The bullet is what says the call failed (red, `ToolStatus::Failed`), and the
model, which reads the code, is the one that reports or acts on it. This used
to be different: a failure rewrote the frame to an `Error: Exit code N` (or
`Error: killed by signal`) row above the body, putting the model's
bookkeeping on screen in front of what the command printed. The strip only
fires when the frame line is actually present, so non-`bash` tools, `!` shell
cells (whose output is raw, never framed, closing on their own
`[exit status: N]` — `docs/input/shell-command.md`), and old rollouts are untouched.

### A flood costs what it adds

The running cell was built several times a frame — the strip's sizing, its
paint, the cursor's seat; once a frame now, `docs/performance/input-latency.md` — and
every build measured **all** the output the command had printed so far: each line copied into a fresh
`Vec<String>`, each line's rows counted again, to say how many rows sit
above the four the window shows. A command that prints for minutes — a
verbose build, a test suite, a `grep -r` over a big tree — made a frame cost
more with every line, on the loop thread that also echoes keys. Measured on
a raw pty against a stand-in provider whose `bash` call floods long lines
(`docs/performance/input-latency.md`), a typed key's echo had a **median of 117 ms and a
worst of 203 ms in a release build**, two cores busy.

None of that work was needed. The part of the output before the live rows
only grows while the call runs: a screen update appends what scrolled out
of the terminal's reach and replaces only the live rows
(`apply_tool_screen`), and a piped chunk only appends. So
`LiveTail::settled_lines` counts a line's display rows **once, the frame it
settles**, keeping the totals and the last few lines' byte ranges — all a
window ending near the output's end can reach back into — beside the live
rows, filled by the render path behind a `RefCell` (the textarea's
wrap-cache pattern; a clone starts cold). A frame measures what printed
since the last one, the line still arriving and the live rows. The counts
start over when what they were taken against changes: the width, where the
body starts (a session frame line in front of it), or the call itself
(`LiveTail::reset` at its start and its end). Piped text that makes the
live rows final only `settle`s them, keeping the counts. The window is the
same walk as before (`running_window`) over the lines it can reach; a window
that would reach above them — never in the shapes a session or a pipe
streams — measures every line, as it always did. The collapsed group's
`(12s · 34 lines)` clock counts the same way (`LiveTail::line_count`).

The same flood's echo after: **a median of 2.8 ms and a worst of 10.8 ms**
in the debug build, the work left on the loop being the frame itself; what
still keeps a core busy is the pty monitor thread folding the flood, which
the loop never waits on. `the_running_window_counts_only_what_settled_since_the_last_frame`
and `a_piped_command_counts_only_what_it_printed_since_the_last_frame` pin
the cost by counting the lines measured per frame (`ui::wrap::rows_scans`),
`a_grouped_command_counts_only_what_it_printed_since_the_last_frame` the
lines copied (`ui::tool::display_lines_split`),
`the_running_window_agrees_with_a_cold_count_at_every_step` holds the warm
counts to a cold build through screen updates, piped appends, a line still
arriving, tabs, wide glyphs, blank lines and a resize, and
`the_running_window_stays_inside_the_frame_budget_on_a_long_flood` is the
wall-clock gate over ~6 MB.

## Live in the Ctrl+O overlay (ours streams; Claude Code doesn't)

Claude Code's transcript pager shows a tool's output only once the tool
**finishes**; while it runs the cell is a static spinner. Ours does better — the
**Ctrl+O overlay updates live** as `bash` streams, so you can pop it open and
watch a long command's output flow in the full-screen view (tail-followed to the
frontier).

Two pieces make this work, and both already existed except one:

- **The loop keeps draining reply events while the overlay is up** (invariant 4),
  and each event schedules its own frame, so `ToolOutput` deltas reach
  `App::push_tool_output` and the overlay repaints — no overlay-specific
  wiring needed (no animation frame is re-armed under an overlay:
  `docs/architecture/overlay-repaint.md`).
- **The `TranscriptCache` signature** (`ui::TranscriptSig`) must notice the
  running call's output growing, or the cached transcript never rebuilds and the
  overlay goes static. The signature's tool-queue term is
  `(queue length, front status, **front output length**)` — the third field is
  the fix: a lone running call's length and status don't change while it streams,
  but its `output.len()` does, so each delta invalidates the cache and the
  overlay re-renders (and, being **tail-following** by default —
  `App::tool_follow` / `settle_tool_scroll`, engaged on open — scrolls the new
  output into view). The unit test
  `transcript_cache_rebuilds_as_a_running_bash_streams_output` locks it; smoke
  Phase 40 proves it end-to-end (a running `Bash(ping)` cell streams into the
  overlay while its siblings still show `⎿ Waiting…`).

The overlay renders the running call's output through `tool_full_lines` (the
*whole* streamed-so-far output, uncapped), the same walk that shows a finished
tool — so a running cell and a finished one read identically, just growing.

## Before the tool runs: a `write` streams while it is generated

Everything above streams a call's **output**, once it runs. A `write` call's
**input** streams too: the model generates its `content` for seconds before
the round ends, and the file streams into the cell as it arrives — the
newest ten numbered rows while it does, the first ten over the `… +N lines`
hint once it has, the committed cell's own peek. That is a different stream
(the `ToolCallDelta` pieces of the round, not this section's
`ToolOutput`/`ToolScreen`), with its own design: `docs/tools/write-streaming.md`.

## Demo (the dummy backend)

`stream::turn_events` interleaves a few `ToolOutput` chunks between each `Bash`
call's `ToolStart` and `ToolEnd`, so `cargo run` (and `scripts/smoke.sh`) show
the live tail without an API key. The committed scrollback is unchanged — the
final cell still comes from `ToolEnd`.

## Verifying against a real model

`examples/tool_smoke.rs` prints every event, `ToolOutput` included:

```bash
OPENROUTER_API_KEY=sk-... ALTER_ZERO_CA_FILE=/root/.ccr/ca-bundle.crt \
  cargo run --example tool_smoke -- openai/gpt-4o-mini \
  "Use bash to run: ping -c 10 google.com"
```

## A short terminal freezes the cell instead of trimming it

The live tail is the region's elastic content, so a terminal without room for
the whole cell used to drop its rows — the `+N lines (Ns · wait …)` footer
first, then the output rows, then the header — into no buffer at all. The strip
bottom-anchors now and commits the rows it cannot paint into the terminal's own
scrollback, frozen: the cell **scrolls**, keeping its newest rows and its
clock row on screen while its head stays readable by scrolling up.
See `docs/architecture/strip-flow.md`.
