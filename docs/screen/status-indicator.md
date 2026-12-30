# Status indicator (codex / Claude-Code style)

A live status line while a turn is in flight, plus a persistent "done" summary —
modelled on the spinner line in openai/codex and Claude Code.

```
> Hi                                                        (committed)

● Happy to help! …                                          (streaming preview — existing)

⣤⣀⣀⣀⣀⣀⣀⣀ Hatching… (1s · ↓ 100 tokens · esc to interrupt)   (live status — the ball hops, verb shimmers)
                                                            (blank gap so the status clears the box)
─────────────────────────────────────                       (input box)
❯ ▏
─────────────────────────────────────
```

On finish the status line is replaced by a dim summary committed to scrollback.
It opens on a mark of its own (see *The mark*), then the **past tense of the
verb the line wore** — `Hatching…` ends as `Hatched for …`:

```
> Hi
● Happy to help! …                 (the finished reply)

✻ Hatched for 20s · 11:14 PM       (the committed turn summary)

> Thanks                           (the next turn — the summary stays put)
```

The rest of the docs call that cell "the `Done for Ns` summary" — its name
from before the verbs were paired. What it says now is the past tense of the
turn's own status verb (see *The verb: rotation and the summary*); `Done`
survives only as the verb old rollouts recorded.

## What shows, and when

The live line is
`{spinner} {verb}… ({elapsed}[ · {arrow} {n} tokens][ · retrying {a}/{max} | · offline for {d}][ · Thinking for {m}] · esc to interrupt)`
— `{elapsed}` and `{m}` are **humanized** by `ui::format_elapsed` (see *Elapsed*
below), so a short turn reads `3s` and a long one `1m 30s` / `1h 5m`:

| phase                | line                                                                          |
|----------------------|-------------------------------------------------------------------------------|
| pre-stream pause     | `⣤⣀⣀⣀⣀⣀⣀⣀ Hatching… (1s · ↑ 7 tokens · esc to interrupt)`                      |
| streaming text       | `⣀⣘⣃⣀⣀⣀⣀⣀ Hatching… (3s · ↓ 100 tokens · esc to interrupt)`                    |
| streaming + thinking | `⣀⣀⣛⣀⣀⣀⣀⣀ Hatching… (3s · ↓ 150 tokens · Thinking for 0s · esc to interrupt)`  |
| generating a tool call | `⣀⣀⣀⣠⣄⣀⣀⣀ Hatching… (3s · ↓ 170 tokens · esc to interrupt)` (count ticks as the call streams) |
| after a tool result  | `⣀⣀⣀⣀⣛⣀⣀⣀ Hatching… (4s · ↑ 200 tokens · esc to interrupt)`                    |
| retrying a failure   | `⣀⣀⣀⣀⣀⣛⣀⣀ Hatching… (5s · ↑ 42 tokens · retrying 2/3 · esc to interrupt)`      |
| waiting for the network | `⣀⣀⣀⣀⣀⣀⣀⣤ Waiting for internet… (2m 3s · ↑ 42 tokens · offline for 1m 10s · esc to interrupt)` — spinner, verb and clause amber, over a `⎿ ((·)) No connection to {host} — trying again · N attempts` row (`docs/llm/offline.md`) |
| finished (committed) | `✻ Hatched for 20s` — the past tense of the verb the line wore last             |
| interrupted (Esc)    | the red `Conversation interrupted` notice, then the same summary over the tally the line last showed — `✻ Hatched for 8s · ≈24.3k tokens`, `≈` marking the share no usage frame reported (see `docs/input/interrupt.md`) |

The turn opens with a **pre-stream pause** (the backend waits `STARTUP_DELAY`,
3s, before its first chunk — so the indicator is visibly *working* before any
text appears): the just-sent **user message is counted into the tally up front
with the `↑` arrow** (uploaded input, like a tool result folded back in), so the
pause shows `↑ N tokens` and the timer ticks. The first streamed chunk flips the
arrow to `↓`. The pause is `DummyAi`'s (`stream::STARTUP_DELAY`, overridable via
`ALTER_ZERO_STARTUP_DELAY_MS` — the smoke test runs short, one phase long); a
real backend's own latency plays the same role.

- **spinner** — the line opens with the session's **spinner style**
  (`docs/screen/spinner.md`); the default is `gravity`, a ball hopping along a
  braille track, and `/spinner` picks among nine. Every frame of a style is
  one width, so nothing after it jitters. Like the shimmer,
  `ui::spinner::spinner_spans` is pure: the frame derives from the
  boundary-supplied `elapsed`. See *The spinner* below.
- **verb** — a whimsical word (`Hatching`, `Spelunking`, …) from
  `STATUS_VERBS`, where each entry is one verb in both its forms (`StatusVerb {
  working, done }` — `Hatching`/`Hatched`, `Brewing`/`Brewed`); which words,
  and why, is *The verb catalog* below. A turn's line opens on the
  entry after the last one a line wore and **moves on to the next every
  `VERB_ROTATION` (30 s)** of the turn's elapsed; the committed summary opens
  with the past tense of whichever verb the line wore last. Deterministic — no
  RNG, testable like `dummy_response`. See *The verb: rotation and the
  summary* below. The verb rests in the **page titles' dress** — the
  `/mcp` and `/skills` headlines' bold banner gradient, washed across the
  verb's own width — and a bright **shimmer wave** sweeps it (below).
- **elapsed** — time since the turn was submitted, **humanized** by the pure
  `ui::format_elapsed(secs)`: bare seconds under a minute (`0s`, `45s` — the
  live seconds keep ticking so a running timer never looks frozen), `{m}m {s}s`
  under an hour (`1m 30s`, `59m 59s`), and `{h}h {m}m` past an hour (`1h 0m`,
  `1h 5m`, `25h 0m` — `h` grows unbounded). It is a **combined two-unit** form,
  distinct from `session::relative_age`'s single-unit static age label (`2m`,
  `1h`); the same helper formats the `Thinking for {m}` clause and the
  `{done verb} for {n}` summary so all three read alike. The value advances even
  when no events arrive (the draw branch re-arms an animation frame while the
  status line is on screen — see the shimmer section).
