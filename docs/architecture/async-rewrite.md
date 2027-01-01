# Async runtime rewrite (codex-style)

The event loop is built on **tokio** with a `select!` over five sources (input,
reply, draw ticks, `@` file-search results — `docs/input/file-search.md` — and
finished Ctrl+V clipboard reads — `docs/input/image-paste.md`), mirroring how
openai/codex drives its TUI. This replaces the previous synchronous
`event::poll` + drain loop. The *render* path (`term.rs`: diff + synchronized
update) is unchanged — only how input/stream/redraw are scheduled changed.

## Why

Codex achieves a very responsive TUI with: cell-diffing, synchronized frames,
a 120 fps frame scheduler that coalesces redraw requests, a paste-burst
detector, and round-robin fairness between input and draw. The first two were
already in this codebase; this change ports the rest.

> Note: for *typing latency* on this app the win is marginal (already ~1 ms,
> dominated by terminal I/O). This rewrite is for architectural fidelity to
> codex, chosen deliberately.

## Pieces

- **`frame.rs`** — `FrameRateLimiter` (`MIN_FRAME_INTERVAL = 8.333 ms` = 120 fps)
  with a pure `clamp_deadline` (never emit sooner than the floor past the last
  frame) and `soonest` (fold a new request into the pending deadline, keeping
  the earliest). A thin async `run_scheduler` task receives requested deadlines
  on an mpsc channel, coalesces + rate-limits them, sleeps until due, then sends
  one draw tick. `FrameRequester` is the cloneable send handle
  (`schedule_frame` / `schedule_frame_in`, and `schedule_input_frame` for a
  key press or a paste, whose frame is not held to the floor —
  `docs/performance/input-latency.md`). Pure parts are unit-tested; the async task is
  covered by `smoke.sh`.

  A tick does not say who asked for it, and one kind of asker wants less
  than a frame: the banner mascot, whose pose is the only thing that can
  have changed when nothing else asked. So the requester **counts** its
  requests — all but `schedule_banner_frame_in`, the mascot's — and the
  loop's `FrameLedger` reads the count as each frame begins: unmoved since
  the frame before began, the frame is the banner's alone and repaints the
  banner's cells without rendering the live region
  (`docs/screen/mascot-animation.md` *A frame of its own*). Everything else that
  re-arms itself asks while a frame is drawn, which moves the count, so a
  frame anything else wanted stays a whole one.

- **`paste.rs`** — `PasteBurst`, a pure state machine: characters arriving within
  `BURST_CHAR_INTERVAL` (8 ms) of each other are a *burst* once `BURST_MIN_CHARS`
  (3) accumulate. The loop uses this to coalesce a paste/fast-type run into a
  single scheduled frame instead of one per char. Unit-tested with injected
  `Instant`s.

- **`stream/`** — `StreamEvent` now travels a `tokio::sync::mpsc::Unbounded`
  channel. The backend still runs on a plain `std::thread` that *only sends*
  (tokio's unbounded `send` is sync, callable off-runtime), preserving "the
  backend never reads stdin".

- **`main.rs` + `src/tui/`** — `#[tokio::main(flavor = "current_thread")]`. After
  the (sync) viewport init queries the cursor, an `EventStream` becomes the sole
  stdin reader. The loop lives in `tui::event_loop::run`, one handler call per
  branch on the `Session` that holds the loop's state (`docs/architecture/module-layout.md`):

  ```text
  tokio::select! {
    Some(Ok(ev)) = events.next()      => on_key / resize → schedule_frame
    Some(se)     = reply_rx.recv()    => stream event   → (commit) + schedule_frame
    Some(())     = draw_rx.recv()     => render current view
    Some(res)    = file_rx.recv()     => @ file-search results → set_file_matches
  }
  ```

  (The fourth branch arrived with the `@` file picker — its background worker
  answers ranked matches on a tokio channel the loop can `select!` on; see
  `docs/input/file-search.md`.)

  `schedule_frame()` after every state change requests a redraw; the scheduler
  emits a coalesced tick that drives the actual paint. `insert_before` queues its
  lines and `set_view_height` adjusts the tracked geometry inline; the tick then
  writes the queued lines *and* repaints the live region in one synchronized
  frame (the flicker fix — `docs/architecture/flicker.md`).

## Invariant 1, restated

The previous "only the main thread reads stdin" becomes: **the `EventStream` is
the sole stdin reader, created *after* the init cursor-position query; the reply
backend only ever sends on its channel.** The reason is unchanged — a second
stdin reader would steal the cursor-position (DSR) reply. `init()` queries the
cursor once, synchronously, before the `EventStream` exists; `insert_before`
tracks the viewport row itself and never queries.

## Fairness

`tokio::select!` polls its branches in a randomized order each iteration, and
for a long time that was the loop's whole fairness policy — the effect codex
gets from its explicit round-robin `poll_draw_first` toggle. It is fair
between sources that are each ready now and then. Against a reply channel
that always has an event ready it gave a due draw tick one poll in fourteen,
so a fast stream held the frame that shows a keystroke behind a dozen more of
its own events.

The loop now polls **input first and the draw tick second** (`biased`), and
only the remaining sources — the reply, the workers, the shells, the
subagents — are chosen at random among themselves, by `next_wake`'s own
`select!`. Neither of the first two can crowd the rest out: keys arrive at a
person's pace, and the scheduler emits at most one frame per floor plus one
per run of keys handled together. See `docs/performance/input-latency.md`.
Between those and the rest comes a timer that is armed only behind a rebuilt
screen, for the next slice of its scrollback; its pace leaves the sources below
it their turn (`docs/architecture/scrollback-refill.md`).
