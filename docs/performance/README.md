# Performance

Measured budgets, and the rules that keep them: resident memory, the idle text
layout, key-to-paint latency, what an idle session spends, the size of the
shipped binary, and build time.
Each page records its measurements and what was tried and refused, so read it
before "optimising" the same thing again.

| Page | What it covers | Code |
| --- | --- | --- |
| [memory.md](memory.md) | Resident memory: what the app holds, what each fix bought, and the rules that keep it small | `tests/*_memory.rs`, `examples/mem_probe.rs`, `src/images/fitted.rs`, `src/llm/body.rs` |
| [text-layout.md](text-layout.md) | The idle text layout: a linker script gathers the functions an idle session runs | `build.rs`, `layout/`, `scripts/text_layout.sh`, `tests/text_layout.rs` |
| [input-latency.md](input-latency.md) | A key is shown when it is typed: the frame scheduler's floors, the loop's order, the transcript worker | `src/frame.rs`, `src/tui/event_loop.rs`, `src/ui/frame_memo.rs`, `src/term/output.rs`, `examples/latency_probe.rs` |
| [idle.md](idle.md) | A session that waits costs what it shows: frames booked for when the screen changes, waits woken by what they wait on | `src/wake.rs`, `src/app/views.rs`, `src/tui/view.rs`, `src/background.rs`, `scripts/smoke/phases/179-idle.sh` |
| [binary-size.md](binary-size.md) | The `dist` profile and what the shipped binary carries | `Cargo.toml` (`[profile.dist]`), `scripts/release.sh` |
| [build-time.md](build-time.md) | Release build time: what each knob bought, and what was refused | `Cargo.toml`, `scripts/build_timings.py` |