- **tokens** — a single cumulative tally for the whole turn (the **user's input**
  message, the reply text, **reasoning deltas**, the **tool-call the model
  generates** (its streamed `name`/`arguments` fragments — counted like reasoning
  so the tally keeps ticking *while the model produces the call*, before it runs),
  and tool output), counted
  app-side by a vocabulary-free, provider-agnostic estimate (the count seam is
  `app::count_tokens` → `tokens::estimate` — one pass over the text pricing
  what every byte-pair tokenizer does with words, digits, indentation and
  punctuation, within a few percent of the common encoders on code, English,
  JSON and shell output, with nothing to load or keep resident; see
  `docs/context/token-estimate.md`). Each
  input/chunk/tool-output is estimated as it arrives and **added** to the tally
  (`↑`/`↓` per source); a piece straddling a chunk boundary can nudge the live
  total a hair above a whole-buffer estimate — fine for a status estimate, and
  it keeps counting O(text), non-blocking. It is **never reset** mid-turn.
  Omitted only while it is 0 — which, now that the input is counted up front, is
  just the very first frame before `count_user_input` runs. **A real backend's
  round-end usage frame snaps the tally to the provider's own accounting**
  (`StreamEvent::Usage` → `App::apply_usage` — the estimate never saw the
  system prompt or the re-sent context, so the snap usually jumps it up), the
  next round's estimates ticking on top; large totals render humanized
  (`ui::format_token_count` — `8.1k`), and the committed summary appends
  `· {n} tokens ({c} cached)`. See `docs/llm/prompt-caching.md`.
- **arrow** — `↑` for **uploaded** tokens (the user's input at turn start, and a
  tool result folded back in), `↓` while the reply (or its reasoning) streams.
  So a turn opens `↑` (the counted input during the pre-stream pause), flips `↓`
  on the first chunk, and back to `↑` after each tool; the count keeps growing
  either way.
- **retrying {a}/{max}** — shown in **amber** (`status_retry_color()`, the
  caution colour it shares only with the offline clause that takes its slot)
  *only while a failed request is being retried*: the
  connection/send failed (or a transient `429`/`5xx` came back) before any
  content streamed, or the connection was lost mid-reply and the round is
  starting over, its partial withdrawn — so the real backend is reconnecting
  (`llm::retry`, see `docs/llm/llm.md`, `docs/llm/offline.md`). `App::set_retry` sets
  it from a `StreamEvent::Retrying`; the next streamed chunk clears it (the
  request recovered). The dummy never retries.
- **Thinking for {m}** — shown *only while actively thinking* (the `{m}`
  humanized by `format_elapsed` like the elapsed). With **Verbose output**
  off, the main turn waits 150 ms into each phase, matching the live block
  (`docs/rendering/thinking-stream.md`). The clause disappears at phase end.
  It wears the palette's **purple** (`status_thinking_color()`), the hue that
  means *reasoning* on this screen: the footer's thinking mode wears it too
  (`docs/screen/footer.md`), so the effort and the thinking it buys read as one fact.
  Every theme keeps it apart from the dim metrics and the amber retry clause
  (`the_thinking_clause_wears_the_thinking_colour`).
- **` · `** — the separators are dim everywhere on the line. A coloured clause
  (retrying, offline, thinking) wears its colour on its words alone, never on
  the dot before it: a lit dot says nothing and only adds noise
  (`the_separators_stay_dim_beside_a_coloured_clause`).
- **esc to interrupt** — the closing clause, always present while the line
  shows: codex's discoverability hint for the Esc interrupt
  (`docs/input/interrupt.md`). An interrupted turn commits the red `Conversation
  interrupted` notice and, under it, the summary below with the elapsed and
  the tally the line was showing — the two numbers the Esc would otherwise
  erase (`docs/input/interrupt.md` *The receipt an interrupted turn keeps*). A
  backend error ends on its red error alone.

Under the line, once the turn has run **three seconds**, hangs Claude Code's
dim **spinner tip** — `  ⎿  Tip: Press ctrl+o to see the whole transcript and
every tool's output` — a key or command worth knowing, the next one in the
catalog each turn and a fresh one every fifteen seconds of its clock; it goes
with the turn, never commits, gives way to the task checklist, and turns off
in `/settings` → **Show tips** (`docs/screen/tips.md`).

## Width: the live line clamps, the summary wraps

The two ends of a turn degrade differently at a narrow terminal, each by what
it *is*. The **live line clamps** to the width with a dim `…`
(`ui::clamp_spans`, threaded through `status_line`/`status_line_with_verb`):
it is one animated strip row by design — `STATUS_ROWS` is fixed, and its
spinner/shimmer spans carry per-frame colours that must never reach
scrollback — so the tail clauses (the amber retry warning, the thinking
clause, the esc hint) give way visibly instead of paint-clipping at the
buffer edge with no cue. The **committed summary wraps**
(`summary_lines` word-wraps to its width, each row hanging under the words so
the mark keeps the margin to itself): its token/cache/shell clauses are
the turn's receipts in permanent scrollback, where extra rows cost nothing —
the old single-line render was written before the usage-frame token clause
outgrew it.

## Where the impurity lives (boundary, not the pure core)

Time is impure, so — exactly like `docs/rendering/timestamps.md` — it stays in `main.rs`:

