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
  diff fast path (a keystroke still ships only changed cells). A commit
  can also leave part of the region untouched. When the new live region
  equals the old one minus exactly the rows just committed at its top,
  `write_above_chunk` discards those rows from `prev` and diffs the rest.
  A reply settling in its preview slot can then change the status while
  leaving the draft alone. A scroll or any other geometry still requires
  a full paint.
- **`reflow` paints the live region too.** It takes the render closure + `App`
  (like `draw`) and brackets the whole rebuild — the empty-tail clear, seating
  the viewport at the top, `write_above(tail)`, and the live-region paint at
  the final viewport — in one synchronized update. Stale `pending`
  lines are dropped first. Both the main and agent views regenerate them
  from history and the current reply buffer. `rebuild_tail` resets the
  renderer, commits the stable rows at the new width and fits history in
  the remaining budget. The preview can now tail-follow a shorter terminal
  without briefly losing the earlier rows. Phase 207 reads the first
  synchronized update containing the purge to catch that one-frame gap.
  An ordinary main-view Ctrl+O return needs only a draw.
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
now repainted **in place** and
`paint_frame` blanks only the rows the previous region left below the new
one, so no frame ever holds a boxless state, bracketed or not. Phase 121 pins
the count of region clears at zero.

## Known divergences from codex

- Codex wraps pending lines itself (`HistoryLineWrapPolicy`, hyperlink-aware)
  and scrolls with margin regions where supported; our `write_above` keeps the
  simpler ratatui portable scroll math we already had.
- Codex *does* rebuild scrollback on resize — it purges the screen + scrollback
  and replays the transcript (`clear_terminal_for_resize_replay` +
  `reflow_transcript_now`), which our `ReflowClear::Purge` mode now mirrors (see
  `docs/architecture/design.md`). What has no codex counterpart is the **atomic-frame**
  treatment: our `reflow` is homegrown and wraps the purge + rebuild in one
  synchronized update, where codex reflows without that framing.
- No zellij special-casing (codex's `InsertHistoryMode::ZellijRaw`).

## Testing

`term.rs`/`main.rs` are the I/O boundary (no unit tests — `scripts/smoke.sh`).
A note on *how* this is testable: `tmux capture-pane` reads tmux's **grid**,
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
- **Phase 94** captures both directions of Ctrl+O and checks for the screen
  switch and the destination text in that order inside the same update.
  In a Linux tmux run with frames up to 75 KB, all 24 entries and 24
  returns originally fell outside synchronized updates. All 48 now fall
  inside them.
- All existing phases (streaming bottom-pin, resize, overlay round-trips,
  interrupt, queue flushes, `/clear`) exercise the deferred-flush ordering
  end to end — they prove the queued lines land, in order, with the box
  seated correctly.
