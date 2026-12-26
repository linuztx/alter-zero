# Test time

What a change waits for before its tests answer, and what keeps that short.
Measured on four cores and 15 GB with the pinned toolchain unless it says
otherwise.

## What runs when

Everything is tested before a change is merged. Not everything has to be tested
after every edit:

| When | What | Where |
| --- | --- | --- |
| after an edit | the unit tests of the module it touched; `AGENTS.md` maps the change to the filter | your machine |
| before the change is done | the smoke phases it can break, `scripts/smoke.sh --changed` (`docs/testing/smoke.md`), then the gate, once | your machine |
| on every push to a pull request or `main` | the gate on Linux, macOS and Windows, and every smoke phase | CI, side by side (`docs/distribution/release.md` *CI*) |

A choice made on your machine may miss something, because CI runs everything.
What CI leaves out or divides up may not, so selftests hold
`scripts/ci_test.sh` and `--shard` to covering all of it.

## The tests wait more than they compute

The library's 9,674 unit tests need 68 s of processor time and took 128 s at
libtest's default of a thread a core. 129 of them run for a second or more, in
the real time of a terminal, a shell or a scripted turn, and those held all
four threads while thousands of quick ones queued. `RUST_TEST_THREADS` in
`.cargo/config.toml` is 16:

| threads | unit tests |
| --- | --- |
| 4, a thread a core | 128 s |
| **16** | **41 s** |
| 32 | 30 s |

Sixteen rather than thirty-two leaves room on CI's three-core Macs for the
tests that hold a frame budget. A variable set in the shell wins, and so does
`-- --test-threads=N`.

Before making a slow test faster, find what it waits for. `tests/headless.rs`
was the slowest file on every system, for two reasons that had nothing to do
with what it checks:

| what it waited for | before | after |
| --- | --- | --- |
| the offline demo's pauses, there for someone watching (`docs/testing/dummy-backend.md`) | 8 s | 4 s |
| on Windows, PowerShell reading forty modules to find a cmdlet (`docs/architecture/windows.md`) | 263 to 482 s | 7 to 10 s |

## The rest is compiling

The unit tests are one program of the whole crate, and one line changed means
building it again, whichever tests are then run:

| | |
| --- | --- |
| every test program, from nothing | 8 min 16 s |
| the unit tests' program, after a one-line edit | 84 to 88 s |

So a narrow filter saves the tests' own time, never the build's, and
`cargo check --lib` is the cheap way to find out that something does not
compile. What the build settings are worth is in
`docs/performance/build-time.md`.