- the loop owns `turn_start` / `thinking_start` `Instant`s;
- while the status line is on screen the draw branch **re-arms** the next
  animation frame 32 ms out (`ui::animation_frame_in`'s `STATUS_FRAME_INTERVAL`
  — codex's status-widget cadence), so the timer advances and the shimmer
  sweeps even through event-less pauses (a tool run, a thinking pause); the
  chain seeds from the Submit keypress's frame and stops by itself on the first
  draw after the turn ends, or that a permission prompt or a question takes
  the region, status line and all (`docs/performance/idle-cpu.md`);
- before each draw the loop writes the computed `elapsed` / `thinking`
  `Duration`s onto the live status via `App::set_status_times`.

The pure `App` owns only what *isn't* time: the verb walk (which verb the line
wears is a pure function of the cursor and the injected `elapsed`), the tip
walk under it (which tip shows is drawn from the tip cursor on the same
injected clock — `docs/screen/tips.md`), the token tally, and the `↓`/`↑` arrow. `ui::status_line(&TurnStatus)` is a pure formatter that reads the
struct (with the boundary-supplied durations) — unit-tested with explicit values.

## State (App)

- `TokenArrow { Down, Up }`.
- `RetryInfo { attempt, max }` — a live retry indicator (see `docs/llm/llm.md`).
- `OfflineInfo { host, attempts, began }` — a live lost-connection wait
  (`docs/llm/offline.md`): `began` is the turn clock's reading when the outage
  started, so `offline for Ns` is one subtraction off the injected `elapsed`.
- `TurnStatus { verb, done_verb, rotates_from, tokens, arrow, elapsed, thinking,
  shell, retry, offline }` (`verb`/`done_verb` are one `StatusVerb`'s two forms, moved
  together; `rotates_from: Option<usize>` is the `STATUS_VERBS` index the line
  opened on when its verb rotates, `None` when it is fixed as given.
  `elapsed: Duration` / `thinking: Option<Duration>` are written by the boundary
  each frame; `thinking` is `Some` only while thinking. A `Duration` rather than
  whole seconds so one value drives the displayed seconds, the shimmer's
  sub-second phase and the verb rotation. `retry: Option<RetryInfo>` is `Some`
  only while a failed request is being retried).
- `App.status: Option<TurnStatus>` — `Some` from `begin_stream` to turn end
  (`turn_active()` == `status.is_some()`).
- `App.verb_cursor: usize` — the `STATUS_VERBS` index the next turn's line
  opens on: one past the last verb a line wore.
- `begin_stream` creates the status (opens on the cursor's verb and advances
  it); `set_status_times(elapsed, thinking)` writes the boundary's times and
  rotates the verb pair with them, moving the cursor along;
  `count_user_input(text)` adds the user message's tokens (`↑`) right after, so
  the pre-stream pause shows the input count uploaded; `push_chunk` adds tokens
  (`↓`, and clears any `retry`); `push_thinking` adds tokens (`↓`, the reply
  buffer untouched — the reasoning text goes to the thinking stream's own
  buffer instead, `docs/rendering/thinking-stream.md` — and clears any `retry`);
  `push_tool_call_progress` adds tokens the same way (`↓`, buffer untouched) as
  the model *generates* a tool call — driven by `StreamEvent::ToolCallDelta`, the
  streamed `name`/`arguments` pieces the real backend surfaces before the
  round's batch, each counted by its `ToolCallFragment::tally_text` (through
  `App::push_tool_call_fragment`, which also previews a `write` as it streams,
  `docs/tools/write-streaming.md`); `set_retry(a, max)` sets the amber `retrying a/max` clause (from a
  `StreamEvent::Retrying`); `set_offline(host, n)` sets the `Waiting for
  internet…` verb, the `offline for` clause and the row under the line (from
  a `StreamEvent::Offline`), and content, a tool round or a retry clears
  either (`TurnStatus::recovered`); `end_tool` adds tokens (`↑`); `fail_stream`
  clears the status (an error is the summary — no "Done" line); `interrupt_turn(secs)`
  clears it too, first building the receipt the boundary records under the
  `Conversation interrupted` notice (`docs/input/interrupt.md`);
  `end_turn(secs)` records the summary and clears the status.

## The "Done for Ns" summary

A new ordered history entry so it survives a resize and lists in the Ctrl+O
transcript, where it reads as it does inline:

- `TurnSummary { verb, secs, timestamp, finished_at, … }`, `HistoryItem::Summary(TurnSummary)` —
  `verb` is the status's `done_verb`, the past tense of the verb the line last
  wore. Its token fields are the receipt (`docs/llm/prompt-caching.md`): `tokens`
  what the usage frames reported, `cached`/`cache_write` their cache halves,
  and `estimated` the estimate's share no frame reported — non-zero only for
  an interrupted turn, whose total then reads `≈` (`docs/input/interrupt.md`).
- `ui::summary_lines` renders a dim `"{verb} for {elapsed}"` behind its mark
  (the seconds humanized by `format_elapsed` — `✻ Hatched for 20s`,
  `✻ Percolated for 1m 30s`), then when the turn finished (*The finish time*
  below), then the receipt's tokens and what is still running, the shells and
  the MCP tasks (`2 shells and 1 MCP task still running`).
- `App::end_turn(elapsed_secs)` (called by the loop on `StreamDone`) pushes it and
  returns it for the loop to commit to scrollback. On `StreamDone` the loop
  reseats the viewport to the idle box height first (the strip is gone) — same
  flush-at-the-bottom dance the final reply line already uses.
- An **Esc interrupt** that keeps its output ends on one too, under the red
  notice: `App::interrupt_turn(elapsed_secs)` builds it with the same
  `App::turn_summary` (one builder for both ends, handed the estimated share
  only here), and the loop records and commits it through the same
  `Session::commit_turn_summary` (`docs/input/interrupt.md` *The receipt an
  interrupted turn keeps*).

## The mark

A finished turn's line opens on a **star** (`SUMMARY_MARK`):

```
✻ Overclocked for 25s · Dec 24 at 7:57 PM · 28.4k tokens (13.1k cached)
```

