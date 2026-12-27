# Testing

How the app is tested beyond its unit tests. The terminal boundary
(`src/main.rs`, `src/tui/`, `src/term.rs`) is verified by driving the real
binary in tmux, and every scripted screen comes from the offline backend.
Which check to run after a change is [AGENTS.md](../../AGENTS.md)'s table.

| Page | What it covers | Code |
| --- | --- | --- |
| [smoke.md](smoke.md) | The smoke suite: the runner, one file per phase, the shared vocabulary, selecting phases, the selftest | `scripts/smoke.sh`, `scripts/smoke/lib.sh`, `scripts/smoke/phases/`, `scripts/smoke/selftest.sh` |
| [test-time.md](test-time.md) | What a change waits for before its tests answer: what runs when, the tests that wait, and compiling | `.cargo/config.toml` |
| [dummy-backend.md](dummy-backend.md) | The offline `DummyAi` and its scenario registry: which demo a prompt plays, and how to add one | `src/stream/dummy/` |

Memory gates (`tests/*_memory.rs`) are described in
[performance/memory.md](../performance/memory.md).
