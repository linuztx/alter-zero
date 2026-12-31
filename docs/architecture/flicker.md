# Flicker-free rendering — scrollback commits join the draw frame

Date: 2026-06-11

## The symptom

While a reply streams, the live region (input box + footer, plus the streaming
strip) **blinks**: every time a finished line commits to scrollback the box
vanishes for a few milliseconds and reappears on the next draw tick. A byte
trace of one pre-fix streaming turn shows why: **14 of 14** live-region clears
(`ESC[J`) were written *outside* any synchronized-update block, each followed
by its box repaint on a separate, later flush — a presentable boxless state
every time a line committed; at a 60 Hz terminal refresh that is a visible
blink every couple of seconds.

## Diagnosis — three windows where a flushed frame lacks the live region

The project already had two anti-flicker layers: `term::draw` brackets the
live-region repaint in a synchronized update (BSU/ESU, DEC mode 2026), and a
kept `prev` buffer diffs still frames so a keystroke ships a couple of cells.
Both only cover the *draw* path. The gaps:

1. **Streaming commits.** `insert_before` performed its terminal I/O
   immediately, outside any synchronized update: scroll the screen up, draw the
   committed lines, then **clear the live region** (`ClearType::AfterCursor`
   from the viewport top — the box, queue rows, and footer all blank), each
   step flushed. The box repaint then waited for the next coalesced draw tick
   (0–8.3 ms at the 120 fps cap, plus terminal refresh). Every committed line
   blinked the region; the mid-insert states (screen scrolled, lines not yet
   drawn) could tear; and the hardware cursor — never hidden, and outside any
   BSU — visibly hopped around the screen as the insert wrote.
2. **Reflow** (resize, Ctrl+O return, `/clear`): same shape — `reflow` rewrote
   the screen and left the live region cleared, the box repainted a tick later.
3. **Ctrl+O enter**: `enter_overlay` cleared the alternate screen and the first
   overlay paint came a tick later — a black flash.

## What codex does (ported from `/tmp/codex/codex-rs/tui`)

- `Tui::insert_history_lines` does **no terminal I/O**: it appends to
  `pending_history_lines` and schedules a frame (`tui.rs`).
- `Tui::draw` performs *everything* inside **one** synchronized update
  (`stdout().sync_update(..)` — crossterm's `SynchronizedUpdate`, the same
  BSU/ESU pair): re-pin the viewport, `flush_pending_history_lines` (the real
  scrollback writes, via `insert_history.rs`), then the live-region
  `terminal.draw`. One atomic frame — the terminal never displays the
  "history written, box missing" intermediate state, and the cursor's travels
  during insertion are invisible (`insert_history_lines` is deliberately
  "cursor-position-neutral").
- The synchronized update also makes the cursor handling safe: nothing needs
  to be hidden/shown around the writes because no intermediate state is ever
  presented.

## The port

`term::InlineViewport` adopts codex's pending-lines model; the public call
shape in `main.rs` barely changes.

- **`insert_before(lines)` queues.** It appends to a new
  `InlineViewport::pending` buffer and returns — infallible now (the I/O moved
  into the frame). Every existing caller already schedules a frame after it.
  The old body (ratatui's portable insert-before scroll math, with the
  tmux-safe draw-then-clear ordering) survives as the private `write_above`.
- **`draw` flushes the queue inside its frame.** The existing BSU/ESU bracket
  now contains: `flush_pending` (write the queued lines above the viewport —
  the region's rows are left stale, to be overwritten in place; see *The
  commit clear — retired* below), then re-pin, render, and repaint the live
  region, then place the cursor — one flush at the end. Scrollback growth and
  the box repaint land as a single atomic update; there is no longer any
  flushed state without the box. Frames with nothing pending keep the `prev`
  diff fast path (a keystroke still ships only changed cells).
- **`reflow` paints the live region too.** It takes the render closure + `App`
  (like `draw`) and brackets the whole rebuild — the empty-tail clear, seating
  the viewport at the top, `write_above(tail)`, and the live-region paint at
  the final viewport — in one synchronized update. A resize repaint or Ctrl+O
  return is now a single atomic frame including the box. Stale `pending`
  lines are dropped first: everything queued is regenerated from `history`,
  and from the buffer of a reply still streaming (*A rebuild writes the reply
  too*, below), so flushing them too would duplicate.
- **`restore` flushes leftovers.** A quit can land between queueing and the
  next tick (e.g. a notice, then an instant Ctrl+C); `restore` writes any
  pending lines before leaving raw mode so committed content is never lost.
- **Switch screens inside the destination frame.** `enter_overlay` and
  `exit_overlay` record the direction. The first `draw_overlay` switches
  and clears inside the synchronized update. The return's `draw` (or
  `reflow` after a resize) switches back inside its own update, which is
  always written: the switch drops `prev`, so that frame never reads as one
  the screen already shows (`docs/performance/idle-cpu.md`). This keeps
  an empty alternate screen and a stale inline screen out of view even
  when the paint spans several writes.