- **Why it has one.** A turn's steps leave dim one-liners of their own
  (`Read 2 files`, `Ran 1 shell command`, `Thought for 3s`), and the summary
  under them was as dim and as bare, so the end of a turn read as one more
  step. Scrolling back, the marks now say where each turn ended. The steps
  stay unmarked: a mark on every line would point at nothing.
- **Why a star.** It is an asterisk, the sign of a footnote, and the line is
  one: how long the turn took, when it finished and what it used, under the
  reply they are about. One of the agents whose look the guide says to match
  ends its turns on it too (`docs/architecture/tui-design.md` *Build from the
  sibling*).
- **Why this star.** `✻` is one column wide, so the words start in the reply's
  own column, and a wrapped row hangs there too. The commoner `✳` is an emoji
  as well, and some terminals draw that two columns wide in its own colours.
  Most coding fonts leave `✻` out and the terminal borrows it from another; the
  space after it is the room a wider drawing may need.
- **It is as dim as its words** (`status_done_color()`). The line is a
  footnote, and the mark's shape is enough to find it by. It isn't bold either:
  a terminal that synthesizes its bold closes its petals up.
- **The `sparkle` spinner passes through the same star.** Its own is lit in the
  theme's accent, and is never as dim as this one in any theme
  (`the_sparkle_is_never_as_dim_as_a_finished_turns_star`), so a turn that has
  ended can't be taken for one still running. No other style draws a star.
- **It is drawn, never recorded.** The rollout keeps the summary's facts and
  not its look, so the turns of a conversation resumed from an older build
  open on the mark too.

## The finish time

The summary says when the turn finished, on the local clock, right after how
long it took — codex's completion stamp (`Worked for 3s • 11:14 PM`) in this
app's separator:

```
✻ Glimmered for 3s · 11:14 PM · 1.2k tokens (800 cached)
✻ Hatched for 8s · Dec 17 at 11:58 PM          (resumed the next day)
✻ Hatched for 8s · Dec 17, 2025 at 11:58 PM    (resumed in another year)
```

- **The instant is recorded, the words derived.** `App::turn_summary` reads the
  host's Unix clock (`App::set_unix_clock`, `tui::host::unix_secs_signed`; the
  goals' clock too) into `TurnSummary::finished_at`, and the summary's
  `timestamp` becomes that instant on the local clock
  (`app::format_finish_time` over `App::local_offset`, read at the instant, so
  a finish across a daylight-saving change keeps its hour). A finished turn and
  a kept interrupt both carry it, since they share the builder; a subagent's
  turn records it at its `StreamDone`, through the clock
  `App::apply_agent_event` hands `AgentRun::apply_at`
  (`app::FinishClock::finished_now` for all three).
- **The format** is `app::CLOCK_TIME_FORMAT`, `%-I:%M %p` (`3:58 PM`, no
  leading zero, no seconds), which `/usage`'s reset times, `/resume`'s dates
  and the Ctrl+O user stamp also use, through the one conversion they share
  (`app::local_datetime`). The clock is 12-hour wherever the host is: codex
  reads the locale's preference through `libc`, which this crate's
  `unsafe_code` ban rules out.
- **Today reads the time alone; another day names it.** The day is decided
  once, when the summary is installed: a live turn is always today, and
  `App::load_session` re-reads every resumed summary against the clock then
  (`app::FinishClock::read`), so a conversation resumed the next morning says
  `Dec 17 at 11:58 PM`, and another year adds it. The `/resume` picker's
  Ctrl+T preview, rendered on a worker, takes the same clock along
  (`App::finish_clock`) and reads its receipts the same way. A committed row never
  changes after that (AGENTS.md invariant 2): a session left open past
  midnight keeps `11:58 PM`, as codex fixes its display date when the cell is
  built.
- **Persisted, optional.** The rollout's summary record carries `finished_at`
  only when known (`docs/sessions/`). A summary recorded before the field
  existed, and a unit-test `App` without the Unix clock, have none and show
  no time. An older summary does carry the item stamp every record has, but
  only as a bare time of day with no instant behind it: such a conversation is
  almost always from an earlier day, and a time with no date there would read
  as today, so it stays unshown.
- **Width.** The time is a clause of the wrapped summary like the others, so
  a narrow terminal wraps it rather than cutting it. Smoke phases match it with
  `CLOCK_TIME_RE` (`scripts/smoke/lib.sh`): 001 in the Ctrl+O transcript, 008
  and 123 on an interrupted turn's receipt.

## Strip geometry

