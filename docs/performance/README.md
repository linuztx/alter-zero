# Performance

Measured budgets, and the rules that keep them: resident memory, idle CPU, the
idle text layout, key-to-paint latency, the time to the first frame, the size
of the shipped binary, and build time.
Each page records its measurements and what was tried and refused, so read it
before "optimising" the same thing again.

| Page | What it covers | Code |
| --- | --- | --- |
| [memory.md](memory.md) | Resident memory across four coding agents, what the app holds, what each fix bought, and the rules that keep it small | `scripts/idle_mem.py`, `tests/*_memory.rs`, `examples/mem_probe.rs`, `src/images/fitted.rs`, `src/llm/body.rs`, `src/json_text.rs` |
| [idle-cpu.md](idle-cpu.md) | Idle CPU across four coding agents and how Alter Zero avoids unnecessary frames and wakeups at rest | `scripts/idle_mem.py --cpu`, `src/ui/animation.rs`, `src/tui/view.rs`, `src/stream/cancel.rs`, `src/permission.rs`, `src/ask.rs`, `src/background.rs`, `scripts/smoke/phases/179-idlecpu.sh` |
| [text-layout.md](text-layout.md) | The idle text layout: a linker script gathers the functions a session runs, at rest, with MCP servers, resumed and in use, and `check` names what its lists lack | `.cargo/config.toml`, `build.rs`, `layout/`, `scripts/text_layout.sh`, `scripts/text_layout/`, `tests/text_layout.rs` |
| [input-latency.md](input-latency.md) | CPU while editing across four coding agents and how Alter Zero keeps keystrokes responsive during a turn | `scripts/active_cpu.py`, `src/frame.rs`, `src/tui/event_loop.rs`, `src/ui/frame_memo.rs`, `src/term/output.rs`, `src/term/cells.rs`, `examples/latency_probe.rs` |
| [startup.md](startup.md) | Time to first input across four coding agents and where Alter Zero spends time before its first frame | `scripts/active_cpu.py`, `examples/startup_probe.rs`, `src/tui/bootstrap.rs`, `src/main.rs`, `src/checkpoint.rs`, `src/llm/backend.rs`, `src/tui/history_store.rs`, `src/builtins.rs`, `build.rs` |
| [binary-size.md](binary-size.md) | The `dist` profile and what the shipped binary carries | `Cargo.toml` (`[profile.dist]`), `scripts/release.sh` |
| [build-time.md](build-time.md) | Release and test build time: what each knob bought, and what was refused | `Cargo.toml`, `.cargo/config.toml`, `scripts/build_timings.py` |
