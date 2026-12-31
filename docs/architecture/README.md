# Architecture

How the app is put together: the design and its invariants, the module map,
the async event loop, and the inline viewport's frame pipeline — how
committed rows, the live region and the overlays reach the terminal. Read
[design.md](design.md) before changing anything under `src/tui/`, `src/term.rs`
or the live-region geometry in `src/ui/layout.rs`, and
[tui-design.md](tui-design.md) before changing anything a user sees.

| Page | What it covers | Code |
| --- | --- | --- |
| [design.md](design.md) | The whole design: the inline TUI's runtime model, the four invariants (one stdin reader, prefix-stable wrap, content-anchored viewport, tool/overlay interleaving), data flow, known limits | `src/lib.rs`, `src/app/types.rs`, `src/ui/layout.rs`, `src/ui/wrap.rs`, `src/stream/mod.rs` |
| [tui-design.md](tui-design.md) | The design language everything on screen follows: building from the sibling, the colour roles and glyphs, page anatomy and families, hint dialects, keys, cells, the live region, copy, and every page with the sibling it was built from. `CLAUDE.md` loads it whole | `src/ui/theme.rs`, `src/ui/palette.rs`, `src/ui/model_view.rs`, `src/ui/*_view.rs`, `src/ui/tests/tui_design.rs` |
| [windows.md](windows.md) | Native Windows console startup, captured PowerShell, process lifetime and verification | `src/term.rs`, `src/subprocess.rs`, `src/tui/headless.rs` |
| [module-layout.md](module-layout.md) | Where every module lives in `src/app/`, `src/ui/`, `src/tui/` and `src/stream/`, and how the splits kept every public path | `src/app/mod.rs`, `src/ui/mod.rs`, `src/tui/mod.rs`, `src/stream/mod.rs`, `tests/api_surface.rs` |
| [async-rewrite.md](async-rewrite.md) | The tokio `select!` loop: its sources, the frame scheduler, and why it replaced the blocking loop | `src/tui/event_loop.rs`, `src/frame.rs` |
| [flicker.md](flicker.md) | Scrollback commits queue and land inside the draw's synchronized update, and the terminal shifts the rows itself, so no frame shows the screen without the input box or rewrites it | `src/term.rs`, `src/term/moves.rs`, `src/term/output.rs`, `src/tui/view.rs`, `src/ui/live.rs` |
| [scrollback-refill.md](scrollback-refill.md) | A rewind, a resize or a `/resume` paints the screen first and writes the rows above it into the scrollback between the frames that follow | `src/term.rs`, `src/term/backlog.rs`, `src/ui/scrollback.rs`, `src/term/ssh.rs`, `src/tui/refill.rs`, `examples/rewind_probe.rs` |
| [slow-stream.md](slow-stream.md) | A model streaming a few tokens a second: the token-sized chunker, in-place region repaints, the floor that keeps the box from hopping | `src/ui/stream_render.rs`, `src/ui/strip_floor.rs`, `src/term.rs`, `src/stream/dummy/script.rs` |
| [overlay-repaint.md](overlay-repaint.md) | Ctrl+O and Ctrl+D paint only the cells that changed, so text stays selectable while a turn streams | `src/term.rs` (`overlay_paint`), `src/tui/view.rs` |
| [view-flow.md](view-flow.md) | A framed inline page taller than the terminal anchors to the bottom and flows its top into scrollback; short terminals get compact pages instead | `src/ui/view_flow.rs`, `src/ui/model_view.rs` |
| [strip-flow.md](strip-flow.md) | The streaming strip above the box is budgeted, and what it cannot paint flows into scrollback, frozen, instead of vanishing | `src/ui/live.rs`, `src/ui/layout.rs` |

Related: [performance/input-latency.md](../performance/input-latency.md) for
what a keystroke waits behind, and [testing/smoke.md](../testing/smoke.md) for
how this boundary is tested.