The strip above the box has two independent slots, each a content row plus a
trailing gap. The **status line + its gap are reserved while a turn runs**,
*except a `!` shell turn* — which hides the spinner status entirely and shows
its elapsed in the `⎿ Running… (Ns)` preview (`ui::strip_has_status`; see
`docs/input/shell-command.md`). The **preview + its gap are only reserved when there is
something to preview**, and the preview's *height* is dynamic (`ui::preview_rows`):
a reply whose buffer is non-empty or a running `!` shell command previews **one**
row, while a running backend tool previews its **whole collapsed cell** (the
wrapped `● name(args)` header *plus* its `⎿ Running…` row — `N` rows, so a long
command isn't clipped mid-run; see `docs/tools/tools.md`). During the pre-stream pause
(and any moment before the first chunk) there is no preview, so the strip is just
status + gap and **no empty preview line is reserved** — codex does the same (its
bottom-pane only reserves a blank *separator* when the status is visible, never an
empty content/preview row; `bottom_pane/mod.rs`):

```
strip = (preview_rows > 0 ? preview (N) + gap (1) : 0) + (has_status ? status (1) + hang (H) + gap (1) : 0)
      = preview(1) + gap + status + gap   streaming a reply
      = preview(N) + gap + status + gap   running a backend tool (N = header + `⎿ Running…`)
      = status + gap only                 during the pre-stream pause
      = preview(1) + gap only             during a `!` shell run (status hidden)
      = 0                                 idle
```

`H` is the rows **hanging off the status line** (`ui::hang_rows`): the task
checklist (`docs/tools/task-tools.md`), else — once the turn has run three seconds —
the spinner tip (`docs/screen/tips.md`), else none. The two share the one slot and
never show together, so `live_height`/`live_layout`/`input_box` take their
sum as one `hang_rows` argument.

`render_live` draws `status_line` below the preview slot (`preview_rows + gap`, 0
when there is no preview, so the status is the strip's top row) *only when*
`has_status`; the `STATUS_GAP_ROWS` row below it stays blank. `live_height`/
`live_layout`/`input_box` take a `has_status: bool` and a `preview_rows: u16`
(the preview content-row count), fed by `strip_has_status`/`preview_rows` from the
`App`-having callers (`render_live`, `cursor_position`, `main.rs`).

The `N` above is **budgeted**, not just measured. The preview is the only row
count in the region that can give way — the status line, the box, the band and
the footer are each decided by state the frame cannot negotiate with — so
`ui::preview_budget` is what the terminal has left once all of them are paid,
and `ui::fitted_preview_rows` (the content's ask clamped to it) is what the
callers above actually pass. Without it a tall preview and an open band asked
for more rows than the terminal had, and the composer was what the clamp took
them from — the reported disappearing textarea (`docs/rendering/table-streaming.md`
*The preview slot is budgeted*).

### The strip outlives the composer

Only the two **modals** — the tool-permission prompt (`docs/tools/permissions.md`)
and the `AskUserQuestion` prompt (`docs/tools/ask.md`) — replace the strip along
with the composer, and they earn it: the turn is *blocked* on the answer, so
there is nothing for the spinner to report. Every other inline view replaces
the **composer alone** and keeps the strip above itself — the `/model`
picker, the `/login` flow, the `/settings` menu (`docs/llm/llm.md`,
`docs/config/settings.md`) and the ↓ background manager band (`docs/tools/background.md`).
They share one geometry: `ui::layout`'s `strip_above_rows` reserves the rows
(this same `strip_rows` sum plus the queued messages and the toast),
`view_split` splits the region between the strip and the view's own frame —
which is a `Length` pinned at the bottom, so a terminal too short for both
squeezes the strip, never the view the user is typing into — and
`render_strip_above` paints exactly what the composer path paints. Anything
opened *beside* a running turn must not hide it: that was the reported bug in
all four (the band first, then the pickers).

## The verb: rotation and the summary

One verb for a whole turn was fine for a ten-second answer and monotonous for a
five-minute agentic one, and the summary drew its verb from a list of its own,
so a line that said `Brewing…` could settle as `Wrapped up for 3m 2s`. Now
**one table pairs every verb with its own past tense** (`STATUS_VERBS`, pinned
by `every_status_verb_pairs_with_its_own_past_tense`), the line walks it as the
turn runs, and the summary names the verb the line wore:

```
⣤⣀⣀⣀⣀⣀⣀⣀ Hatching… (12s · ↓ 850 tokens · esc to interrupt)
⣤⣀⣀⣀⣀⣀⣀⣀ Percolating… (41s · ↓ 3.2k tokens · esc to interrupt)    (30 s in: the next verb)
✻ Percolated for 52s                                                 (the verb it wore last)
```

- **Every 30 seconds** (`VERB_ROTATION`). A quick answer keeps a single verb,
  so its summary names the one the user watched; a long agentic turn gets a
  fresh word every half minute, enough to say it is still going without
  pulling the eye off the reply streaming above it — the verb is the
  brightest text on the line. And 30 s is a whole number of shimmer sweeps
  (2 s each), so a swap always lands at the start of a sweep, with the band
  still off the text — the word changes under a quiet line, never mid-crest
  (`every_verb_swap_happens_with_the_shimmer_band_off_the_word`, which
  checks the outgoing verb's last frame, the swap frame and the next one, at
  every swap down the table).
- **The summary names the verb the user saw.** The rotation happens in
  `App::set_status_times`, which moves `verb` and `done_verb` together, and
  the boundary calls it once per draw and nowhere else — so the verb it set
  *is* the verb on screen. The summary reads `done_verb`, while its seconds
  come from the boundary's own end-of-turn clock: a turn that ends a few
  milliseconds past a rotation no frame drew still settles on the verb the
  last frame wore (`the_summary_names_the_verb_the_last_frame_drew`).
- **The walk starts somewhere random and continues across turns.** A
  session's first turn opens on a verb picked at random at startup (*The
  verb catalog* below). From there `App::verb_cursor` is always one past the
  last verb a line wore — `begin_stream` and every rotation move it — so the
  next turn opens on a fresh verb, never the one the summary above it just
  named, whichever way the turn ended (an interrupt or an error included,
  since the cursor moves with the line, not at a turn-end site).
- **Fixed verbs stay fixed.** A `!` shell's `Running…` (whose status line is
  hidden anyway) and a `/compact`'s `Compacting…` name an operation rather
  than a mood: their status carries `rotates_from: None`, so the clock never
  moves them on and they leave the walk where the last AI turn left it.
- **A task in progress** dresses the line in its `activeForm`
  (`docs/tools/task-tools.md`) — a phrase with no past tense the app could derive —
  so the summary keeps the turn's own verb, which rotates underneath and is
  back on the line the moment the task completes.
- **The agent session view** walks the same table on the agent's own clock
  (`ui::agent_view_status` reads `AgentRun::status_verb`). Its rotation rides
  the per-frame runtime injection (`App::set_agent_runtime` →
  `AgentRun::rotate_verb`), never the freeze the boundary applies as each
  agent event lands (`App::freeze_agent_runtime`, which pins the exact elapsed
  a settle records): only a drawn frame moves the verb, so the agent's
  `{verb} for Ns` summary names the verb its view showed. An agent's first
  turn opens on the session's own first verb (`AgentRun::with_first_verb`,
  given `App::first_status_verb` at the launch); a chat continuation opens
  one verb past the last, like a new main turn.