- `paint_frame` queues `Show` instead of ratatui's `show_cursor` (which
  `execute!`s — an extra mid-frame flush).

  That sentence was the intent for a long time before it was true. The
  cursor move right above that `Show` went through ratatui's
  `set_cursor_position`, which `execute!`s too, as does the `append_lines`
  a scroll used — so the paint went out in one write and the `Show` with
  the end of the synchronized update in a second, and a frame that scrolled
  wrote the scroll ahead of the repaint it made room for. And std's
  `Stdout`, which the frame was written to, is a line writer over a 1 KB
  buffer: it writes at every newline and whenever it fills. The frame paths
  now queue their moves, scrolls and clears (`InlineViewport::queue_cursor`),
  and the viewport writes through `term::output::FrameWriter`, which holds a
  frame until the flush and hands it to the terminal in one `write`
  (`docs/performance/input-latency.md` *A frame was several writes*).

## Cursor visibility — the kitty cursor-trail refinement

Date: 2026-07-09

The synchronized update stops the terminal from *presenting* a torn or boxless
intermediate frame, but it does **not** stop a terminal that animates cursor
motion (kitty's `cursor_trail`) from streaking. That animation is driven by the
cursor's *logical* position: a frame that homes the cursor to the top
(`clear_scrollback_and_screen`'s `ESC[H` on a resize / `/clear`) or scrolls it
(`write_above` on a scrollback commit) and only re-seats it on the prompt at the
end still moved a **shown** cursor from the prompt → the top → back, so kitty
draws a trail down from the top even though every byte rode one BSU/ESU frame.
This is the "cursor animation starts on top, not from the text area" report.

So the earlier "nothing needs to be hidden/shown around the writes" holds only
for *tearing*, not for cursor-trail. The frame now also **hides the cursor for
its whole body** and shows it only at the final prompt seat — codex's rule that
the cursor is only ever *shown* where it comes to rest:

- `draw` and `reflow` queue `Hide` immediately after `BeginSynchronizedUpdate`,
  before any `flush_pending` / `write_above` scroll, `clear_scrollback_and_screen`
  home, or cell blit. `paint_frame` queues the matching `Show` after positioning
  the cursor, so it reappears only at the prompt, never mid-flight. A frame
  the screen already shows queues none of it, since it is not written at all
  (`docs/performance/idle-cpu.md`).
- The first `draw_overlay` hides the cursor **before** the alt-screen switch
  and hides it again after the switch in case the terminal reset visibility.
  The overlay keeps it hidden until the inline paint puts it back on the prompt.
- Hiding costs nothing on a plain terminal: the Hide + Show land in the same
  synchronized update, so the cursor simply reappears at the prompt with no
  visible flicker (the same hide-then-show-at-rest dance ratatui does per draw).
  The mid-stream "cursor stays visible on the prompt row" behaviour is
  unchanged — between frames it is shown, on the prompt, exactly as before.

### Why deferral is safe (ordering)

- `set_view_height` mutates the *tracked* height immediately, so queued lines
  flush with the latest height — the `StreamDone` "reseat to idle before the
  final inserts" dance still works, and now applies to every line in the
  batch (strictly less over-scroll than inserting at the stale strip height).
- Pending lines only accumulate in the conversation view (the overlay defers
  commits by design — invariant 4), and only `draw`/`reflow`/`restore` flush
  them — never `draw_overlay` — so queued lines can never be written into the
  alternate screen.
- Pending lines are always the newest content, so `reflow`'s
  regenerate-from-history covers them; dropping the queue there loses nothing.
- Every queueing path schedules a frame already; `restore` is the backstop.

## The commit clear — retired (2026-09-20)

`write_above` kept one more step from ratatui's `insert_before`: after the
scroll and the committed rows, an `ESC[J` blanking the live region for the
repaint that followed in the same frame. Inside the synchronized update it is
never presented — Phase 15's rule — but a terminal that honours no mode 2026
renders whatever it has parsed when its refresh comes due, and a commit frame
of a few KB can straddle a pty read with the clear in the first half: a
presented frame with no box, once per committed line. A slow model makes that
a blink a second (`docs/architecture/slow-stream.md`, which measured it). The region is
now repainted **in place** — the blit overwrites every cell — and
`paint_frame` blanks only the rows the previous region left below the new
one, so no frame ever holds a boxless state, bracketed or not. Phase 121 pins
the count of region clears at zero.

## The box is never rewritten (2026-12-25)

Everything above keeps a torn frame from being *presented*, and leans on the
synchronized update to do it. A terminal without mode 2026, or a relay in
between that drops it, draws as it reads, and the middle of a commit frame
was bad. Room for a committed line came from scrolling the **whole screen**
up a row and painting the region over whatever that left, so for every line
the composer jumped up a row and was then rewritten from its top rule down.
Cut the frame anywhere and the box is half where it was and half where it
belongs.

A model that says a sentence, calls a tool and says the next commits a line
or two every few frames. Recorded at 87×32 and replayed through a terminal
emulator an escape at a time, asking after each one whether the composer is
on the screen whole, in one place:

| a turn of | frames | that broke the box | bytes |
| --- | --- | --- | --- |
| sentences between tool calls | 82 → 79 | 18 → 0 | 47 KB → 16 KB |
| the same with the thinking shown | 135 → 136 | 20 → 0 | 77 KB → 31 KB |
| a markdown reply | 78 → 77 | 24 → 0 | 69 KB → 22 KB |

So the rows are not written again to move them. The terminal **shifts** them
(`term::moves`):

- **The conversation scrolls inside margins** that end where the region
  starts: `ESC[1;{m}r`, newlines on the margin's last row, `ESC[r`. Margins
  whose top is the screen's own first row still feed the scrollback, so what
  leaves them is kept, and the rows under them do not move.
- **A region with room under it is pushed down whole** by inserting rows
  above it (`ESC[{n}L`), and pulled up by deleting them (`ESC[{n}M`).
- **A region that changes height parts at a seam.** The strip grows over the
  box, a draft wraps in the middle of it and a band opens under it: in each,
  the rows above the change go with the conversation and the ones under it
  with the box. `moves::parting` picks the seam that leaves the most rows
  reading as they already do.
- **What is left to write is a diff.** `Moves::carry` says what the region's
  rows show once they have moved, and the paint is a `Buffer::diff` against
  that. `prev` used to be dropped by every commit, since the rows under it had
  gone; now it goes with them, and a commit frame writes its lines, the
  status line's few cells and nothing of the box.

`Moves::plan` is one piece of arithmetic over the old region, the rows to
commit and the new height, and it covers every case the whole-screen path
does: a strip that settles into the rows it commits, a commit taller than the
screen, one that runs out of room half way. A frame goes the old way when

- the screen isn't known to hold the last painted region: the first frame, the
  return from an overlay, a purge rebuild;
- the region leaves a single row above it, since margins take two;
- a **sixel or iTerm2 picture** may be on the screen. Those are pixels over
  the cells, and terminals disagree on whether they go along with rows that
  move inside margins. A kitty picture is placeholder characters and a
  half-block one plain cells, so both move like text;
- the terminal is **Zellij** (`ZELLIJ` is set), which keeps only what the
  whole screen scrolls. `ALTER_ZERO_SCROLL_MARGINS=0` says the same of any
  other terminal whose scrollback turns out to miss rows, and `=1` overrides
  the check.

**A committed row stops at its last cell** where it lands on a row known to be
blank: the ones just opened, scrolled up or purged. That is a good part of
the bytes saved, and it is what a copy out of the scrollback shows: a row
written to the edge brings the spaces that filled it along. A row written
over one the strip gave up is still written whole, having something to cover,
and a message's bubble reaches the edge as before, its ground being no blank.

**A blank between two words wears its neighbour's ink** (`term::ink_blanks`).
It shows none of its own, and changing colour for it cost two escapes: a
quarter of what a rebuilt conversation writes (`docs/input/backtrack.md` *What a
rewind costs*). A rewind also writes its last screenful as a frame ahead of the
rebuild, which then leaves the screen as it found it.

## A rebuild writes the reply too (2026-12-26)

A purge takes a streaming reply's committed rows with the rest of the
scrollback, and no history holds them yet. The rebuild used to leave them for
the draw after it: for one frame the screen had the conversation, the strip's
few rows of the reply and nothing of what stood between, and it did at every
step of a dragged window edge. Resized to 72×12 in a reply of twenty list items
and a paragraph of 120 words, the frame that purged held 24 of those 140
pieces. Under a page too tall for its window the rest stayed out until the page
closed, since commits wait there (`docs/architecture/view-flow.md`).

`ui::repaint_tail` now writes them under the history it renders, inside the
same synchronized frame, for the main conversation and an agent's session view
alike (`Session::reflow_transcript` is the half they share). The tail is built
first and the strip measured after it: with the whole reply still unwritten the
strip was as tall as the screen allowed, and shrank a frame later.

A first `StreamRender::commit` of the text so far is not enough. A paragraph is
one source line, and a line whose end is unsettled, by a `**` not yet closed or
a word that may become a URL, is withheld whole
(`docs/rendering/markdown.md`). The stream had written the paragraph's first
rows before that marker came; a render that meets the text there for the first
time writes none of them, and all 120 words of the example were gone again. So
the render remembers how much of the text it had when its last line was last
settled, and `StreamRender::recommit` takes the text in two steps, as far as
that and then the rest, which is how it streamed.

## Known divergences from codex

- Codex wraps pending lines itself (`HistoryLineWrapPolicy`, hyperlink-aware);
  ours are wrapped by `ui` before they are queued. Both write them inside
  margins and leave the viewport's rows alone. Codex moves the viewport only
  as a whole; a frame that commits lines *and* changes the region's height is
  one plan here (*The box is never rewritten*).
- Codex *does* rebuild scrollback on resize — it purges the screen + scrollback
  and replays the transcript (`clear_terminal_for_resize_replay` +
  `reflow_transcript_now`), which our `ReflowClear::Purge` mode now mirrors (see
  `docs/architecture/design.md`). What has no codex counterpart is the **atomic-frame**
  treatment: our `reflow` is homegrown and wraps the purge + rebuild in one
  synchronized update, where codex reflows without that framing.
- In Zellij codex writes the lines raw (`InsertHistoryMode::ZellijRaw`); ours
  scroll the whole screen, as every terminal's did before.

## Testing

`term.rs`/`main.rs` are the I/O boundary (no unit tests — `scripts/smoke.sh`).
The moves are the exception, since what they are for can be asked of a
terminal emulator and not of tmux: `term::moves` runs a real
`InlineViewport` into one (`vt100`, which is given a scrollback for the rows
that leave through margins) and looks at the screen after every escape.

- `no_frame_of_a_turn_ever_breaks_the_box`: random turns of commits, strips
  that grow and settle and screenfuls at once, with the box whole, once, in
  every state between two escapes.
- `moving_the_rows_leaves_what_scrolling_the_whole_screen_does`: the same
  kind of turn drawn both ways, on screens from two rows up, with the box
  growing too and a banner in motion above it. The screen, the scrollback,
  the cursor and the tracked region must come out equal after every frame.
- The plan, the seam and the carried rows are asserted by themselves, and
  the ways out (a picture over the cells, Zellij, the variable) each have a
  test.

A note on *how* the rest is testable: `tmux capture-pane` reads tmux's **grid**,
which mutates as bytes parse — synchronized updates protect what a terminal
*presents*, not what a mid-parse capture samples. So capture sampling cannot
distinguish a harmless in-frame transient from a genuinely flushed blank frame
(a hammer probe still catches ~0.4% boxless grid states post-fix). The guard
asserts at the **byte level** instead, where the property is exact:

- **Phase 15** records the raw output stream of a whole streaming turn
  (`tmux pipe-pane`) and walks it: every `ESC[J` live-region clear must sit
  between `ESC[?2026h` and `ESC[?2026l`, so a terminal honouring mode 2026
  can never present the boxless intermediate state. Deterministic in both
  directions — the pre-fix build recorded **14/14 clears outside** any sync
  block; the fix records **0 outside** (and fewer clears overall, since a
  frame batches its commits). The recording closes before the quit:
  `restore`'s teardown clear is legitimately unbracketed.
- **Phase 34** records the raw output stream across a resize (`tmux pipe-pane`,
  like Phase 15) and walks it: the reflow must emit a cursor Hide (`ESC[?25l`)
  **before** it homes/clears the screen (`ESC[H` / `ESC[2J` / `ESC[3J`) and a
  Show (`ESC[?25h`) after — the byte-level proof of the cursor-trail refinement.
  Deterministic in both directions: the pre-fix build recorded **0 hides** in
  the resize frame (`scripts/cursor_hide_check.sh` is the standalone Red→Green
  probe), the fix records the Hide before the first home/clear.
- **Phase 208** runs the demo's turn of thoughts, replies and tool calls in a
  24-row pane and holds the box to three things: its rule is written no more
  often than it changes, which is never (the build before the margins wrote it
  38 times), its footer only ever moves down, and what the terminal kept is row
  for row the same turn in a pane so tall that nothing scrolled, since rows that
  leave through a margin are the ones a terminal could drop on the way.
- **Phase 212** stops a reply under a list, in a wrapped paragraph whose last
  words have just opened a `**`, shrinks the window and reads the frame that
  purged: all of the reply's 140 marks have to be in it, once each.
- **Phase 94** captures both directions of Ctrl+O and checks for the screen
  switch and the destination text in that order inside the same update.
  In a Linux tmux run with frames up to 75 KB, all 24 entries and 24
  returns originally fell outside synchronized updates. All 48 now fall
  inside them.
- All existing phases (streaming bottom-pin, resize, overlay round-trips,
  interrupt, queue flushes, `/clear`) exercise the deferred-flush ordering
  end to end — they prove the queued lines land, in order, with the box
  seated correctly.