- **The `/spinner` picker's sample line** is a first turn's line, so it opens
  on the session's first verb and walks the table the same way while the
  user browses (`docs/screen/spinner.md`).
- **Old rollouts read as they were recorded.** Summaries written before the
  pairing (`Done`, `Finished`, `Completed`, `Wrapped up`, `Ready`) still load
  as their own statics (`session::LEGACY_DONE_VERBS`), and so do the past
  tenses of the verbs the catalog has since retired (`Worked`, `Generated`,
  `Computed`, `Synthesized` — `session::RETIRED_STATUS_VERBS`, see *The verb
  catalog*); a verb this build doesn't know at all loads as `Done`.

## The verb catalog

The line's word is there to give the wait some character, and for a long
time it did not have much. The table had ten entries and opened on
`Working…`, then `Generating…`, with `Computing…` and `Synthesizing…` further
down — words any progress bar prints — and the walk restarted at the top every
session, so the two blandest words were the two every session showed first.
Ten entries at one per 30 s also meant a long turn came back to `Generating…`
every five minutes.

`STATUS_VERBS` is now sixty verbs written for this app, and the rules a word
has to meet are each pinned by a test, so the next edit cannot quietly undo
them:

- **Character, never a process word.** No word a generic progress line could
  print — `Working`, `Generating`, `Processing`, `Computing`, `Thinking`,
  `Loading`, … (`no_status_verb_is_a_generic_process_word`). The strip says
  what the turn is *actually* doing elsewhere: a tool cell, the `● Thinking…`
  block, a task's activeForm.
- **Never a word the strip already means something by.** `Running…` is a
  command in flight, `Waiting…` a call queued behind it, `Thinking…` the
  model's reasoning, `Waiting for internet…` a lost connection, `Compacting…`
  a `/compact`. The status verb sits one row from all of them, so it may be
  none of their words (`no_status_verb_borrows_a_word_the_strip_already_means_something_by`,
  checked against the labels' own constants).
- **A regular verb.** The summary is the word's own past tense, so every
  entry pairs `-ing` with `-ed` on the same stem — no `Spinning`/`Spun`
  (`every_status_verb_pairs_with_its_own_past_tense`).
- **Short enough to read whole.** The `/spinner` preview walks the whole
  table while the user browses, so each word must fit an 80-column terminal's
  preview column with the clock at half an hour and `esc to interrupt)`
  intact (`every_verb_reads_whole_in_the_preview_on_a_standard_terminal`);
  the longest entries are twelve columns (`Overclocking`, `Unscrambling`).
- **Long enough not to repeat.** Sixty entries at one per `VERB_ROTATION`
  is half an hour of one turn before the line comes back to a word
  (`the_line_never_repeats_a_verb_inside_half_an_hour`).
- **How the summary reads, too.** A word is picked for its past tense as
  much as for its live form: `Spelunked for 3m 2s · 48k tokens` is fine, while
  anything that reads as idling (`Daydreaming`, `Dawdling`), trickery
  (`Scheming`, `Bamboozling`), damage (`Jamming` — the summary would say
  `Jammed`) or a security event (`Sniffing`, `Hacking`) is out: the line sits
  beside real commands and must never read as an alarm. Nothing collides with
  the receipt either — no `Caching`, whose `Cached for 12s · 3k tokens (2k
  cached)` would say one word twice in two senses.

**The order walks a handful of themes in turn** so neighbours differ: the
mascots (`Hatching`, `Sprouting`, `Skittering`, `Blooming`, `Glimmering`,
`Shimmering` — the last one the verb's own shimmer), the kitchen
(`Percolating`, `Simmering`, `Marinating`, `Fermenting`, …), the workshop
(`Tinkering`, `Whittling`, `Soldering`, `Tempering`, …), the expedition
(`Spelunking`, `Foraging`, `Sleuthing`, `Excavating`, …), the study
(`Pondering`, `Mulling`, `Cogitating`, `Noodling`, …), the alchemist's bench
(`Conjuring`, `Transmuting`, `Alchemizing`, `Divining`, …), the terminal
(`Grepping`, `Defragging`, `Overclocking`), the ranch (`Wrangling`,
`Herding`, `Galloping`) and the bandstand (`Riffing`, `Harmonizing`).

**A session opens on a random verb.** The table's first entry is
`Hatching`, after the default mascot, a crested hatchling
(`docs/screen/mascot.md`), but a session does not start there. Starting there made
`Hatching…` the one word every session's first turn, every agent's first
turn and the `/spinner` preview showed, launch after launch, which is the
monotony the catalog exists to end. So the boundary picks the session's
first verb at startup (`tui::bootstrap`: eight bytes from the OS entropy
source, `tui::host::random_bytes`, through the pure
`StatusVerb::opening_index`) and seeds the walk with it
(`App::seed_status_verbs`, the `App::seed_tips` pattern). A session's first
turn opens there, and so do every agent's first turn
(`AgentRun::with_first_verb`, given `App::first_status_verb` at the launch)
and the `/spinner` preview's sample line: one pick per session, shared, so
"the session's first verb" is one fact everywhere rather than three. The
order stays fixed; the random start only chooses where the walk begins, so
every verb still comes round before any repeats.

**Randomness stays at the boundary.** The pure core never draws a random
number: it takes the start as a seed, and an `App` nobody seeds (every unit
test) opens on the table's first entry, so the tests still know which word
each turn wears. `ALTER_ZERO_FIRST_VERB` pins the start for a run by name
(the verb's live form, in any case; a name the table does not hold is no
pin), which is how the smoke suite keeps its phases deterministic.

**What did not change.** `VERB_ROTATION` is still 30 s. The six verbs the
old table had that already had some character (`Pondering`, `Cooking`,
`Brewing`, `Crunching`, `Conjuring`, `Churning`) stay; the four it drops
restore from old rollouts by value (`session::RETIRED_STATUS_VERBS`). The
agent tree's `⎿ Working…` row is not a status verb — it is a subagent's
activity before its first call (`docs/agents/agent-tool.md`) — and is unchanged.

**The smoke suite follows the table, never the reverse.** `SUMMARY_RE` (in
`scripts/smoke/lib.sh` and the three standalone scripts) names every past
tense, `SUMMARY_TURN1`…`3` a launch's first three, and `VERB_TURN1` the live
word a launch, an agent and the `/spinner` preview open on (the phases that
find the status line by its word write `"${VERB_TURN1}…"`). They hold only
because `lib.sh` exports `ALTER_ZERO_FIRST_VERB="$VERB_TURN1"` (and spells it
out in every launch string), pinning the suite's walk to the table's first
entry. All of it is pinned by
`the_smoke_scripts_summary_patterns_follow_the_verb_table`, which names the
exact line to paste when the table changes.

## The shimmer wave (ported from openai/codex)

The verb (`Hatching…`) renders one **bold span per char**, colours from
`ui::shimmer_spans` — a faithful port of codex `tui/src/shimmer.rs`:

- a raised-cosine brightness band (`t = ½(1 + cos(π·dist/5))`, half-width 5
  chars) sweeps the text once per **2 s**, with 10 chars of off-text padding on
  each side so it slides on and off the ends;
- each char blends from its **resting colour** toward the theme's `text`
  colour by `t · 0.9`. Codex rests the verb on grey (`#888888`), which this
  line wore until the verb took the page titles' dress: now each char rests
  on `status_verb_color(col, total)` — the banner gradient
  (`header_gradient_at`, the one wash the mascot and every page title wear)
  at the char's display column across the verb's own width, the same keying
  `page_title_spans` uses, so between crests (most of the sweep) the verb is
  char-for-char what a `/mcp` or `/skills` title looks like, in whichever
  theme is active (`the_status_verb_rests_in_the_page_titles_dress_in_every_theme`).
  The crest still lifts each char toward the text colour, so the wave reads
  as a glint passing over coloured text. A task's activeForm is the verb too
  and wears the same dress; the offline verb keeps its warning amber, and
  the spinner before it takes the same one (`docs/llm/offline.md`), so a
  waiting line is told apart from an ordinary one by colour;
- codex reads a process-start clock inside the renderer; our port stays **pure**
  by deriving the phase from the boundary-supplied `TurnStatus::elapsed`
  (sub-second resolution), so tests pin the wave at exact phases;
- codex animates by re-arming a frame from its widget every 32 ms; our loop does
  the same from the draw branch while `App::turn_active()` (replacing the earlier
  1 s ticker — the seconds now also advance from these frames).

The `SHIMMER_*` constants (base/highlight colours, sweep, padding, band width,
max blend) live with the other styling consts in `ui/theme.rs`.

**One other caller.** The thinking stream's live `● Thinking…` header wears the
same wave (`docs/rendering/thinking-stream.md`), sweeping against the frame pulse rather
than the turn's elapsed. It goes through `ui::shimmer_spans_from`, which takes
the **resting** colour — `shimmer_spans` is that with codex's grey base. The
header passes a near-white floor instead, because grey-at-rest is right for a
metric and wrong for a header. Either way the spans are **live-only**: each
carries a colour sampled from one frame, so committing them to scrollback would
freeze the sweep mid-stride forever.

## The spinner

The line opens with a **spinner** (codex has no equivalent — it shimmers a
static `•`): the frame `ui::spinner::spinner_spans` draws for the session's
style at `TurnStatus::elapsed`, the same phase the shimmer reads, on the same
32 ms draw re-arm. It ends in the separator space before the verb and keeps
one width across its frames, so the verb never shifts as it moves.

`/spinner` (`docs/screen/spinner.md`) picks the style among nine, from a
picker whose rows and preview animate live, and persists it in
`spinner.json`. The strip builds its status row through
`ui::styled_status_line(status, verb, spinner, width)` for `App::spinner()`
(main turn and agent session view alike); `status_line` /
`status_line_with_verb` are its **default** case, the `gravity` ball, which is
what a session with no saved choice opens with.

## The pre-stream pause (dummy backend)

`DummyAi` waits `STARTUP_DELAY` (3s) before playing back its first event, so the
status indicator is visibly working before any reply text — the point of the
pause is to show it off. The wait is an interruptible `nap` (an Esc during it
reaps the thread at once and streams nothing). The delay is configurable
(`DummyAi::with_startup_delay`); `main.rs` reads `ALTER_ZERO_STARTUP_DELAY_MS`
(so the smoke test runs short and one phase long), defaulting to `STARTUP_DELAY`.
Its twin, `ALTER_ZERO_CHUNK_DELAY_MS` (`DummyAi::with_chunk_delay`), sets the
pause after every streamed piece — `CHUNK_DELAY`, 45 ms, by default — which is
how the offline backend mimics a model streaming a few tokens a second
(`docs/architecture/slow-stream.md`).
A real backend's own first-token latency plays the same role. During the pause
the strip is **status + gap only** — no preview row is reserved (`preview_rows`
is 0 while the reply buffer is empty and no tool runs), so the status sits
one blank below the committed user message, with no stray empty line above it
(the "don't preserve a line" fix; codex reserves no empty preview row either —
see *Strip geometry*).

## Thinking in the dummy backend

`StreamEvent::ThinkingStart` / `ThinkingEnd` are emitted by `DummyAi` after the
first text segment (so the demo shows `↓ tokens · Thinking for Ns`), with
`DUMMY_THINKING` streamed word-by-word as `StreamEvent::ThinkingChunk`s in
between — one `THINK_CHUNK_DELAY` pause per event, so the timer is visible and
the token tally keeps ticking through the phase (a real API's reasoning
deltas; the text is counted via `App::push_thinking`, which also feeds the
thinking stream's live block when a phase is open — `docs/rendering/thinking-stream.md`).
The loop maps the pair to `thinking_start = Some(now)` / `None`; the thinking
*seconds* reach the status only through `set_status_times`.

## Tool-call generation in the dummy backend

The same demo trick covers the model *generating* a tool call. Before each
scripted batch, `DummyAi` streams a few `StreamEvent::ToolCallDelta` pieces
(`DUMMY_READ_CALL` / `DUMMY_BASH_CALL` — the `name`, then JSON `arguments`
pieces, each under its call's slot): the naming piece pauses one
`THINK_CHUNK_DELAY`, each argument piece one chunk delay, so the token tally
visibly ticks while the call is produced — just like reasoning. The loop
counts them via `App::push_tool_call_fragment`; none of these calls preview
anything. The file-change demo's `write` is the exception: it is generated
from its real arguments in token-sized pieces, so the file streams into its
cell (`docs/tools/write-streaming.md`). A real backend surfaces the same events
straight from its streamed `tool_calls` deltas (`openai::Delta::tool_calls`),
ahead of the round's batch.

## Testing

- `app`: every status verb pairs with its own past tense and appears once; the
  summary is the past tense of the verb the line wore; the verb moves on every
  30 s and wraps the table; the summary names the verb the last frame drew,
  even past a rotation no frame drew; the next turn opens one verb past the
  last shown, an interrupted one's included; fixed-verb turns (`!` shell,
  `/compact`) never rotate nor move the walk; an agent session view's verb
  rotates with the agent's runtime, its summary names the verb its view wore,
  an event's runtime freeze never moves it, and a chat continuation opens one
  verb on; `count_user_input` adds the input tokens with
  `↑` (no-op when idle) and the first chunk flips the arrow back to `↓`; tokens
  accumulate (`↓`) and survive a tool (`↑`, not reset); thinking chunks grow the
  tally (`↓`) without touching the reply buffer; `end_turn` records the summary
  and clears status; `fail_stream` clears status; `interrupt_turn` hands back a
  receipt over the tally the line showed, the frames' tokens apart from the
  estimated rest (`docs/input/interrupt.md`); `set_status_times` writes the
  boundary durations.
- `ui`: `format_elapsed` buckets (bare seconds under a minute, `{m}m {s}s`
  under an hour, `{h}h {m}m` past one) and that `status_line`/`summary_lines`
  humanize a long elapsed / thinking / done time through it; `status_line` for
  each phase (no tokens at 0; `↓`/`↑`; `Thinking for`);
  the offline verb outranks a task verb and rests on the warning amber, the
  spinner before it waits in the same amber whatever its style, the
  `offline for` clause and the row under the line (`docs/llm/offline.md`);
  `preview_rows` is 0 on the pre-stream pause, so `live_height` reserves
  no preview row and `render_live` draws the status as the strip's top row (with
  `↑` tokens, no reserved blank above it); `live_layout` tiles the four areas for
  every `(streaming, has_preview)` combination;
  the default line opens with the gravity track at every phase, and every
  style one space before the verb (each style's own frames are
  `ui/tests/spinner.rs`, `docs/screen/spinner.md` *Tests*); the verb
  per-char bold spans resting in the page titles' gradient in every theme, the
  metrics dim, the thinking clause purple and every separator dim beside a
  coloured clause; the wave's crest lifts its char
  toward the highlight, off-band chars sit at rest, and the crest moves as
  `elapsed` advances; every verb swap happens with the band off the word — the
  outgoing verb's last frame, the swap and the next frame, at every swap down
  the table (the rotation is a whole number of sweeps); the `/spinner`
  preview walks the verbs like a
  first turn; `summary_lines` is one line, dim from its mark on in
  every theme, a wrapped one hangs under its words and loses none of them, and
  the `sparkle` is never as dim as that mark; the strip stacks preview / gap /
  status / gap above the box; `conversation` / `transcript` render a `Summary`.
- `stream`: `turn_events` emits a paired `ThinkingStart`/`ThinkingEnd` with
  `ThinkingChunk`s strictly inside the pair; chunks still reconstruct the reply;
  `DummyAi` waits the startup delay before the first chunk (a short delay in the
  test), and a cancel during the wait streams nothing.
- `session`: every status verb's past tense round-trips; a legacy summary verb
  (`Finished`, `Wrapped up`, …) loads as recorded; an unknown one as `Done`.
- `src/tui/` (smoke): the live line shows `tokens` while streaming with a blank
  gap row between it and the box, and a committed summary after the turn
  settles. A phase that waits for *a* turn to settle matches
  `scripts/smoke/lib.sh`'s `SUMMARY_RE` — the mark, then any past tense in the
  table — or counts summaries (`wait_summaries`/`count_summaries`), whatever
  verbs they wear, since a turn past 30 s ends on a later verb than it opened on; only
  the phases that tell turns apart on one screen name a turn's own verb
  (`SUMMARY_TURN1`…`3`). `the_smoke_scripts_summary_patterns_follow_the_verb_table`
  pins all of them to `STATUS_VERBS` (`docs/testing/smoke.md`). Phase 20 (longer startup delay): mid-pause the status shows
  `↑ N tokens` with no reply text, then the reply streams with the arrow `↓`.

## …and on a terminal too short for it

Past the preview slot, `live_layout` starves the strip itself, and the status
row was simply not painted — the spinner, the elapsed and the token tally gone
with it. It freezes into the terminal's real scrollback now, like every other
strip row the region cannot show (`docs/architecture/strip-flow.md`).
